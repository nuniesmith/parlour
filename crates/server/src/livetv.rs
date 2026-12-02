//! Live TV source refreshes on the Postgres queue (LTV3, D43).
//!
//! - **The schedule.** The once-a-minute tick that queues podcast
//!   checks (`crate::podcasts::spawn`) also looks for Live TV sources
//!   whose refresh is due (`parlour_catalog::livetv_refresh::
//!   due_sources`: an `m3u` source or (LTV8) a tuner, under 24
//!   failures in a row, whose cron schedule has fired since its last
//!   refresh) and, when there
//!   are some, queues one `refresh_livetv` job with
//!   `{"trigger": "schedule"}`, unless one is already waiting, or one
//!   started within the hour is still running.
//! - **The job.** A worker of its own (a provider can be slow, and
//!   must never hold up scans or podcast checks) claims it and
//!   refreshes the sources that are due when it runs. A job queued
//!   with `{"source_id": …}` refreshes that one source whatever its
//!   schedule says ("refresh now"). A source's failure is recorded on
//!   the source and listed on the job by the source's name; only a
//!   database error fails the job.
//! - **Activity** gets one entry per source refreshed:
//!   `livetv.refreshed` (applied, or unchanged since the last one),
//!   `livetv.failed`, or `livetv.uploaded` for a file an admin sent.
//! - **The notice** for sources failing repeatedly is reconciled with
//!   the others (`notices.rs`).
//! - **Logos** (LTV4). After a source's playlist is applied, the job
//!   brings its library's channel logos into the artwork cache
//!   (`parlour_catalog::livetv_channels::cache_logos`). A job queued
//!   with `{"logos": <library id>}` does only that, for one library:
//!   the admin routes queue one when channels are made or their first
//!   stream changes, and the sources page's "Fetch logos" does too. A
//!   logo that can't be cached is listed on the job by the channel's
//!   name, never by its address.
//!
//! Routes (admins only; everyone else gets the admin surface's 404):
//! - `POST /api/v1/admin/livetv/sources/{id}/refresh` — "refresh now":
//!   queues `{"source_id"}` (202, the job). A second click while it
//!   waits returns the same job. It counts toward the failures like a
//!   scheduled refresh. LTV4's sources page carries the button.
//! - `POST /api/v1/admin/livetv/sources/{id}/playlist` (the file as
//!   the body, plain or gzip, up to the fetch's cap) — apply an
//!   uploaded playlist now, by the same rules as a fetched one
//!   (200, what it changed). A file the guard refuses (not an M3U, an
//!   HLS stream playlist, no entries) is a 400 that changes nothing.
//!
//! Secrets (TODO Phase 13, reading 5): a source's address and its
//! streams' URLs are never logged, never put in a job, a notice,
//! Activity or an error. Everything here names a source by its name.

use std::path::{Path as FsPath, PathBuf};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use parlour_catalog::livetv_refresh::{
    self, ApplyReport, RefreshOutcome, UploadOutcome, MAX_PLAYLIST_BYTES,
};
use serde::Serialize;
use uuid::Uuid;

use crate::activity::{self, Entry};
use crate::auth::AdminUser;
use crate::error::AppError;
use crate::http::AppState;

/// The payload marker of a scheduled refresh.
pub const SCHEDULE: &str = "schedule";

/// Queue a scheduled refresh if any source is due at `now` and no
/// refresh is already waiting. A `running` job that started over an
/// hour ago doesn't count (a restart can leave one behind). Returns
/// the new job's id.
pub async fn tick(
    pool: &parlour_db::PgPool,
    now: DateTime<Utc>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let due = livetv_refresh::due_sources(pool, now).await?;
    if due.is_empty() {
        return Ok(None);
    }
    let (busy,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (
             SELECT 1 FROM jobs
             WHERE kind = 'refresh_livetv'
               AND (status = 'queued'
                    OR (status = 'running' AND started_at > now() - interval '1 hour'))
         )",
    )
    .fetch_one(pool)
    .await?;
    if busy {
        return Ok(None);
    }
    let id = parlour_jobs::enqueue(
        pool,
        parlour_jobs::JobKind::RefreshLiveTv,
        None,
        serde_json::json!({ "trigger": SCHEDULE }),
    )
    .await?;
    tracing::info!(job_id = %id, due = due.len(), "live tv refresh queued");
    Ok(Some(id))
}

/// What a run did, for the job's result.
#[derive(Debug, Default, Clone, Serialize)]
pub struct RunSummary {
    pub sources: usize,
    pub applied: usize,
    pub not_modified: usize,
    pub failed: usize,
    pub new_streams: usize,
    pub changed_streams: usize,
    pub gone_streams: usize,
    pub returned_streams: usize,
    pub channels_added: usize,
    /// LTV4: channel logos fetched into the artwork cache, and those
    /// that couldn't be.
    pub logos_cached: usize,
    pub logos_failed: usize,
}

/// A source's name and its library's, for sentences.
async fn names(pool: &parlour_db::PgPool, source_id: Uuid) -> (String, String) {
    let row: Result<Option<(String, String)>, _> = sqlx::query_as(
        "SELECT s.name, l.name FROM livetv_sources s JOIN libraries l ON l.id = s.library_id
         WHERE s.id = $1",
    )
    .bind(source_id)
    .fetch_optional(pool)
    .await;
    match row {
        Ok(Some(names)) => names,
        _ => ("a source".to_string(), "Live TV".to_string()),
    }
}

/// What a source's list is called in a sentence: a tuner's is its
/// lineup (LTV8), anything else's its playlist.
async fn list_word(pool: &parlour_db::PgPool, source_id: Uuid) -> &'static str {
    let kind: Option<(String,)> = sqlx::query_as("SELECT kind FROM livetv_sources WHERE id = $1")
        .bind(source_id)
        .fetch_optional(pool)
        .await
        .unwrap_or(None);
    match kind {
        Some((k,)) if k == "hdhomerun" => "lineup",
        _ => "playlist",
    }
}

/// "12 streams: 2 new, 1 changed, 1 gone, 1 back; 2 channels added".
fn report_sentence(r: &ApplyReport) -> String {
    let mut parts = Vec::new();
    for (n, what) in [
        (r.new, "new"),
        (r.changed, "changed"),
        (r.gone, "gone"),
        (r.returned, "back"),
    ] {
        if n > 0 {
            parts.push(format!("{n} {what}"));
        }
    }
    let streams = if r.entries == 1 { "stream" } else { "streams" };
    let mut s = if parts.is_empty() {
        format!("{} {streams}, no changes", r.entries)
    } else {
        format!("{} {streams}: {}", r.entries, parts.join(", "))
    };
    if r.channels_added > 0 {
        let channels = if r.channels_added == 1 {
            "channel"
        } else {
            "channels"
        };
        s.push_str(&format!("; {} {channels} added", r.channels_added));
    }
    if let Some(n) = r.tuners {
        s.push_str(&format!("; {n} tuner{}", if n == 1 { "" } else { "s" }));
    }
    s
}

/// The Activity entry for one refresh. `None` for a kind of source
/// that doesn't refresh.
fn activity_entry(
    source: &str,
    library: &str,
    source_id: Uuid,
    trigger: &str,
    outcome: &RefreshOutcome,
) -> Option<Entry> {
    let detail = |extra: serde_json::Value| {
        let mut d = serde_json::json!({
            "source_id": source_id,
            "source": source,
            "library": library,
            "trigger": trigger,
        });
        if let (Some(d), Some(extra)) = (d.as_object_mut(), extra.as_object()) {
            d.extend(extra.clone());
        }
        d
    };
    Some(match outcome {
        RefreshOutcome::NotModified => Entry::system(
            "livetv.refreshed",
            format!(
                "Live TV source {source} ({library}) refreshed: unchanged since the last refresh"
            ),
        )
        .detail(detail(serde_json::json!({ "outcome": "not_modified" }))),
        RefreshOutcome::Applied(report) => Entry::system(
            "livetv.refreshed",
            format!(
                "Live TV source {source} ({library}) refreshed: {}",
                report_sentence(report)
            ),
        )
        .detail(detail(
            serde_json::json!({ "outcome": "applied", "report": report }),
        )),
        RefreshOutcome::Failed {
            error,
            consecutive_failures,
            schedule_stopped,
        } => Entry::system(
            "livetv.failed",
            format!(
                "Live TV source {source} ({library}) wasn't refreshed: {error}. Nothing was changed"
            ),
        )
        .detail(detail(serde_json::json!({
            "outcome": "failed",
            "error": error,
            "consecutive_failures": consecutive_failures,
            "schedule_stopped": schedule_stopped,
        }))),
        RefreshOutcome::Unsupported => return None,
    })
}

/// The payload key of a logos-only job (LTV4).
pub const LOGOS: &str = "logos";

/// Queue a logos-only job for a library, unless one is already waiting
/// (that one is returned).
pub async fn queue_logos(pool: &parlour_db::PgPool, library_id: Uuid) -> Result<Uuid, sqlx::Error> {
    let waiting: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM jobs
         WHERE kind = 'refresh_livetv' AND status = 'queued' AND payload->>'logos' = $1
         ORDER BY created_at LIMIT 1",
    )
    .bind(library_id.to_string())
    .fetch_optional(pool)
    .await?;
    if let Some((id,)) = waiting {
        return Ok(id);
    }
    parlour_jobs::enqueue(
        pool,
        parlour_jobs::JobKind::RefreshLiveTv,
        None,
        serde_json::json!({ LOGOS: library_id }),
    )
    .await
}

/// Cache one library's logos, listing each failure on the job by the
/// channel's name.
async fn logos_for(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    artwork_dir: &FsPath,
    library_id: Uuid,
    job_id: Uuid,
    summary: &mut RunSummary,
) -> Result<(), sqlx::Error> {
    let report =
        parlour_catalog::livetv_channels::cache_logos(pool, http, artwork_dir, library_id).await?;
    summary.logos_cached += report.cached;
    summary.logos_failed += report.failed;
    for (channel, why) in &report.failures {
        let message = format!("the logo wasn't cached: {why}");
        let _ = parlour_jobs::add_error(pool, job_id, Some(channel), &message).await;
    }
    Ok(())
}

/// Run one claimed `refresh_livetv` job. `artwork_dir` is where logos
/// are cached; `None` leaves them alone (tests that don't look at them).
pub async fn run_refresh_job_claimed(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    job: parlour_jobs::Job,
    artwork_dir: Option<&FsPath>,
) {
    if let Some(library) = job.payload.get(LOGOS) {
        let Some(library_id) = library.as_str().and_then(|s| Uuid::parse_str(s).ok()) else {
            let _ = parlour_jobs::fail(pool, job.id, "the job names no valid library").await;
            return;
        };
        let mut summary = RunSummary::default();
        let result = match artwork_dir {
            Some(dir) => logos_for(pool, http, dir, library_id, job.id, &mut summary).await,
            None => Ok(()),
        };
        match result {
            Ok(()) => {
                let value = serde_json::to_value(&summary).unwrap_or(serde_json::Value::Null);
                let _ = parlour_jobs::set_result(pool, job.id, value).await;
                let _ = parlour_jobs::complete(pool, job.id).await;
            }
            Err(e) => {
                tracing::warn!(job_id = %job.id, error = %e, "live tv logos failed");
                let _ = parlour_jobs::fail(pool, job.id, &e.to_string()).await;
            }
        }
        return;
    }
    let trigger = if job.payload.get("source_id").is_some() {
        "manual"
    } else {
        SCHEDULE
    };
    let sources: Result<Vec<(Uuid, String)>, sqlx::Error> = match job.payload.get("source_id") {
        Some(id) => match id.as_str().and_then(|s| Uuid::parse_str(s).ok()) {
            Some(id) => {
                sqlx::query_as("SELECT id, name FROM livetv_sources WHERE id = $1")
                    .bind(id)
                    .fetch_all(pool)
                    .await
            }
            None => {
                let _ = parlour_jobs::fail(pool, job.id, "the job names no valid source").await;
                return;
            }
        },
        None => livetv_refresh::due_sources(pool, Utc::now()).await,
    };
    let result = match sources {
        Ok(sources) => refresh_sources(pool, http, &sources, job.id, trigger, artwork_dir).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(summary) => {
            tracing::info!(job_id = %job.id, sources = summary.sources,
                applied = summary.applied, not_modified = summary.not_modified,
                failed = summary.failed, new_streams = summary.new_streams,
                gone_streams = summary.gone_streams, "live tv refresh finished");
            let value = serde_json::to_value(&summary).unwrap_or(serde_json::Value::Null);
            let _ = parlour_jobs::set_result(pool, job.id, value).await;
            let _ = parlour_jobs::complete(pool, job.id).await;
        }
        Err(e) => {
            tracing::warn!(job_id = %job.id, error = %e, "live tv refresh failed");
            let _ = parlour_jobs::fail(pool, job.id, &e.to_string()).await;
        }
    }
}

/// Refresh each source in turn, recording each one's Activity and
/// listing each failure on the job by the source's name.
async fn refresh_sources(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    sources: &[(Uuid, String)],
    job_id: Uuid,
    trigger: &str,
    artwork_dir: Option<&FsPath>,
) -> Result<RunSummary, sqlx::Error> {
    let mut summary = RunSummary::default();
    let mut libraries: Vec<Uuid> = Vec::new();
    let total = i32::try_from(sources.len()).unwrap_or(i32::MAX);
    let _ = parlour_jobs::set_progress(pool, job_id, 0, total).await;
    for (done, (id, name)) in sources.iter().enumerate() {
        let Some(outcome) = livetv_refresh::refresh_source(pool, http, *id).await? else {
            continue; // removed meanwhile
        };
        summary.sources += 1;
        match &outcome {
            RefreshOutcome::NotModified => summary.not_modified += 1,
            RefreshOutcome::Applied(r) => {
                summary.applied += 1;
                let library: Option<(Uuid,)> =
                    sqlx::query_as("SELECT library_id FROM livetv_sources WHERE id = $1")
                        .bind(id)
                        .fetch_optional(pool)
                        .await?;
                if let Some((library,)) = library {
                    if !libraries.contains(&library) {
                        libraries.push(library);
                    }
                }
                summary.new_streams += r.new;
                summary.changed_streams += r.changed;
                summary.gone_streams += r.gone;
                summary.returned_streams += r.returned;
                summary.channels_added += r.channels_added;
            }
            RefreshOutcome::Failed { error, .. } => {
                summary.failed += 1;
                tracing::info!(source_id = %id, reason = %error, "live tv source not refreshed");
                let message = format!(
                    "the {} wasn't refreshed: {error}",
                    list_word(pool, *id).await
                );
                let _ = parlour_jobs::add_error(pool, job_id, Some(name), &message).await;
            }
            RefreshOutcome::Unsupported => {
                let _ = parlour_jobs::add_error(
                    pool,
                    job_id,
                    Some(name),
                    "this kind of source isn't refreshed",
                )
                .await;
            }
        }
        let (source, library) = names(pool, *id).await;
        if let Some(entry) = activity_entry(&source, &library, *id, trigger, &outcome) {
            activity::record(pool, entry).await;
        }
        let done = i32::try_from(done + 1).unwrap_or(i32::MAX);
        let _ = parlour_jobs::set_progress(pool, job_id, done, total).await;
    }
    // LTV4: the applied libraries' logos follow their streams.
    if let Some(dir) = artwork_dir {
        for library in libraries {
            logos_for(pool, http, dir, library, job_id, &mut summary).await?;
        }
    }
    Ok(summary)
}

/// Start the refresh worker. Called once from `main`; the schedule
/// rides the podcast tick (`crate::podcasts::spawn`), and tests drive
/// both by hand.
pub fn spawn_worker(pool: parlour_db::PgPool, artwork_dir: PathBuf) {
    tokio::spawn(async move {
        let http = parlour_catalog::podcasts::http_client();
        loop {
            match parlour_jobs::claim_next(&pool, parlour_jobs::JobKind::RefreshLiveTv).await {
                Ok(Some(job)) => {
                    run_refresh_job_claimed(&pool, &http, job, Some(&artwork_dir)).await
                }
                Ok(None) => tokio::time::sleep(Duration::from_secs(3)).await,
                Err(e) => {
                    tracing::warn!(error = %e, "live tv job claim failed");
                    tokio::time::sleep(Duration::from_secs(10)).await;
                }
            }
        }
    });
}

// ---------------------------------------------------------------- routes

fn parse_source_id(id: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound("no such source".into()))
}

async fn source_kind(state: &AppState, id: Uuid) -> Result<String, AppError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT kind FROM livetv_sources WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(AppError::from)?;
    row.map(|(k,)| k)
        .ok_or_else(|| AppError::NotFound("no such source".into()))
}

/// Queue "refresh now" for a source, unless one is already waiting
/// (that one is returned). LTV4's add-a-source queues one too.
pub async fn queue_refresh(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let waiting: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM jobs
         WHERE kind = 'refresh_livetv' AND status = 'queued' AND payload->>'source_id' = $1
         ORDER BY created_at LIMIT 1",
    )
    .bind(source_id.to_string())
    .fetch_optional(pool)
    .await?;
    match waiting {
        Some((job,)) => Ok(job),
        None => {
            parlour_jobs::enqueue(
                pool,
                parlour_jobs::JobKind::RefreshLiveTv,
                None,
                serde_json::json!({ "source_id": source_id }),
            )
            .await
        }
    }
}

async fn refresh_now(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let id = parse_source_id(&id)?;
    if !matches!(source_kind(&state, id).await?.as_str(), "m3u" | "hdhomerun") {
        return Err(AppError::BadRequest(
            "This kind of source isn't refreshed.".into(),
        ));
    }
    let job_id = queue_refresh(&state.pool, id)
        .await
        .map_err(AppError::from)?;
    let job = parlour_jobs::get(&state.pool, job_id)
        .await
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::Internal("job vanished".into()))?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

async fn upload_playlist(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<ApplyReport>, AppError> {
    let id = parse_source_id(&id)?;
    let outcome = livetv_refresh::apply_upload(&state.pool, id, body.to_vec())
        .await
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::NotFound("no such source".into()))?;
    match outcome {
        UploadOutcome::Refused(why) => Err(AppError::BadRequest(format!(
            "That file can't be used: {why}."
        ))),
        UploadOutcome::Applied(report) => {
            let (source, library) = names(&state.pool, id).await;
            activity::record(
                &state.pool,
                Entry::by_user(
                    "livetv.uploaded",
                    admin.0.user_id,
                    &admin.0.username,
                    format!(
                        "{} uploaded a playlist for Live TV source {source} ({library}): {}",
                        admin.0.username,
                        report_sentence(&report)
                    ),
                )
                .detail(serde_json::json!({
                    "source_id": id,
                    "source": source,
                    "library": library,
                    "trigger": "upload",
                    "outcome": "applied",
                    "report": report,
                })),
            )
            .await;
            // LTV4: the library's logos follow the applied file, as
            // after a fetched refresh.
            let library: Option<(Uuid,)> =
                sqlx::query_as("SELECT library_id FROM livetv_sources WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&state.pool)
                    .await
                    .map_err(AppError::from)?;
            if let Some((library,)) = library {
                queue_logos(&state.pool, library)
                    .await
                    .map_err(AppError::from)?;
            }
            Ok(Json(report))
        }
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/admin/livetv/sources/{id}/refresh",
            post(refresh_now),
        )
        .route(
            "/api/v1/admin/livetv/sources/{id}/playlist",
            // A playlist can outgrow the default 2 MB body limit; the
            // fetch's own cap applies instead.
            post(upload_playlist).layer(DefaultBodyLimit::max(MAX_PLAYLIST_BYTES)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(entries: usize, new: usize, gone: usize, channels: usize) -> ApplyReport {
        ApplyReport {
            entries,
            new,
            gone,
            channels_added: channels,
            ..ApplyReport::default()
        }
    }

    #[test]
    fn reports_read_as_sentences() {
        assert_eq!(
            report_sentence(&report(4, 4, 0, 4)),
            "4 streams: 4 new; 4 channels added"
        );
        assert_eq!(report_sentence(&report(1, 0, 0, 0)), "1 stream, no changes");
        let mut r = report(12, 2, 1, 1);
        r.changed = 1;
        r.returned = 1;
        assert_eq!(
            report_sentence(&r),
            "12 streams: 2 new, 1 changed, 1 gone, 1 back; 1 channel added"
        );
        // LTV8: a tuner's refresh says how many tuners it read.
        let mut r = report(5, 0, 0, 0);
        r.tuners = Some(3);
        assert_eq!(report_sentence(&r), "5 streams, no changes; 3 tuners");
    }

    #[test]
    fn activity_names_the_source_never_an_address() {
        let id = Uuid::from_u128(7);
        let failed = RefreshOutcome::Failed {
            error: "the playlist's address answered HTTP 503".into(),
            consecutive_failures: 3,
            schedule_stopped: false,
        };
        let entry = activity_entry("Harbour IPTV", "Live TV", id, "schedule", &failed).unwrap();
        assert_eq!(entry.kind, "livetv.failed");
        assert_eq!(
            entry.summary,
            "Live TV source Harbour IPTV (Live TV) wasn't refreshed: \
             the playlist's address answered HTTP 503. Nothing was changed"
        );
        assert_eq!(entry.detail["consecutive_failures"], 3);
        assert_eq!(entry.detail["trigger"], "schedule");
        let applied = RefreshOutcome::Applied(report(4, 4, 0, 4));
        let entry = activity_entry("Harbour IPTV", "Live TV", id, "manual", &applied).unwrap();
        assert_eq!(entry.kind, "livetv.refreshed");
        assert_eq!(entry.detail["report"]["new"], 4);
        assert_eq!(entry.detail["source_id"], id.to_string());
        let entry = activity_entry(
            "Harbour IPTV",
            "Live TV",
            id,
            "manual",
            &RefreshOutcome::NotModified,
        )
        .unwrap();
        assert!(entry.summary.ends_with("unchanged since the last refresh"));
        assert!(activity_entry(
            "Tuner",
            "Live TV",
            id,
            "manual",
            &RefreshOutcome::Unsupported
        )
        .is_none());
    }
}

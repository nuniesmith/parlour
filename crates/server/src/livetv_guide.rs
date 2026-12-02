//! LTV5: the Live TV guide (XMLTV), Server → Live TV → Guide. The
//! rules are in `parlour_catalog::livetv_guide` (refresh, window,
//! matching) and `parlour_catalog::livetv_xmltv` (the parse), and in
//! TODO.md, Phase 13, LTV5 and its readings.
//!
//! - **The schedule.** The once-a-minute podcast tick also queues one
//!   `refresh_livetv_guide` job with `{"trigger": "schedule"}` when a
//!   guide source is due (its cron, `30 9 * * *` by default, fired since
//!   its last refresh; under 24 failures in a row), unless one is
//!   waiting or one started within the hour is running.
//! - **The job.** A worker of its own: a guide is large and slow, and
//!   must never hold up playlist refreshes. `{"guide_source_id"}`
//!   refreshes one source whatever its schedule ("refresh now"). A
//!   source's failure is recorded on the source and listed on the job by
//!   its name; only a database error fails the job.
//! - **Activity** gets one entry per source per refresh:
//!   `livetv.guide_refreshed` (applied, or unchanged), `livetv.guide_failed`,
//!   or `livetv.guide_uploaded`; and `livetv.guide_source_added`,
//!   `…_changed`, `…_removed` for an admin's edits. Guide links set by
//!   hand write none (as LTV4's channel edits don't).
//! - **The notice** for a guide failing repeatedly
//!   (`livetv_guide_failing:{id}`) is reconciled with the others
//!   (`notices.rs`), on POD2's numbers.
//! - **Pruning.** The 15-minute tick deletes programmes that ended
//!   before the window ([`prune`]).
//!
//! Routes (admins only; everyone else gets the admin surface's 404):
//! - `GET  /api/v1/admin/livetv/libraries/{id}/guide-sources` — the
//!   library's guide sources, by priority, with refresh state and counts.
//! - `POST /api/v1/admin/livetv/libraries/{id}/guide-sources` `{"name",
//!   "address" | "suggestion": {"source_id", "key"}, "user_agent"?,
//!   "priority"?, "refresh_schedule"?}` — add one (201); the first
//!   refresh is queued at once. A suggestion is added by its key, so the
//!   address never passes through the page.
//! - `GET  /api/v1/admin/livetv/libraries/{id}/guide-suggestions` — the
//!   guide addresses the library's playlists name (`url-tvg`), read from
//!   each playlist now: the playlist, the host and a key; never added by
//!   themselves (D42).
//! - `GET`/`PUT`/`DELETE /api/v1/admin/livetv/guide-sources/{id}` — one
//!   source; change name, address, User-Agent, priority, schedule;
//!   remove (its channels' links go back to automatic matching).
//! - `POST /api/v1/admin/livetv/guide-sources/{id}/refresh` — "refresh
//!   now" (202, the job).
//! - `POST /api/v1/admin/livetv/guide-sources/{id}/guide` (the file as
//!   the body, plain or gzip) — apply an uploaded guide now (200); a
//!   file the guard refuses is a 400 that changes nothing.
//! - `GET  /api/v1/admin/livetv/libraries/{id}/guide` — every channel
//!   with its guide link (how it was made, the guide channel, its
//!   source, what is on now), the counts, and the unmatched ones.
//! - `GET  /api/v1/admin/livetv/libraries/{id}/guide-channels?q=` — the
//!   guide channels to link by hand (up to 100, searched by id or name).
//! - `PUT  /api/v1/admin/livetv/channels/{id}/guide` `{"link": "auto" |
//!   "none" | "manual", "guide_channel_id"?}` — the override.
//! - `POST /api/v1/admin/livetv/libraries/{id}/guide/match` — match the
//!   library's channels again now.
//!
//! Secrets (TODO Phase 13, reading 5): a guide's address is never sent
//! back (its host, and whether it holds credentials), nor logged, nor
//! put in a job, notice, Activity entry or error. Nor is an icon's.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use parlour_catalog::livetv_channels::{address_summary, is_fetchable};
use parlour_catalog::livetv_guide::{
    self as guide, GuideOutcome, GuideReport, GuideUploadOutcome, MatchReport, Suggestions,
    MAX_FAILED_REFRESHES,
};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::activity::{self, Entry};
use crate::auth::AdminUser;
use crate::error::AppError;
use crate::http::AppState;

/// The payload marker of a scheduled refresh.
pub const SCHEDULE: &str = "schedule";
/// The payload key of a one-source refresh.
pub const SOURCE: &str = "guide_source_id";
/// The longest guide source name kept.
const MAX_NAME: usize = 200;
const MAX_USER_AGENT: usize = 500;
/// The highest priority number (lower first).
const MAX_PRIORITY: i32 = 1000;

fn db(e: sqlx::Error) -> AppError {
    AppError::from(e)
}

// ------------------------------------------------------------ the job

/// Queue a scheduled guide refresh if any source is due at `now` and
/// none is already waiting (a `running` one over an hour old doesn't
/// count). Returns the new job's id.
pub async fn tick(
    pool: &parlour_db::PgPool,
    now: DateTime<Utc>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let due = guide::due_guide_sources(pool, now).await?;
    if due.is_empty() {
        return Ok(None);
    }
    let (busy,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (
             SELECT 1 FROM jobs
             WHERE kind = 'refresh_livetv_guide'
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
        parlour_jobs::JobKind::RefreshLiveTvGuide,
        None,
        serde_json::json!({ "trigger": SCHEDULE }),
    )
    .await?;
    tracing::info!(job_id = %id, due = due.len(), "live tv guide refresh queued");
    Ok(Some(id))
}

/// The 15-minute tick's part: programmes that ended before the window
/// go.
pub async fn prune(pool: &parlour_db::PgPool) {
    match guide::prune_programmes(pool, Utc::now()).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(programmes = n, "live tv guide pruned"),
        Err(e) => tracing::warn!(error = %e, "live tv guide prune failed"),
    }
}

/// What a run did, for the job's result.
#[derive(Debug, Default, Clone, Serialize)]
pub struct RunSummary {
    pub sources: usize,
    pub applied: usize,
    pub not_modified: usize,
    pub failed: usize,
    pub channels: usize,
    pub programmes: usize,
}

/// A guide source's name and its library's, for sentences.
async fn names(pool: &parlour_db::PgPool, source_id: Uuid) -> (String, String) {
    let row: Result<Option<(String, String)>, _> = sqlx::query_as(
        "SELECT s.name, l.name FROM livetv_guide_sources s
         JOIN libraries l ON l.id = s.library_id WHERE s.id = $1",
    )
    .bind(source_id)
    .fetch_optional(pool)
    .await;
    match row {
        Ok(Some(names)) => names,
        _ => ("a guide".to_string(), "Live TV".to_string()),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "40 channels, 1,200 programmes: 2 new channels, 1 gone; 38 channels
/// matched, 2 unmatched".
pub fn report_sentence(r: &GuideReport) -> String {
    let mut s = format!(
        "{}, {}",
        plural(r.channels, "channel", "channels"),
        plural(r.programmes, "programme", "programmes")
    );
    let mut parts = Vec::new();
    for (n, what) in [
        (r.new_channels, "new"),
        (r.gone_channels, "gone"),
        (r.returned_channels, "back"),
    ] {
        if n > 0 {
            parts.push(format!("{n} {what}"));
        }
    }
    if !parts.is_empty() {
        s.push_str(&format!(" ({})", parts.join(", ")));
    }
    let m = &r.matching;
    let matched = m.by_tvg_id + m.by_name + m.manual;
    if m.channels > 0 {
        s.push_str(&format!(
            "; {} of {} matched",
            matched,
            plural(m.channels, "channel", "channels")
        ));
    }
    s
}

/// The Activity entry for one refresh.
fn activity_entry(
    source: &str,
    library: &str,
    source_id: Uuid,
    trigger: &str,
    outcome: &GuideOutcome,
) -> Entry {
    let detail = |extra: serde_json::Value| {
        let mut d = serde_json::json!({
            "guide_source_id": source_id,
            "source": source,
            "library": library,
            "trigger": trigger,
        });
        if let (Some(d), Some(extra)) = (d.as_object_mut(), extra.as_object()) {
            d.extend(extra.clone());
        }
        d
    };
    match outcome {
        GuideOutcome::NotModified => Entry::system(
            "livetv.guide_refreshed",
            format!("Live TV guide {source} ({library}) refreshed: unchanged since the last refresh"),
        )
        .detail(detail(serde_json::json!({ "outcome": "not_modified" }))),
        GuideOutcome::Applied(report) => Entry::system(
            "livetv.guide_refreshed",
            format!(
                "Live TV guide {source} ({library}) refreshed: {}",
                report_sentence(report)
            ),
        )
        .detail(detail(
            serde_json::json!({ "outcome": "applied", "report": report }),
        )),
        GuideOutcome::Failed {
            error,
            consecutive_failures,
            schedule_stopped,
        } => Entry::system(
            "livetv.guide_failed",
            format!(
                "Live TV guide {source} ({library}) wasn't refreshed: {error}. The old guide is kept"
            ),
        )
        .detail(detail(serde_json::json!({
            "outcome": "failed",
            "error": error,
            "consecutive_failures": consecutive_failures,
            "schedule_stopped": schedule_stopped,
        }))),
    }
}

/// Run one claimed `refresh_livetv_guide` job.
pub async fn run_guide_job_claimed(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    job: parlour_jobs::Job,
) {
    let trigger = if job.payload.get(SOURCE).is_some() {
        "manual"
    } else {
        SCHEDULE
    };
    let sources: Result<Vec<(Uuid, String)>, sqlx::Error> = match job.payload.get(SOURCE) {
        Some(id) => match id.as_str().and_then(|s| Uuid::parse_str(s).ok()) {
            Some(id) => {
                sqlx::query_as("SELECT id, name FROM livetv_guide_sources WHERE id = $1")
                    .bind(id)
                    .fetch_all(pool)
                    .await
            }
            None => {
                let _ = parlour_jobs::fail(pool, job.id, "the job names no valid guide").await;
                return;
            }
        },
        None => guide::due_guide_sources(pool, Utc::now()).await,
    };
    let result = match sources {
        Ok(sources) => refresh_sources(pool, http, &sources, job.id, trigger).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(summary) => {
            tracing::info!(job_id = %job.id, sources = summary.sources,
                applied = summary.applied, not_modified = summary.not_modified,
                failed = summary.failed, programmes = summary.programmes,
                "live tv guide refresh finished");
            let value = serde_json::to_value(&summary).unwrap_or(serde_json::Value::Null);
            let _ = parlour_jobs::set_result(pool, job.id, value).await;
            let _ = parlour_jobs::complete(pool, job.id).await;
        }
        Err(e) => {
            tracing::warn!(job_id = %job.id, error = %e, "live tv guide refresh failed");
            let _ = parlour_jobs::fail(pool, job.id, &e.to_string()).await;
        }
    }
}

async fn refresh_sources(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    sources: &[(Uuid, String)],
    job_id: Uuid,
    trigger: &str,
) -> Result<RunSummary, sqlx::Error> {
    let mut summary = RunSummary::default();
    let total = i32::try_from(sources.len()).unwrap_or(i32::MAX);
    let _ = parlour_jobs::set_progress(pool, job_id, 0, total).await;
    for (done, (id, name)) in sources.iter().enumerate() {
        let Some(outcome) = guide::refresh_guide(pool, http, *id).await? else {
            continue; // removed meanwhile
        };
        summary.sources += 1;
        match &outcome {
            GuideOutcome::NotModified => summary.not_modified += 1,
            GuideOutcome::Applied(r) => {
                summary.applied += 1;
                summary.channels += r.channels;
                summary.programmes += r.programmes;
            }
            GuideOutcome::Failed { error, .. } => {
                summary.failed += 1;
                tracing::info!(guide_source_id = %id, reason = %error, "live tv guide not refreshed");
                let message = format!("the guide wasn't refreshed: {error}");
                let _ = parlour_jobs::add_error(pool, job_id, Some(name), &message).await;
            }
        }
        let (source, library) = names(pool, *id).await;
        activity::record(
            pool,
            activity_entry(&source, &library, *id, trigger, &outcome),
        )
        .await;
        let done = i32::try_from(done + 1).unwrap_or(i32::MAX);
        let _ = parlour_jobs::set_progress(pool, job_id, done, total).await;
    }
    Ok(summary)
}

/// Start the guide worker. Called once from `main`; the schedule rides
/// the podcast tick and the pruning the 15-minute tick.
pub fn spawn_worker(pool: parlour_db::PgPool) {
    tokio::spawn(async move {
        let http = parlour_catalog::podcasts::http_client();
        loop {
            match parlour_jobs::claim_next(&pool, parlour_jobs::JobKind::RefreshLiveTvGuide).await {
                Ok(Some(job)) => run_guide_job_claimed(&pool, &http, job).await,
                Ok(None) => tokio::time::sleep(Duration::from_secs(3)).await,
                Err(e) => {
                    tracing::warn!(error = %e, "live tv guide job claim failed");
                    tokio::time::sleep(Duration::from_secs(10)).await;
                }
            }
        }
    });
}

/// Queue "refresh now" for a guide source, unless one is already
/// waiting (that one is returned).
pub async fn queue_refresh(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let waiting: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM jobs
         WHERE kind = 'refresh_livetv_guide' AND status = 'queued'
           AND payload->>'guide_source_id' = $1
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
                parlour_jobs::JobKind::RefreshLiveTvGuide,
                None,
                serde_json::json!({ SOURCE: source_id }),
            )
            .await
        }
    }
}

// ------------------------------------------------------------ input

fn parse_id(id: &str, what: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound(format!("no such {what}")))
}

/// `Some(None)` for an explicit `null`, `None` when the key is absent.
fn double<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// The Live TV library `id`, and its name.
async fn livetv_library(state: &AppState, id: &str) -> Result<(Uuid, String), AppError> {
    let library_id = parse_id(id, "library")?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT name, kind FROM libraries WHERE id = $1")
            .bind(library_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(db)?;
    match row {
        None => Err(AppError::NotFound("no such library".into())),
        Some((_, kind)) if kind != "livetv" => Err(AppError::BadRequest(
            "Only a Live TV library has a guide.".into(),
        )),
        Some((name, _)) => Ok((library_id, name)),
    }
}

fn clean_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("A guide source needs a name.".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(AppError::BadRequest(format!(
            "A guide source's name can be at most {MAX_NAME} characters."
        )));
    }
    Ok(name.to_string())
}

fn clean_address(raw: &str) -> Result<String, AppError> {
    // Never quoted back: it can hold the account's credentials.
    if !is_fetchable(raw) {
        return Err(AppError::BadRequest(
            "The guide's address must be a full http or https address.".into(),
        ));
    }
    Ok(raw.trim().to_string())
}

fn clean_user_agent(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(ua) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if ua.len() > MAX_USER_AGENT || axum::http::HeaderValue::from_str(ua).is_err() {
        return Err(AppError::BadRequest(format!(
            "The User-Agent must be plain text, at most {MAX_USER_AGENT} characters."
        )));
    }
    Ok(Some(ua.to_string()))
}

fn clean_priority(n: i32) -> Result<i32, AppError> {
    if !(0..=MAX_PRIORITY).contains(&n) {
        return Err(AppError::BadRequest(format!(
            "The priority is a whole number from 0 to {MAX_PRIORITY}; lower comes first."
        )));
    }
    Ok(n)
}

fn clean_schedule(raw: &str) -> Result<String, AppError> {
    let s = raw.trim();
    parlour_jobs::cron::CronSchedule::parse(s).map_err(|_| {
        AppError::BadRequest(
            "The refresh schedule must be a five-field cron expression, in UTC.".into(),
        )
    })?;
    Ok(s.to_string())
}

// ------------------------------------------------------------ sources

#[derive(sqlx::FromRow)]
struct GuideSourceRead {
    id: Uuid,
    library_id: Uuid,
    name: String,
    address: String,
    user_agent: Option<String>,
    priority: i32,
    refresh_schedule: String,
    last_checked_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    consecutive_failures: i32,
    created_at: DateTime<Utc>,
    channels: i64,
    available_channels: i64,
    programmes: i64,
    linked_channels: i64,
    guide_until: Option<DateTime<Utc>>,
}

macro_rules! guide_source_select {
    ($where:literal) => {
        concat!(
            "SELECT s.id, s.library_id, s.name, s.address, s.user_agent, s.priority,
                    s.refresh_schedule, s.last_checked_at, s.last_error,
                    s.consecutive_failures, s.created_at,
                    (SELECT count(*) FROM livetv_guide_channels g
                     WHERE g.guide_source_id = s.id) AS channels,
                    (SELECT count(*) FROM livetv_guide_channels g
                     WHERE g.guide_source_id = s.id AND g.available) AS available_channels,
                    (SELECT count(*) FROM livetv_programmes p
                     JOIN livetv_guide_channels g ON g.id = p.guide_channel_id
                     WHERE g.guide_source_id = s.id) AS programmes,
                    (SELECT count(*) FROM livetv_channels c
                     JOIN livetv_guide_channels g ON g.id = c.guide_channel_id
                     WHERE g.guide_source_id = s.id) AS linked_channels,
                    (SELECT max(p.ends_at) FROM livetv_programmes p
                     JOIN livetv_guide_channels g ON g.id = p.guide_channel_id
                     WHERE g.guide_source_id = s.id) AS guide_until
             FROM livetv_guide_sources s ",
            $where
        )
    };
}

/// A guide source as the admin page shows it: never its address.
#[derive(Debug, Serialize)]
pub struct GuideSourceDto {
    id: Uuid,
    library_id: Uuid,
    name: String,
    host: Option<String>,
    credentials: bool,
    user_agent: Option<String>,
    priority: i32,
    refresh_schedule: String,
    last_checked_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    consecutive_failures: i32,
    schedule_stopped: bool,
    next_refresh_at: Option<DateTime<Utc>>,
    /// Guide channels it lists (and those still listed).
    channels: i64,
    available_channels: i64,
    /// Programmes kept from it, and when the last one ends.
    programmes: i64,
    guide_until: Option<DateTime<Utc>>,
    /// The library's channels linked to one of its guide channels.
    linked_channels: i64,
    created_at: DateTime<Utc>,
}

impl From<GuideSourceRead> for GuideSourceDto {
    fn from(s: GuideSourceRead) -> Self {
        let summary = address_summary(&s.address);
        let stopped = s.consecutive_failures >= MAX_FAILED_REFRESHES;
        let next_refresh_at = if stopped {
            None
        } else {
            match s.last_checked_at {
                None => Some(Utc::now()),
                Some(last) => guide::guide_schedule_of(&s.refresh_schedule).next_after(last),
            }
        };
        GuideSourceDto {
            id: s.id,
            library_id: s.library_id,
            name: s.name,
            host: summary.host,
            credentials: summary.credentials,
            user_agent: s.user_agent,
            priority: s.priority,
            refresh_schedule: s.refresh_schedule,
            last_checked_at: s.last_checked_at,
            last_error: s.last_error,
            consecutive_failures: s.consecutive_failures,
            schedule_stopped: stopped,
            next_refresh_at,
            channels: s.channels,
            available_channels: s.available_channels,
            programmes: s.programmes,
            guide_until: s.guide_until,
            linked_channels: s.linked_channels,
            created_at: s.created_at,
        }
    }
}

pub(crate) async fn load_source(state: &AppState, id: Uuid) -> Result<GuideSourceDto, AppError> {
    let row: Option<GuideSourceRead> = sqlx::query_as(guide_source_select!("WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(db)?;
    row.map(GuideSourceDto::from)
        .ok_or_else(|| AppError::NotFound("no such guide source".into()))
}

async fn sources_of(state: &AppState, library_id: Uuid) -> Result<Vec<GuideSourceDto>, AppError> {
    let rows: Vec<GuideSourceRead> = sqlx::query_as(guide_source_select!(
        "WHERE s.library_id = $1 ORDER BY s.priority, s.name, s.id"
    ))
    .bind(library_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    Ok(rows.into_iter().map(GuideSourceDto::from).collect())
}

async fn list_sources(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<GuideSourceDto>>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    Ok(Json(sources_of(&state, library_id).await?))
}

async fn get_source(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<GuideSourceDto>, AppError> {
    let id = parse_id(&id, "guide source")?;
    Ok(Json(load_source(&state, id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SuggestionRef {
    source_id: Uuid,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewGuideSource {
    name: String,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    suggestion: Option<SuggestionRef>,
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    priority: Option<i32>,
    #[serde(default)]
    refresh_schedule: Option<String>,
}

#[derive(Serialize)]
struct CreatedGuideSource {
    #[serde(flatten)]
    source: GuideSourceDto,
    /// The first refresh, queued at once.
    refresh_job_id: Uuid,
}

pub(crate) async fn name_taken(
    state: &AppState,
    library_id: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> Result<bool, AppError> {
    let (taken,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM livetv_guide_sources
                        WHERE library_id = $1 AND name = $2 AND id IS DISTINCT FROM $3)",
    )
    .bind(library_id)
    .bind(name)
    .bind(except)
    .fetch_one(&state.pool)
    .await
    .map_err(db)?;
    Ok(taken)
}

async fn add_source(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<NewGuideSource>,
) -> Result<(StatusCode, Json<CreatedGuideSource>), AppError> {
    let (library_id, library) = livetv_library(&state, &id).await?;
    let name = clean_name(&body.name)?;
    let user_agent = clean_user_agent(body.user_agent.as_deref())?;
    let priority = clean_priority(body.priority.unwrap_or(0))?;
    let schedule = clean_schedule(
        body.refresh_schedule
            .as_deref()
            .unwrap_or(guide::DEFAULT_GUIDE_SCHEDULE),
    )?;
    if name_taken(&state, library_id, &name, None).await? {
        return Err(AppError::Conflict(format!(
            "This library already has a guide source called {name}."
        )));
    }
    let (address, from_playlist) = match (&body.address, &body.suggestion) {
        (Some(a), None) => (clean_address(a)?, None),
        (None, Some(s)) => {
            // Read the playlist again for the address the key names: it
            // never travels through the page.
            let found = guide::guide_suggestions(
                &state.pool,
                &state.podcast_http,
                library_id,
                Some(s.source_id),
            )
            .await
            .map_err(db)?;
            match found.suggestions.into_iter().find(|x| x.key == s.key) {
                Some(x) => (x.address, Some(x.source)),
                None => {
                    return Err(AppError::BadRequest(match found.errors.first() {
                        Some(e) => format!("The playlist couldn't be read: {}.", e.error),
                        None => "That playlist no longer names this guide.".into(),
                    }))
                }
            }
        }
        _ => {
            return Err(AppError::BadRequest(
                "Give the guide's address, or pick one a playlist suggests.".into(),
            ))
        }
    };
    let (source_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_guide_sources
             (library_id, name, address, user_agent, priority, refresh_schedule)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(library_id)
    .bind(&name)
    .bind(&address)
    .bind(&user_agent)
    .bind(priority)
    .bind(&schedule)
    .fetch_one(&state.pool)
    .await
    .map_err(db)?;
    let job = queue_refresh(&state.pool, source_id).await.map_err(db)?;
    let mut summary = format!(
        "{} added Live TV guide {name} ({library}), priority {priority}",
        admin.0.username
    );
    if let Some(playlist) = &from_playlist {
        summary.push_str(&format!(", as suggested by playlist {playlist}"));
    }
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.guide_source_added",
            admin.0.user_id,
            &admin.0.username,
            summary,
        )
        .detail(serde_json::json!({
            "guide_source_id": source_id,
            "source": name,
            "library": library,
            "priority": priority,
            "suggested_by": from_playlist,
        })),
    )
    .await;
    let source = load_source(&state, source_id).await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedGuideSource {
            source,
            refresh_job_id: job,
        }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuideSourcePatch {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default, deserialize_with = "double")]
    user_agent: Option<Option<String>>,
    #[serde(default)]
    priority: Option<i32>,
    #[serde(default)]
    refresh_schedule: Option<String>,
}

#[derive(sqlx::FromRow)]
struct GuideSourceBefore {
    library_id: Uuid,
    name: String,
    library: String,
    user_agent: Option<String>,
    priority: i32,
    refresh_schedule: String,
}

#[derive(Serialize)]
struct UpdatedGuideSource {
    #[serde(flatten)]
    source: GuideSourceDto,
    /// The library's channels matched again (when the priority changed).
    matching: Option<MatchReport>,
}

async fn put_source(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<GuideSourcePatch>,
) -> Result<Json<UpdatedGuideSource>, AppError> {
    let id = parse_id(&id, "guide source")?;
    let name = body.name.as_deref().map(clean_name).transpose()?;
    let address = body.address.as_deref().map(clean_address).transpose()?;
    let user_agent = match &body.user_agent {
        None => None,
        Some(v) => Some(clean_user_agent(v.as_deref())?),
    };
    let priority = body.priority.map(clean_priority).transpose()?;
    let schedule = body
        .refresh_schedule
        .as_deref()
        .map(clean_schedule)
        .transpose()?;
    let before: Option<GuideSourceBefore> = sqlx::query_as(
        "SELECT s.library_id, s.name, l.name AS library, s.user_agent, s.priority,
                s.refresh_schedule
         FROM livetv_guide_sources s JOIN libraries l ON l.id = s.library_id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(db)?;
    let Some(before) = before else {
        return Err(AppError::NotFound("no such guide source".into()));
    };
    if let Some(n) = &name {
        if name_taken(&state, before.library_id, n, Some(id)).await? {
            return Err(AppError::Conflict(format!(
                "This library already has a guide source called {n}."
            )));
        }
    }
    let mut tx = state.pool.begin().await.map_err(db)?;
    parlour_catalog::livetv_channels::lock_library(&mut tx, before.library_id)
        .await
        .map_err(db)?;
    let Some((address_changed,)): Option<(bool,)> = sqlx::query_as(
        "SELECT ($2::text IS NOT NULL AND $2 IS DISTINCT FROM address)
         FROM livetv_guide_sources WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .bind(address.as_deref())
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    else {
        return Err(AppError::NotFound("no such guide source".into()));
    };
    sqlx::query(
        "UPDATE livetv_guide_sources SET
             name = COALESCE($2, name),
             address = COALESCE($3, address),
             user_agent = CASE WHEN $4 THEN $5 ELSE user_agent END,
             priority = COALESCE($6, priority),
             refresh_schedule = COALESCE($7, refresh_schedule),
             etag = CASE WHEN $8 THEN NULL ELSE etag END,
             last_modified = CASE WHEN $8 THEN NULL ELSE last_modified END,
             last_error = CASE WHEN $8 THEN NULL ELSE last_error END,
             consecutive_failures = CASE WHEN $8 THEN 0 ELSE consecutive_failures END,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(name.as_deref())
    .bind(address.as_deref())
    .bind(user_agent.is_some())
    .bind(user_agent.clone().flatten())
    .bind(priority)
    .bind(schedule.as_deref())
    .bind(address_changed)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    let priority_changed = priority.is_some_and(|p| p != before.priority);
    let matching = if priority_changed {
        Some(
            guide::match_library_in(&mut tx, before.library_id)
                .await
                .map_err(db)?,
        )
    } else {
        None
    };
    tx.commit().await.map_err(db)?;

    let mut changed: Vec<String> = Vec::new();
    if name.as_deref().is_some_and(|n| n != before.name) {
        changed.push(format!("renamed from {}", before.name));
    }
    if address_changed {
        changed.push("a new address".to_string());
    }
    if user_agent
        .as_ref()
        .is_some_and(|ua| *ua != before.user_agent)
    {
        changed.push("the User-Agent".to_string());
    }
    if let Some(p) = priority.filter(|_| priority_changed) {
        changed.push(format!("priority {} → {p}", before.priority));
    }
    if schedule
        .as_deref()
        .is_some_and(|s| s != before.refresh_schedule)
    {
        changed.push("the refresh schedule".to_string());
    }
    let source = load_source(&state, id).await?;
    if !changed.is_empty() {
        activity::record(
            &state.pool,
            Entry::by_user(
                "livetv.guide_source_changed",
                admin.0.user_id,
                &admin.0.username,
                format!(
                    "{} changed Live TV guide {} ({}): {}",
                    admin.0.username,
                    source.name,
                    before.library,
                    changed.join(", ")
                ),
            )
            .detail(serde_json::json!({
                "guide_source_id": id,
                "source": source.name,
                "library": before.library,
                "priority": source.priority,
                "address_changed": address_changed,
            })),
        )
        .await;
    }
    Ok(Json(UpdatedGuideSource { source, matching }))
}

#[derive(Serialize)]
struct RemovedGuideSource {
    channels_removed: i64,
    programmes_removed: i64,
    /// The library's channels matched again without it.
    matching: MatchReport,
}

async fn delete_source(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<RemovedGuideSource>, AppError> {
    let id = parse_id(&id, "guide source")?;
    let current: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT s.library_id, s.name, l.name
         FROM livetv_guide_sources s JOIN libraries l ON l.id = s.library_id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(db)?;
    let Some((library_id, name, library)) = current else {
        return Err(AppError::NotFound("no such guide source".into()));
    };
    let mut tx = state.pool.begin().await.map_err(db)?;
    parlour_catalog::livetv_channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    let (channels, programmes): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM livetv_guide_channels WHERE guide_source_id = $1),
                (SELECT count(*) FROM livetv_programmes p
                 JOIN livetv_guide_channels g ON g.id = p.guide_channel_id
                 WHERE g.guide_source_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    // Its channels' links, by hand or not, go back to automatic
    // matching (reading 9); the links themselves are cleared by the
    // foreign key.
    sqlx::query(
        "UPDATE livetv_channels SET guide_match = NULL, updated_at = now()
         WHERE guide_channel_id IN (SELECT id FROM livetv_guide_channels
                                    WHERE guide_source_id = $1)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query("DELETE FROM livetv_guide_sources WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let matching = guide::match_library_in(&mut tx, library_id)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.guide_source_removed",
            admin.0.user_id,
            &admin.0.username,
            format!(
                "{} removed Live TV guide {name} ({library}): {} and {} removed",
                admin.0.username,
                plural(channels as usize, "guide channel", "guide channels"),
                plural(programmes as usize, "programme", "programmes"),
            ),
        )
        .detail(serde_json::json!({
            "guide_source_id": id,
            "source": name,
            "library": library,
            "channels_removed": channels,
            "programmes_removed": programmes,
        })),
    )
    .await;
    Ok(Json(RemovedGuideSource {
        channels_removed: channels,
        programmes_removed: programmes,
        matching,
    }))
}

async fn refresh_now(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let id = parse_id(&id, "guide source")?;
    let exists: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM livetv_guide_sources WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await
            .map_err(db)?;
    if exists.is_none() {
        return Err(AppError::NotFound("no such guide source".into()));
    }
    let job_id = queue_refresh(&state.pool, id).await.map_err(db)?;
    let job = parlour_jobs::get(&state.pool, job_id)
        .await
        .map_err(db)?
        .ok_or_else(|| AppError::Internal("job vanished".into()))?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

async fn upload_guide(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<GuideReport>, AppError> {
    let id = parse_id(&id, "guide source")?;
    let outcome = guide::apply_guide_upload(&state.pool, id, body.to_vec())
        .await
        .map_err(db)?
        .ok_or_else(|| AppError::NotFound("no such guide source".into()))?;
    match outcome {
        GuideUploadOutcome::Refused(why) => Err(AppError::BadRequest(format!(
            "That file can't be used: {why}."
        ))),
        GuideUploadOutcome::Applied(report) => {
            let (source, library) = names(&state.pool, id).await;
            activity::record(
                &state.pool,
                Entry::by_user(
                    "livetv.guide_uploaded",
                    admin.0.user_id,
                    &admin.0.username,
                    format!(
                        "{} uploaded a guide for Live TV guide {source} ({library}): {}",
                        admin.0.username,
                        report_sentence(&report)
                    ),
                )
                .detail(serde_json::json!({
                    "guide_source_id": id,
                    "source": source,
                    "library": library,
                    "trigger": "upload",
                    "outcome": "applied",
                    "report": report,
                })),
            )
            .await;
            Ok(Json(report))
        }
    }
}

async fn suggestions(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<Suggestions>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    let found = guide::guide_suggestions(&state.pool, &state.podcast_http, library_id, None)
        .await
        .map_err(db)?;
    Ok(Json(found))
}

// ------------------------------------------------------------ matching

#[derive(Debug, Serialize, sqlx::FromRow)]
struct LinkedGuide {
    #[serde(skip)]
    channel_id: Uuid,
    guide_channel_id: Uuid,
    xmltv_id: String,
    display_name: Option<String>,
    guide_source_id: Uuid,
    source: String,
    priority: i32,
    available: bool,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct OnNow {
    #[serde(skip)]
    guide_channel_id: Uuid,
    title: String,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
struct ChannelGuide {
    id: Uuid,
    number: Option<String>,
    name: String,
    group: Option<String>,
    hidden: bool,
    /// Its streams' `tvg-id`s, in failover order.
    tvg_ids: Vec<String>,
    /// `tvg_id`, `name`, `manual`, or `null` (unmatched).
    guide_match: Option<String>,
    guide: Option<LinkedGuide>,
    /// What its guide says is on now.
    now: Option<OnNow>,
}

#[derive(Debug, Serialize)]
struct GuideOverview {
    sources: Vec<GuideSourceDto>,
    counts: MatchReport,
    channels: Vec<ChannelGuide>,
}

type ChannelGuideRow = (
    Uuid,
    Option<String>,
    String,
    Option<String>,
    bool,
    Option<String>,
    Vec<String>,
);

async fn overview(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<GuideOverview>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    let rows: Vec<ChannelGuideRow> = sqlx::query_as(
        "SELECT c.id, c.number, c.name, c.group_name, c.hidden, c.guide_match,
                COALESCE(array_agg(t.tvg_id ORDER BY cs.position)
                         FILTER (WHERE t.tvg_id IS NOT NULL), '{}') AS tvg_ids
         FROM livetv_channels c
         LEFT JOIN livetv_channel_streams cs ON cs.channel_id = c.id
         LEFT JOIN livetv_streams t ON t.id = cs.stream_id
         WHERE c.library_id = $1
         GROUP BY c.id
         ORDER BY (c.number IS NULL), string_to_array(c.number, '.')::int[],
                  lower(c.name), c.id",
    )
    .bind(library_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    let linked: Vec<LinkedGuide> = sqlx::query_as(
        "SELECT c.id AS channel_id, g.id AS guide_channel_id, g.xmltv_id,
                g.display_names[1] AS display_name, s.id AS guide_source_id,
                s.name AS source, s.priority, g.available
         FROM livetv_channels c
         JOIN livetv_guide_channels g ON g.id = c.guide_channel_id
         JOIN livetv_guide_sources s ON s.id = g.guide_source_id
         WHERE c.library_id = $1",
    )
    .bind(library_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    let now: Vec<OnNow> = sqlx::query_as(
        "SELECT p.guide_channel_id, p.title, p.starts_at, p.ends_at
         FROM livetv_programmes p
         WHERE p.starts_at <= now() AND p.ends_at > now()
           AND p.guide_channel_id IN (SELECT guide_channel_id FROM livetv_channels
                                      WHERE library_id = $1 AND guide_channel_id IS NOT NULL)
         ORDER BY p.guide_channel_id, p.starts_at DESC",
    )
    .bind(library_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    let mut linked: std::collections::HashMap<Uuid, LinkedGuide> =
        linked.into_iter().map(|l| (l.channel_id, l)).collect();
    let mut on_now: std::collections::HashMap<Uuid, OnNow> = std::collections::HashMap::new();
    for p in now {
        on_now.entry(p.guide_channel_id).or_insert(p);
    }
    let mut counts = MatchReport::default();
    let channels: Vec<ChannelGuide> = rows
        .into_iter()
        .map(|(id, number, name, group, hidden, guide_match, tvg_ids)| {
            let guide = linked.remove(&id);
            counts.channels += 1;
            match (guide_match.as_deref(), &guide) {
                (Some("manual"), _) => counts.manual += 1,
                (Some("tvg_id"), Some(_)) => counts.by_tvg_id += 1,
                (Some("name"), Some(_)) => counts.by_name += 1,
                _ => counts.unmatched += 1,
            }
            let now = guide.as_ref().and_then(|g| {
                on_now.get(&g.guide_channel_id).map(|p| OnNow {
                    guide_channel_id: p.guide_channel_id,
                    title: p.title.clone(),
                    starts_at: p.starts_at,
                    ends_at: p.ends_at,
                })
            });
            ChannelGuide {
                id,
                number,
                name,
                group,
                hidden,
                tvg_ids,
                guide_match,
                guide,
                now,
            }
        })
        .collect();
    Ok(Json(GuideOverview {
        sources: sources_of(&state, library_id).await?,
        counts,
        channels,
    }))
}

#[derive(Deserialize)]
struct GuideChannelQuery {
    #[serde(default)]
    q: Option<String>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct GuideChannelDto {
    id: Uuid,
    xmltv_id: String,
    display_names: Vec<String>,
    guide_source_id: Uuid,
    source: String,
    priority: i32,
    available: bool,
    /// Whether the guide names an icon (its address is never sent).
    has_icon: bool,
    programmes: i64,
}

/// `%` and `_` taken literally in an ILIKE pattern.
fn like_pattern(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 2);
    out.push('%');
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

async fn guide_channels(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Query(query): Query<GuideChannelQuery>,
) -> Result<Json<Vec<GuideChannelDto>>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    let q = query.q.as_deref().map(str::trim).unwrap_or("");
    if q.chars().count() > 200 {
        return Err(AppError::BadRequest("The search is too long.".into()));
    }
    let rows: Vec<GuideChannelDto> = sqlx::query_as(
        "SELECT g.id, g.xmltv_id, g.display_names, s.id AS guide_source_id, s.name AS source,
                s.priority, g.available, (g.icon_url IS NOT NULL) AS has_icon,
                (SELECT count(*) FROM livetv_programmes p
                 WHERE p.guide_channel_id = g.id) AS programmes
         FROM livetv_guide_channels g
         JOIN livetv_guide_sources s ON s.id = g.guide_source_id
         WHERE s.library_id = $1
           AND ($2 = '' OR g.xmltv_id ILIKE $3
                OR EXISTS (SELECT 1 FROM unnest(g.display_names) n WHERE n ILIKE $3))
         ORDER BY g.available DESC, s.priority, s.name, lower(COALESCE(g.display_names[1], g.xmltv_id)),
                  g.xmltv_id
         LIMIT 100",
    )
    .bind(library_id)
    .bind(q)
    .bind(like_pattern(q))
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    Ok(Json(rows))
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum LinkMode {
    /// Back to automatic matching.
    Auto,
    /// No guide, by hand.
    None,
    /// This guide channel, by hand.
    Manual,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkBody {
    link: LinkMode,
    #[serde(default)]
    guide_channel_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
struct LinkResult {
    channel_id: Uuid,
    guide_channel_id: Option<Uuid>,
    guide_match: Option<String>,
}

async fn set_link(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<LinkBody>,
) -> Result<Json<LinkResult>, AppError> {
    let channel_id = parse_id(&id, "channel")?;
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT c.library_id FROM livetv_channels c WHERE c.id = $1")
            .bind(channel_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(db)?;
    let Some((library_id,)) = row else {
        return Err(AppError::NotFound("no such channel".into()));
    };
    let mut tx = state.pool.begin().await.map_err(db)?;
    parlour_catalog::livetv_channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    match (body.link, body.guide_channel_id) {
        (LinkMode::Manual, Some(guide_channel_id)) => {
            let ours: Option<(Uuid,)> = sqlx::query_as(
                "SELECT g.id FROM livetv_guide_channels g
                 JOIN livetv_guide_sources s ON s.id = g.guide_source_id
                 WHERE g.id = $1 AND s.library_id = $2",
            )
            .bind(guide_channel_id)
            .bind(library_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db)?;
            if ours.is_none() {
                return Err(AppError::BadRequest(
                    "That guide channel isn't one of this library's guides.".into(),
                ));
            }
            sqlx::query(
                "UPDATE livetv_channels SET guide_channel_id = $2, guide_match = 'manual',
                        updated_at = now()
                 WHERE id = $1",
            )
            .bind(channel_id)
            .bind(guide_channel_id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        }
        (LinkMode::Manual, None) => {
            return Err(AppError::BadRequest(
                "Pick the guide channel to link.".into(),
            ))
        }
        (LinkMode::None, None) => {
            sqlx::query(
                "UPDATE livetv_channels SET guide_channel_id = NULL, guide_match = 'manual',
                        updated_at = now()
                 WHERE id = $1",
            )
            .bind(channel_id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        }
        (LinkMode::Auto, None) => {
            sqlx::query(
                "UPDATE livetv_channels SET guide_channel_id = NULL, guide_match = NULL,
                        updated_at = now()
                 WHERE id = $1",
            )
            .bind(channel_id)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
            guide::match_library_in(&mut tx, library_id)
                .await
                .map_err(db)?;
        }
        (_, Some(_)) => {
            return Err(AppError::BadRequest(
                "Only a link by hand names a guide channel.".into(),
            ))
        }
    }
    let (guide_channel_id, guide_match): (Option<Uuid>, Option<String>) =
        sqlx::query_as("SELECT guide_channel_id, guide_match FROM livetv_channels WHERE id = $1")
            .bind(channel_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(Json(LinkResult {
        channel_id,
        guide_channel_id,
        guide_match,
    }))
}

async fn match_now(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<MatchReport>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    let report = guide::match_library(&state.pool, library_id)
        .await
        .map_err(db)?;
    Ok(Json(report))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/admin/livetv/libraries/{id}/guide-sources",
            get(list_sources).post(add_source),
        )
        .route(
            "/api/v1/admin/livetv/libraries/{id}/guide-suggestions",
            get(suggestions),
        )
        .route("/api/v1/admin/livetv/libraries/{id}/guide", get(overview))
        .route(
            "/api/v1/admin/livetv/libraries/{id}/guide-channels",
            get(guide_channels),
        )
        .route(
            "/api/v1/admin/livetv/libraries/{id}/guide/match",
            post(match_now),
        )
        .route(
            "/api/v1/admin/livetv/guide-sources/{id}",
            get(get_source).put(put_source).delete(delete_source),
        )
        .route(
            "/api/v1/admin/livetv/guide-sources/{id}/refresh",
            post(refresh_now),
        )
        .route(
            "/api/v1/admin/livetv/guide-sources/{id}/guide",
            // A guide outgrows the default 2 MB body limit; the
            // fetch's own cap applies instead.
            post(upload_guide).layer(DefaultBodyLimit::max(guide::MAX_GUIDE_BYTES)),
        )
        .route("/api/v1/admin/livetv/channels/{id}/guide", put(set_link))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(address: &str, failures: i32, last: Option<DateTime<Utc>>) -> GuideSourceRead {
        GuideSourceRead {
            id: Uuid::nil(),
            library_id: Uuid::nil(),
            name: "Harbour Guide".into(),
            address: address.into(),
            user_agent: None,
            priority: 0,
            refresh_schedule: "30 9 * * *".into(),
            last_checked_at: last,
            last_error: None,
            consecutive_failures: failures,
            created_at: Utc::now(),
            channels: 0,
            available_channels: 0,
            programmes: 0,
            linked_channels: 0,
            guide_until: None,
        }
    }

    #[test]
    fn a_guide_source_shows_its_host_never_its_address() {
        let address = "http://epg.example.test:8080/xmltv.php?username=u&token=fake-feed-token";
        let dto = GuideSourceDto::from(read(address, 0, None));
        let text = serde_json::to_string(&dto).unwrap();
        assert!(!text.contains("fake-feed-token"), "{text}");
        assert!(!text.contains("xmltv.php"), "{text}");
        assert_eq!(dto.host.as_deref(), Some("epg.example.test:8080"));
        assert!(dto.credentials);
    }

    #[test]
    fn the_guide_refreshes_daily_at_0930_until_it_stops() {
        let last = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let dto = GuideSourceDto::from(read("https://epg.example.test/g.xml", 3, Some(last)));
        assert_eq!(
            dto.next_refresh_at.unwrap().to_rfc3339(),
            "2026-12-02T09:30:00+00:00"
        );
        let dto = GuideSourceDto::from(read("https://epg.example.test/g.xml", 24, Some(last)));
        assert!(dto.schedule_stopped);
        assert_eq!(dto.next_refresh_at, None);
    }

    #[test]
    fn input_is_checked_without_quoting_the_address() {
        let err = clean_address("ftp://epg.example.test/fake-feed-token.xml")
            .unwrap_err()
            .to_string();
        assert!(!err.contains("fake-feed-token"), "{err}");
        assert!(clean_priority(0).is_ok());
        assert!(clean_priority(1000).is_ok());
        assert!(clean_priority(-1).is_err());
        assert!(clean_priority(1001).is_err());
        assert!(clean_name("  ").is_err());
        assert!(clean_schedule("30 9 * * *").is_ok());
        assert!(clean_schedule("daily").is_err());
        assert_eq!(like_pattern("50%_a\\"), "%50\\%\\_a\\\\%");
        let body: LinkBody = serde_json::from_str(r#"{"link": "none"}"#).unwrap();
        assert!(body.link == LinkMode::None && body.guide_channel_id.is_none());
        assert!(serde_json::from_str::<LinkBody>(r#"{"link": "sometimes"}"#).is_err());
    }

    #[test]
    fn reports_and_activity_read_as_sentences() {
        let report = GuideReport {
            channels: 40,
            new_channels: 2,
            gone_channels: 1,
            programmes: 1200,
            matching: MatchReport {
                channels: 40,
                by_tvg_id: 30,
                by_name: 6,
                manual: 2,
                unmatched: 2,
                changed: 3,
            },
            ..GuideReport::default()
        };
        assert_eq!(
            report_sentence(&report),
            "40 channels, 1200 programmes (2 new, 1 gone); 38 of 40 channels matched"
        );
        let id = Uuid::from_u128(9);
        let failed = GuideOutcome::Failed {
            error: "the guide's address answered HTTP 503".into(),
            consecutive_failures: 3,
            schedule_stopped: false,
        };
        let entry = activity_entry("Harbour Guide", "Live TV", id, "schedule", &failed);
        assert_eq!(entry.kind, "livetv.guide_failed");
        assert_eq!(
            entry.summary,
            "Live TV guide Harbour Guide (Live TV) wasn't refreshed: \
             the guide's address answered HTTP 503. The old guide is kept"
        );
        assert_eq!(entry.detail["guide_source_id"], id.to_string());
        let entry = activity_entry(
            "Harbour Guide",
            "Live TV",
            id,
            "manual",
            &GuideOutcome::Applied(report),
        );
        assert_eq!(entry.kind, "livetv.guide_refreshed");
        assert_eq!(entry.detail["report"]["programmes"], 1200);
        assert_eq!(entry.detail["trigger"], "manual");
    }
}

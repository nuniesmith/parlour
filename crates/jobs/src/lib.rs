//! Parlour background jobs (Milestone 1.3, task C6).
//!
//! A Postgres-backed job table claimed with
//! `FOR UPDATE SKIP LOCKED`. No Redis until Postgres demonstrably
//! cannot keep up (it will, at household scale).
//!
//! Jobs keep scans, metadata, artwork, segment detection, imports,
//! exports, feed refreshes and off-peak work out of request paths. The
//! row itself carries progress and per-file errors so the admin UI can
//! show a running scan truthfully instead of spinning. Finished jobs
//! are deleted after [`RETENTION_DAYS`], and a job keeps at most
//! [`MAX_ERRORS`] errors (review L6).

pub mod cron;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

/// A kind of background job. Stored as text (`as_str`) so new kinds
/// do not need a migration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    /// Off-peak full-ladder conversions (T14, D89).
    Pretranscode,
    /// Off-peak scrub thumbnails (T28, D90).
    Trickplay,
    ScanLibrary,
    FetchMetadata,
    DownloadArtwork,
    ImportEmby,
    /// Nightly retention sweep of the activity feed (UI4).
    PurgeActivity,
    /// The cheap intro/credits pass over a library's new or changed
    /// episodes, queued after a scan (SEG2).
    DetectSegments,
    /// An admin's export of the whole server as a `parlour-export`
    /// bundle (XFER2).
    ExportBundle,
    /// An admin's import of a `parlour-export` bundle (XFER3).
    ImportBundle,
    /// Check podcast feeds: the shows whose schedule is due, or one
    /// show asked for by name (POD2, D32).
    RefreshPodcasts,
    /// Fetch the transcripts podcast feeds list (P2.0-2).
    FetchTranscripts,
    /// Measure how loud new and changed songs are (D152).
    MeasureLoudness,
    /// Refresh Live TV playlists: the sources whose schedule is due,
    /// or one source asked for by name (LTV3, D43).
    RefreshLiveTv,
    /// Refresh Live TV guides (XMLTV): the guide sources whose
    /// schedule is due, or one asked for by name (LTV5, D43).
    RefreshLiveTvGuide,
}

impl JobKind {
    pub const ALL: [JobKind; 15] = [
        JobKind::Pretranscode,
        JobKind::Trickplay,
        JobKind::ScanLibrary,
        JobKind::FetchMetadata,
        JobKind::DownloadArtwork,
        JobKind::ImportEmby,
        JobKind::PurgeActivity,
        JobKind::DetectSegments,
        JobKind::ExportBundle,
        JobKind::ImportBundle,
        JobKind::RefreshPodcasts,
        JobKind::FetchTranscripts,
        JobKind::MeasureLoudness,
        JobKind::RefreshLiveTv,
        JobKind::RefreshLiveTvGuide,
    ];

    /// The kind stored as `name`, if there is one.
    pub fn parse(name: &str) -> Option<JobKind> {
        Self::ALL.into_iter().find(|k| k.as_str() == name)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            JobKind::Pretranscode => "pretranscode",
            JobKind::Trickplay => "trickplay",
            JobKind::ScanLibrary => "scan_library",
            JobKind::FetchMetadata => "fetch_metadata",
            JobKind::DownloadArtwork => "download_artwork",
            JobKind::ImportEmby => "import_emby",
            JobKind::PurgeActivity => "purge_activity",
            JobKind::DetectSegments => "detect_segments",
            JobKind::ExportBundle => "export_bundle",
            JobKind::ImportBundle => "import_bundle",
            JobKind::RefreshPodcasts => "refresh_podcasts",
            JobKind::FetchTranscripts => "fetch_transcripts",
            JobKind::MeasureLoudness => "measure_loudness",
            JobKind::RefreshLiveTv => "refresh_livetv",
            JobKind::RefreshLiveTvGuide => "refresh_livetv_guide",
        }
    }
}

/// One row of the `jobs` table.
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Job {
    pub id: Uuid,
    pub kind: String,
    pub library_id: Option<Uuid>,
    pub payload: serde_json::Value,
    pub status: String,
    pub progress_done: i32,
    pub progress_total: i32,
    pub errors: serde_json::Value,
    pub result: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

/// Queue a job and return its id.
pub async fn enqueue(
    pool: &parlour_db::PgPool,
    kind: JobKind,
    library_id: Option<Uuid>,
    payload: serde_json::Value,
) -> Result<Uuid, sqlx::Error> {
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO jobs (kind, library_id, payload) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(kind.as_str())
    .bind(library_id)
    .bind(payload)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

/// Atomically claim one specific queued job (used when the caller
/// just enqueued it and wants to run it now). Returns false when
/// someone else already claimed it.
pub async fn claim_by_id(pool: &parlour_db::PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE jobs SET status = 'running', started_at = now(), finished_at = NULL
         WHERE id = $1 AND status = 'queued'",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Claim the oldest queued job of a kind, if any. SKIP LOCKED means
/// two workers never take the same row.
pub async fn claim_next(
    pool: &parlour_db::PgPool,
    kind: JobKind,
) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as::<_, Job>(
        "UPDATE jobs SET status = 'running', started_at = now(), finished_at = NULL
         WHERE id = (
             SELECT id FROM jobs
             WHERE status = 'queued' AND kind = $1
             ORDER BY created_at
             FOR UPDATE SKIP LOCKED
             LIMIT 1
         )
         RETURNING id, kind, library_id, payload, status, progress_done,
                   progress_total, errors, result, created_at, started_at, finished_at",
    )
    .bind(kind.as_str())
    .fetch_optional(pool)
    .await
}

pub async fn set_progress(
    pool: &parlour_db::PgPool,
    id: Uuid,
    done: i32,
    total: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE jobs SET progress_done = $2, progress_total = $3 WHERE id = $1")
        .bind(id)
        .bind(done)
        .bind(total)
        .execute(pool)
        .await?;
    Ok(())
}

/// How long a finished job is kept (review L6).
pub const RETENTION_DAYS: i32 = 30;

/// The most errors one job keeps (review L6).
pub const MAX_ERRORS: i32 = 100;

/// Delete jobs that finished more than `days` ago; queued and running
/// jobs stay. Returns how many were deleted.
pub async fn purge_finished_older_than(
    pool: &parlour_db::PgPool,
    days: i32,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "DELETE FROM jobs WHERE status IN ('succeeded', 'failed')
                            AND finished_at < now() - make_interval(days => $1)",
    )
    .bind(days)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Append one error entry (`{path?, message}`) to a job's error list,
/// keeping at most [`MAX_ERRORS`].
pub async fn add_error(
    pool: &parlour_db::PgPool,
    id: Uuid,
    path: Option<&str>,
    message: &str,
) -> Result<(), sqlx::Error> {
    let entry = serde_json::json!({ "path": path, "message": message });
    // At the cap, the newest error replaces the last kept one, so a job
    // keeps its first errors and always its latest (the reason it failed).
    sqlx::query(
        "UPDATE jobs SET errors = CASE WHEN jsonb_array_length(errors) < $3 THEN errors
                                       ELSE errors - (jsonb_array_length(errors) - 1) END
                                  || $2::jsonb
         WHERE id = $1",
    )
    .bind(id)
    .bind(serde_json::json!([entry]))
    .bind(MAX_ERRORS)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn complete(pool: &parlour_db::PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE jobs SET status = 'succeeded', finished_at = now(),
                progress_done = progress_total
         WHERE id = $1",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// Record a finished job's JSON summary (counts an admin can read).
pub async fn set_result(
    pool: &parlour_db::PgPool,
    id: Uuid,
    result: serde_json::Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE jobs SET result = $2 WHERE id = $1")
        .bind(id)
        .bind(result)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn fail(pool: &parlour_db::PgPool, id: Uuid, message: &str) -> Result<(), sqlx::Error> {
    add_error(pool, id, None, message).await?;
    sqlx::query("UPDATE jobs SET status = 'failed', finished_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// The error [`fail_interrupted`] adds to each job it fails. The jobs
/// page shows it.
pub const INTERRUPTED: &str = "interrupted by a server restart";

/// Fail every job still marked `running`, adding [`INTERRUPTED`] to its
/// errors, and return how many there were (T18; review 2026-12-03 H1).
///
/// Only the worker that claimed a job ever moves it out of `running`.
/// A job that a stop or crash cut short would otherwise stay `running`
/// for good, and automatic scans of its library, which wait for any
/// queued or running scan, would never run again.
///
/// Call this at boot, before any worker starts. Parlour runs one server
/// per database, so at that point nothing can own those rows. Several
/// servers on one database would need leases instead, and a DECISIONS
/// entry first.
pub async fn fail_interrupted(pool: &parlour_db::PgPool) -> Result<u64, sqlx::Error> {
    let entry = serde_json::json!([{ "path": null, "message": INTERRUPTED }]);
    let done = sqlx::query(
        "UPDATE jobs SET status = 'failed', finished_at = now(),
                errors = CASE WHEN jsonb_array_length(errors) < $2 THEN errors
                              ELSE errors - (jsonb_array_length(errors) - 1) END
                         || $1::jsonb
         WHERE status = 'running'",
    )
    .bind(entry)
    .bind(MAX_ERRORS)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

pub async fn get(pool: &parlour_db::PgPool, id: Uuid) -> Result<Option<Job>, sqlx::Error> {
    sqlx::query_as::<_, Job>(
        "SELECT id, kind, library_id, payload, status, progress_done, progress_total,
                errors, result, created_at, started_at, finished_at
         FROM jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn list_recent(
    pool: &parlour_db::PgPool,
    library_id: Option<Uuid>,
    kind: Option<JobKind>,
    limit: i64,
) -> Result<Vec<Job>, sqlx::Error> {
    sqlx::query_as::<_, Job>(
        "SELECT id, kind, library_id, payload, status, progress_done, progress_total,
                errors, result, created_at, started_at, finished_at
         FROM jobs
         WHERE ($1::uuid IS NULL OR library_id = $1)
           AND ($3::text IS NULL OR kind = $3)
         ORDER BY created_at DESC
         LIMIT $2",
    )
    .bind(library_id)
    .bind(limit)
    .bind(kind.map(|k| k.as_str()))
    .fetch_all(pool)
    .await
}

/// Has a job of this kind already been queued/started since `since`?
/// The nightly safety net uses this so it fires once a day, not
/// once per scheduler tick.
pub async fn exists_since(
    pool: &parlour_db::PgPool,
    kind: JobKind,
    library_id: Option<Uuid>,
    since: DateTime<Utc>,
    payload_marker: &str,
) -> Result<bool, sqlx::Error> {
    let row: (bool,) = sqlx::query_as(
        "SELECT EXISTS (
             SELECT 1 FROM jobs
             WHERE kind = $1 AND created_at >= $3
               AND ($2::uuid IS NULL OR library_id = $2)
               AND payload ->> 'trigger' = $4
         )",
    )
    .bind(kind.as_str())
    .bind(library_id)
    .bind(since)
    .bind(payload_marker)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_kind_strings_are_stable() {
        assert_eq!(JobKind::ScanLibrary.as_str(), "scan_library");
        assert_eq!(JobKind::DetectSegments.as_str(), "detect_segments");
        assert_eq!(JobKind::DetectSegments.as_str(), "detect_segments");
        assert_eq!(JobKind::ExportBundle.as_str(), "export_bundle");
        assert_eq!(JobKind::ImportBundle.as_str(), "import_bundle");
        assert_eq!(JobKind::RefreshPodcasts.as_str(), "refresh_podcasts");
        assert_eq!(JobKind::RefreshLiveTv.as_str(), "refresh_livetv");
        assert_eq!(JobKind::RefreshLiveTvGuide.as_str(), "refresh_livetv_guide");
    }

    #[test]
    fn every_kind_parses_back_and_nothing_else_does() {
        for kind in JobKind::ALL {
            assert_eq!(JobKind::parse(kind.as_str()), Some(kind));
        }
        let mut names: Vec<_> = JobKind::ALL.iter().map(|k| k.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), JobKind::ALL.len(), "names are distinct");
        assert_eq!(JobKind::parse("Export_Bundle"), None);
        assert_eq!(JobKind::parse(""), None);
    }
}

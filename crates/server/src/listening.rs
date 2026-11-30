//! Listening sessions (Phase 10, AB8; D29/D35;
//! `docs/AUDIOBOOKS-PODCASTS.md`, "Listening sessions and Home shelves
//! (AB8)").
//!
//! A listen is a **session**, not a play count, as Audiobookshelf keeps
//! it: a book's listens never touch `user_data.play_count`. The web
//! player opens one through the existing playback reports
//! (`POST /api/v1/playback/{start,progress,stopped}`, which hand an
//! audiobook to this module) and the session is kept in
//! `listening_sessions`, per profile. The live-session registry
//! (`crate::playback`) carries it too, so an open listening session
//! shows in Now Playing beside the viewing sessions and an admin can
//! stop it there. A closed session goes into the Activity feed
//! (`playback.listened`).
//!
//! - `GET /api/v1/listening/sessions?before=&limit=` — this profile's
//!   own sessions, newest first, open ones included (`live` while the
//!   player is still reporting)
//! - `GET /api/v1/listening/stats?tz=` — this profile's listening
//!   totals: all time, today, per day and per book
//! - `GET /api/v1/admin/listening/sessions?profile_id=&before=&limit=`
//!   — every profile's sessions, for admins
//!
//! POD5 widened sessions to podcast episodes (`Target::Episode`,
//! `listening_sessions.episode_id`): the same open / replace / beat /
//! close rules, reached through the same reports with `episode_id`.
//! An episode's session is listed with its show, and counts in the
//! stats' totals and days (the per-book list stays books).
//!
//! CL3 is what a native app needs on top:
//! - **Its device token (CL1).** The three reports, the history and the
//!   stats are all on the bearer allowlist, and they answer for the
//!   token's profile.
//! - **Sessions recorded offline and uploaded later**, through
//!   `POST /api/v1/listening/sessions` ([`upload_sessions`]). This is a
//!   batch of closed sessions, each under an id the app made, with the
//!   app's own clock stored (D33).
//!
//!   An uploaded session is an ordinary row: the same history, stats,
//!   Activity line and CL2 sync feed as a live one. It **never writes
//!   progress**. Sessions are history, and the book's or episode's
//!   position is current state, written only by its own `PUT …/progress`
//!   (last arrival wins). So a late upload can't rewind newer progress
//!   from another device.
//!
//! The written contract is CL6's `docs/API-AUDIO.md`.

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::{AdminUser, AuthUser};
use crate::error::AppError;
use crate::http::AppState;

/// Slack on top of the wall-clock time between two reports, for the
/// listening time one report may add (timer jitter, a slow request).
pub const LISTENED_SLACK_MS: i64 = 5_000;

/// A session not heard from for this long is closed at its last
/// report. The same span after which the live registry forgets a
/// session.
pub const STALE_AFTER_SECS: i64 = 3600;

/// A session counts as live (Now Playing, `live`) while it has
/// reported within this many seconds — the viewing sessions' rule.
pub const LIVE_SECS: i64 = 90;

/// How much listening time one report adds. The player says how long
/// it listened since its previous report (`reported`); a client that
/// doesn't say is credited with how far the position moved forward.
/// Either way the claim is never negative and never more than the
/// wall-clock time since the previous report plus
/// [`LISTENED_SLACK_MS`], so a client can't report more listening than
/// there was time for.
pub fn listened_increment(reported: Option<i64>, position_delta_ms: i64, wall_ms: i64) -> i64 {
    let claimed = reported.unwrap_or(position_delta_ms);
    claimed.clamp(0, wall_ms.max(0) + LISTENED_SLACK_MS)
}

/// How a listening time reads in a sentence: "45 s", "18 min",
/// "2 h 5 min".
pub fn listened_label(ms: i64) -> String {
    let secs = ms.max(0) / 1000;
    if secs < 60 {
        return format!("{secs} s");
    }
    let mins = secs / 60;
    let (h, m) = (mins / 60, mins % 60);
    match (h, m) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// What a session is a listen to: a book (`listening_sessions.item_id`)
/// or a podcast episode (`episode_id`, POD5). Exactly one is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Book(Uuid),
    Episode(Uuid),
}

impl Target {
    /// The book's or the episode's id.
    pub fn id(self) -> Uuid {
        match self {
            Target::Book(id) | Target::Episode(id) => id,
        }
    }
    /// The `item_id` column's value.
    pub fn item_id(self) -> Option<Uuid> {
        match self {
            Target::Book(id) => Some(id),
            Target::Episode(_) => None,
        }
    }
    /// The `episode_id` column's value.
    pub fn episode_id(self) -> Option<Uuid> {
        match self {
            Target::Episode(id) => Some(id),
            Target::Book(_) => None,
        }
    }
}

/// What a player said about itself when it opened a session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientLabels {
    pub name: Option<String>,
    pub version: Option<String>,
    pub device: Option<String>,
}

/// A session as stored, the parts the reports need.
#[derive(Debug, Clone, FromRow)]
pub struct OpenSession {
    pub id: Uuid,
    pub started_at: DateTime<Utc>,
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub client_name: Option<String>,
    pub client_version: Option<String>,
    pub device_name: Option<String>,
}

/// One report against an open session.
#[derive(Debug, Clone, Copy)]
pub struct Beat {
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    /// Listening time since the previous report, as the player
    /// measured it.
    pub listened_ms: Option<i64>,
}

/// Open a session for `profile_id` on a book or an episode. Any
/// session the same profile still has open on the same one is closed
/// first (`replaced`), with its Activity line.
pub async fn open(
    pool: &parlour_db::PgPool,
    session_id: Uuid,
    profile_id: Uuid,
    target: Target,
    position_ms: i64,
    duration_ms: Option<i64>,
    client: &ClientLabels,
) -> Result<(), AppError> {
    let replaced: Vec<(Uuid,)> = sqlx::query_as(
        "UPDATE listening_sessions SET ended_at = now(), end_reason = 'replaced',
                                       updated_at = now()
         WHERE profile_id = $1 AND item_id IS NOT DISTINCT FROM $2
           AND episode_id IS NOT DISTINCT FROM $3 AND ended_at IS NULL
         RETURNING id",
    )
    .bind(profile_id)
    .bind(target.item_id())
    .bind(target.episode_id())
    .fetch_all(pool)
    .await
    .map_err(AppError::from)?;
    for (id,) in replaced {
        record_closed(pool, id).await;
    }
    sqlx::query(
        "INSERT INTO listening_sessions
             (id, profile_id, item_id, start_position_ms, position_ms, duration_ms,
              client_name, client_version, device_name, episode_id)
         VALUES ($1, $2, $3, $4, $4, $5, $6, $7, $8, $9)",
    )
    .bind(session_id)
    .bind(profile_id)
    .bind(target.item_id())
    .bind(position_ms.max(0))
    .bind(duration_ms.filter(|d| *d > 0))
    .bind(&client.name)
    .bind(&client.version)
    .bind(&client.device)
    .bind(target.episode_id())
    .execute(pool)
    .await
    .map_err(AppError::from)?;
    Ok(())
}

/// Apply one report to the profile's open session on the book or
/// episode: the
/// one named by `session_id`, or without one the most recently heard
/// from. `close` ends it as well (`stopped`). Returns the session, or
/// `None` when no open session matches (it was closed meanwhile, or
/// never opened).
pub async fn report(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    target: Target,
    session_id: Option<Uuid>,
    beat: Beat,
    close: bool,
) -> Result<Option<OpenSession>, AppError> {
    let mut tx = pool.begin().await.map_err(AppError::from)?;
    let current: Option<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT id, position_ms,
                GREATEST((EXTRACT(EPOCH FROM (now() - last_seen_at)) * 1000)::bigint, 0)
         FROM listening_sessions
         WHERE profile_id = $1 AND item_id IS NOT DISTINCT FROM $2
           AND episode_id IS NOT DISTINCT FROM $4 AND ended_at IS NULL
           AND ($3::uuid IS NULL OR id = $3)
         ORDER BY last_seen_at DESC, id
         LIMIT 1
         FOR UPDATE",
    )
    .bind(profile_id)
    .bind(target.item_id())
    .bind(session_id)
    .bind(target.episode_id())
    .fetch_optional(&mut *tx)
    .await
    .map_err(AppError::from)?;
    let Some((id, stored_position, wall_ms)) = current else {
        return Ok(None);
    };
    let position = beat.position_ms.max(0);
    let add = listened_increment(beat.listened_ms, position - stored_position, wall_ms);
    let row = sqlx::query_as::<_, OpenSession>(
        "UPDATE listening_sessions SET
             position_ms = $2,
             duration_ms = COALESCE($3, duration_ms),
             listened_ms = listened_ms + $4,
             last_seen_at = now(),
             ended_at = CASE WHEN $5 THEN now() END,
             end_reason = CASE WHEN $5 THEN 'stopped' END,
             updated_at = now()
         WHERE id = $1
         RETURNING id, started_at, position_ms, duration_ms, client_name, client_version,
                   device_name",
    )
    .bind(id)
    .bind(position)
    .bind(beat.duration_ms.filter(|d| *d > 0))
    .bind(add)
    .bind(close)
    .fetch_one(&mut *tx)
    .await
    .map_err(AppError::from)?;
    tx.commit().await.map_err(AppError::from)?;
    if close {
        record_closed(pool, id).await;
    }
    Ok(Some(row))
}

/// An admin stopped the session from Now Playing: close it where it
/// is (`admin`). Returns whether an open session was closed.
pub async fn close_by_admin(pool: &parlour_db::PgPool, session_id: Uuid) -> bool {
    let closed: Result<Option<(Uuid,)>, _> = sqlx::query_as(
        "UPDATE listening_sessions SET ended_at = now(), end_reason = 'admin',
                                       updated_at = now()
         WHERE id = $1 AND ended_at IS NULL
         RETURNING id",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await;
    match closed {
        Ok(Some((id,))) => {
            record_closed(pool, id).await;
            true
        }
        Ok(None) => false,
        Err(e) => {
            tracing::warn!(error = %e, %session_id, "could not close a listening session");
            false
        }
    }
}

/// Close every session silent for [`STALE_AFTER_SECS`], at its last
/// report (`timeout`): a player that went away without its stop
/// report. Run by the server's periodic tick. Returns how many closed.
pub async fn close_stale(pool: &parlour_db::PgPool) -> u64 {
    let closed: Result<Vec<(Uuid,)>, _> = sqlx::query_as(
        "UPDATE listening_sessions SET ended_at = last_seen_at, end_reason = 'timeout',
                                       updated_at = now()
         WHERE ended_at IS NULL AND last_seen_at < now() - make_interval(secs => $1)
         RETURNING id",
    )
    .bind(STALE_AFTER_SECS as f64)
    .fetch_all(pool)
    .await;
    match closed {
        Ok(rows) => {
            for (id,) in &rows {
                record_closed(pool, *id).await;
            }
            rows.len() as u64
        }
        Err(e) => {
            tracing::warn!(error = %e, "could not close stale listening sessions");
            0
        }
    }
}

// ------------------------------------------------------- offline upload

/// CL3: the most sessions one upload may carry.
pub const UPLOAD_MAX_SESSIONS: usize = 100;

/// CL3: how old (by its start) an uploaded session may be. It matches
/// the Activity feed's retention and CL2's tombstones: an app offline
/// longer than that resyncs from scratch anyway.
pub const UPLOAD_MAX_AGE_DAYS: i64 = 90;

/// CL3: how far ahead of the server's clock an app's clock may run
/// before its session counts as being in the future.
pub const UPLOAD_CLOCK_SKEW_SECS: i64 = 300;

/// One session an app recorded while offline (CL3). Every time is the
/// app's own clock, and is stored as sent (D33).
#[derive(Debug, Clone, Deserialize)]
pub struct UploadedSession {
    /// Made by the app, once per session, and kept until the upload
    /// succeeds: a retry with the same id finds the session again.
    pub id: Uuid,
    /// The book, or…
    #[serde(default)]
    pub item_id: Option<Uuid>,
    /// …the podcast episode (exactly one of the two).
    #[serde(default)]
    pub episode_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub start_position_ms: i64,
    /// Where the session ended.
    pub position_ms: i64,
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// Listening time in the session, pauses excluded. When absent, it
    /// is how far the position moved forward. Either way it is capped by
    /// `ended_at − started_at`.
    #[serde(default)]
    pub listened_ms: Option<i64>,
    #[serde(default)]
    pub client_name: Option<String>,
    #[serde(default)]
    pub client_version: Option<String>,
    #[serde(default)]
    pub device_name: Option<String>,
}

/// An uploaded session that passed [`validate_upload`]: what is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidUpload {
    pub id: Uuid,
    pub target: Target,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub start_position_ms: i64,
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub listened_ms: i64,
    pub client: ClientLabels,
}

/// What happened to one uploaded session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadStatus {
    /// Stored for the first time.
    Created,
    /// Uploaded before and stored again, since it differed (last
    /// arrival wins).
    Updated,
    /// Uploaded before, identically: nothing was written.
    Unchanged,
    /// Not stored. Retrying it as it is would only be refused again.
    Rejected,
}

/// Why an uploaded session was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    /// Its fields don't make a session: times out of order or in the
    /// future, a negative position, no target or two.
    Invalid,
    /// It started more than [`UPLOAD_MAX_AGE_DAYS`] ago.
    TooOld,
    /// Its book or episode is gone, or out of this profile's reach now
    /// (a grant, or D41's flag), as it would be 404 anywhere else.
    NotFound,
    /// Its id is already taken by another profile's session, by a
    /// session the player reported live, or by a session on another book
    /// or episode.
    Conflict,
}

/// A refused session: the reason, and a sentence for a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    pub reason: RejectReason,
    pub message: String,
}

impl Rejection {
    fn new(reason: RejectReason, message: impl Into<String>) -> Self {
        Rejection {
            reason,
            message: message.into(),
        }
    }
}

/// The listening time an uploaded session is credited with. It is the
/// app's own measure, or without one how far the position moved forward.
/// Either way it is never negative and never more than the session's
/// own span: there is no slack here, since both ends are the app's clock.
pub fn uploaded_listened(reported: Option<i64>, position_delta_ms: i64, span_ms: i64) -> i64 {
    reported
        .unwrap_or(position_delta_ms)
        .clamp(0, span_ms.max(0))
}

/// Check one uploaded session against the rules that need no database,
/// at the server's time `now`.
pub fn validate_upload(s: &UploadedSession, now: DateTime<Utc>) -> Result<ValidUpload, Rejection> {
    use RejectReason::{Invalid, TooOld};
    if s.id.is_nil() {
        return Err(Rejection::new(Invalid, "id must be a UUID the app made"));
    }
    let target = match (s.item_id, s.episode_id) {
        (Some(book), None) => Target::Book(book),
        (None, Some(episode)) => Target::Episode(episode),
        (Some(_), Some(_)) => {
            return Err(Rejection::new(
                Invalid,
                "send item_id or episode_id, not both",
            ))
        }
        (None, None) => return Err(Rejection::new(Invalid, "send item_id or episode_id")),
    };
    if s.ended_at < s.started_at {
        return Err(Rejection::new(Invalid, "ended_at is before started_at"));
    }
    if s.ended_at > now + chrono::Duration::seconds(UPLOAD_CLOCK_SKEW_SECS) {
        return Err(Rejection::new(Invalid, "ended_at is in the future"));
    }
    if s.started_at < now - chrono::Duration::days(UPLOAD_MAX_AGE_DAYS) {
        return Err(Rejection::new(
            TooOld,
            format!("sessions older than {UPLOAD_MAX_AGE_DAYS} days are not taken"),
        ));
    }
    if s.start_position_ms < 0 || s.position_ms < 0 {
        return Err(Rejection::new(Invalid, "positions must not be negative"));
    }
    let span_ms = (s.ended_at - s.started_at).num_milliseconds();
    let label = |raw: &Option<String>, max| crate::playback::clean_label(raw.as_deref(), max);
    Ok(ValidUpload {
        id: s.id,
        target,
        started_at: s.started_at,
        ended_at: s.ended_at,
        start_position_ms: s.start_position_ms,
        position_ms: s.position_ms,
        duration_ms: s.duration_ms.filter(|d| *d > 0),
        listened_ms: uploaded_listened(s.listened_ms, s.position_ms - s.start_position_ms, span_ms),
        // The same bounds as the live reports' labels.
        client: ClientLabels {
            name: label(&s.client_name, 80),
            version: label(&s.client_version, 40),
            device: label(&s.device_name, 80),
        },
    })
}

/// The batch as a whole: 1 to [`UPLOAD_MAX_SESSIONS`] sessions, no id
/// twice. A batch that fails this is a 400 and nothing in it is stored.
pub fn check_batch(sessions: &[UploadedSession]) -> Result<(), AppError> {
    if sessions.is_empty() || sessions.len() > UPLOAD_MAX_SESSIONS {
        return Err(AppError::BadRequest(format!(
            "send 1 to {UPLOAD_MAX_SESSIONS} sessions"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for s in sessions {
        if !seen.insert(s.id) {
            return Err(AppError::BadRequest(format!(
                "session {} is in the batch twice",
                s.id
            )));
        }
    }
    Ok(())
}

/// The stored session an upload's id already names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Existing {
    pub profile_id: Uuid,
    pub target: Target,
    /// Uploaded before (`uploaded_at` set), not reported live.
    pub uploaded: bool,
}

/// Whether an upload may take the place of the stored session with its
/// id. Only this profile's own earlier upload of the same book or
/// episode may be replaced (last arrival wins). Anything else is a
/// conflict, and the stored session is left as it is.
pub fn may_replace(existing: Existing, profile_id: Uuid, target: Target) -> Result<(), Rejection> {
    let conflict = |m: &str| Err(Rejection::new(RejectReason::Conflict, m));
    if existing.profile_id != profile_id {
        return conflict("that id is another session's");
    }
    if !existing.uploaded {
        return conflict("that id is a session the player reported live");
    }
    if existing.target != target {
        return conflict("that id is a session on another book or episode");
    }
    Ok(())
}

/// Whether `profile_id` can reach the book or episode now: the reports'
/// own rule (a grant on its library; for an episode, D41's flag too).
async fn reachable(app: &AppState, profile_id: Uuid, target: Target) -> Result<bool, AppError> {
    match target {
        Target::Book(id) => {
            let row: Option<(bool,)> = sqlx::query_as(
                "SELECT true FROM media_items i
                 JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
                 WHERE i.id = $2 AND i.kind = 'audiobook'",
            )
            .bind(profile_id)
            .bind(id)
            .fetch_optional(&app.pool)
            .await
            .map_err(AppError::from)?;
            Ok(row.is_some())
        }
        Target::Episode(id) => {
            match crate::podcast_api::require_episode_access(app, profile_id, id).await {
                Ok(()) => Ok(true),
                Err(AppError::NotFound(_)) => Ok(false),
                Err(e) => Err(e),
            }
        }
    }
}

/// Store one checked upload for `profile_id`: insert it, or replace
/// this profile's earlier upload of it when it differs. A new session
/// writes its Activity line, as a closed live one does; a replaced one
/// doesn't write another.
pub async fn store_upload(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    v: &ValidUpload,
) -> Result<Result<UploadStatus, Rejection>, AppError> {
    let mut tx = pool.begin().await.map_err(AppError::from)?;
    let inserted: Option<(Uuid,)> = sqlx::query_as(
        "INSERT INTO listening_sessions
             (id, profile_id, item_id, episode_id, started_at, last_seen_at, ended_at,
              end_reason, start_position_ms, position_ms, duration_ms, listened_ms,
              client_name, client_version, device_name, updated_at, uploaded_at)
         VALUES ($1, $2, $3, $4, $5, $6, $6, 'stopped', $7, $8, $9, $10, $11, $12, $13,
                 now(), now())
         ON CONFLICT (id) DO NOTHING
         RETURNING id",
    )
    .bind(v.id)
    .bind(profile_id)
    .bind(v.target.item_id())
    .bind(v.target.episode_id())
    .bind(v.started_at)
    .bind(v.ended_at)
    .bind(v.start_position_ms)
    .bind(v.position_ms)
    .bind(v.duration_ms)
    .bind(v.listened_ms)
    .bind(&v.client.name)
    .bind(&v.client.version)
    .bind(&v.client.device)
    .fetch_optional(&mut *tx)
    .await
    .map_err(AppError::from)?;
    if inserted.is_some() {
        tx.commit().await.map_err(AppError::from)?;
        record_closed(pool, v.id).await;
        return Ok(Ok(UploadStatus::Created));
    }
    let stored: Option<(Uuid, Option<Uuid>, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT profile_id, item_id, episode_id, uploaded_at IS NOT NULL
         FROM listening_sessions WHERE id = $1 FOR UPDATE",
    )
    .bind(v.id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(AppError::from)?;
    let Some((owner, item_id, episode_id, uploaded)) = stored else {
        // Deleted between the two statements (its book went): as gone.
        return Ok(Err(Rejection::new(
            RejectReason::NotFound,
            "its book or episode is gone",
        )));
    };
    let target = match (item_id, episode_id) {
        (Some(book), _) => Target::Book(book),
        (None, Some(episode)) => Target::Episode(episode),
        (None, None) => unreachable!("listening_sessions_one_target_check"),
    };
    let existing = Existing {
        profile_id: owner,
        target,
        uploaded,
    };
    if let Err(rejection) = may_replace(existing, profile_id, v.target) {
        return Ok(Err(rejection));
    }
    // Compared in SQL, so a time is compared as stored (to the µs).
    let changed: Option<(Uuid,)> = sqlx::query_as(
        "UPDATE listening_sessions SET
             started_at = $2, last_seen_at = $3, ended_at = $3, end_reason = 'stopped',
             start_position_ms = $4, position_ms = $5, duration_ms = $6, listened_ms = $7,
             client_name = $8, client_version = $9, device_name = $10,
             updated_at = now(), uploaded_at = now()
         WHERE id = $1
           AND (started_at, ended_at, start_position_ms, position_ms, duration_ms,
                listened_ms, client_name, client_version, device_name)
               IS DISTINCT FROM
               ($2::timestamptz, $3::timestamptz, $4::bigint, $5::bigint, $6::bigint,
                $7::bigint, $8::text, $9::text, $10::text)
         RETURNING id",
    )
    .bind(v.id)
    .bind(v.started_at)
    .bind(v.ended_at)
    .bind(v.start_position_ms)
    .bind(v.position_ms)
    .bind(v.duration_ms)
    .bind(v.listened_ms)
    .bind(&v.client.name)
    .bind(&v.client.version)
    .bind(&v.client.device)
    .fetch_optional(&mut *tx)
    .await
    .map_err(AppError::from)?;
    tx.commit().await.map_err(AppError::from)?;
    Ok(Ok(if changed.is_some() {
        UploadStatus::Updated
    } else {
        UploadStatus::Unchanged
    }))
}

#[derive(Deserialize)]
struct UploadBody {
    sessions: Vec<UploadedSession>,
}

#[derive(Debug, Serialize)]
struct UploadResult {
    id: Uuid,
    status: UploadStatus,
    /// Why, when `rejected`; null otherwise.
    reason: Option<RejectReason>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct UploadAnswer {
    /// One per uploaded session, in the order sent.
    results: Vec<UploadResult>,
}

/// `POST /api/v1/listening/sessions` (CL3): store sessions an app
/// recorded while offline, for the active profile (a device token's own
/// profile). Each session gets its own outcome, so one that is refused
/// doesn't hold back the rest. The answer is 200 whenever the batch
/// itself could be read.
async fn upload_sessions(
    State(app): State<AppState>,
    user: AuthUser,
    Json(body): Json<UploadBody>,
) -> Result<Json<UploadAnswer>, AppError> {
    let profile_id = crate::audiobooks::active_profile(&user)?;
    check_batch(&body.sessions)?;
    let now = Utc::now();
    let mut results = Vec::with_capacity(body.sessions.len());
    for s in &body.sessions {
        let outcome = match validate_upload(s, now) {
            Err(rejection) => Err(rejection),
            Ok(v) if !reachable(&app, profile_id, v.target).await? => Err(Rejection::new(
                RejectReason::NotFound,
                "no such book or episode",
            )),
            Ok(v) => store_upload(&app.pool, profile_id, &v).await?,
        };
        results.push(match outcome {
            Ok(status) => UploadResult {
                id: s.id,
                status,
                reason: None,
                error: None,
            },
            Err(r) => UploadResult {
                id: s.id,
                status: UploadStatus::Rejected,
                reason: Some(r.reason),
                error: Some(r.message),
            },
        });
    }
    Ok(Json(UploadAnswer { results }))
}

/// The Activity line for a closed session (D29: closed sessions feed
/// the Activity feed). Never fails the caller.
async fn record_closed(pool: &parlour_db::PgPool, session_id: Uuid) {
    #[derive(FromRow)]
    struct Closed {
        profile_id: Uuid,
        item_id: Option<Uuid>,
        episode_id: Option<Uuid>,
        podcast_id: Option<Uuid>,
        user_id: Uuid,
        username: String,
        start_position_ms: i64,
        position_ms: i64,
        duration_ms: Option<i64>,
        listened_ms: i64,
        started_at: DateTime<Utc>,
        ended_at: Option<DateTime<Utc>>,
        end_reason: Option<String>,
        uploaded_at: Option<DateTime<Utc>>,
    }
    let row = sqlx::query_as::<_, Closed>(
        "SELECT s.profile_id, s.item_id, s.episode_id,
                (SELECT e.podcast_id FROM podcast_episodes e WHERE e.id = s.episode_id)
                    AS podcast_id,
                u.id AS user_id, u.username, s.start_position_ms,
                s.position_ms, s.duration_ms, s.listened_ms, s.started_at, s.ended_at,
                s.end_reason, s.uploaded_at
         FROM listening_sessions s
         JOIN profiles p ON p.id = s.profile_id
         JOIN users u ON u.id = p.user_id
         WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(pool)
    .await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, %session_id, "could not read a closed listening session");
            return;
        }
    };
    let title = match (row.item_id, row.episode_id) {
        (Some(item_id), _) => crate::activity::item_label(pool, item_id).await,
        (None, Some(episode_id)) => episode_label(pool, episode_id).await,
        (None, None) => "something".to_string(),
    };
    let mut entry = crate::activity::Entry::by_user(
        "playback.listened",
        row.user_id,
        &row.username,
        format!(
            "{} listened to {title} for {}",
            row.username,
            listened_label(row.listened_ms)
        ),
    )
    .profile(row.profile_id);
    // An episode isn't a catalog item, so the line names it in its
    // detail instead (Activity's item link is to `media_items`).
    if let Some(item_id) = row.item_id {
        entry = entry.item(item_id);
    }
    crate::activity::record(
        pool,
        entry.detail(serde_json::json!({
            "session_id": session_id,
            "episode_id": row.episode_id,
            "podcast_id": row.podcast_id,
            "started_at": row.started_at,
            "ended_at": row.ended_at,
            "end_reason": row.end_reason,
            "start_position_ms": row.start_position_ms,
            "position_ms": row.position_ms,
            "duration_ms": row.duration_ms,
            "listened_ms": row.listened_ms,
            // CL3: when an app uploaded it after listening offline.
            "uploaded_at": row.uploaded_at,
        })),
    )
    .await;
}

/// How an episode reads in an Activity line or on Now Playing: "Show ·
/// Episode". Never fails the caller.
pub async fn episode_label(pool: &parlour_db::PgPool, episode_id: Uuid) -> String {
    let row: Result<Option<(String, String)>, _> = sqlx::query_as(
        "SELECT p.title, e.title FROM podcast_episodes e
         JOIN podcasts p ON p.id = e.podcast_id WHERE e.id = $1",
    )
    .bind(episode_id)
    .fetch_optional(pool)
    .await;
    match row {
        Ok(Some((show, episode))) => format!("{show} · {episode}"),
        _ => "an episode".to_string(),
    }
}

// ------------------------------------------------------------- reading

#[derive(Debug, Serialize, FromRow)]
struct SessionDto {
    id: Uuid,
    profile_id: Uuid,
    username: String,
    profile_name: String,
    /// The book, or null for an episode's session (POD5).
    item_id: Option<Uuid>,
    /// POD5: the episode and its show, for an episode's session.
    episode_id: Option<Uuid>,
    podcast_id: Option<Uuid>,
    show_title: Option<String>,
    /// The show's cached artwork file (never sent).
    #[serde(skip)]
    show_image_path: Option<String>,
    /// POD6: an episode's show artwork (Parlour's route), or `null`.
    #[sqlx(skip)]
    artwork_url: Option<String>,
    title: String,
    has_cover: bool,
    authors: Vec<String>,
    started_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    end_reason: Option<String>,
    start_position_ms: i64,
    position_ms: i64,
    duration_ms: Option<i64>,
    listened_ms: i64,
    client_name: Option<String>,
    client_version: Option<String>,
    device_name: Option<String>,
    /// CL3: when an app uploaded it after listening offline; null for a
    /// session the player reported live.
    uploaded_at: Option<DateTime<Utc>>,
    /// Open and reporting within the last [`LIVE_SECS`] seconds.
    live: bool,
}

#[derive(Serialize)]
struct SessionPage {
    sessions: Vec<SessionDto>,
    /// Pass as `before` for the next page; null on the last page.
    next_before: Option<DateTime<Utc>>,
}

/// `$1` profile or NULL (every profile), `$2` `before` or NULL, `$3`
/// limit, `$4` whether to keep only books and episodes the profile `$1`
/// can reach (the profile's own view; an admin's view shows
/// everything). An episode is reached through its show's library, and
/// an explicit show only by a profile allowed explicit content (D41).
const SESSIONS_SQL: &str = "
    SELECT s.id, s.profile_id, u.username, p.name AS profile_name, s.item_id,
           s.episode_id, e.podcast_id, pc.title AS show_title,
           pc.image_path AS show_image_path,
           COALESCE(i.title, e.title) AS title,
           EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                   AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_cover,
           COALESCE((SELECT array_agg(pp.name ORDER BY ip.sort_order, pp.name)
                     FROM item_people ip JOIN people pp ON pp.id = ip.person_id
                     WHERE ip.item_id = i.id AND ip.role = 'author'), '{}') AS authors,
           s.started_at, s.last_seen_at, s.ended_at, s.end_reason, s.start_position_ms,
           s.position_ms, s.duration_ms, s.listened_ms, s.client_name, s.client_version,
           s.device_name, s.uploaded_at,
           (s.ended_at IS NULL AND s.last_seen_at > now() - make_interval(secs => $5)) AS live
    FROM listening_sessions s
    JOIN profiles p ON p.id = s.profile_id
    JOIN users u ON u.id = p.user_id
    LEFT JOIN media_items i ON i.id = s.item_id
    LEFT JOIN podcast_episodes e ON e.id = s.episode_id
    LEFT JOIN podcasts pc ON pc.id = e.podcast_id
    WHERE ($1::uuid IS NULL OR s.profile_id = $1)
      AND ($2::timestamptz IS NULL OR s.started_at < $2)
      AND (NOT $4 OR (EXISTS (SELECT 1 FROM library_access a
                              WHERE a.library_id = COALESCE(i.library_id, pc.library_id)
                                AND a.profile_id = $1)
                      AND (pc.id IS NULL OR NOT pc.explicit OR p.allow_explicit)))
    ORDER BY s.started_at DESC, s.id
    LIMIT $3";

#[derive(Deserialize)]
struct PageQuery {
    limit: Option<i64>,
    before: Option<DateTime<Utc>>,
    profile_id: Option<Uuid>,
}

async fn page(
    app: &AppState,
    profile_id: Option<Uuid>,
    own: bool,
    q: &PageQuery,
) -> Result<SessionPage, AppError> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut sessions = sqlx::query_as::<_, SessionDto>(SESSIONS_SQL)
        .bind(profile_id)
        .bind(q.before)
        .bind(limit + 1)
        .bind(own)
        .bind(LIVE_SECS as f64)
        .fetch_all(&app.pool)
        .await
        .map_err(AppError::from)?;
    let more = sessions.len() as i64 > limit;
    sessions.truncate(limit as usize);
    for s in &mut sessions {
        s.artwork_url = s.podcast_id.and_then(|id| {
            parlour_catalog::podcast_artwork::artwork_route(id, s.show_image_path.as_deref())
        });
    }
    let next_before = if more {
        sessions.last().map(|s| s.started_at)
    } else {
        None
    };
    Ok(SessionPage {
        sessions,
        next_before,
    })
}

async fn my_sessions(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<PageQuery>,
) -> Result<Json<SessionPage>, AppError> {
    let profile_id = crate::audiobooks::active_profile(&user)?;
    Ok(Json(page(&app, Some(profile_id), true, &q).await?))
}

async fn all_sessions(
    State(app): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<PageQuery>,
) -> Result<Json<SessionPage>, AppError> {
    Ok(Json(page(&app, q.profile_id, false, &q).await?))
}

#[derive(Deserialize)]
struct StatsQuery {
    /// IANA time zone the days are counted in (the listener's); UTC
    /// when absent.
    tz: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
struct DayDto {
    /// `YYYY-MM-DD` in the requested time zone.
    date: String,
    listened_ms: i64,
}

#[derive(Debug, Serialize, FromRow)]
struct BookTotalDto {
    item_id: Uuid,
    title: String,
    has_cover: bool,
    listened_ms: i64,
    sessions: i64,
    last_listened_at: DateTime<Utc>,
}

/// POD6: listening per show (UI-AUDIO-REFERENCE §4.4's "total time per
/// show"), as `BookTotalDto` is per book.
#[derive(Debug, Serialize, FromRow)]
struct ShowTotalDto {
    podcast_id: Uuid,
    title: String,
    #[serde(skip)]
    image_path: Option<String>,
    #[sqlx(skip)]
    artwork_url: Option<String>,
    listened_ms: i64,
    sessions: i64,
    /// Distinct episodes listened to.
    episodes: i64,
    last_listened_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub(crate) struct StatsDto {
    time_zone: String,
    total_ms: i64,
    sessions: i64,
    days_listened: i64,
    today_ms: i64,
    /// Days with listening, newest first.
    days: Vec<DayDto>,
    /// Books by listening time, most first. Episodes count in the
    /// totals and days above, not here (POD5).
    books: Vec<BookTotalDto>,
    /// POD6: shows by listening time, most first, as the profile can
    /// reach them (its grant, and D41's flag).
    shows: Vec<ShowTotalDto>,
}

/// This profile's listening stats, from its sessions. A session counts
/// on the day it started, in the listener's time zone.
async fn my_stats(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<StatsQuery>,
) -> Result<Json<StatsDto>, AppError> {
    let profile_id = crate::audiobooks::active_profile(&user)?;
    Ok(Json(stats_for(&app, profile_id, q.tz.as_deref()).await?))
}

/// The time zone a stats request names, trimmed (UTC when absent or
/// blank); 400 when Postgres doesn't know it.
pub(crate) async fn known_time_zone(app: &AppState, tz: Option<&str>) -> Result<String, AppError> {
    let tz = tz
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC")
        .to_string();
    let known: Option<(bool,)> =
        sqlx::query_as("SELECT true FROM pg_timezone_names WHERE name = $1 LIMIT 1")
            .bind(&tz)
            .fetch_optional(&app.pool)
            .await
            .map_err(AppError::from)?;
    if known.is_none() {
        return Err(AppError::BadRequest(format!("unknown time zone '{tz}'")));
    }
    Ok(tz)
}

/// The stats `GET /api/v1/listening/stats` answers, for `profile_id`
/// with days counted in `tz` (UTC when absent); the CL2 sync feed
/// carries the same. 400 for an unknown time zone.
pub(crate) async fn stats_for(
    app: &AppState,
    profile_id: Uuid,
    tz: Option<&str>,
) -> Result<StatsDto, AppError> {
    let tz = known_time_zone(app, tz).await?;
    let (total_ms, sessions, days_listened, today_ms): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(s.listened_ms), 0)::bigint,
                COUNT(*),
                COUNT(DISTINCT (s.started_at AT TIME ZONE $2)::date)
                    FILTER (WHERE s.listened_ms > 0),
                COALESCE(SUM(s.listened_ms) FILTER (
                    WHERE (s.started_at AT TIME ZONE $2)::date = (now() AT TIME ZONE $2)::date
                ), 0)::bigint
         FROM listening_sessions s
         JOIN profiles pr ON pr.id = s.profile_id
         LEFT JOIN media_items i ON i.id = s.item_id
         LEFT JOIN podcast_episodes e ON e.id = s.episode_id
         LEFT JOIN podcasts pc ON pc.id = e.podcast_id
         JOIN library_access a ON a.library_id = COALESCE(i.library_id, pc.library_id)
                              AND a.profile_id = $1
         WHERE s.profile_id = $1 AND (pc.id IS NULL OR NOT pc.explicit OR pr.allow_explicit)",
    )
    .bind(profile_id)
    .bind(&tz)
    .fetch_one(&app.pool)
    .await
    .map_err(AppError::from)?;
    let days = sqlx::query_as::<_, DayDto>(
        "SELECT to_char((s.started_at AT TIME ZONE $2)::date, 'YYYY-MM-DD') AS date,
                SUM(s.listened_ms)::bigint AS listened_ms
         FROM listening_sessions s
         JOIN profiles pr ON pr.id = s.profile_id
         LEFT JOIN media_items i ON i.id = s.item_id
         LEFT JOIN podcast_episodes e ON e.id = s.episode_id
         LEFT JOIN podcasts pc ON pc.id = e.podcast_id
         JOIN library_access a ON a.library_id = COALESCE(i.library_id, pc.library_id)
                              AND a.profile_id = $1
         WHERE s.profile_id = $1 AND s.listened_ms > 0
           AND (pc.id IS NULL OR NOT pc.explicit OR pr.allow_explicit)
         GROUP BY 1
         ORDER BY 1 DESC",
    )
    .bind(profile_id)
    .bind(&tz)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let books = sqlx::query_as::<_, BookTotalDto>(
        "SELECT i.id AS item_id, i.title,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_cover,
                SUM(s.listened_ms)::bigint AS listened_ms,
                COUNT(*) AS sessions,
                MAX(s.last_seen_at) AS last_listened_at
         FROM listening_sessions s
         JOIN media_items i ON i.id = s.item_id
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
         WHERE s.profile_id = $1
         GROUP BY i.id
         ORDER BY 4 DESC, i.sort_title, i.id",
    )
    .bind(profile_id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let mut shows = sqlx::query_as::<_, ShowTotalDto>(
        "SELECT pc.id AS podcast_id, pc.title, pc.image_path,
                SUM(s.listened_ms)::bigint AS listened_ms,
                COUNT(*) AS sessions,
                COUNT(DISTINCT s.episode_id) AS episodes,
                MAX(s.last_seen_at) AS last_listened_at
         FROM listening_sessions s
         JOIN profiles pr ON pr.id = s.profile_id
         JOIN podcast_episodes e ON e.id = s.episode_id
         JOIN podcasts pc ON pc.id = e.podcast_id
         JOIN library_access a ON a.library_id = pc.library_id AND a.profile_id = $1
         WHERE s.profile_id = $1 AND (NOT pc.explicit OR pr.allow_explicit)
         GROUP BY pc.id
         ORDER BY 4 DESC, pc.sort_title, pc.id",
    )
    .bind(profile_id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    for show in &mut shows {
        show.artwork_url = parlour_catalog::podcast_artwork::artwork_route(
            show.podcast_id,
            show.image_path.as_deref(),
        );
    }
    Ok(StatsDto {
        time_zone: tz,
        total_ms,
        sessions,
        days_listened,
        today_ms,
        days,
        books,
        shows,
    })
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/listening/sessions",
            get(my_sessions).post(upload_sessions),
        )
        .route("/api/v1/listening/stats", get(my_stats))
        .route("/api/v1/admin/listening/sessions", get(all_sessions))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listening_time_is_the_players_word_capped_by_the_clock() {
        // The player's own measure wins when it sends one...
        assert_eq!(listened_increment(Some(15_000), 40_000, 15_200), 15_000);
        // ...but never more than the time since the last report (+5 s).
        assert_eq!(listened_increment(Some(600_000), 0, 15_000), 20_000);
        // A paused player that reports 0 adds nothing, whatever moved.
        assert_eq!(listened_increment(Some(0), 30_000, 30_000), 0);
        // Never negative.
        assert_eq!(listened_increment(Some(-5), 0, 10_000), 0);
        assert_eq!(listened_increment(None, -60_000, 10_000), 0);
        // Without a measure: how far the position moved forward.
        assert_eq!(listened_increment(None, 12_000, 15_000), 12_000);
        // A seek forward is not listening beyond the clock.
        assert_eq!(listened_increment(None, 3_600_000, 15_000), 20_000);
        // A clock that reads backwards counts as no time.
        assert_eq!(listened_increment(Some(9_000), 0, -1_000), 5_000);
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    /// A 30-minute session on a book, five days before `NOW`.
    fn offline_session() -> UploadedSession {
        UploadedSession {
            id: Uuid::from_u128(1),
            item_id: Some(Uuid::from_u128(10)),
            episode_id: None,
            started_at: at("2026-11-24T20:00:00Z"),
            ended_at: at("2026-11-24T20:30:00Z"),
            start_position_ms: 60_000,
            position_ms: 1_860_000,
            duration_ms: Some(36_000_000),
            listened_ms: Some(1_700_000),
            client_name: Some("  Parlour iOS ".into()),
            client_version: Some("0.1".into()),
            device_name: Some("Phone\u{7}".into()),
        }
    }

    const NOW: &str = "2026-11-29T12:00:00Z";

    fn reason(s: &UploadedSession) -> RejectReason {
        validate_upload(s, at(NOW)).unwrap_err().reason
    }

    #[test]
    fn an_offline_session_is_stored_on_its_own_clock() {
        let v = validate_upload(&offline_session(), at(NOW)).unwrap();
        assert_eq!(v.target, Target::Book(Uuid::from_u128(10)));
        // The app's times, as sent (D33).
        assert_eq!(v.started_at, at("2026-11-24T20:00:00Z"));
        assert_eq!(v.ended_at, at("2026-11-24T20:30:00Z"));
        assert_eq!((v.start_position_ms, v.position_ms), (60_000, 1_860_000));
        assert_eq!(v.listened_ms, 1_700_000);
        // Labels cleaned as the live reports' are.
        assert_eq!(v.client.name.as_deref(), Some("Parlour iOS"));
        assert_eq!(v.client.device.as_deref(), Some("Phone"));
        // An episode instead of a book.
        let mut s = offline_session();
        s.item_id = None;
        s.episode_id = Some(Uuid::from_u128(20));
        let v = validate_upload(&s, at(NOW)).unwrap();
        assert_eq!(v.target, Target::Episode(Uuid::from_u128(20)));
        // A zero or negative duration is dropped, as the reports drop it.
        s.duration_ms = Some(0);
        assert_eq!(validate_upload(&s, at(NOW)).unwrap().duration_ms, None);
    }

    #[test]
    fn uploaded_listening_time_is_capped_by_the_sessions_own_span() {
        // The app's word, within the span.
        assert_eq!(uploaded_listened(Some(1_000), 0, 60_000), 1_000);
        // Never more than the span itself (no slack: both ends are the
        // app's clock).
        assert_eq!(uploaded_listened(Some(90_000), 0, 60_000), 60_000);
        // Without a measure: forward movement, capped the same way.
        assert_eq!(uploaded_listened(None, 30_000, 60_000), 30_000);
        assert_eq!(uploaded_listened(None, 3_600_000, 60_000), 60_000);
        // Never negative: a seek back, or a negative claim.
        assert_eq!(uploaded_listened(None, -30_000, 60_000), 0);
        assert_eq!(uploaded_listened(Some(-1), 0, 60_000), 0);
        // A session with no span adds nothing.
        assert_eq!(uploaded_listened(Some(5_000), 5_000, 0), 0);
        let mut s = offline_session();
        s.listened_ms = Some(10 * 3_600_000);
        assert_eq!(
            validate_upload(&s, at(NOW)).unwrap().listened_ms,
            30 * 60_000
        );
    }

    #[test]
    fn upload_validation_refuses_what_is_not_a_session() {
        use RejectReason::{Invalid, TooOld};
        let mut s = offline_session();
        s.id = Uuid::nil();
        assert_eq!(reason(&s), Invalid, "no id");
        let mut s = offline_session();
        s.episode_id = Some(Uuid::from_u128(20));
        assert_eq!(reason(&s), Invalid, "a book and an episode");
        s.item_id = None;
        s.episode_id = None;
        assert_eq!(reason(&s), Invalid, "neither");
        let mut s = offline_session();
        s.ended_at = s.started_at - chrono::Duration::seconds(1);
        assert_eq!(reason(&s), Invalid, "ends before it starts");
        let mut s = offline_session();
        s.position_ms = -1;
        assert_eq!(reason(&s), Invalid, "negative position");
        let mut s = offline_session();
        s.start_position_ms = -1;
        assert_eq!(reason(&s), Invalid, "negative start");
        // The future: the app's clock may run up to 5 min ahead.
        let mut s = offline_session();
        s.started_at = at(NOW);
        s.ended_at = at(NOW) + chrono::Duration::seconds(UPLOAD_CLOCK_SKEW_SECS);
        assert!(validate_upload(&s, at(NOW)).is_ok(), "within the skew");
        s.ended_at += chrono::Duration::seconds(1);
        assert_eq!(reason(&s), Invalid, "past the skew");
        // The age limit, by the session's start.
        let mut s = offline_session();
        s.started_at = at(NOW) - chrono::Duration::days(UPLOAD_MAX_AGE_DAYS);
        s.ended_at = s.started_at + chrono::Duration::minutes(30);
        assert!(validate_upload(&s, at(NOW)).is_ok(), "exactly 90 days");
        s.started_at -= chrono::Duration::seconds(1);
        assert_eq!(reason(&s), TooOld);
        // A zero-length session is still a session.
        let mut s = offline_session();
        s.ended_at = s.started_at;
        assert_eq!(validate_upload(&s, at(NOW)).unwrap().listened_ms, 0);
    }

    #[test]
    fn a_batch_is_one_to_a_hundred_sessions_each_id_once() {
        assert!(check_batch(&[]).is_err(), "empty");
        let many: Vec<UploadedSession> = (1..=UPLOAD_MAX_SESSIONS as u128)
            .map(|n| UploadedSession {
                id: Uuid::from_u128(n),
                ..offline_session()
            })
            .collect();
        assert!(check_batch(&many).is_ok(), "exactly the limit");
        let mut too_many = many.clone();
        too_many.push(UploadedSession {
            id: Uuid::from_u128(1_000),
            ..offline_session()
        });
        assert!(check_batch(&too_many).is_err(), "one over");
        let twice = vec![offline_session(), offline_session()];
        assert!(check_batch(&twice).is_err(), "the same id twice");
    }

    #[test]
    fn only_my_own_earlier_upload_of_the_same_thing_is_replaced() {
        let me = Uuid::from_u128(100);
        let book = Target::Book(Uuid::from_u128(10));
        let mine = Existing {
            profile_id: me,
            target: book,
            uploaded: true,
        };
        // A retry or a re-upload of my own: last arrival wins.
        assert!(may_replace(mine, me, book).is_ok());
        let conflict = |e: Existing, target| may_replace(e, me, target).unwrap_err().reason;
        // Another profile's id.
        let theirs = Existing {
            profile_id: Uuid::from_u128(200),
            ..mine
        };
        assert_eq!(conflict(theirs, book), RejectReason::Conflict);
        // A session the player reported live is never overwritten.
        let live = Existing {
            uploaded: false,
            ..mine
        };
        assert_eq!(conflict(live, book), RejectReason::Conflict);
        // The same id on another book, or on an episode.
        assert_eq!(
            conflict(mine, Target::Book(Uuid::from_u128(11))),
            RejectReason::Conflict
        );
        assert_eq!(
            conflict(mine, Target::Episode(Uuid::from_u128(10))),
            RejectReason::Conflict
        );
    }

    #[test]
    fn upload_outcomes_read_as_snake_case() {
        assert_eq!(
            serde_json::to_value(UploadStatus::Unchanged).unwrap(),
            "unchanged"
        );
        assert_eq!(
            serde_json::to_value(RejectReason::NotFound).unwrap(),
            "not_found"
        );
        assert_eq!(
            serde_json::to_value(RejectReason::TooOld).unwrap(),
            "too_old"
        );
    }

    #[test]
    fn listening_time_reads_as_a_phrase() {
        assert_eq!(listened_label(0), "0 s");
        assert_eq!(listened_label(45_900), "45 s");
        assert_eq!(listened_label(60_000), "1 min");
        assert_eq!(listened_label(18 * 60_000 + 59_000), "18 min");
        assert_eq!(listened_label(2 * 3_600_000), "2 h");
        assert_eq!(listened_label(2 * 3_600_000 + 5 * 60_000), "2 h 5 min");
        assert_eq!(listened_label(-10), "0 s");
    }
}

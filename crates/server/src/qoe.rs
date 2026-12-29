//! T24 (D65): what a video playback measured, its quality of experience
//! (STREAMING §5 item 12), and where the next playback's bandwidth
//! estimate starts (§5 item 11, S-7).
//!
//! - The web player posts its numbers as `qoe` on
//!   `POST /api/v1/playback/stopped`. [`Qoe::read`] reads them, and
//!   [`record`] keeps one row per playback session in `playback_qoe`.
//! - playback-info returns `last_bandwidth_kbps`: the bandwidth the same
//!   device last measured on the same kind of network
//!   ([`last_bandwidth`]).
//! - `GET /api/v1/admin/playback/quality?before=&limit=` pages the rows,
//!   newest first, for Server → Sessions.
//! - The nightly Activity clean-up job removes rows older than
//!   [`RETENTION_DAYS`] ([`purge_older_than`]).

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::{AdminUser, AuthUser, Credential};
use crate::error::AppError;
use crate::http::AppState;
use crate::playback::SessionInfo;

/// How long the measurements are kept: as long as Activity.
pub const RETENTION_DAYS: i32 = 90;

/// The caps on what a player may report. A number past its cap is kept
/// at the cap; one that is negative, not a number or missing is dropped.
const MAX_STARTUP_MS: i64 = 3_600_000;
/// Played time and stall time: a week.
const MAX_SPAN_MS: i64 = 7 * 24 * 3_600_000;
/// Stalls, rung switches and recoveries.
const MAX_COUNT: i64 = 1_000_000;
const MAX_FRAMES: i64 = 1_000_000_000;
/// 10 Gbit/s.
const MAX_KBPS: i64 = 10_000_000;
/// The longest error text kept.
const MAX_ERROR_CHARS: usize = 120;

/// A playback's numbers as the server keeps them. Each field is read
/// from the player's report on its own, so a missing or unreadable one
/// costs only itself: the stopped report is never refused for them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Qoe {
    /// From the viewer asking to play to the first frame playing. `None`
    /// when it never played.
    pub startup_ms: Option<i32>,
    /// The media time that played, seeks excluded.
    pub played_ms: i64,
    /// Stalls after the first frame: not the waits that seeks cause.
    pub rebuffer_count: i32,
    pub rebuffer_ms: i64,
    /// Changes of rung after the first one.
    pub switch_count: i32,
    /// Dropped and total frames, both or neither.
    pub dropped_frames: Option<i64>,
    pub total_frames: Option<i64>,
    /// The bits of media loaded over the seconds of media they hold.
    pub avg_bitrate_kbps: Option<i32>,
    /// The player's own estimate of the link at the end, once it had
    /// measured some segments: what the next start begins from.
    pub bandwidth_kbps: Option<i32>,
    /// The steps of the recovery ladder it took.
    pub recoveries: i32,
    /// Why it stopped, when it ended on an error.
    pub error: Option<String>,
}

/// A whole number from one field of a report: a finite, non-negative
/// JSON number, rounded, and kept at `max` when it is larger.
fn number(report: &Value, key: &str, max: i64) -> Option<i64> {
    let n = report.get(key)?.as_f64()?;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    // `as` saturates, and `max` is far below where that starts.
    Some((n.round() as i64).min(max))
}

/// [`number`] for a column that is an `integer`: every cap fits one.
fn small(report: &Value, key: &str, max: i64) -> Option<i32> {
    number(report, key, max).and_then(|n| i32::try_from(n).ok())
}

impl Qoe {
    /// The `qoe` object of a stopped report; `None` when it isn't an
    /// object.
    pub fn read(report: &Value) -> Option<Qoe> {
        if !report.is_object() {
            return None;
        }
        // Dropped frames are part of the total, so they mean something
        // only together.
        let frames = match (
            number(report, "dropped_frames", MAX_FRAMES),
            number(report, "total_frames", MAX_FRAMES),
        ) {
            (Some(dropped), Some(total)) => Some((dropped.min(total), total)),
            _ => None,
        };
        Some(Qoe {
            startup_ms: small(report, "startup_ms", MAX_STARTUP_MS),
            played_ms: number(report, "played_ms", MAX_SPAN_MS).unwrap_or(0),
            rebuffer_count: small(report, "rebuffer_count", MAX_COUNT).unwrap_or(0),
            rebuffer_ms: number(report, "rebuffer_ms", MAX_SPAN_MS).unwrap_or(0),
            switch_count: small(report, "switch_count", MAX_COUNT).unwrap_or(0),
            dropped_frames: frames.map(|(dropped, _)| dropped),
            total_frames: frames.map(|(_, total)| total),
            avg_bitrate_kbps: small(report, "avg_bitrate_kbps", MAX_KBPS),
            // Nothing measured is no measurement.
            bandwidth_kbps: small(report, "bandwidth_kbps", MAX_KBPS).filter(|k| *k > 0),
            recoveries: small(report, "recoveries", MAX_COUNT).unwrap_or(0),
            error: crate::playback::clean_label(
                report.get("error").and_then(Value::as_str),
                MAX_ERROR_CHARS,
            ),
        })
    }
}

/// The credential a request came in on, as the device that measured:
/// a web sign-in, or an app's device token.
fn device(user: &AuthUser) -> (Option<Uuid>, Option<Uuid>) {
    match user.credential {
        Credential::Session(id) => (Some(id), None),
        Credential::Device(id) => (None, Some(id)),
    }
}

/// Keep a stopped report's numbers for the session it names. `ended` is
/// the registry's entry for that session when this report ended it: the
/// row is then written whole, with what the registry knew (UI3). A later
/// report for the same session, such as the page closing after the video
/// ended, only brings the numbers up to date. A row that is another
/// profile's, or another item's, is left alone.
#[allow(clippy::too_many_arguments)]
pub async fn record(
    pool: &parlour_db::PgPool,
    session_id: Uuid,
    profile_id: Uuid,
    item_id: Uuid,
    ended: Option<&SessionInfo>,
    user: &AuthUser,
    network: &'static str,
    qoe: &Qoe,
) -> Result<(), sqlx::Error> {
    let Some(session) = ended else {
        sqlx::query(
            "UPDATE playback_qoe SET
                ended_at = now(), played_ms = $4, startup_ms = $5, rebuffer_count = $6,
                rebuffer_ms = $7, switch_count = $8, dropped_frames = $9, total_frames = $10,
                avg_bitrate_kbps = $11, bandwidth_kbps = $12, recoveries = $13, error = $14
             WHERE session_id = $1 AND profile_id = $2 AND item_id = $3",
        )
        .bind(session_id)
        .bind(profile_id)
        .bind(item_id)
        .bind(qoe.played_ms)
        .bind(qoe.startup_ms)
        .bind(qoe.rebuffer_count)
        .bind(qoe.rebuffer_ms)
        .bind(qoe.switch_count)
        .bind(qoe.dropped_frames)
        .bind(qoe.total_frames)
        .bind(qoe.avg_bitrate_kbps)
        .bind(qoe.bandwidth_kbps)
        .bind(qoe.recoveries)
        .bind(qoe.error.as_deref())
        .execute(pool)
        .await?;
        return Ok(());
    };
    let (web_session_id, device_token_id) = device(user);
    sqlx::query(
        "INSERT INTO playback_qoe (session_id, profile_id, item_id, file_id, web_session_id,
             device_token_id, client_name, device_name, network, delivery, action, started_at,
             played_ms, startup_ms, rebuffer_count, rebuffer_ms, switch_count, dropped_frames,
             total_frames, avg_bitrate_kbps, bandwidth_kbps, recoveries, error)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18,
                 $19, $20, $21, $22, $23)
         ON CONFLICT (session_id) DO UPDATE SET
             ended_at = now(), played_ms = EXCLUDED.played_ms, startup_ms = EXCLUDED.startup_ms,
             rebuffer_count = EXCLUDED.rebuffer_count, rebuffer_ms = EXCLUDED.rebuffer_ms,
             switch_count = EXCLUDED.switch_count, dropped_frames = EXCLUDED.dropped_frames,
             total_frames = EXCLUDED.total_frames, avg_bitrate_kbps = EXCLUDED.avg_bitrate_kbps,
             bandwidth_kbps = EXCLUDED.bandwidth_kbps, recoveries = EXCLUDED.recoveries,
             error = EXCLUDED.error
         WHERE playback_qoe.profile_id = EXCLUDED.profile_id
           AND playback_qoe.item_id = EXCLUDED.item_id",
    )
    .bind(session_id)
    .bind(profile_id)
    .bind(item_id)
    .bind(session.file_id)
    .bind(web_session_id)
    .bind(device_token_id)
    .bind(session.client.name.as_deref())
    .bind(session.client.device.as_deref())
    .bind(network)
    .bind(session.plan.as_ref().map(|p| p.delivery))
    .bind(session.plan.as_ref().map(|p| p.action.as_str()))
    .bind(session.started_at)
    .bind(qoe.played_ms)
    .bind(qoe.startup_ms)
    .bind(qoe.rebuffer_count)
    .bind(qoe.rebuffer_ms)
    .bind(qoe.switch_count)
    .bind(qoe.dropped_frames)
    .bind(qoe.total_frames)
    .bind(qoe.avg_bitrate_kbps)
    .bind(qoe.bandwidth_kbps)
    .bind(qoe.recoveries)
    .bind(qoe.error.as_deref())
    .execute(pool)
    .await?;
    Ok(())
}

/// The bandwidth, in kbps, that the device behind this request last
/// measured on this kind of network: where its next playback's estimate
/// starts (S-7). `None` when it has measured none there in the kept
/// 90 days.
pub async fn last_bandwidth(
    pool: &parlour_db::PgPool,
    user: &AuthUser,
    network: &'static str,
) -> Result<Option<i32>, sqlx::Error> {
    let row: Option<(i32,)> = match device(user) {
        (Some(web_session_id), _) => {
            sqlx::query_as(
                "SELECT bandwidth_kbps FROM playback_qoe
                 WHERE web_session_id = $1 AND network = $2 AND bandwidth_kbps IS NOT NULL
                 ORDER BY ended_at DESC LIMIT 1",
            )
            .bind(web_session_id)
            .bind(network)
            .fetch_optional(pool)
            .await?
        }
        (_, Some(device_token_id)) => {
            sqlx::query_as(
                "SELECT bandwidth_kbps FROM playback_qoe
                 WHERE device_token_id = $1 AND network = $2 AND bandwidth_kbps IS NOT NULL
                 ORDER BY ended_at DESC LIMIT 1",
            )
            .bind(device_token_id)
            .bind(network)
            .fetch_optional(pool)
            .await?
        }
        (None, None) => None,
    };
    Ok(row.map(|(kbps,)| kbps))
}

/// Delete measurements older than `days`; returns how many rows went.
pub async fn purge_older_than(pool: &parlour_db::PgPool, days: i32) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query("DELETE FROM playback_qoe WHERE ended_at < now() - make_interval(days => $1)")
            .bind(days)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}

/// One finished playback as Server → Sessions lists it.
#[derive(Debug, Serialize, FromRow)]
struct QualityDto {
    session_id: Uuid,
    profile_id: Uuid,
    username: String,
    profile_name: String,
    item_id: Uuid,
    /// The title, or for an episode "Show S1:E2 · Episode title".
    title: String,
    client_name: Option<String>,
    device_name: Option<String>,
    /// `lan`, `tailnet` or `public` (T19).
    network: String,
    /// `file` or `hls`, and the engine's action; null when the player
    /// never asked for a plan.
    delivery: Option<String>,
    action: Option<String>,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    played_ms: i64,
    startup_ms: Option<i32>,
    rebuffer_count: i32,
    rebuffer_ms: i64,
    switch_count: i32,
    dropped_frames: Option<i64>,
    total_frames: Option<i64>,
    avg_bitrate_kbps: Option<i32>,
    bandwidth_kbps: Option<i32>,
    recoveries: i32,
    error: Option<String>,
}

#[derive(Serialize)]
struct QualityPage {
    sessions: Vec<QualityDto>,
    /// Pass as `before`, with `next_before_session` as
    /// `before_session`, for the next page; null on the last page.
    next_before: Option<DateTime<Utc>>,
    /// R6: the last row's session, so rows that end at the same moment
    /// as it are neither skipped nor repeated on the next page.
    next_before_session: Option<Uuid>,
}

#[derive(Deserialize)]
struct QualityQuery {
    limit: Option<i64>,
    before: Option<DateTime<Utc>>,
    before_session: Option<Uuid>,
}

/// `$1` `before` or NULL, `$2` limit, `$3` `before_session` or NULL. The
/// cursor is the pair in the page's order (R6): without a session, every
/// row ending at `before` is past it.
const QUALITY_SQL: &str = "
    SELECT q.session_id, q.profile_id, u.username, p.name AS profile_name, q.item_id,
           CASE WHEN i.kind = 'episode' AND sr.title IS NOT NULL
                THEN sr.title || ' '
                     || COALESCE(i.aired_on::text,
                            'S' || COALESCE(i.season_number::text, '?')
                            || ':E' || COALESCE(i.episode_number::text, '?')
                            || COALESCE('–' || i.episode_number_end, ''))
                     || ' · ' || i.title
                WHEN i.kind = 'extra' THEN sr.title || ' · ' || i.title
                ELSE i.title END AS title,
           q.client_name, q.device_name, q.network, q.delivery, q.action, q.started_at,
           q.ended_at, q.played_ms, q.startup_ms, q.rebuffer_count, q.rebuffer_ms,
           q.switch_count, q.dropped_frames, q.total_frames, q.avg_bitrate_kbps,
           q.bandwidth_kbps, q.recoveries, q.error
    FROM playback_qoe q
    JOIN profiles p ON p.id = q.profile_id
    JOIN users u ON u.id = p.user_id
    JOIN media_items i ON i.id = q.item_id
    LEFT JOIN media_items se ON se.id = i.parent_id AND i.kind = 'episode'
    LEFT JOIN media_items sr
      ON sr.id = CASE i.kind WHEN 'extra' THEN i.parent_id ELSE se.parent_id END
    WHERE ($1::timestamptz IS NULL OR q.ended_at < $1
           OR (q.ended_at = $1 AND q.session_id > $3::uuid))
    ORDER BY q.ended_at DESC, q.session_id
    LIMIT $2";

async fn quality(
    State(app): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<QualityQuery>,
) -> Result<Json<QualityPage>, AppError> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let mut sessions = sqlx::query_as::<_, QualityDto>(QUALITY_SQL)
        .bind(q.before)
        .bind(limit + 1)
        .bind(q.before_session)
        .fetch_all(&app.pool)
        .await
        .map_err(AppError::from)?;
    let more = sessions.len() as i64 > limit;
    sessions.truncate(limit as usize);
    let last = sessions.last().filter(|_| more);
    Ok(Json(QualityPage {
        next_before: last.map(|s| s.ended_at),
        next_before_session: last.map(|s| s.session_id),
        sessions,
    }))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/admin/playback/quality", get(quality))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_full_report_reads_as_sent() {
        let qoe = Qoe::read(&json!({
            "startup_ms": 1234.4,
            "played_ms": 600000,
            "rebuffer_count": 2,
            "rebuffer_ms": 3500.6,
            "switch_count": 1,
            "dropped_frames": 12,
            "total_frames": 14400,
            "avg_bitrate_kbps": 4200,
            "bandwidth_kbps": 35000,
            "recoveries": 1,
            "error": null,
        }))
        .unwrap();
        assert_eq!(
            qoe,
            Qoe {
                startup_ms: Some(1234),
                played_ms: 600_000,
                rebuffer_count: 2,
                rebuffer_ms: 3501,
                switch_count: 1,
                dropped_frames: Some(12),
                total_frames: Some(14_400),
                avg_bitrate_kbps: Some(4200),
                bandwidth_kbps: Some(35_000),
                recoveries: 1,
                error: None,
            }
        );
    }

    #[test]
    fn a_bad_field_costs_only_itself() {
        let qoe = Qoe::read(&json!({
            "startup_ms": "fast",
            "played_ms": -5,
            "rebuffer_count": 3,
            "rebuffer_ms": null,
            "switch_count": [1],
            "bandwidth_kbps": 0,
            "avg_bitrate_kbps": {"kbps": 1},
            "error": 7,
        }))
        .unwrap();
        assert_eq!(qoe.startup_ms, None);
        assert_eq!(qoe.played_ms, 0);
        assert_eq!(qoe.rebuffer_count, 3);
        assert_eq!(qoe.rebuffer_ms, 0);
        assert_eq!(qoe.switch_count, 0);
        assert_eq!(
            qoe.bandwidth_kbps, None,
            "nothing measured is no measurement"
        );
        assert_eq!(qoe.avg_bitrate_kbps, None);
        assert_eq!(qoe.error, None);
    }

    #[test]
    fn numbers_past_their_caps_stay_at_the_cap() {
        let qoe = Qoe::read(&json!({
            "startup_ms": 1e12,
            "played_ms": 1e300,
            "rebuffer_count": 5e9,
            "bandwidth_kbps": 1e9,
            "recoveries": 1e7,
        }))
        .unwrap();
        assert_eq!(qoe.startup_ms, Some(MAX_STARTUP_MS as i32));
        assert_eq!(qoe.played_ms, MAX_SPAN_MS);
        assert_eq!(qoe.rebuffer_count, MAX_COUNT as i32);
        assert_eq!(qoe.bandwidth_kbps, Some(MAX_KBPS as i32));
        assert_eq!(qoe.recoveries, MAX_COUNT as i32);
    }

    #[test]
    fn frames_come_as_a_pair_and_dropped_never_exceed_the_total() {
        let only_dropped = Qoe::read(&json!({"dropped_frames": 5})).unwrap();
        assert_eq!(
            (only_dropped.dropped_frames, only_dropped.total_frames),
            (None, None)
        );
        let too_many = Qoe::read(&json!({"dropped_frames": 50, "total_frames": 40})).unwrap();
        assert_eq!(
            (too_many.dropped_frames, too_many.total_frames),
            (Some(40), Some(40))
        );
    }

    #[test]
    fn an_error_is_cleaned_and_cut() {
        let long = format!("networkError: fragLoadError\n{}", "x".repeat(400));
        let qoe = Qoe::read(&json!({ "error": long })).unwrap();
        let error = qoe.error.unwrap();
        assert!(error.starts_with("networkError: fragLoadError"));
        assert!(!error.contains('\n'), "control characters go");
        assert_eq!(error.chars().count(), MAX_ERROR_CHARS);
        assert_eq!(Qoe::read(&json!({"error": "   "})).unwrap().error, None);
    }

    #[test]
    fn only_an_object_is_a_report() {
        assert_eq!(Qoe::read(&json!(null)), None);
        assert_eq!(Qoe::read(&json!([1, 2])), None);
        assert_eq!(Qoe::read(&json!("qoe")), None);
        assert_eq!(Qoe::read(&json!({})), Some(Qoe::default()));
    }
}

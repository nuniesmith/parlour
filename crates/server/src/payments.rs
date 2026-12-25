//! P2.0-4 (D53, D54): a profile's payments to podcasts. Spec:
//! `docs/PODCAST-PAYMENTS.md`.
//!
//! - `POST /api/v1/value/payments` — a phone reports a payment it made
//! - `GET /api/v1/value/payments?podcast_id=&before=&before_id=&limit=` — this
//!   profile's history, newest first, with its totals
//!
//! The phone pays from the listener's own wallet and reports afterwards.
//! Parlour holds no keys, invoices, preimages or balances, so a report is
//! the phone's word. The money has gone by then: a report is kept even
//! when the show has since gone out of reach, without a link to it.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::audiobooks::active_profile;
use crate::auth::AuthUser;
use crate::error::AppError;
use crate::http::AppState;

/// The longest message a payment may carry.
pub const MAX_MESSAGE_CHARS: usize = 500;
const MAX_TITLE_CHARS: usize = 500;
/// 1 BTC. More than this is a mistake in the report.
const MAX_SATS: i64 = 100_000_000;
const MAX_RECIPIENTS: i32 = 1000;
const MAX_PAGE: i64 = 200;

/// `/api/v1/sync` answers these rows too.
#[derive(Debug, Serialize, FromRow)]
pub struct PaymentDto {
    pub id: Uuid,
    /// Null once the show (or episode) is gone; the titles stay.
    pub podcast_id: Option<Uuid>,
    pub episode_id: Option<Uuid>,
    pub show_title: String,
    pub episode_title: Option<String>,
    pub action: String,
    /// What the wallet confirmed.
    pub sats: i64,
    pub paid: i32,
    pub failed: i32,
    /// Recipients the wallet gave no answer about.
    pub unconfirmed: i32,
    pub message: Option<String>,
    pub sent_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
struct Report {
    id: Uuid,
    podcast_id: Uuid,
    #[serde(default)]
    episode_id: Option<Uuid>,
    show_title: String,
    #[serde(default)]
    episode_title: Option<String>,
    action: String,
    sats: i64,
    paid: i32,
    failed: i32,
    #[serde(default)]
    unconfirmed: i32,
    #[serde(default)]
    message: Option<String>,
    sent_at: DateTime<Utc>,
}

/// The report, tidied, or why it can't be kept.
fn check(mut r: Report, now: DateTime<Utc>) -> Result<Report, &'static str> {
    fn tidy(text: Option<String>) -> Option<String> {
        text.map(|t| t.replace('\0', "").trim().to_string())
            .filter(|t| !t.is_empty())
    }
    if r.id.is_nil() {
        return Err("id must be a UUID the app made");
    }
    if !matches!(r.action.as_str(), "boost" | "stream") {
        return Err("action is boost or stream");
    }
    if !(0..=MAX_SATS).contains(&r.sats) {
        return Err("sats is out of range");
    }
    if [r.paid, r.failed, r.unconfirmed]
        .iter()
        .any(|n| !(0..=MAX_RECIPIENTS).contains(n))
    {
        return Err("a recipient count is out of range");
    }
    if r.paid + r.unconfirmed == 0 {
        return Err("nobody was paid");
    }
    if (r.paid == 0) != (r.sats == 0) {
        return Err("sats is the sum the paid recipients got");
    }
    if r.sent_at > now + Duration::minutes(5) {
        return Err("sent_at is in the future");
    }
    r.message = tidy(r.message);
    if r.message
        .as_ref()
        .is_some_and(|m| m.chars().count() > MAX_MESSAGE_CHARS)
    {
        return Err("a message is at most 500 characters");
    }
    let shorten = |t: String| t.chars().take(MAX_TITLE_CHARS).collect::<String>();
    r.show_title = tidy(Some(r.show_title))
        .map(shorten)
        .ok_or("show_title is empty")?;
    r.episode_title = tidy(r.episode_title).map(shorten);
    Ok(r)
}

/// Keeps one report. The same id again changes nothing, unless it settles
/// recipients the first report had no answer about.
async fn report(
    State(app): State<AppState>,
    user: AuthUser,
    Json(body): Json<Report>,
) -> Result<(StatusCode, Json<PaymentDto>), AppError> {
    let profile_id = active_profile(&user)?;
    let r = check(body, Utc::now()).map_err(|why| AppError::BadRequest(why.into()))?;
    let show: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT p.id, p.title FROM podcasts p
         JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
         JOIN profiles pr ON pr.id = $1
         WHERE p.id = $2 AND (NOT p.explicit OR pr.allow_explicit)",
    )
    .bind(profile_id)
    .bind(r.podcast_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    let episode: Option<(Uuid, String)> = match (&show, r.episode_id) {
        (Some((podcast_id, _)), Some(id)) => sqlx::query_as(
            "SELECT id, title FROM podcast_episodes WHERE id = $1 AND podcast_id = $2",
        )
        .bind(id)
        .bind(podcast_id)
        .fetch_optional(&app.pool)
        .await
        .map_err(AppError::from)?,
        _ => None,
    };
    let (podcast_id, show_title) = match show {
        Some((id, title)) => (Some(id), title),
        None => (None, r.show_title),
    };
    let (episode_id, episode_title) = match episode {
        Some((id, title)) => (Some(id), Some(title)),
        None => (None, r.episode_title),
    };
    let written: Option<(bool,)> = sqlx::query_as(
        "INSERT INTO value_payments
             (id, profile_id, podcast_id, episode_id, show_title, episode_title, action,
              sats, paid, failed, unconfirmed, message, sent_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         ON CONFLICT (id) DO UPDATE
             SET sats = EXCLUDED.sats, paid = EXCLUDED.paid, failed = EXCLUDED.failed,
                 unconfirmed = EXCLUDED.unconfirmed, updated_at = now()
             WHERE value_payments.profile_id = EXCLUDED.profile_id
               AND EXCLUDED.unconfirmed < value_payments.unconfirmed
         RETURNING (xmax = 0)",
    )
    .bind(r.id)
    .bind(profile_id)
    .bind(podcast_id)
    .bind(episode_id)
    .bind(show_title)
    .bind(episode_title)
    .bind(&r.action)
    .bind(r.sats)
    .bind(r.paid)
    .bind(r.failed)
    .bind(r.unconfirmed)
    .bind(&r.message)
    .bind(r.sent_at)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    let kept: Option<PaymentDto> = sqlx::query_as(
        "SELECT id, podcast_id, episode_id, show_title, episode_title, action, sats, paid,
                failed, unconfirmed, message, sent_at, updated_at
         FROM value_payments WHERE id = $1 AND profile_id = $2",
    )
    .bind(r.id)
    .bind(profile_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    let kept = kept.ok_or_else(|| AppError::Conflict("that id is another payment's".into()))?;
    let status = if written == Some((true,)) {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(kept)))
}

#[derive(Deserialize)]
struct ListQuery {
    podcast_id: Option<Uuid>,
    /// The last row's `sent_at` and `id`, for the next page.
    before: Option<DateTime<Utc>>,
    before_id: Option<Uuid>,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct PaymentsDto {
    payments: Vec<PaymentDto>,
    /// The sums cover every page, and one show's with `podcast_id`.
    total_sats: i64,
    /// Since the start of this month, in UTC.
    month_sats: i64,
}

async fn list(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<PaymentsDto>, AppError> {
    let profile_id = active_profile(&user)?;
    if q.before.is_some() != q.before_id.is_some() {
        return Err(AppError::BadRequest(
            "send before and before_id together".into(),
        ));
    }
    let payments = sqlx::query_as(
        "SELECT v.id, v.podcast_id, v.episode_id, v.show_title, v.episode_title, v.action,
                v.sats, v.paid, v.failed, v.unconfirmed, v.message, v.sent_at, v.updated_at
         FROM value_payments v
         WHERE v.profile_id = $1 AND ($2::uuid IS NULL OR v.podcast_id = $2)
           AND ($3::timestamptz IS NULL OR (v.sent_at, v.id) < ($3, $4))
         ORDER BY v.sent_at DESC, v.id DESC
         LIMIT $5",
    )
    .bind(profile_id)
    .bind(q.podcast_id)
    .bind(q.before)
    .bind(q.before_id)
    .bind(q.limit.unwrap_or(50).clamp(1, MAX_PAGE))
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let (total_sats, month_sats) = sqlx::query_as(
        "SELECT COALESCE(sum(sats), 0)::bigint,
                COALESCE(sum(sats) FILTER (
                    WHERE sent_at >= date_trunc('month', now(), 'UTC')), 0)::bigint
         FROM value_payments
         WHERE profile_id = $1 AND ($2::uuid IS NULL OR podcast_id = $2)",
    )
    .bind(profile_id)
    .bind(q.podcast_id)
    .fetch_one(&app.pool)
    .await
    .map_err(AppError::from)?;
    Ok(Json(PaymentsDto {
        payments,
        total_sats,
        month_sats,
    }))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/value/payments", get(list).post(report))
}

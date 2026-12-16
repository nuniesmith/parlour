//! T6 (D82): the uplink budget. The home upload link is the real limit
//! on remote streams, so an admin sets its total on Server → Streaming,
//! and each remote video transcode's master playlist lists only the
//! rungs that fit its equal share (`parlour_transcode::hls::within_share`).
//!
//! - **Off until set.** Without a total, remote sessions get every rung.
//!   The page's hint shows the highest bandwidth a remote player has
//!   measured (T24's QoE rows); measuring the uplink itself would take
//!   traffic.
//! - **Who is remote** ([`is_remote`]): a public address; a tailnet one
//!   unless the admin counts the tailnet as home; and (R4) any request
//!   whose forwarded chain had a hop that couldn't be read.
//! - **Shares** ([`share`]): the total divided equally among the remote
//!   transcode sessions now, so a share changes as they start and end.
//!
//! - `GET /api/v1/admin/uplink` — the setting and the hint.
//! - `PUT /api/v1/admin/uplink` — `{ total_kbps, tailnet_home }`.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use parlour_core::NetworkKind;

use crate::auth::AdminUser;
use crate::error::AppError;
use crate::http::AppState;

/// The smallest and largest total an admin may set, in kb/s.
pub const MIN_KBPS: i64 = 500;
pub const MAX_KBPS: i64 = 10_000_000;

/// The setting in force.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Uplink {
    /// The total upload for remote streams; `None`: no budget.
    pub total_kbps: Option<u32>,
    /// Tailnet sessions count as at home (the tailnet caveat, §5 item 3).
    pub tailnet_home: bool,
}

/// Keep the classification, not today's tailnet policy, on a session.
#[derive(Clone, Copy)]
pub struct Route(pub NetworkKind, pub bool);

impl Uplink {
    pub fn charges(self, route: Route) -> bool {
        is_remote(route.0, route.1, self.tailnet_home)
    }
}

pub fn no_share() -> AppError {
    AppError::Unavailable("There isn't enough upload speed for this video. Try again when another remote stream ends.".into())
}

#[derive(Debug, FromRow)]
struct Saved {
    total_kbps: Option<i32>,
    tailnet_home: bool,
    updated_at: DateTime<Utc>,
    updated_by: Option<String>,
}

async fn saved(pool: &parlour_db::PgPool) -> Result<Option<Saved>, sqlx::Error> {
    sqlx::query_as::<_, Saved>(
        "SELECT s.total_kbps, s.tailnet_home, s.updated_at, u.username AS updated_by
         FROM uplink_settings s LEFT JOIN users u ON u.id = s.updated_by",
    )
    .fetch_optional(pool)
    .await
}

/// The setting in force: no row is no budget.
pub async fn uplink(pool: &parlour_db::PgPool) -> Result<Uplink, sqlx::Error> {
    Ok(saved(pool).await?.map_or(Uplink::default(), |s| Uplink {
        total_kbps: s.total_kbps.and_then(|k| u32::try_from(k).ok()),
        tailnet_home: s.tailnet_home,
    }))
}

/// Whether a session on `network` shares the budget. `unreadable`: its
/// forwarded chain had a hop that couldn't be read (R4), so its address
/// is only a proxy's, and it counts as remote whatever that is.
pub fn is_remote(network: NetworkKind, unreadable: bool, tailnet_home: bool) -> bool {
    unreadable
        || match network {
            NetworkKind::Lan => false,
            NetworkKind::Tailnet => !tailnet_home,
            NetworkKind::Public => true,
        }
}

/// One remote session's share of `total_kbps` among `remote` sessions
/// (itself included, so never fewer than one).
pub fn share(total_kbps: u32, remote: usize) -> u32 {
    total_kbps / u32::try_from(remote.max(1)).unwrap_or(u32::MAX)
}

/// `GET /api/v1/admin/uplink`.
#[derive(Debug, Serialize)]
pub struct UplinkView {
    pub total_kbps: Option<i32>,
    pub tailnet_home: bool,
    /// `saved` or `default` (nothing saved: no budget).
    pub source: &'static str,
    pub updated_at: Option<DateTime<Utc>>,
    pub updated_by: Option<String>,
    /// The hint: the highest bandwidth a player measured off the LAN.
    pub highest_measured_kbps: Option<i32>,
    pub min_kbps: i64,
    pub max_kbps: i64,
}

async fn view(app: &AppState) -> Result<UplinkView, AppError> {
    let s = saved(&app.pool).await?;
    let (highest,): (Option<i32>,) = sqlx::query_as(
        "SELECT max(bandwidth_kbps) FROM playback_qoe WHERE network IN ('tailnet', 'public')",
    )
    .fetch_one(&app.pool)
    .await?;
    Ok(UplinkView {
        total_kbps: s.as_ref().and_then(|s| s.total_kbps),
        tailnet_home: s.as_ref().is_some_and(|s| s.tailnet_home),
        source: if s.is_some() { "saved" } else { "default" },
        updated_at: s.as_ref().map(|s| s.updated_at),
        updated_by: s.and_then(|s| s.updated_by),
        highest_measured_kbps: highest,
        min_kbps: MIN_KBPS,
        max_kbps: MAX_KBPS,
    })
}

async fn get_uplink(
    State(app): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<UplinkView>, AppError> {
    Ok(Json(view(&app).await?))
}

/// `PUT /api/v1/admin/uplink`. Strict; a null total turns the budget off.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveUplink {
    total_kbps: Option<i64>,
    tailnet_home: bool,
}

async fn save_uplink(
    State(app): State<AppState>,
    admin: AdminUser,
    Json(body): Json<SaveUplink>,
) -> Result<Json<UplinkView>, AppError> {
    let total = match body.total_kbps {
        None => None,
        Some(k) if (MIN_KBPS..=MAX_KBPS).contains(&k) => Some(k as i32),
        Some(_) => {
            return Err(AppError::BadRequest(format!(
                "the upload total must be a whole number of kb/s from {MIN_KBPS} to {MAX_KBPS}"
            )))
        }
    };
    sqlx::query(
        "INSERT INTO uplink_settings (id, total_kbps, tailnet_home, updated_at, updated_by)
         VALUES (true, $1, $2, now(), $3)
         ON CONFLICT (id) DO UPDATE
             SET total_kbps = EXCLUDED.total_kbps, tailnet_home = EXCLUDED.tailnet_home,
                 updated_at = now(), updated_by = EXCLUDED.updated_by",
    )
    .bind(total)
    .bind(body.tailnet_home)
    .bind(admin.0.user_id)
    .execute(&app.pool)
    .await?;
    let what = match total {
        Some(k) => format!("Upload budget for remote streams set to {k} kb/s"),
        None => "Upload budget for remote streams turned off".to_string(),
    };
    crate::activity::record(
        &app.pool,
        crate::activity::Entry::by_user(
            "playback.uplink_settings",
            admin.0.user_id,
            &admin.0.username,
            what,
        )
        .detail(serde_json::json!({ "total_kbps": total, "tailnet_home": body.tailnet_home })),
    )
    .await;
    Ok(Json(view(&app).await?))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/admin/uplink", get(get_uplink).put(save_uplink))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Who shares the budget: public always; the tailnet unless it
    /// counts as home; the LAN never, unless its chain was unreadable.
    #[test]
    fn who_is_remote() {
        use NetworkKind::*;
        for (network, unreadable, tailnet_home, want) in [
            (Lan, false, false, false),
            (Lan, true, false, true),
            (Lan, true, true, true),
            (Tailnet, false, false, true),
            (Tailnet, false, true, false),
            (Tailnet, true, true, true),
            (Public, false, true, true),
        ] {
            assert_eq!(
                is_remote(network, unreadable, tailnet_home),
                want,
                "{network:?} unreadable={unreadable} tailnet_home={tailnet_home}"
            );
        }
    }

    #[test]
    fn the_total_is_shared_equally() {
        assert_eq!(share(10_000, 1), 10_000);
        assert_eq!(share(10_000, 3), 3_333);
        // Never divided by nobody.
        assert_eq!(share(10_000, 0), 10_000);
    }
}

//! LTV8: optional external inputs (D42), admins only. Both are off
//! until the admin adds them; nothing is discovered or enabled by
//! itself (TODO Phase 13, reading 7).
//!
//! - **HDHomeRun** tuners are a source kind of their own (`hdhomerun`),
//!   added on LTV4's sources route (`crate::livetv_admin`) by address
//!   and refreshed by LTV3's job (`parlour_catalog::livetv_hdhomerun`,
//!   `livetv_refresh::refresh_tuner`).
//! - **Dispatcharr** is a preset, not a client of its API. Dispatcharr
//!   publishes an M3U, an XMLTV guide and an HDHomeRun emulation per
//!   channel profile, so "Add Dispatcharr" asks for its M3U and EPG links
//!   and makes an `m3u` source and a guide source from them, in one go.
//!   (Its HDHR link can instead be added as an HDHomeRun tuner.)
//!
//! Route:
//! - `POST /api/v1/admin/livetv/libraries/{id}/dispatcharr` `{"name"?,
//!   "m3u_address", "epg_address", "selection_mode", "user_agent"?}` —
//!   201 with both new sources and their first refresh jobs. The name
//!   (default "Dispatcharr") is used for both; a name either list
//!   already holds is a 409 and nothing is made. The two are made in
//!   one transaction, with LTV4's and LTV5's defaults (daily at 09:00
//!   and 09:30 UTC; the guide at priority 0), and each is edited or
//!   removed on its own page afterwards.
//!
//! Secrets (TODO Phase 13, reading 5): neither link is ever sent back,
//! quoted in an error or put in Activity; the pages show hosts only.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::activity::{self, Entry};
use crate::auth::AdminUser;
use crate::error::AppError;
use crate::http::AppState;
use crate::livetv_admin::{
    clean_address, clean_mode, clean_name, clean_user_agent, library_of_channels, SourceDto,
    RADIO_SOURCE_KINDS,
};
use crate::livetv_guide::GuideSourceDto;

/// The name both sources get when the admin gives none.
pub const DEFAULT_NAME: &str = "Dispatcharr";

fn db(e: sqlx::Error) -> AppError {
    AppError::from(e)
}

/// "Add Dispatcharr", as the page sends it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispatcharrBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub m3u_address: Option<String>,
    #[serde(default)]
    pub epg_address: Option<String>,
    /// No default (LTV1 reading 5), as for any playlist.
    #[serde(default)]
    pub selection_mode: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
}

/// What the preset makes: an `m3u` source and a guide source. Holds
/// both addresses, so it has no `Debug`.
pub struct PresetPlan {
    pub name: String,
    pub user_agent: Option<String>,
    pub playlist: PlannedPlaylist,
    pub guide: PlannedGuide,
}

/// The `livetv_sources` row the preset makes.
pub struct PlannedPlaylist {
    pub kind: &'static str,
    pub address: String,
    pub selection_mode: String,
    pub refresh_schedule: &'static str,
}

/// The `livetv_guide_sources` row the preset makes.
pub struct PlannedGuide {
    pub address: String,
    pub priority: i32,
    pub refresh_schedule: &'static str,
}

/// Check "Add Dispatcharr" and plan its two sources. Errors are fixed
/// sentences: they never quote a link.
pub fn plan_dispatcharr(body: &DispatcharrBody) -> Result<PresetPlan, AppError> {
    let name = clean_name(body.name.as_deref().unwrap_or(DEFAULT_NAME), "source")?;
    let link = |raw: Option<&str>, what: &str| -> Result<String, AppError> {
        let raw = raw
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                AppError::BadRequest(format!(
                    "Give Dispatcharr's {what} link (its Channels page lists it)."
                ))
            })?;
        clean_address(raw).map_err(|_| {
            AppError::BadRequest(format!(
                "Dispatcharr's {what} link must be a full http or https address."
            ))
        })
    };
    let playlist = link(body.m3u_address.as_deref(), "M3U")?;
    let guide = link(body.epg_address.as_deref(), "EPG")?;
    if playlist == guide {
        return Err(AppError::BadRequest(
            "The M3U and EPG links are the same address; Dispatcharr gives one of each.".into(),
        ));
    }
    let selection_mode = clean_mode(body.selection_mode.as_deref().unwrap_or(""))?;
    let user_agent = clean_user_agent(body.user_agent.as_deref())?;
    Ok(PresetPlan {
        name,
        user_agent,
        playlist: PlannedPlaylist {
            kind: "m3u",
            address: playlist,
            selection_mode,
            refresh_schedule: parlour_catalog::livetv_refresh::DEFAULT_SCHEDULE,
        },
        guide: PlannedGuide {
            address: guide,
            priority: 0,
            refresh_schedule: parlour_catalog::livetv_guide::DEFAULT_GUIDE_SCHEDULE,
        },
    })
}

#[derive(Serialize)]
struct CreatedPreset {
    source: SourceDto,
    guide_source: GuideSourceDto,
    /// The playlist's first refresh, queued at once.
    refresh_job_id: Uuid,
    /// The guide's first refresh, queued at once.
    guide_refresh_job_id: Uuid,
}

async fn add_dispatcharr(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<DispatcharrBody>,
) -> Result<(StatusCode, Json<CreatedPreset>), AppError> {
    let (library_id, library, radio) = library_of_channels(&state, &id).await?;
    // LTV10: Dispatcharr publishes TV; a radio library takes neither link.
    if radio {
        return Err(AppError::BadRequest(RADIO_SOURCE_KINDS.into()));
    }
    let plan = plan_dispatcharr(&body)?;
    let name = &plan.name;
    if crate::livetv_admin::name_taken(&state, library_id, name, None).await? {
        return Err(AppError::Conflict(format!(
            "This library already has a source called {name}."
        )));
    }
    if crate::livetv_guide::name_taken(&state, library_id, name, None).await? {
        return Err(AppError::Conflict(format!(
            "This library already has a guide source called {name}."
        )));
    }
    let mut tx = state.pool.begin().await.map_err(db)?;
    let (source_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_sources
             (library_id, kind, name, address, user_agent, selection_mode, refresh_schedule)
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(library_id)
    .bind(plan.playlist.kind)
    .bind(name)
    .bind(&plan.playlist.address)
    .bind(&plan.user_agent)
    .bind(&plan.playlist.selection_mode)
    .bind(plan.playlist.refresh_schedule)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    let (guide_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_guide_sources
             (library_id, name, address, user_agent, priority, refresh_schedule)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(library_id)
    .bind(name)
    .bind(&plan.guide.address)
    .bind(&plan.user_agent)
    .bind(plan.guide.priority)
    .bind(plan.guide.refresh_schedule)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    tx.commit().await.map_err(db)?;
    let refresh_job_id = crate::livetv::queue_refresh(&state.pool, source_id)
        .await
        .map_err(db)?;
    let guide_refresh_job_id = crate::livetv_guide::queue_refresh(&state.pool, guide_id)
        .await
        .map_err(db)?;

    let mode = &plan.playlist.selection_mode;
    let user = &admin.0.username;
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.source_added",
            admin.0.user_id,
            user,
            format!(
                "{user} added Dispatcharr's playlist as Live TV source {name} ({library}), carrying {}",
                if mode == "all" {
                    "every channel"
                } else {
                    "chosen channels"
                }
            ),
        )
        .detail(serde_json::json!({
            "source_id": source_id,
            "source": name,
            "library": library,
            "kind": "m3u",
            "selection_mode": mode,
            "preset": "dispatcharr",
        })),
    )
    .await;
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.guide_source_added",
            admin.0.user_id,
            user,
            format!(
                "{user} added Dispatcharr's guide as Live TV guide {name} ({library}), priority {}",
                plan.guide.priority
            ),
        )
        .detail(serde_json::json!({
            "guide_source_id": guide_id,
            "source": name,
            "library": library,
            "priority": plan.guide.priority,
            "preset": "dispatcharr",
        })),
    )
    .await;

    let source = crate::livetv_admin::load_source(&state, source_id).await?;
    let guide_source = crate::livetv_guide::load_source(&state, guide_id).await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedPreset {
            source,
            guide_source,
            refresh_job_id,
            guide_refresh_job_id,
        }),
    ))
}

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/v1/admin/livetv/libraries/{id}/dispatcharr",
        post(add_dispatcharr),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const M3U: &str = "http://dispatcharr.example.test:9191/output/m3u/kids?token=fake-feed-token";
    const EPG: &str = "http://dispatcharr.example.test:9191/output/epg/kids?token=fake-feed-token";

    fn body(m3u: Option<&str>, epg: Option<&str>, mode: Option<&str>) -> DispatcharrBody {
        DispatcharrBody {
            name: None,
            m3u_address: m3u.map(str::to_string),
            epg_address: epg.map(str::to_string),
            selection_mode: mode.map(str::to_string),
            user_agent: None,
        }
    }

    #[test]
    fn the_preset_plans_a_playlist_and_a_guide() {
        let plan = plan_dispatcharr(&body(Some(M3U), Some(EPG), Some("chosen"))).unwrap();
        assert_eq!(plan.name, DEFAULT_NAME);
        assert_eq!(plan.playlist.kind, "m3u");
        assert_eq!(plan.playlist.address, M3U);
        assert_eq!(plan.playlist.selection_mode, "chosen");
        assert_eq!(plan.playlist.refresh_schedule, "0 9 * * *");
        assert_eq!(plan.guide.address, EPG);
        assert_eq!(plan.guide.priority, 0);
        assert_eq!(plan.guide.refresh_schedule, "30 9 * * *");
        assert_eq!(plan.user_agent, None);

        let mut named = body(Some(M3U), Some(EPG), Some("all"));
        named.name = Some("  Living room  ".into());
        named.user_agent = Some("Parlour-Test/1".into());
        let plan = plan_dispatcharr(&named).unwrap();
        assert_eq!(plan.name, "Living room");
        assert_eq!(plan.playlist.selection_mode, "all");
        assert_eq!(plan.user_agent.as_deref(), Some("Parlour-Test/1"));
    }

    #[test]
    fn the_preset_needs_both_links_and_a_mode_and_quotes_neither() {
        let refusals = [
            body(None, Some(EPG), Some("all")),
            body(Some(M3U), None, Some("all")),
            body(Some(M3U), Some("  "), Some("all")),
            body(
                Some("ftp://dispatcharr.example.test/fake-feed-token"),
                Some(EPG),
                Some("all"),
            ),
            body(Some(M3U), Some(M3U), Some("all")),
            body(Some(M3U), Some(EPG), None),
        ];
        for b in &refusals {
            let Err(err) = plan_dispatcharr(b) else {
                panic!("refused input was accepted");
            };
            let text = err.to_string();
            assert!(!text.contains("fake-feed-token"), "{text}");
            assert!(!text.contains("dispatcharr.example.test"), "{text}");
        }
    }
}

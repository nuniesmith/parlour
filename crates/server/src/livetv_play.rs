//! LTV6: live playback, built to D44 (a server-side proxied remux; the
//! first build has no direct path). The runner is
//! `crate::live_runner`; the sessions ride `crate::playback`'s reports.
//!
//! Routes (a signed-in profile with a grant to the channel's library; a
//! hidden channel to admins only, as LTV4's logo route has it; anyone
//! else gets a 404):
//! - `GET /api/v1/livetv/channels/{id}/playback-info?client=&convert=`
//!   — start the channel (or join its run, when someone is watching
//!   it), wait until its first playlist is written, and answer with a
//!   channel-scoped stream URL. The client gets HLS, always. The
//!   answers that aren't a stream:
//!   - **503 `all_tuners_in_use`** — every stream of the channel is on a
//!     source at its `max_streams`, or answered 503 / HDHomeRun error
//!     805: "All tuners / connections for this channel are in use."
//!   - **422 `unplayable`** — the channel's codecs are outside what the
//!     client decodes (`parlour_playback::live_refusal`) and this server
//!     can't convert them, with the reason. Otherwise the client gets the
//!     channel converted (D151, `crate::live_convert`). `convert=true`
//!     asks for that: an app found that its device can't decode what the
//!     server took for playable. A refused viewer has left the channel.
//!     Also (LTV8) a channel whose only available streams a tuner tags
//!     `drm`, before any run starts.
//!   - **502** — none of its streams started; **409** — it has no
//!     stream; **503 `unavailable`** — still starting after
//!     [`START_WAIT`], try again.
//! - `GET /api/v1/livetv/channels/{id}/{hls|converted}/{asset}?token=` — the live
//!   playlist (`playlist.m3u8`, every segment line carrying the token)
//!   and its segments (`seg-N.ts`). Each request resets the run's idle
//!   clock. 503 with `Retry-After` while the run starts, 404 once it has
//!   stopped (the player asks playback-info again).
//!
//! Sessions: `POST /api/v1/playback/{start,progress,stopped}` take
//! `channel_id` in place of `item_id` (as POD5's take `episode_id`).
//! `stopped` leaves the channel, so its tuner is free for another; so
//! does asking for another one before this one has a session (R25-52).
//! The session is in Now Playing and Activity, the admin stop revokes
//! the channel's token, and nothing is written for the profile: no
//! position, no Continue Watching.
//!
//! Secrets (TODO.md Phase 13, reading 5): no answer, log or Activity
//! entry here carries a stream's or a source's address.

use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::{AuthUser, ClientIp};
use crate::error::AppError;
use crate::http::AppState;
use crate::live_runner::{drm_refusal, failover_order, Candidate, Failure, RunState, PLAYLIST};
use crate::playback::MaybeUser;

/// How long playback-info waits for a channel to start: long enough to
/// fail over across a few streams.
pub const START_WAIT: Duration = Duration::from_secs(45);

fn db(e: sqlx::Error) -> AppError {
    AppError::from(e)
}

/// A channel a profile may watch.
#[derive(sqlx::FromRow)]
pub(crate) struct ChannelRow {
    pub name: String,
    pub number: Option<String>,
    pub logo_path: Option<String>,
}

/// The channel, when this profile may watch it: a grant to its library
/// and the channel not hidden, or an admin. 404 otherwise.
pub(crate) async fn require_channel(
    app: &AppState,
    is_admin: bool,
    profile_id: Uuid,
    channel_id: Uuid,
) -> Result<ChannelRow, AppError> {
    sqlx::query_as::<_, ChannelRow>(
        "SELECT c.name, c.number, c.logo_path FROM livetv_channels c
         WHERE c.id = $1
           AND ($3 OR (NOT c.hidden AND EXISTS (
                SELECT 1 FROM library_access a
                WHERE a.library_id = c.library_id AND a.profile_id = $2)))",
    )
    .bind(channel_id)
    .bind(profile_id)
    .bind(is_admin)
    .fetch_optional(&app.pool)
    .await
    .map_err(db)?
    .ok_or_else(|| AppError::NotFound("no such channel".into()))
}

/// A channel id from the path. A malformed one is a JSON 404, as on
/// every other Live TV route (LTV9 discrepancy 3; fixed in the
/// review/fix loop, 2026-12-02) — not the framework's 400.
fn channel_id_from_path(id: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound("no such channel".into()))
}

/// "101 Harbour News", or the name alone when it has no number; for
/// Activity.
pub(crate) async fn channel_label(pool: &parlour_db::PgPool, channel_id: Uuid) -> String {
    let row: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT name, number FROM livetv_channels WHERE id = $1")
            .bind(channel_id)
            .fetch_optional(pool)
            .await
            .unwrap_or(None);
    match row {
        Some((name, Some(number))) => format!("{number} {name}"),
        Some((name, None)) => name,
        None => "a channel".to_string(),
    }
}

/// The channel's streams in failover order. A channel with nothing but
/// copy-protected streams (LTV8) is refused here, before a run starts.
async fn attempts(
    app: &AppState,
    channel_id: Uuid,
) -> Result<Vec<crate::live_runner::Attempt>, AppError> {
    let rows = sqlx::query_as::<_, Candidate>(
        "SELECT s.id AS stream_id, s.source_id, src.name AS source_name, src.max_streams,
                cs.position, s.available, s.drm, s.url, s.user_agent AS stream_user_agent,
                src.user_agent AS source_user_agent, s.referrer, (l.kind = 'radio') AS radio
         FROM livetv_channel_streams cs
         JOIN livetv_streams s ON s.id = cs.stream_id
         JOIN livetv_sources src ON src.id = s.source_id
         JOIN libraries l ON l.id = src.library_id
         WHERE cs.channel_id = $1
         ORDER BY cs.position",
    )
    .bind(channel_id)
    .fetch_all(&app.pool)
    .await
    .map_err(db)?;
    if let Some(why) = drm_refusal(&rows) {
        return Err(AppError::Unplayable(why.to_string()));
    }
    Ok(failover_order(rows))
}

#[derive(Deserialize)]
struct InfoQuery {
    client: Option<String>,
    #[serde(default)]
    convert: bool,
}

#[derive(Serialize)]
struct LiveVideo {
    codec: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
}

#[derive(Serialize)]
struct LiveAudio {
    codec: Option<String>,
    channels: Option<i32>,
}

#[derive(Serialize)]
struct LivePlaybackInfo {
    channel_id: Uuid,
    name: String,
    number: Option<String>,
    logo_url: Option<String>,
    /// Always "hls" (D44: no direct path).
    stream_kind: &'static str,
    stream_url: String,
    live: bool,
    /// Made for this player (D151); else the channel's streams as they are.
    converted: bool,
    /// How much of the channel the player can pause or rewind into.
    window_secs: u32,
    video: Option<LiveVideo>,
    audio: Option<LiveAudio>,
}

async fn playback_info(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    Path(channel_id): Path<String>,
    Query(q): Query<InfoQuery>,
) -> Result<Json<LivePlaybackInfo>, AppError> {
    let channel_id = channel_id_from_path(&channel_id)?;
    let profile_id = user
        .active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))?;
    let channel = require_channel(&app, user.is_admin, profile_id, channel_id).await?;
    let client =
        crate::playback::parse_client(q.client.as_deref()).unwrap_or(parlour_core::ClientKind::Web);
    let network = crate::client_addr::network_of(ip);
    let live = &app.playback.live;
    let asked = std::time::Instant::now();
    let attempts = attempts(&app, channel_id).await?;
    for other in live.channels_of(profile_id) {
        if other != channel_id {
            crate::playback::left_channel(&app, profile_id, other);
        }
    }
    let run = live.ensure(channel_id, profile_id, attempts);
    let facts = match live.settle(channel_id, run, START_WAIT).await {
        RunState::Live(facts) => facts,
        RunState::Starting => {
            return Err(AppError::Unavailable(
                "The channel is still starting. Try again in a moment.".into(),
            ))
        }
        RunState::Failed(Failure::Busy) => {
            return Err(AppError::TunersBusy(Failure::Busy.message().into()))
        }
        RunState::Failed(Failure::NoStream) => {
            return Err(AppError::Conflict(Failure::NoStream.message().into()))
        }
        RunState::Failed(Failure::Unreachable) => {
            return Err(AppError::Upstream(Failure::Unreachable.message().into()))
        }
        RunState::Ended => {
            return Err(AppError::Upstream(
                "The channel's stream stopped as it started. Try again.".into(),
            ))
        }
    };
    let input = &facts.input;
    let refusal =
        parlour_playback::live_refusal(input.video.as_deref(), input.audio.as_deref(), client);
    let converted = if refusal.is_some() || q.convert {
        let why = refusal.unwrap_or_else(|| "This device can't decode this channel.".into());
        let left = START_WAIT.saturating_sub(asked.elapsed());
        match crate::live_convert::ensure(&app, channel_id, run, input, &why, left).await {
            Ok(plan) => Some(plan),
            Err(e) => {
                crate::playback::left_channel(&app, profile_id, channel_id);
                return Err(e);
            }
        }
    } else {
        None
    };
    // LTV10: radio-browser asks for a click each time a user starts a
    // station it lists (its docs); sent from the server, unawaited.
    crate::radio::count_click(&app, facts.stream_id);
    crate::playback::remember_book_plan(
        &app.playback,
        profile_id,
        channel_id,
        crate::playback::StreamPlan::for_live(client, network, input, converted.as_ref()),
    );
    let token = crate::playback::make_channel_token(
        &app.playback,
        channel_id,
        profile_id,
        user.device_id(),
    );
    let picture = converted.and_then(|c| c.picture);
    let sound = converted.is_some_and(|c| c.sound);
    let folder = if converted.is_some() {
        crate::live_convert::FOLDER
    } else {
        "hls"
    };
    Ok(Json(LivePlaybackInfo {
        channel_id,
        logo_url: parlour_catalog::livetv_channels::logo_route(
            channel_id,
            channel.logo_path.as_deref(),
        ),
        name: channel.name,
        number: channel.number,
        stream_kind: "hls",
        stream_url: format!(
            "/api/v1/livetv/channels/{channel_id}/{folder}/{PLAYLIST}?token={token}"
        ),
        live: true,
        converted: converted.is_some(),
        window_secs: crate::live_runner::WINDOW_SECS,
        video: input.video.as_ref().map(|codec| LiveVideo {
            codec: Some(picture.map_or(codec.clone(), |_| "h264".into())),
            width: picture.map_or(input.width, |p| i32::try_from(p.cost().width).ok()),
            height: picture.map_or(input.height, |p| i32::try_from(p.cost().height).ok()),
        }),
        audio: input.audio.as_ref().map(|codec| LiveAudio {
            codec: Some(if sound { "aac".into() } else { codec.clone() }),
            channels: if sound { Some(2) } else { input.audio_channels },
        }),
    }))
}

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

/// Only the run's own files: the playlist and `seg-<digits>.ts`.
pub(crate) fn servable(asset: &str) -> bool {
    asset == PLAYLIST
        || asset
            .strip_prefix("seg-")
            .and_then(|r| r.strip_suffix(".ts"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The playlist as served: each segment line carries the token, so a
/// player with no session cookie (and an admin stop) works segment by
/// segment as it does for the playlist.
pub(crate) fn with_token(playlist: &str, token: Option<&str>) -> String {
    let Some(token) = token else {
        return playlist.to_string();
    };
    let mut out = String::with_capacity(playlist.len() + 64);
    for line in playlist.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') && servable(trimmed) {
            out.push_str(trimmed);
            out.push_str("?token=");
            out.push_str(token);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

async fn stream_hls(
    State(app): State<AppState>,
    user: MaybeUser,
    Path((channel_id, asset)): Path<(String, String)>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    serve(app, user, channel_id, asset, q, false).await
}

/// The same files of the channel's conversion (D151).
async fn stream_converted(
    State(app): State<AppState>,
    user: MaybeUser,
    Path((channel_id, asset)): Path<(String, String)>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    serve(app, user, channel_id, asset, q, true).await
}

async fn serve(
    app: AppState,
    user: MaybeUser,
    channel_id: String,
    asset: String,
    q: TokenQuery,
    converted: bool,
) -> Result<Response, AppError> {
    let channel_id = channel_id_from_path(&channel_id)?;
    let denied = || AppError::Unauthorized("media access denied".into());
    // T9 (review L12): the channel's grant is checked for a token too.
    let (profile_id, is_admin) =
        match crate::playback::channel_token_profile(&app, q.token.as_deref(), channel_id).await? {
            Some(by_token) => by_token,
            None => {
                let user = user.0.ok_or_else(denied)?;
                (user.active_profile_id.ok_or_else(denied)?, user.is_admin)
            }
        };
    require_channel(&app, is_admin, profile_id, channel_id)
        .await
        .map_err(|_| denied())?;
    if !servable(&asset) {
        return Err(AppError::NotFound("not found".into()));
    }
    let dir = match app.playback.live.touch(channel_id, Some(profile_id)) {
        Ok(dir) if converted => {
            app.transcodes.live.touch(channel_id);
            dir.join(crate::live_convert::FOLDER)
        }
        Ok(dir) => dir,
        Err(true) => {
            return Ok((
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::RETRY_AFTER, "1")],
                "the channel is starting",
            )
                .into_response())
        }
        Err(false) => {
            return Err(AppError::NotFound(
                "This channel isn't playing now. Open it again.".into(),
            ))
        }
    };
    let bytes = tokio::fs::read(dir.join(&asset))
        .await
        .map_err(|_| AppError::NotFound("not found".into()))?;
    let no_store = HeaderValue::from_static("no-cache, no-store");
    if asset == PLAYLIST {
        let text = with_token(&String::from_utf8_lossy(&bytes), q.token.as_deref());
        return Ok((
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/vnd.apple.mpegurl"),
                ),
                (header::CACHE_CONTROL, no_store),
            ],
            text,
        )
            .into_response());
    }
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("video/mp2t")),
            (header::CACHE_CONTROL, no_store),
        ],
        bytes,
    )
        .into_response())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/livetv/channels/{id}/playback-info",
            get(playback_info),
        )
        .route("/api/v1/livetv/channels/{id}/hls/{asset}", get(stream_hls))
        .route(
            "/api/v1/livetv/channels/{id}/converted/{asset}",
            get(stream_converted),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_runs_own_files_are_served() {
        assert!(servable("playlist.m3u8"));
        assert!(servable("seg-00012.ts"));
        assert!(!servable("seg-.ts"));
        assert!(!servable("seg-1a.ts"));
        assert!(!servable("../playlist.m3u8"));
        assert!(!servable(".ready"));
        assert!(!servable("init.mp4"));
    }

    #[test]
    fn the_served_playlist_carries_the_token_on_each_segment() {
        let raw = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n\
                   #EXT-X-MEDIA-SEQUENCE:7\n#EXTINF:4.000000,\nseg-00007.ts\n\
                   #EXTINF:4.000000,\nseg-00008.ts\n";
        let served = with_token(raw, Some("abc.def"));
        assert!(
            served.contains("\nseg-00007.ts?token=abc.def\n"),
            "{served}"
        );
        assert!(
            served.contains("\nseg-00008.ts?token=abc.def\n"),
            "{served}"
        );
        assert!(served.contains("#EXT-X-MEDIA-SEQUENCE:7\n"), "{served}");
        assert_eq!(with_token(raw, None), raw);
    }
}

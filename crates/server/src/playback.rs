//! Playback surface (Milestone 1.6).
//!
//! - `GET /api/v1/items/{id}/playback-info` — the plan (P1), plus
//!   the item's intro/credits/recap segments (SEG1), what the
//!   active profile wants done with them (SEG5), and the episode
//!   that follows with the profile's autoplay choice (SEG6)
//! - `GET /api/v1/stream/{file_id}` — Range streaming (P2)
//! - `GET /api/v1/stream/{file_id}/hls/{asset}` — remux (P3)
//! - `GET /api/v1/stream/{file_id}/aac.m4a` — a book track as AAC in
//!   MP4, for a client profile that can't play the original (AB10);
//!   made once by the same cached-ffmpeg runner as the remux
//! - `POST /api/v1/playback/{start,progress,stopped}` — reporting
//!   into `user_data` + the live-session registry (P4, P8)
//! - `POST /api/v1/items/{id}/{played,favorite}` — marks (P5)
//! - `GET /api/v1/subtitles/{track_id}` — WebVTT extraction (P6)
//! - `GET /api/v1/admin/sessions` — Now Playing (P8, UI3): each
//!   live session with the plan it was actually given, the
//!   client, and where the request came from
//! - `POST /api/v1/admin/sessions/{id}/stop` — admin stop (UI3):
//!   revokes the session's stream tokens and marks it stopped
//!
//! AB8: the same three reports carry **listening** sessions for an
//! audiobook. A book's reports never write `user_data` (no position
//! there, no `play_count`: a listen is a session, D29); the session is
//! kept in `listening_sessions` (`crate::listening`) and sits in the
//! same live registry, so Now Playing and the admin stop cover it.
//! The book's position is still written through
//! `PUT /api/v1/audiobooks/{id}/progress` (AB4/AB11), unchanged.
//!
//! POD5: a podcast episode's listen is the same kind of session. The
//! reports name it with `episode_id` instead of `item_id`; it is
//! reached through its show's library grant and D41's explicit flag
//! (`crate::podcast_api`), and its position is written through
//! `PUT /api/v1/podcast-episodes/{id}/progress`.
//!
//! LTV6: a live channel's viewing is a session too. The reports name it
//! with `channel_id`; it sits in the registry (Now Playing) and
//! Activity, the admin stop revokes its channel-scoped stream token
//! (`make_channel_token`: the same HMAC with the channel in place of a
//! file, and a `scope` neither kind of token crosses), and it writes no
//! `user_data` at all. The live routes and runner are
//! `crate::livetv_play` and `crate::live_runner`.
//!
//! Media URLs carry a short-lived HMAC stream token (file +
//! profile + expiry) so a leaked URL is neither permanent nor a
//! skeleton key; a valid session cookie + library access also
//! works for the same URLs.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode, Version};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sqlx::FromRow;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use uuid::Uuid;

use parlour_core::{ClientKind, NetworkKind};
use parlour_playback::{
    container_for_plan, hdr_shown_as, pick_audio, pick_subtitle, shows_hdr, AudioStream,
    CapsSource, DeviceCaps, FileFacts, FileFormat, SubtitleChoice,
};

use crate::auth::{AdminUser, AuthUser, ClientIp, Credential, UnreadableHop};

/// Optional-auth extractor: media URLs are authorised by stream
/// token *or* session cookie, so a missing/invalid session must
/// not reject the request before the token is checked. (axum's
/// `Option<T>` blanket impl doesn't cover stateful extractors.)
pub struct MaybeUser(pub Option<AuthUser>);

impl axum::extract::FromRequestParts<AppState> for MaybeUser {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self(AuthUser::from_request_parts(parts, state).await.ok()))
    }
}
use crate::error::AppError;
use crate::http::AppState;

type HmacSha256 = Hmac<Sha256>;

const TOKEN_TTL_SECS: i64 = 6 * 3600;
/// A film's download address (D141): a file of several gigabytes can take
/// longer than a stream token lives, and a new address starts it again.
pub(crate) const DOWNLOAD_TTL_SECS: i64 = 24 * 3600;
const TEXT_SUBTITLE_FORMATS: &[&str] = &[
    "srt",
    "subrip",
    "ass",
    "ssa",
    "vtt",
    "webvtt",
    "mov_text",
    "text",
    "microdvd",
    "subviewer",
    // A `.sub` sidecar listed before L5 read its contents; the next scan
    // stores what it is.
    "sub",
];

// ---------------------------------------------------------------------
// Shared playback state (lives on AppState)

#[derive(Clone)]
pub struct SessionInfo {
    /// Video copies start counting at the start report. Video encodes
    /// already count in the transcode registry from playback-info.
    copy_route: Option<crate::uplink::Route>,
    /// The browser session or device it plays on.
    credential: Credential,
    pub profile_id: Uuid,
    pub item_id: Uuid,
    pub file_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    /// The plan playback-info handed this profile for this file
    /// (UI3). `None` when the client never asked for one.
    pub plan: Option<StreamPlan>,
    pub client: ClientInfo,
    pub remote: RemoteInfo,
    /// Set by an admin stop: the session is hidden from Now
    /// Playing and its next progress report is answered 409.
    pub stopped: bool,
    /// A listening session on an audiobook (AB8): kept in
    /// `listening_sessions` as well, positions are book-global, and
    /// an admin stop revokes every track of the book.
    pub book: bool,
    /// POD5: a listening session (`book` is set too) on a podcast
    /// episode; `item_id` then holds the episode's id, and an admin
    /// stop revokes the episode's stream token.
    pub episode: bool,
    /// LTV6: a live TV session; `item_id` then holds the channel's id.
    /// It writes no `user_data` (no position, no Continue Watching),
    /// and an admin stop revokes the channel's stream token.
    pub channel: bool,
}

/// First video stream: what Now Playing shows of it, and what the plan
/// reads (T23, T29).
#[derive(sqlx::FromRow)]
struct VideoFacts {
    frame_rate: Option<f64>,
    rotation: Option<i32>,
    codec: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    hdr_format: Option<String>,
    bit_depth: Option<i32>,
    dv_profile: Option<i32>,
    dv_compat: Option<i32>,
}
/// First audio stream: codec, language, channels, default flag.
type AudioFacts = (Option<String>, Option<String>, Option<i32>, bool);

/// One source stream and what the server does with it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct VideoPlan {
    pub codec: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub hdr_format: Option<String>,
    /// T23: whether the client shows that HDR as HDR, as its report says:
    /// null for SDR video, and when the client sent no report.
    pub hdr_shown: Option<bool>,
    /// T29: when `hdr_shown` is false, what the client shows instead:
    /// `HDR10`, `HLG` or `SDR`. Dolby Vision it doesn't show plays as
    /// its base layer ([`hdr_shown_as`]).
    pub hdr_shown_as: Option<&'static str>,
    /// "direct_play" | "copy" | "transcode"
    pub mode: &'static str,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct AudioPlan {
    pub codec: Option<String>,
    pub language: Option<String>,
    pub channels: Option<i32>,
    pub is_default: bool,
    /// "direct_play" | "copy" | "transcode"
    pub mode: &'static str,
}

/// The stream decision as the Now Playing card shows it (UI3):
/// source → what the server is doing, with the engine's reason.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct StreamPlan {
    /// `PlaybackAction` / `PlaybackReason` names, as playback-info
    /// reports them.
    pub action: String,
    pub reason: String,
    /// "file" (the original bytes) or "hls" (remux output).
    pub delivery: &'static str,
    /// Client kind and network the plan was decided for.
    pub client: &'static str,
    pub network: &'static str,
    /// T23 (D60): `report` when a video's plan was made from the client's
    /// own report of what it plays, `table` when from its kind's static
    /// table (it sent none). Null for a book's or a live channel's plan.
    pub decided_from: Option<&'static str>,
    pub container: Option<String>,
    pub bitrate_kbps: Option<i64>,
    pub video: Option<VideoPlan>,
    pub audio: Option<AudioPlan>,
    #[serde(skip)]
    decided_at: DateTime<Utc>,
}

impl StreamPlan {
    /// AB10: a book's plan as Now Playing shows it — the decision for
    /// its tracks under the profile the book page named, `delivery`
    /// "file" (the original) or "aac" (the fallback copy).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn for_book(
        plan: parlour_core::PlaybackPlan,
        delivery: &'static str,
        client: ClientKind,
        network: NetworkKind,
        container: Option<String>,
        bitrate_kbps: Option<i64>,
        codec: Option<String>,
        channels: Option<i32>,
    ) -> Self {
        Self {
            action: format!("{:?}", plan.action),
            reason: format!("{:?}", plan.reason),
            delivery,
            client: client_name(client),
            network: network_name(network),
            decided_from: None,
            container,
            bitrate_kbps,
            video: None,
            audio: Some(AudioPlan {
                codec,
                language: None,
                channels,
                is_default: true,
                mode: stream_mode(plan.action),
            }),
            decided_at: Utc::now(),
        }
    }
}

impl StreamPlan {
    /// LTV6: a live channel's plan as Now Playing shows it: the input's
    /// streams copied into Parlour's live HLS (D44) or `converted` for
    /// this player (D151), delivery "live".
    pub(crate) fn for_live(
        client: ClientKind,
        network: NetworkKind,
        input: &crate::live_runner::InputFacts,
        converted: Option<&crate::live_convert::Plan>,
    ) -> Self {
        let mode = |made: bool| if made { "transcode" } else { "copy" };
        let action = match converted {
            Some(_) => parlour_core::PlaybackAction::Transcode,
            None => parlour_core::PlaybackAction::Remux,
        };
        Self {
            action: format!("{action:?}"),
            reason: "Live".to_string(),
            delivery: "live",
            client: client_name(client),
            network: network_name(network),
            decided_from: None,
            container: input.container.clone(),
            bitrate_kbps: None,
            video: input.video.as_ref().map(|codec| VideoPlan {
                codec: Some(codec.clone()),
                width: input.width,
                height: input.height,
                hdr_format: None,
                hdr_shown: None,
                hdr_shown_as: None,
                mode: mode(converted.is_some_and(|c| c.picture.is_some())),
            }),
            audio: input.audio.as_ref().map(|codec| AudioPlan {
                codec: Some(codec.clone()),
                language: None,
                channels: input.audio_channels,
                is_default: true,
                mode: mode(converted.is_some_and(|c| c.sound)),
            }),
            decided_at: Utc::now(),
        }
    }
}

/// AB10: keep the plan a book's detail just handed this profile, for
/// the listening session's start report to pick up (as playback-info's
/// plan is for a video's). Kept under (profile, book).
pub(crate) fn remember_book_plan(
    state: &PlaybackState,
    profile_id: Uuid,
    book_id: Uuid,
    plan: StreamPlan,
) {
    let now = Utc::now();
    let mut plans = state.plans.lock().unwrap();
    plans.retain(|_, p| (now - p.decided_at).num_seconds() <= TOKEN_TTL_SECS);
    plans.insert((profile_id, book_id), plan);
}

fn book_plan(state: &PlaybackState, profile_id: Uuid, book_id: Uuid) -> Option<StreamPlan> {
    state
        .plans
        .lock()
        .unwrap()
        .get(&(profile_id, book_id))
        .cloned()
}

/// Per-stream mode for an overall action. A remux copies every
/// stream into the new container untouched.
pub(crate) fn stream_mode(action: parlour_core::PlaybackAction) -> &'static str {
    match action {
        parlour_core::PlaybackAction::DirectPlay => "direct_play",
        parlour_core::PlaybackAction::Remux => "copy",
        parlour_core::PlaybackAction::Transcode => "transcode",
    }
}

/// What the client said about itself at playback start, plus its
/// User-Agent. Display only — capabilities never come from here.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ClientInfo {
    pub name: Option<String>,
    pub version: Option<String>,
    pub device: Option<String>,
    pub user_agent: Option<String>,
}

/// Where the start report came from. `ip` is the client's address
/// (`ClientIp`): the socket peer, or the address a trusted proxy
/// forwards for (T19). With no trusted proxies set, behind a reverse
/// proxy `ip` is the proxy, so the first hop of its `X-Forwarded-For`
/// is carried separately, unverified. Once proxies are listed the
/// server either believes that header or ignores it, so no unverified
/// claim is shown.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct RemoteInfo {
    pub ip: Option<String>,
    pub forwarded_for: Option<String>,
    pub protocol: Option<String>,
}

fn protocol_name(version: Version) -> Option<String> {
    let name = match version {
        Version::HTTP_09 => "HTTP/0.9",
        Version::HTTP_10 => "HTTP/1.0",
        Version::HTTP_11 => "HTTP/1.1",
        Version::HTTP_2 => "HTTP/2",
        Version::HTTP_3 => "HTTP/3",
        _ => return None,
    };
    Some(name.to_string())
}

/// Trim, drop control characters, cap the length; blank is `None`.
pub(crate) fn clean_label(raw: Option<&str>, max: usize) -> Option<String> {
    let cleaned: String = raw?
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Sessions with no report for this long are not "now playing".
const SESSION_LIVE_SECS: i64 = crate::listening::LIVE_SECS;
/// ...and are forgotten entirely after this long (when a listening
/// session is closed as stale, too).
const SESSION_FORGET_SECS: i64 = crate::listening::STALE_AFTER_SECS;

#[derive(Clone, PartialEq)]
enum RemuxStatus {
    /// T20: waiting for a free remux slot (`MAX_REMUXES`); ffmpeg hasn't
    /// started and nothing is written yet.
    Queued,
    /// T20: about to start ffmpeg. The folder may still hold an older
    /// run's files until the job has emptied it, so nothing is served.
    Starting,
    /// ffmpeg is at work, in a folder that holds only this run's files
    /// (the video remux serves its playlist while it grows).
    Running,
    Ready,
    Failed(String),
    /// T21: not started, because the copy wouldn't fit on the cache's
    /// disk even with everything the cache may delete gone. Unlike a
    /// failure, it is tried again when a viewer starts the video again
    /// (`forget_no_room`), as room may have been made since. Its
    /// playlist's polls don't try again.
    NoRoom,
}

pub struct PlaybackState {
    secret: Vec<u8>,
    pub cache_dir: PathBuf,
    sessions: Mutex<HashMap<Uuid, SessionInfo>>,
    /// Latest plan handed out per (profile, file) by playback-info,
    /// picked up by the start report (UI3).
    plans: Mutex<HashMap<(Uuid, Uuid), StreamPlan>>,
    /// Admin stop (UI3): stream tokens for (profile, file) issued
    /// at or before this instant (ms) are refused.
    revoked: Mutex<HashMap<(Uuid, Uuid), i64>>,
    /// Cached ffmpeg jobs (P3's remux, AB10's audio fallback) by output
    /// folder: the stamp each was started for, and where it stands.
    remux: std::sync::Arc<Mutex<HashMap<PathBuf, (String, RemuxStatus)>>>,
    /// T20: the video remuxes that may run at once (`MAX_REMUXES`). A
    /// remux started while all are taken waits for one, `Queued`.
    remux_slots: std::sync::Arc<tokio::sync::Semaphore>,
    /// The one copy made for a download at a time (D141), beside the
    /// remuxes, so a download never takes a viewer's slot.
    download_slot: std::sync::Arc<tokio::sync::Semaphore>,
    /// The one conversion for a download at a time (D146). It can wait
    /// long for viewers, so it doesn't hold up the plain copies.
    convert_slot: std::sync::Arc<tokio::sync::Semaphore>,
    /// T30: how long a cache job's ffmpeg may go without progress before
    /// it is stopped (`REMUX_STALL`; tests shorten it).
    remux_stall: std::time::Duration,
    /// T12: when each remux folder was last asked for (its playlist or a
    /// segment), and how long a running remux may go unasked before it
    /// gives its slot to a queued one (`REMUX_ABANDONED`; tests shorten
    /// it).
    remux_asked: Mutex<HashMap<PathBuf, std::time::Instant>>,
    remux_abandoned: Mutex<std::time::Duration>,
    /// LTV6 (D44): the live runs, one per watched channel, apart from
    /// the remux cache above.
    pub live: crate::live_runner::LiveRuns,
    /// T21 (D58): the cache manager that keeps the copies above within
    /// their budget.
    pub cache: crate::cache::CacheState,
    /// Review L4 (D112): one turn per file with captions, by the media
    /// file's id or the sidecar track's, so that many who ask at once start
    /// one run. It holds the run (D175).
    caption_turns: Mutex<HashMap<Uuid, std::sync::Arc<CaptionTurn>>>,
}

impl PlaybackState {
    pub fn new() -> Self {
        use rand::RngCore;
        let mut secret = vec![0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut secret);
        Self {
            secret,
            cache_dir: PathBuf::from("cache"),
            sessions: Mutex::new(HashMap::new()),
            plans: Mutex::new(HashMap::new()),
            revoked: Mutex::new(HashMap::new()),
            remux: std::sync::Arc::new(Mutex::new(HashMap::new())),
            remux_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_REMUXES)),
            download_slot: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
            convert_slot: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
            remux_stall: REMUX_STALL,
            remux_asked: Mutex::new(HashMap::new()),
            remux_abandoned: Mutex::new(REMUX_ABANDONED),
            live: crate::live_runner::LiveRuns::new(std::path::Path::new("cache")),
            cache: crate::cache::CacheState::new(),
            caption_turns: Mutex::new(HashMap::new()),
        }
    }

    /// The turn a request holds while it looks for a copy in WebVTT or
    /// starts the run that makes it. Turns that no request holds go, unless
    /// their run goes on or failed just now.
    fn caption_turn(&self, of: Uuid) -> std::sync::Arc<CaptionTurn> {
        let mut turns = self.caption_turns.lock().unwrap();
        turns.retain(|_, turn| {
            let matters = |run: &CaptionRun| match run.state() {
                Taking::Running => true,
                Taking::Failed(at) => at.elapsed() < CAPTIONS_AGAIN,
                Taking::Done | Taking::Left => false,
            };
            std::sync::Arc::strong_count(turn) > 1
                || turn
                    .try_lock()
                    .is_ok_and(|run| run.as_ref().is_some_and(matters))
        });
        turns.entry(of).or_default().clone()
    }

    pub fn configure(&mut self, cache_dir: PathBuf, secret: Option<String>) {
        self.live.configure(&cache_dir);
        self.cache_dir = cache_dir;
        if let Some(s) = secret {
            if !s.is_empty() {
                self.secret = s.into_bytes();
            }
        }
    }

    /// T30: how long a cache job's ffmpeg may go without progress
    /// (tests shorten it).
    /// T12: how long a running remux may go unasked while another waits
    /// for its slot (tests shorten it).
    pub fn set_remux_abandoned(&self, after: std::time::Duration) {
        *self.remux_abandoned.lock().unwrap() = after;
    }

    /// T12: a viewer asked for something of the remux in `dir`.
    fn remux_asked(&self, dir: &std::path::Path) {
        self.remux_asked
            .lock()
            .unwrap()
            .insert(dir.to_path_buf(), std::time::Instant::now());
    }

    /// T12: whether the running remux in `dir` is abandoned: unasked for
    /// the limit while a remux waits for a slot.
    fn remux_abandoned(&self, dir: &std::path::Path) -> bool {
        let unasked = self
            .remux_asked
            .lock()
            .unwrap()
            .get(dir)
            .is_none_or(|t| t.elapsed() >= *self.remux_abandoned.lock().unwrap());
        unasked
            && self.remux.lock().unwrap().iter().any(|(dir, (_, status))| {
                *status == RemuxStatus::Queued && !crate::cache::is_download(dir)
            })
    }

    pub fn set_remux_stall(&mut self, stall: std::time::Duration) {
        self.remux_stall = stall;
    }
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------
// Stream tokens

#[derive(Serialize, Deserialize)]
struct TokenClaims {
    fid: Uuid,
    pid: Uuid,
    exp: i64,
    /// Issued-at, milliseconds. Tokens minted before this field
    /// existed read as 0 and so fall to any later revocation.
    #[serde(default)]
    iat: i64,
    /// CL1: the device token the URL was minted under, when a native
    /// app asked for it. The stream token stops working the moment that
    /// device token is revoked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dev: Option<Uuid>,
    /// LTV6: what `fid` names. Absent on a file's (or an episode's)
    /// token, as every token minted before LTV6 is; `"channel"` on a
    /// live channel's, so neither kind opens the other's routes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
}

/// LTV6: the scope a live channel's stream token carries.
const CHANNEL_SCOPE: &str = "channel";

enum TokenCheck {
    /// Genuine and current: the profile it was issued to, and the
    /// device token it was minted under (CL1), if any.
    Valid(Uuid, Option<Uuid>),
    /// Genuine token, but an admin stopped the session it fed.
    Revoked,
    Invalid,
}

/// A stream token for `file_id` (or an episode's id), issued to
/// `profile_id`. `device` is the device token of the request asking
/// (CL1: [`AuthUser::device_id`]); a token minted under one is refused
/// once that device token is revoked.
pub(crate) fn make_token(
    state: &PlaybackState,
    file_id: Uuid,
    profile_id: Uuid,
    device: Option<Uuid>,
) -> String {
    sign_token(state, file_id, profile_id, device, None, TOKEN_TTL_SECS)
}

/// [`make_token`], for [`DOWNLOAD_TTL_SECS`].
pub(crate) fn make_download_token(
    state: &PlaybackState,
    file_id: Uuid,
    profile_id: Uuid,
    device: Option<Uuid>,
) -> String {
    sign_token(state, file_id, profile_id, device, None, DOWNLOAD_TTL_SECS)
}

/// LTV6: a stream token for a live channel, the same HMAC with the
/// channel in place of a file. Only the channel's own routes take it.
pub(crate) fn make_channel_token(
    state: &PlaybackState,
    channel_id: Uuid,
    profile_id: Uuid,
    device: Option<Uuid>,
) -> String {
    sign_token(
        state,
        channel_id,
        profile_id,
        device,
        Some(CHANNEL_SCOPE.to_string()),
        TOKEN_TTL_SECS,
    )
}

fn sign_token(
    state: &PlaybackState,
    id: Uuid,
    profile_id: Uuid,
    device: Option<Uuid>,
    scope: Option<String>,
    ttl_secs: i64,
) -> String {
    let claims = TokenClaims {
        fid: id,
        pid: profile_id,
        exp: Utc::now().timestamp() + ttl_secs,
        iat: Utc::now().timestamp_millis(),
        dev: device,
        scope,
    };
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap_or_default());
    let mut mac = HmacSha256::new_from_slice(&state.secret).expect("hmac key");
    mac.update(payload.as_bytes());
    let sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{payload}.{sig}")
}

fn decode_token(state: &PlaybackState, token: &str) -> Option<TokenClaims> {
    let (payload, sig) = token.split_once('.')?;
    let mut mac = HmacSha256::new_from_slice(&state.secret).ok()?;
    mac.update(payload.as_bytes());
    let sig_bytes = URL_SAFE_NO_PAD.decode(sig).ok()?;
    mac.verify_slice(&sig_bytes).ok()?;
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()
}

fn verify_token(state: &PlaybackState, token: &str, file_id: Uuid) -> TokenCheck {
    verify_scoped(state, token, file_id, None)
}

/// A token is good for `id` only under its own scope: a file's (no
/// scope) or a channel's (LTV6).
fn verify_scoped(state: &PlaybackState, token: &str, id: Uuid, scope: Option<&str>) -> TokenCheck {
    let Some(claims) = decode_token(state, token) else {
        return TokenCheck::Invalid;
    };
    if claims.fid != id || claims.scope.as_deref() != scope || claims.exp < Utc::now().timestamp() {
        return TokenCheck::Invalid;
    }
    let revoked_at = state
        .revoked
        .lock()
        .unwrap()
        .get(&(claims.pid, claims.fid))
        .copied();
    match revoked_at {
        Some(at) if claims.iat <= at => TokenCheck::Revoked,
        _ => TokenCheck::Valid(claims.pid, claims.dev),
    }
}

/// Refuse every stream token already issued to this profile for
/// this file. Tokens minted afterwards (a deliberate new
/// playback-info) work again.
fn revoke_tokens(state: &PlaybackState, profile_id: Uuid, file_id: Uuid) {
    let now = Utc::now().timestamp_millis();
    let mut revoked = state.revoked.lock().unwrap();
    // A revocation outlives every token it could apply to after
    // the longest token lifetime; drop those.
    revoked.retain(|_, at| now - *at <= DOWNLOAD_TTL_SECS * 1000);
    revoked.insert((profile_id, file_id), now);
}

/// CL1: a genuine stream token minted under a device token works only
/// while that device token is live.
async fn check_device(app: &AppState, device: Option<Uuid>, profile: Uuid) -> Result<(), AppError> {
    match device {
        Some(id) if !crate::auth::device_live(&app.pool, id, profile).await? => {
            Err(AppError::Unauthorized("this device was signed out".into()))
        }
        _ => Ok(()),
    }
}

/// T9 (review L12): a stream token is honoured only while the profile
/// it was issued to still exists under an account that isn't
/// disabled. Whether that profile may still have the thing itself is
/// each caller's check (the library grant, D41, a channel's grant),
/// run for a token as for a session; so a token lives 6 h, but no
/// longer than the access it was minted for. Returns the account's
/// admin flag.
async fn token_account(app: &AppState, profile_id: Uuid) -> Result<bool, AppError> {
    let row: Option<(bool,)> = sqlx::query_as(
        "SELECT u.is_admin FROM profiles p JOIN users u ON u.id = p.user_id
         WHERE p.id = $1 AND u.disabled_at IS NULL",
    )
    .bind(profile_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    row.map(|(admin,)| admin)
        .ok_or_else(|| AppError::Unauthorized("this account can't play now".into()))
}

/// POD5: what a stream token says about `id` (a file's id, or an
/// episode's, which stands in for one): the profile it was issued to
/// when it is valid, `None` when it is absent, forged, expired or for
/// something else, and an error when an admin stopped the stream it
/// fed, or (CL1) the device token it was minted under is revoked (a
/// session cookie must not quietly re-authorise it).
pub(crate) async fn token_profile(
    app: &AppState,
    token: Option<&str>,
    id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    match token.map(|t| verify_token(&app.playback, t, id)) {
        Some(TokenCheck::Valid(pid, dev)) => {
            check_device(app, dev, pid).await?;
            token_account(app, pid).await?;
            Ok(Some(pid))
        }
        Some(TokenCheck::Revoked) => Err(AppError::Unauthorized("this stream was stopped".into())),
        Some(TokenCheck::Invalid) | None => Ok(None),
    }
}

/// LTV6: what a channel-scoped stream token says about `channel_id`,
/// by [`token_profile`]'s rules: the profile, and whether it was an admin
/// who asked for it (for the channel's grant). An app never is one (CL1),
/// also on an admin's account.
pub(crate) async fn channel_token_profile(
    app: &AppState,
    token: Option<&str>,
    channel_id: Uuid,
) -> Result<Option<(Uuid, bool)>, AppError> {
    match token.map(|t| verify_scoped(&app.playback, t, channel_id, Some(CHANNEL_SCOPE))) {
        Some(TokenCheck::Valid(pid, dev)) => {
            check_device(app, dev, pid).await?;
            let is_admin = token_account(app, pid).await?;
            Ok(Some((pid, is_admin && dev.is_none())))
        }
        Some(TokenCheck::Revoked) => Err(AppError::Unauthorized("this stream was stopped".into())),
        Some(TokenCheck::Invalid) | None => Ok(None),
    }
}

/// Authorise a media request: a valid stream token for this
/// file, or a signed-in session (or device token, CL1); then the
/// profile either names must still have the file's library (and its
/// rating limit), checked on every request (T9, review L12).
pub(crate) async fn authorise_media(
    app: &AppState,
    file_id: Uuid,
    token: Option<&str>,
    session_user: Option<&AuthUser>,
) -> Result<Uuid, AppError> {
    let denied = || AppError::Unauthorized("media access denied".into());
    let profile_id = match token_profile(app, token, file_id).await? {
        Some(pid) => pid,
        None => session_user
            .and_then(|u| u.active_profile_id)
            .ok_or_else(denied)?,
    };
    let ok: Option<(bool,)> = sqlx::query_as(
        "SELECT true FROM media_files f
         JOIN library_access a ON a.library_id = f.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, f.item_id)
         WHERE f.id = $1",
    )
    .bind(file_id)
    .bind(profile_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    ok.map(|_| profile_id).ok_or_else(denied)
}

// ---------------------------------------------------------------------
// File rows

#[derive(FromRow)]
#[allow(dead_code)]
struct FileRow {
    id: Uuid,
    library_id: Uuid,
    item_id: Uuid,
    path: String,
    size_bytes: i64,
    /// With `size_bytes`, the remux's stamp (T20): a file changed in
    /// place is remuxed again.
    mtime: DateTime<Utc>,
    container: Option<String>,
    duration_ms: Option<i64>,
    /// The first video stream's codec, which the remux copies (T20:
    /// HEVC is tagged `hvc1`).
    video_codec: Option<String>,
}

async fn load_file(app: &AppState, file_id: Uuid) -> Result<FileRow, AppError> {
    sqlx::query_as::<_, FileRow>(
        "SELECT f.id, f.library_id, f.item_id, f.path, f.size_bytes, f.mtime, f.container,
                f.duration_ms,
                (SELECT s.codec FROM media_streams s
                 WHERE s.file_id = f.id AND s.kind = 'video'
                 ORDER BY s.stream_index LIMIT 1) AS video_codec
         FROM media_files f WHERE f.id = $1 AND f.available",
    )
    .bind(file_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("file".into()))
}

pub(crate) fn content_type_for(container: Option<&str>, path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "ts" | "m2ts" => "video/mp2t",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "m4a" | "m4b" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "wma" => "audio/x-ms-wma",
        _ => match container.unwrap_or("") {
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            _ => "application/octet-stream",
        },
    }
}

// ---------------------------------------------------------------------
// P1: playback info

#[derive(Deserialize)]
struct PlaybackInfoQuery {
    client: Option<String>,
    /// T5 (D87): a picture subtitle track the viewer chose. One this
    /// client can't show itself is drawn into the video.
    subtitle: Option<Uuid>,
    /// D121: the audio track the viewer chose, by its `stream_index`. One
    /// the file doesn't have leaves the usual choice.
    audio: Option<i32>,
    /// D158: a file of the edition the viewer chose. Without it, the
    /// edition last played, then the plain one.
    file_id: Option<Uuid>,
    /// D159: with `file_id`, exactly this part of the film.
    part: Option<i32>,
    // No `network`: the server decides it from the client's address
    // (T19); a `network=` the client sends is ignored.
}

// T23 (D60): what a device reports it plays. The shape is documented for
// the apps in ARCHITECTURE §4, "What a device reports".

/// The most a request with a report may weigh. A real report is a few
/// hundred bytes.
pub(crate) const CAPS_REPORT_BYTES: usize = 16 * 1024;
/// The most file formats one report may list under `direct`.
const MAX_REPORT_FORMATS: usize = 16;
/// The most names in any one list of a report.
const MAX_REPORT_NAMES: usize = 64;
/// The longest name a report may use.
const MAX_REPORT_NAME: usize = 32;

/// The body of `POST /api/v1/items/{id}/playback-info`. Fields left out
/// count as empty, and unknown fields are ignored, so a newer client's
/// report still reads.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct PlaybackInfoBody {
    /// What the client plays, tested on the device. Without it, the plan
    /// is the table's, as for `GET`.
    pub caps: Option<CapsReport>,
}

/// A client's report of what it plays. Names are ffprobe's, in lower
/// case: containers as its first format name (`matroska`, `avi`,
/// `mpegts`), with `mp4` for the catalog's `mov` and `webm` for a `.webm`
/// file; codecs as its `codec_name` (`h264`, `hevc`, `aac`, `eac3`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CapsReport {
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub hardware_hevc: bool,
    /// The containers it plays as files, each with the codecs that play
    /// in it.
    pub direct: Vec<FormatReport>,
    /// What it decodes in Parlour's HLS: fMP4 segments, the sound in MP4.
    pub hls: CodecsReport,
    /// The video codecs it decodes at 10 bits.
    pub ten_bit: Vec<String>,
    /// The HDR formats it shows as HDR: `hdr10`, `hlg`, `dolby_vision`.
    pub hdr: Vec<String>,
}

/// One container under `direct`, with its codecs.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FormatReport {
    pub container: String,
    pub video: Vec<String>,
    pub audio: Vec<String>,
}

/// The codecs a client decodes in one delivery.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CodecsReport {
    pub video: Vec<String>,
    pub audio: Vec<String>,
}

/// One name from a report: trimmed and in lower case, 1 to 32 letters,
/// digits, `_`, `.` or `-`.
fn report_name(raw: &str, what: &str) -> Result<String, String> {
    let name = raw.trim().to_ascii_lowercase();
    let ok = !name.is_empty()
        && name.len() <= MAX_REPORT_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if ok {
        Ok(name)
    } else {
        Err(format!(
            "{what} has a name that isn't a codec or format name"
        ))
    }
}

/// One list from a report: each name read as [`report_name`] does, and
/// each once.
fn report_names(list: Vec<String>, what: &str) -> Result<Vec<String>, String> {
    if list.len() > MAX_REPORT_NAMES {
        return Err(format!("{what} lists more than {MAX_REPORT_NAMES} names"));
    }
    let mut names: Vec<String> = Vec::with_capacity(list.len());
    for raw in &list {
        let name = report_name(raw, what)?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// A report read into what the engine plans from (T23). `Err` says what
/// is wrong with it, for a 400. `Ok(None)` for a report that names no
/// video codec at all: no real player decodes nothing, so a client whose
/// test went wrong is planned from its kind's table, as if it had sent
/// nothing, rather than refused everything.
pub(crate) fn caps_from_report(report: CapsReport) -> Result<Option<DeviceCaps>, String> {
    if report.direct.len() > MAX_REPORT_FORMATS {
        return Err(format!(
            "direct lists more than {MAX_REPORT_FORMATS} formats"
        ));
    }
    let mut direct = Vec::with_capacity(report.direct.len());
    for format in report.direct {
        direct.push(FileFormat {
            container: report_name(&format.container, "direct")?,
            video: report_names(format.video, "direct")?,
            audio: report_names(format.audio, "direct")?,
        });
    }
    let caps = DeviceCaps {
        max_size: report
            .max_width
            .zip(report.max_height)
            .filter(|&(w, h)| w > 0 && h > 0)
            .map(|(w, h)| (w.max(h), w.min(h))),
        direct,
        hls_video: report_names(report.hls.video, "hls")?,
        hls_audio: report_names(report.hls.audio, "hls")?,
        ten_bit: report_names(report.ten_bit, "ten_bit")?,
        hdr: report_names(report.hdr, "hdr")?,
        source: CapsSource::Report,
    };
    let names_video = !caps.hls_video.is_empty() || caps.direct.iter().any(|f| !f.video.is_empty());
    Ok(names_video.then_some(caps))
}

#[derive(Serialize, FromRow)]
struct SubTrackRow {
    id: Uuid,
    stream_index: Option<i32>,
    source: String,
    format: Option<String>,
    language: Option<String>,
    title: Option<String>,
    is_forced: bool,
    is_default: bool,
    is_sdh: bool,
}

#[derive(Serialize)]
struct SubtitleDto {
    id: Uuid,
    language: Option<String>,
    title: Option<String>,
    is_forced: bool,
    is_default: bool,
    is_sdh: bool,
    source: String,
    text: bool,
    url: Option<String>,
    /// T5 (D87): a picture track inside the file, which choosing
    /// (`?subtitle=<id>`) draws into the video.
    burnable: bool,
}

#[derive(Clone, Serialize, FromRow)]
struct AudioDto {
    stream_index: i32,
    codec: Option<String>,
    language: Option<String>,
    is_default: bool,
}

/// One segment as the player sees it (SEG1): already resolved to
/// at most one per kind, manual winning over auto, automatic rows
/// below the confidence floor left out (D17), and nothing for a kind
/// an admin marked as having none (D21).
#[derive(Serialize)]
struct SegmentDto {
    kind: &'static str,
    start_ms: i64,
    end_ms: i64,
    source: &'static str,
    confidence: f32,
}

/// The item's effective segments, start-ordered — the same read path
/// the SEG4 editor reports from (`crate::segments`). Unknown kind or
/// source strings (a newer schema than this binary) are skipped
/// rather than failing playback.
///
/// The times are from the item's main file. An edition of another length
/// has other times, so it gets none (D158). Nor does a part (D159).
async fn load_segments(app: &AppState, file: &FileRow) -> Result<Vec<SegmentDto>, AppError> {
    let (fits,): (bool,) = sqlx::query_as(
        "SELECT COALESCE((SELECT m.id = $2 OR abs(m.duration_ms - $3) <= 2000
                          FROM media_files m
                          WHERE m.id = parlour_main_file($1) AND m.part_index IS NULL), false)
                AND NOT EXISTS (SELECT 1 FROM media_files f
                                WHERE f.id = $2 AND f.part_index IS NOT NULL)",
    )
    .bind(file.item_id)
    .bind(file.id)
    .bind(file.duration_ms)
    .fetch_one(&app.pool)
    .await
    .map_err(AppError::from)?;
    if !fits {
        return Ok(Vec::new());
    }
    Ok(crate::segments::effective_for(&app.pool, file.item_id)
        .await?
        .into_iter()
        .map(|s| SegmentDto {
            kind: s.kind.as_str(),
            start_ms: s.start_ms,
            end_ms: s.end_ms,
            source: s.source.as_str(),
            confidence: s.confidence,
        })
        .collect())
}

#[derive(Serialize)]
struct PlaybackInfo {
    transcode_id: Option<Uuid>,
    video_sentence: Option<String>,
    item_id: Uuid,
    file_id: Uuid,
    action: String,
    reason: String,
    stream_kind: String,
    stream_url: String,
    /// T23 (D60): `report` when the plan was made from the client's own
    /// report (`POST`), `table` when from its kind's static table (`GET`,
    /// or a report that named no video codec).
    decided_from: &'static str,
    /// The file's length as the scan measured it, or null. A remux's
    /// playlist grows while it is made (T20), and the player's own
    /// measure of the stream's length grows with it, so the player
    /// takes this one until the playlist has ended.
    duration_ms: Option<i64>,
    /// T24 (S-7, D65): the bandwidth, in kbps, that this device (its
    /// web sign-in or device token) last measured on this kind of
    /// network, or null. The player starts its estimate there, so its
    /// first rung fits the link.
    last_bandwidth_kbps: Option<i32>,
    resume_position_ms: i64,
    played: bool,
    /// D159: which part of the film this file is. Null for a whole film.
    /// `duration_ms` and `resume_position_ms` are this file's own.
    part: Option<PartDto>,
    /// The part to open when this one ends, with `?file_id=&part=`.
    next_part: Option<NextPartDto>,
    subtitles: Vec<SubtitleDto>,
    default_subtitle_id: Option<Uuid>,
    /// T2 (review M1): the audio stream the plan carries, by its
    /// `stream_index`: the one asked for (`?audio=`, D121), else the
    /// profile's language, else the file's default, else the first. A remux carries only it; an app that plays the
    /// file itself selects it. Null for a file with no sound.
    audio_stream_index: Option<i32>,
    audio_streams: Vec<AudioDto>,
    segments: Vec<SegmentDto>,
    /// The active profile's choice for those segments (SEG5, D22):
    /// `button`, `auto` or `off` (Preferences → Playback). Read here,
    /// like the subtitle pick, so a change made on another device
    /// applies to the next playback.
    segment_skip: String,
    /// The episode after this one in series order (SEG6, D23), for the
    /// player's countdown card: season, then episode, on into later
    /// seasons, watched or not, skipping any with no available file.
    /// Shaped like a Home Next Up row. Null for a movie and for the
    /// last episode; sent whatever `autoplay_next` says.
    next_episode: Option<crate::discover::NextUpDto>,
    /// Whether the active profile wants that episode played after the
    /// countdown (SEG6; Preferences → Playback, default on), read here
    /// like `segment_skip`.
    autoplay_next: bool,
    warnings: Vec<String>,
    /// T5 (D87): the picture subtitle drawn into this stream, if any.
    burned_subtitle_id: Option<Uuid>,
    /// T28 (D90): the file's scrub thumbnails, once made; else null.
    trickplay: Option<crate::trickplay::Sheets>,
}

/// One row of `parlour_parts` (D159).
#[derive(Debug, Clone, FromRow)]
struct Part {
    id: Uuid,
    part_index: i32,
    available: bool,
    duration_ms: Option<i64>,
    /// Where it starts in the whole film; null when a length is unknown.
    start_ms: Option<i64>,
    total_ms: Option<i64>,
}

/// The parts of the version `file_id` belongs to. Empty for a whole film.
async fn load_parts(pool: &parlour_db::PgPool, file_id: Uuid) -> Result<Vec<Part>, AppError> {
    sqlx::query_as(
        "SELECT id, part_index, available, duration_ms, start_ms, total_ms
         FROM parlour_parts($1)",
    )
    .bind(file_id)
    .fetch_all(pool)
    .await
    .map_err(AppError::from)
}

/// A place this close to a part's end belongs to the next part: players
/// stop a little short of the end.
const PART_END_MS: i64 = 2000;

/// The part a film's saved place is in, and the place within it.
/// `file` is the one last played: without every length, the place is
/// counted from its start.
fn place_in_parts(parts: &[Part], file: Option<Uuid>, position: i64) -> (usize, i64) {
    let at = match parts.iter().all(|p| p.start_ms.is_some()) {
        true => parts.iter().rposition(|p| p.start_ms <= Some(position)),
        false => parts.iter().position(|p| Some(p.id) == file),
    }
    .unwrap_or(0);
    let within = position - parts[at].start_ms.unwrap_or(0);
    let ended = parts[at]
        .duration_ms
        .is_some_and(|d| d > 0 && within >= d - PART_END_MS);
    match ended && at + 1 < parts.len() {
        true => (at + 1, 0),
        false => (at, within),
    }
}

#[derive(Serialize)]
struct PartDto {
    index: i32,
    count: usize,
}

#[derive(Serialize)]
struct NextPartDto {
    file_id: Uuid,
    index: i32,
}

/// What playback-info reads from the active profile on every call, so
/// a change made on another device applies to the next playback.
#[derive(Clone, FromRow)]
struct ProfilePrefs {
    audio_lang: Option<String>,
    subtitle_lang: Option<String>,
    subtitle_mode: String,
    segment_skip: String,
    autoplay_next: bool,
}

fn is_text_sub(format: Option<&str>) -> bool {
    format
        .map(|f| TEXT_SUBTITLE_FORMATS.contains(&f.to_lowercase().as_str()))
        .unwrap_or(false)
}

/// Every profile name a client may send (`?client=`), as the 400 for an
/// unknown one lists them. `firetv` is an alias of `androidtv` (CL5,
/// reading 3): answers name the profile `androidtv`.
pub(crate) const CLIENT_NAMES: &str = "web, android, androidtv, firetv, ios, tvos";

/// A client's capability profile by the name it sends (`?client=`):
/// `web`, `android`, `androidtv` / `firetv`, `ios`, `tvos`. `None` for
/// a missing or unknown name; each caller says what that means. Names
/// are matched exactly (lower case).
pub(crate) fn parse_client(name: Option<&str>) -> Option<ClientKind> {
    match name? {
        "web" => Some(ClientKind::Web),
        "android" => Some(ClientKind::AndroidPhone),
        "androidtv" | "firetv" => Some(ClientKind::AndroidTv),
        "ios" => Some(ClientKind::Ios),
        "tvos" => Some(ClientKind::TvOs),
        _ => None,
    }
}

/// CL5: the profile an **audio** route decides with. No name keeps the
/// answer AB3 gave (`Ok(None)`: original files, no `plan`); an unknown
/// name is a 400, never a guess (video's playback-info reads one as
/// `web`). One rule and one message for every audio route: the book
/// detail, the show page, the episode, playlists and the download
/// manifests.
pub(crate) fn audio_client(name: Option<&str>) -> Result<Option<ClientKind>, AppError> {
    match name {
        None => Ok(None),
        Some(name) => parse_client(Some(name)).map(Some).ok_or_else(|| {
            AppError::BadRequest(format!("unknown client profile {name:?} ({CLIENT_NAMES})"))
        }),
    }
}

/// AB10/CL5: one audio stream decision as every audio route reports it
/// (`plan` on a book's track, an episode, a download manifest's file).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AudioPlanDto {
    /// `DirectPlay` | `Remux` (AAC copied into MP4) | `Transcode` (to AAC)
    pub action: String,
    /// `Direct` | `ContainerUnsupported` | `CodecUnsupported`
    pub reason: String,
    /// `direct_play` | `copy` | `transcode`
    pub mode: &'static str,
    /// `file` (the original) or `aac` (the fallback copy)
    pub delivery: &'static str,
    /// The profile the decision was made for, by its canonical name
    /// (`firetv` reads `androidtv`).
    pub client: &'static str,
}

impl AudioPlanDto {
    pub(crate) fn new(plan: parlour_core::PlaybackPlan, client: ClientKind) -> Self {
        Self {
            action: format!("{:?}", plan.action),
            reason: format!("{:?}", plan.reason),
            mode: stream_mode(plan.action),
            delivery: audio_delivery(plan),
            client: client_name(client),
        }
    }
}

/// `file` when the profile plays the original, else `aac`.
pub(crate) fn audio_delivery(plan: parlour_core::PlaybackPlan) -> &'static str {
    if plan.action == parlour_core::PlaybackAction::DirectPlay {
        "file"
    } else {
        "aac"
    }
}

pub(crate) fn client_name(client: ClientKind) -> &'static str {
    match client {
        ClientKind::Web => "web",
        ClientKind::AndroidPhone => "android",
        ClientKind::AndroidTv => "androidtv",
        ClientKind::Ios => "ios",
        ClientKind::TvOs => "tvos",
    }
}

pub(crate) fn network_name(network: NetworkKind) -> &'static str {
    match network {
        NetworkKind::Lan => "lan",
        NetworkKind::Tailnet => "tailnet",
        NetworkKind::Public => "public",
    }
}

/// P1: how a video plays for this client, planned from its kind's static
/// table. A client that tests what it plays sends the result with a
/// `POST` instead ([`playback_info_reported`], T23).
async fn playback_info(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    UnreadableHop(unreadable): UnreadableHop,
    Path(item_id): Path<Uuid>,
    Query(q): Query<PlaybackInfoQuery>,
) -> Result<Json<PlaybackInfo>, AppError> {
    plan_playback(app, user, ip, unreadable, item_id, q, None).await
}

/// T23 (D60): playback-info with the client's own report of what it
/// plays, which the plan is made from: the same answer as `GET`, with
/// `decided_from: "report"`. A bad name, or too many, is a 400 (JSON
/// of the wrong shape is axum's 422). A report that names no video codec
/// is set aside for the table ([`caps_from_report`]).
async fn playback_info_reported(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    UnreadableHop(unreadable): UnreadableHop,
    Path(item_id): Path<Uuid>,
    Query(q): Query<PlaybackInfoQuery>,
    Json(body): Json<PlaybackInfoBody>,
) -> Result<Json<PlaybackInfo>, AppError> {
    let hardware_hevc = body.caps.as_ref().is_some_and(|r| r.hardware_hevc);
    let caps = match body.caps {
        Some(report) => caps_from_report(report)
            .map_err(|why| AppError::BadRequest(format!("capability report: {why}")))?,
        None => None,
    };
    plan_playback(
        app,
        user,
        ip,
        unreadable,
        item_id,
        q,
        caps.map(|c| (c, hardware_hevc)),
    )
    .await
}

/// A video as a plan reads it: the file that plays, the profile's
/// choices and the sound they pick.
pub(crate) struct VideoSource {
    file: FileRow,
    profile: ProfilePrefs,
    audio: Vec<AudioDto>,
    /// The chosen sound's place in `audio`.
    audio_place: Option<usize>,
    video_facts: Option<VideoFacts>,
    pub(crate) facts: FileFacts,
    /// The film's parts, if it is in parts (D159).
    parts: Vec<Part>,
    /// Where in this file the profile left off.
    resume_ms: i64,
    played: bool,
}

impl VideoSource {
    /// Whether this is one file of several (D159).
    pub(crate) fn in_parts(&self) -> bool {
        !self.parts.is_empty()
    }

    /// The part after this one that can be played.
    fn next_part(&self) -> Option<NextPartDto> {
        let at = self.parts.iter().position(|p| p.id == self.file.id)?;
        let next = self.parts[at + 1..].iter().find(|p| p.available)?;
        Some(NextPartDto {
            file_id: next.id,
            index: next.part_index,
        })
    }

    /// The picture's size when the device plays it unconverted, for
    /// choosing between copies of one edition.
    fn picture_unconverted(&self, caps: &DeviceCaps) -> Option<i64> {
        use parlour_core::{PlaybackAction, PlaybackReason};
        let plan = parlour_playback::decide(&self.facts, caps);
        let converted = plan.action == PlaybackAction::Transcode
            && plan.reason != PlaybackReason::AudioCodecUnsupported;
        (!converted).then(|| {
            i64::from(self.facts.width.unwrap_or(0)) * i64::from(self.facts.height.unwrap_or(0))
        })
    }
}

/// Load `item_id` for `profile_id`, with the audio track asked for, if
/// any. 404 when the profile can't reach it; `None` when it has no
/// available file.
///
/// D158: `file_id` names the edition, and is a 404 when it isn't one of
/// the item's. Without it, that is the edition last played, then the main
/// file's. Of several copies of the edition, the one with the largest
/// picture that `caps` plays unconverted, else the first by path.
///
/// D159: of a film in parts, `part` of the version `file_id` belongs to,
/// or else the part the saved place is in.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn load_video(
    app: &AppState,
    profile_id: Uuid,
    item_id: Uuid,
    file_id: Option<Uuid>,
    part: Option<i32>,
    wanted_audio: Option<i32>,
    caps: &DeviceCaps,
) -> Result<Option<VideoSource>, AppError> {
    // Access-checked item load (no access = 404).
    let item: Option<(Uuid,)> = sqlx::query_as(
        "SELECT i.library_id FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE i.id = $1",
    )
    .bind(item_id)
    .bind(profile_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    if item.is_none() {
        return Err(AppError::NotFound("not found".into()));
    }

    // In `parlour_main_file`'s order.
    let files: Vec<(Uuid, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, edition, version_key FROM media_files WHERE item_id = $1 AND available
         ORDER BY edition IS NOT NULL, part_index NULLS FIRST, relative_path, path",
    )
    .bind(item_id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let named = match file_id {
        Some(id) => Some(
            files
                .iter()
                .find(|(file, ..)| *file == id)
                .ok_or_else(|| AppError::NotFound("this title has no such file".into()))?,
        ),
        None => None,
    };
    let Some((_, main, _)) = files.first() else {
        return Ok(None);
    };
    type Saved = (i64, bool, Option<Uuid>, Option<String>);
    let saved: Option<Saved> = sqlx::query_as(
        "SELECT parlour_resume(u.played, u.position_ms, u.duration_ms), u.played, f.id, f.edition
         FROM user_data u
         LEFT JOIN media_files f ON f.id = u.file_id AND f.item_id = u.item_id
         WHERE u.profile_id = $1 AND u.item_id = $2",
    )
    .bind(profile_id)
    .bind(item_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    // A position from before D158 is the main file's.
    let last = match &saved {
        Some((_, _, Some(_), edition)) => edition,
        _ => main,
    };
    let edition = match named {
        Some((_, edition, _)) => edition,
        None if files.iter().any(|(_, e, _)| e == last) => last,
        None => main,
    };

    let profile = sqlx::query_as::<_, ProfilePrefs>(
        "SELECT audio_lang, subtitle_lang, subtitle_mode, segment_skip, autoplay_next
         FROM profiles WHERE id = $1",
    )
    .bind(profile_id)
    .fetch_one(&app.pool)
    .await
    .map_err(AppError::from)?;
    let mut best: Option<VideoSource> = None;
    let mut seen: Vec<&String> = Vec::new();
    for (id, _, version) in files.iter().filter(|(_, e, _)| e == edition) {
        if let (Some(_), Some((_, _, wanted))) = (part, named) {
            if version != wanted {
                continue;
            }
        }
        // A version in parts is weighed by its first part.
        if let Some(version) = version {
            if seen.contains(&version) {
                continue;
            }
            seen.push(version);
        }
        let copy = read_video(app, *id, profile.clone(), wanted_audio).await?;
        let better = best
            .as_ref()
            .is_none_or(|b| copy.picture_unconverted(caps) > b.picture_unconverted(caps));
        if better {
            best = Some(copy);
        }
    }
    let Some(mut best) = best else {
        return Ok(None);
    };
    let (position, played, last_file) = match saved {
        Some((position, played, file, _)) => (position, played, file),
        None => (0, false, None),
    };
    let resume = if edition == last { position } else { 0 };
    let parts = load_parts(&app.pool, best.file.id).await?;
    if parts.is_empty() {
        best.resume_ms = resume;
        best.played = played;
        return Ok(Some(best));
    }
    let (at, within) = place_in_parts(&parts, last_file, resume);
    let chosen = match part {
        Some(wanted) => parts
            .iter()
            .position(|p| p.part_index == wanted && p.available)
            .ok_or_else(|| AppError::NotFound("this film has no such part".into()))?,
        // A part that is gone is passed over, as when the one before ends.
        None => (at..parts.len())
            .chain(0..at)
            .find(|&i| parts[i].available)
            .unwrap_or(0),
    };
    let mut file = read_video(app, parts[chosen].id, profile, wanted_audio).await?;
    file.resume_ms = if chosen == at { within } else { 0 };
    file.played = played;
    file.parts = parts;
    Ok(Some(file))
}

/// One file as [`load_video`] weighs it, with the sound `profile` hears.
async fn read_video(
    app: &AppState,
    file_id: Uuid,
    profile: ProfilePrefs,
    wanted_audio: Option<i32>,
) -> Result<VideoSource, AppError> {
    let file = load_file(app, file_id).await?;
    let audio = sqlx::query_as::<_, AudioDto>(
        "SELECT stream_index, codec, language, is_default FROM media_streams
         WHERE file_id = $1 AND kind = 'audio' ORDER BY stream_index",
    )
    .bind(file.id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;

    // D121: the track the viewer chose. T2 (review M1): else the sound in
    // the profile's language, else the file's default, else the first. Its
    // place among the audio streams is what the remux maps and stamps.
    let chosen_audio =
        wanted_audio.and_then(|wanted| audio.iter().position(|a| a.stream_index == wanted));
    let audio_place = chosen_audio.or_else(|| {
        pick_audio(
            &audio
                .iter()
                .map(|a| AudioStream {
                    language: a.language.clone(),
                    is_default: a.is_default,
                })
                .collect::<Vec<_>>(),
            profile.audio_lang.as_deref(),
        )
    });
    let audio_codec = audio_place.and_then(|i| audio[i].codec.clone());
    let video_facts: Option<VideoFacts> = sqlx::query_as(
        "SELECT codec, width, height, hdr_format, bit_depth, dv_profile, dv_compat, frame_rate, rotation
             FROM media_streams
             WHERE file_id = $1 AND kind = 'video' ORDER BY stream_index LIMIT 1",
    )
    .bind(file.id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    let bitrate_kbps = match (file.duration_ms, file.size_bytes) {
        (Some(d), s) if d > 0 => Some(s * 8 / d),
        _ => None,
    };

    let facts = FileFacts {
        // T23: a WebM file is planned as `webm`, not as the catalog's
        // `matroska`.
        container: container_for_plan(file.container.as_deref(), &file.path),
        video_codec: file.video_codec.clone(),
        audio_codec,
        bitrate_kbps,
        hdr_format: video_facts.as_ref().and_then(|v| v.hdr_format.clone()),
        // T29: the depth and the Dolby Vision record, null until a probe
        // since T29 has read the file.
        bit_depth: video_facts.as_ref().and_then(|v| v.bit_depth),
        dv_profile: video_facts.as_ref().and_then(|v| v.dv_profile),
        dv_compat: video_facts.as_ref().and_then(|v| v.dv_compat),
        // T2: the size a video transcode's ladder is cut from.
        width: video_facts.as_ref().and_then(|v| v.width),
        height: video_facts.as_ref().and_then(|v| v.height),
        frame_rate: video_facts.as_ref().and_then(|v| v.frame_rate),
        rotation: video_facts.as_ref().and_then(|v| v.rotation),
        duration_ms: file.duration_ms,
    };
    Ok(VideoSource {
        file,
        profile,
        audio,
        audio_place,
        video_facts,
        facts,
        parts: Vec::new(),
        resume_ms: 0,
        played: false,
    })
}

/// A file's subtitle tracks, as stored and as listed for a player, with
/// the one the profile's choices pick.
async fn load_subtitles(
    app: &AppState,
    file_id: Uuid,
    profile: &ProfilePrefs,
    token: &str,
) -> Result<(Vec<SubTrackRow>, Vec<SubtitleDto>, Option<Uuid>), AppError> {
    // Subtitles for this file + auto-pick.
    let track_rows = sqlx::query_as::<_, SubTrackRow>(
        "SELECT id, stream_index, source, format, language, title, is_forced, is_default, is_sdh
         FROM subtitle_tracks WHERE file_id = $1 ORDER BY source, stream_index",
    )
    .bind(file_id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let choices: Vec<SubtitleChoice> = track_rows
        .iter()
        .map(|t| SubtitleChoice {
            language: t.language.clone(),
            is_forced: t.is_forced,
            is_default: t.is_default,
            is_text: is_text_sub(t.format.as_deref()),
        })
        .collect();
    let default_idx = pick_subtitle(
        &choices,
        &profile.subtitle_mode,
        profile.subtitle_lang.as_deref(),
        profile.audio_lang.as_deref(),
    );
    let default_subtitle_id = default_idx.map(|i| track_rows[i].id);
    let subtitles: Vec<SubtitleDto> = track_rows
        .iter()
        .map(|t| {
            let text = is_text_sub(t.format.as_deref());
            SubtitleDto {
                id: t.id,
                language: t.language.clone(),
                title: t.title.clone(),
                is_forced: t.is_forced,
                is_default: t.is_default,
                is_sdh: t.is_sdh,
                source: t.source.clone(),
                text,
                url: text.then(|| format!("/api/v1/subtitles/{}?token={token}", t.id)),
                burnable: !text && t.source == "embedded" && t.stream_index.is_some(),
            }
        })
        .collect();
    Ok((track_rows, subtitles, default_subtitle_id))
}

/// Playback-info for either route: `caps` is the client's report, if it
/// sent one that reads.
async fn plan_playback(
    app: AppState,
    user: AuthUser,
    ip: Option<std::net::IpAddr>,
    unreadable: bool,
    item_id: Uuid,
    q: PlaybackInfoQuery,
    caps: Option<(DeviceCaps, bool)>,
) -> Result<Json<PlaybackInfo>, AppError> {
    let Some(profile_id) = user.active_profile_id else {
        return Err(AppError::BadRequest("select a profile first".into()));
    };
    // Video reads a missing or unknown profile name as the browser's.
    let client = parse_client(q.client.as_deref()).unwrap_or(ClientKind::Web);
    // T23 (D60): the plan is made from the client's own report, or from
    // its kind's table when it sent none.
    let (caps, hardware_hevc) = caps.unwrap_or_else(|| (DeviceCaps::table(client), false));
    let video = load_video(&app, profile_id, item_id, q.file_id, q.part, q.audio, &caps)
        .await?
        .ok_or_else(|| AppError::BadRequest("this item has no playable file yet".into()))?;
    let next_part = video.next_part();
    let VideoSource {
        file,
        profile,
        audio,
        audio_place,
        video_facts,
        facts,
        parts,
        resume_ms: resume_position_ms,
        played,
    } = video;
    let part = parts.iter().find(|p| p.id == file.id).map(|p| PartDto {
        index: p.part_index,
        count: parts.len(),
    });
    let bitrate_kbps = facts.bitrate_kbps;
    let audio_facts: Option<AudioFacts> = sqlx::query_as(
        "SELECT codec, language, channels, is_default FROM media_streams
         WHERE file_id = $1 AND kind = 'audio' ORDER BY stream_index OFFSET $2 LIMIT 1",
    )
    .bind(file.id)
    .bind(audio_place.unwrap_or(0) as i64)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;

    let decided_from = match caps.source {
        CapsSource::Report => "report",
        CapsSource::Table => "table",
    };
    // T19: the network is the server's call, from the client's address
    // (`ClientIp`), never what the client says.
    let network = crate::client_addr::network_of(ip);
    // T26: what a hardware backend decodes from.
    let source = parlour_transcode::SourceFacts {
        codec: video_facts.as_ref().and_then(|v| v.codec.clone()),
        bit_depth: video_facts.as_ref().and_then(|v| v.bit_depth),
        rotation: video_facts.as_ref().and_then(|v| v.rotation),
    };
    // T13: a file changed in place gets a new ladder.
    let stamp = format!("{}:{}", file.size_bytes, file.mtime.timestamp_micros());
    // T2, T26: the preferred encoder whose test encode passed (T1).
    // D191: `hardware_hevc` alone asks for HEVC. `hls_video` says how a
    // film that is HEVC already may arrive.
    let backend = app.transcoding.preferred();
    let encoder = backend.map(|k| app.transcoding.encoder(k, hardware_hevc));
    // T5 (D87): the picture subtitle the viewer chose, if it is inside
    // the file and this client can't show it itself. A sidecar picture
    // track isn't drawn in yet.
    let chosen: Option<(Uuid, i32, Option<String>)> = match q.subtitle {
        Some(id) => sqlx::query_as(
            "SELECT id, stream_index, format FROM subtitle_tracks
             WHERE id = $1 AND file_id = $2 AND source = 'embedded' AND stream_index IS NOT NULL",
        )
        .bind(id)
        .bind(file.id)
        .fetch_optional(&app.pool)
        .await
        .map_err(AppError::from)?,
        None => None,
    };
    let mut burn = chosen
        .filter(|(_, _, format)| {
            !is_text_sub(format.as_deref())
                && parlour_playback::burns_picture_subtitles(
                    client,
                    parlour_playback::decide(&facts, &caps).action,
                )
        })
        .map(|(id, stream, _)| (id, stream));
    // T4 (D88): the first tone mapper whose test passed.
    let tonemapper = backend.and_then(|kind| app.transcoding.tonemapper(kind));
    let route = crate::uplink::Route(network, unreadable);
    let settings = crate::uplink::uplink(&app.pool).await?;
    let share =
        crate::transcode::upload_share(&app, settings, route, Some((user.credential, file.id)));
    let mut decision = parlour_playback::plan(
        &facts,
        &caps,
        encoder,
        share,
        burn.is_some(),
        tonemapper.is_some(),
    );
    let mut burn_note = None;
    // A burn that can't be converted (HDR, no encoder, …) plays as it
    // would have without it, and says so.
    if burn.is_some() && matches!(decision.video, Some(Err(_))) {
        let without =
            parlour_playback::plan(&facts, &caps, encoder, share, false, tonemapper.is_some());
        if decision.plan.reason == parlour_core::PlaybackReason::SubtitleBurnIn
            || !matches!(without.video, Some(Err(_)))
        {
            decision = without;
        }
        burn = None;
        burn_note = Some(
            "The subtitle you chose can't be drawn into this video here, so it plays without it."
                .to_string(),
        );
    }
    let plan = decision.plan;
    let mut video_sentence = None;
    let mut output = None;
    let mut spare = None;
    // T22: the remux, if any, and what it does with the sound.
    let remux = match (plan.action, plan.reason) {
        (parlour_core::PlaybackAction::DirectPlay, _) => None,
        (parlour_core::PlaybackAction::Remux, _) => Some(RemuxSound::Copy),
        (
            parlour_core::PlaybackAction::Transcode,
            parlour_core::PlaybackReason::AudioCodecUnsupported,
        ) => Some(RemuxSound::Aac),
        (parlour_core::PlaybackAction::Transcode, _) => {
            use parlour_transcode::hls;
            let video = decision.video.expect("video conversion plan");
            let sentence = parlour_playback::video_sentence(
                &facts,
                &caps,
                plan.reason,
                client,
                video.as_ref().map(|v| v.ladder.codec).map_err(|b| *b),
            );
            let Ok(video) = video else {
                return Err(AppError::Unplayable(sentence));
            };
            // The upright picture the subtitle's canvas is scaled to.
            let (w, h) = (
                facts.width.unwrap_or(0) as u32,
                facts.height.unwrap_or(0) as u32,
            );
            let (w, h) = match facts.rotation {
                Some(90 | -90) => (h, w),
                _ => (w, h),
            };
            let made = |ladder: &parlour_core::ladder::LadderPlan| hls::Output {
                rungs: hls::rungs_out(ladder, facts.frame_rate),
                start: ladder.start,
                audio: audio_place.map(|i| (ladder.audio, i)),
                duration_ms: file.duration_ms.expect("planned length") as u64,
                burn: burn.map(|(_, stream)| hls::Burn {
                    stream: stream as u32,
                    width: w,
                    height: h,
                }),
                // T4 (D88): a plan converts HDR only with a mapper.
                tonemap: parlour_playback::hdr_transfer(&facts)
                    .zip(tonemapper)
                    .map(|(transfer, mapper)| hls::ToneMap { transfer, mapper }),
            };
            let mut out = made(&video.ladder);
            if share.is_some_and(|k| hls::within_share(&out, k).is_none()) {
                return Err(crate::uplink::no_share());
            }
            // T11 (D81): within the backend's budget, beside the runs
            // converting now: fewer rungs, or none.
            let kind = backend.expect("a planned transcode has an encoder");
            let planned = out.rungs.len();
            let mut sentence = sentence;
            if let Some(budget) = app.transcoding.budget(kind) {
                use parlour_transcode::budget::{Admission, Budget};
                if hardware_hevc
                    && kind == parlour_transcode::BackendKind::Software
                    && ["hevc", "h264"]
                        .iter()
                        .all(|c| caps.hls_video.iter().any(|v| v == c))
                    && app.transcoding.hevc(kind)
                {
                    hls::add_hevc(&mut out);
                }
                match crate::transcode::admission(
                    &app,
                    user.credential,
                    file.id,
                    &stamp,
                    kind,
                    budget,
                    &out,
                ) {
                    Admission::Whole => {}
                    Admission::Fewer(n) => {
                        match budget {
                            // Every size costs a card the same: keep the
                            // one to start on and the biggest.
                            Budget::Sessions(_) => {
                                out = made(&parlour_playback::cut_ladder(video.ladder, n))
                            }
                            Budget::Pixels(_) => {
                                out.rungs.truncate(n);
                                out.start = out.start.min(n - 1);
                            }
                        }
                        if n < planned {
                            sentence.push_str(
                                " The server is busy converting other videos, so this one is \
                             sent at fewer sizes than usual.",
                            );
                        }
                    }
                    Admission::Full => {
                        return Err(AppError::Unavailable(
                            "The server is converting as many videos as it can. Try again \
                             when one of them ends."
                                .into(),
                        ))
                    }
                }
            }
            if out.rungs.len() > planned {
                sentence.push_str(" HEVC is also available.");
            }
            // T27: what the CPU, or another card, makes if this one fails.
            if kind == parlour_transcode::BackendKind::Nvenc {
                let encoder = Some(parlour_playback::SOFTWARE);
                let burns = burn.is_some();
                spare = parlour_playback::plan(
                    &facts,
                    &caps,
                    encoder,
                    share,
                    burns,
                    out.tonemap.is_some(),
                )
                .video
                .and_then(Result::ok)
                .map(|v| made(&v.ladder));
            }
            video_sentence = Some(sentence);
            output = Some(out);
            None
        }
    };

    let token = make_token(&app.playback, file.id, profile_id, user.device_id());
    let stream_kind = if remux.is_some() || output.is_some() {
        "hls"
    } else {
        "file"
    };
    let stream_url = match remux {
        Some(sound) => {
            // T21: a viewer starting the video again tries a remux that
            // found no room again (its playlist's polls don't).
            let audio = audio_place.unwrap_or(0);
            forget_no_room(&app, &remux_dir(&app, file.id, sound, audio));
            ensure_job(&app, remux_job(&app, &file, sound, audio));
            // T2: the playlist rebuilds the job from its address, so a
            // stream other than the first is named there.
            let carried = match audio {
                0 => String::new(),
                n => format!("&audio={n}"),
            };
            Some(format!(
                "/api/v1/stream/{}/{}/playlist.m3u8?token={token}{carried}",
                file.id,
                sound.route()
            ))
        }
        None => None,
    };

    // UI3: remember the plan this profile was just handed for this
    // file, so the start report can attach it to the session.
    {
        // Each stream's own mode: T22's remux copies the video and
        // converts the sound.
        let (video_mode, audio_mode) = match remux {
            None if output.is_some() => ("transcode", "transcode"),
            None => ("direct_play", "direct_play"),
            Some(RemuxSound::Copy) => ("copy", "copy"),
            Some(RemuxSound::Aac) => ("copy", "transcode"),
        };
        let now = Utc::now();
        let mut plans = app.playback.plans.lock().unwrap();
        plans.retain(|_, p| (now - p.decided_at).num_seconds() <= TOKEN_TTL_SECS);
        plans.insert(
            (profile_id, file.id),
            StreamPlan {
                action: format!("{:?}", plan.action),
                reason: format!("{:?}", plan.reason),
                delivery: stream_kind,
                client: client_name(client),
                network: network_name(network),
                decided_from: Some(decided_from),
                container: facts.container.clone(),
                bitrate_kbps,
                video: video_facts.map(|v| VideoPlan {
                    hdr_shown: shows_hdr(&caps, v.hdr_format.as_deref()),
                    hdr_shown_as: hdr_shown_as(&caps, &facts),
                    codec: v.codec,
                    width: v.width,
                    height: v.height,
                    hdr_format: v.hdr_format,
                    mode: video_mode,
                }),
                audio: audio_facts.map(|(codec, language, channels, is_default)| AudioPlan {
                    codec,
                    language,
                    channels,
                    is_default,
                    mode: audio_mode,
                }),
                decided_at: now,
            },
        );
    }

    let (track_rows, subtitles, default_subtitle_id) =
        load_subtitles(&app, file.id, &profile, &token).await?;
    // T2: the player says when picture subtitles won't be shown (T5
    // burns them in).
    // Only a picture track inside the file can be drawn in (L5: picture
    // sidecars are listed, but the note's offer doesn't hold for them).
    let pictures: Vec<&str> = track_rows
        .iter()
        .filter(|t| !is_text_sub(t.format.as_deref()) && t.source == "embedded")
        .filter_map(|t| t.format.as_deref())
        .collect();
    let warnings: Vec<String> = match burn {
        // The sentence says why it converts.
        Some(_) => Vec::new(),
        None => parlour_playback::picture_subtitle_note(&pictures, client, plan.action)
            .into_iter()
            .chain(burn_note)
            .collect(),
    };
    let segments = load_segments(&app, &file).await?;
    let trickplay = crate::trickplay::sheets(&app, file.id, &token).await?;
    // The next part comes first, also for an app that doesn't know parts.
    let next_episode = match next_part {
        Some(_) => None,
        None => crate::discover::next_episode(&app.pool, profile_id, item_id).await?,
    };
    let last_bandwidth_kbps = crate::qoe::last_bandwidth(&app.pool, &user, network_name(network))
        .await
        .map_err(AppError::from)?;

    if output.is_none() {
        crate::transcode::end_for(&app, user.credential, file.id, None);
    }
    let transcode_id = output.map(|out| {
        crate::transcode::start(
            &app,
            user.credential,
            profile_id,
            file.id,
            file.path,
            &stamp,
            backend.expect("a planned transcode has an encoder"),
            source,
            out,
            spare,
            resume_position_ms,
            route,
        )
    });
    let stream_url = match transcode_id {
        Some(id) => format!("/api/v1/transcode/{id}/master.m3u8?token={token}"),
        None => {
            crate::transcode::end_for(&app, user.credential, file.id, None);
            stream_url.unwrap_or_else(|| format!("/api/v1/stream/{}?token={token}", file.id))
        }
    };
    Ok(Json(PlaybackInfo {
        transcode_id,
        video_sentence,
        item_id,
        file_id: file.id,
        action: format!("{:?}", plan.action),
        reason: format!("{:?}", plan.reason),
        stream_kind: stream_kind.to_string(),
        stream_url,
        decided_from,
        duration_ms: file.duration_ms,
        last_bandwidth_kbps,
        resume_position_ms,
        played,
        part,
        next_part,
        subtitles,
        default_subtitle_id,
        audio_stream_index: audio_place.map(|i| audio[i].stream_index),
        audio_streams: audio,
        segments,
        segment_skip: profile.segment_skip,
        next_episode,
        autoplay_next: profile.autoplay_next,
        warnings,
        burned_subtitle_id: burn.map(|(id, _)| id),
        trickplay,
    }))
}

// ---------------------------------------------------------------------
// P2: file streaming with Range

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
    /// A remux (T2): the audio stream it carries, by its place among the
    /// file's audio streams. Playback-info adds it when that isn't the
    /// first, and the playlist passes it on to its segments (D121).
    audio: Option<usize>,
}

async fn stream_file(
    State(app): State<AppState>,
    headers: HeaderMap,
    user: MaybeUser,
    Path(file_id): Path<Uuid>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    authorise_media(&app, file_id, q.token.as_deref(), user.0.as_ref()).await?;
    let file = load_file(&app, file_id).await?;
    serve_range(
        &file.path,
        file.size_bytes,
        &headers,
        content_type_for(file.container.as_deref(), &file.path),
    )
    .await
}

/// T13: how a ladder's segment or init segment may be kept by the
/// browser: a session's address names fixed content and carries a
/// token.
pub(crate) const IMMUTABLE: &str = "private, max-age=31536000, immutable";

/// The file at `path`, or the part of it that `headers` ask for. Its `ETag`
/// names the file as it is now, so an interrupted download goes on where it
/// stopped and starts again only when the file has changed (R25-12).
pub(crate) async fn serve_range(
    path: &str,
    size: i64,
    headers: &HeaderMap,
    content_type: &'static str,
) -> Result<Response, AppError> {
    let missing = |_| AppError::NotFound("file".into());
    let mut f = tokio::fs::File::open(path).await.map_err(missing)?;
    let tag = file_tag(&f.metadata().await.map_err(missing)?);
    let asked = |name| headers.get(name).and_then(|v| v.to_str().ok());
    // Android's download manager goes on only with the file it began.
    if asked(header::IF_MATCH).is_some_and(|held| held != "*" && !held.contains(&tag)) {
        return Ok(StatusCode::PRECONDITION_FAILED.into_response());
    }
    // A browser asks whether what it kept still holds.
    if asked(header::IF_NONE_MATCH).is_some_and(|held| held.contains(&tag)) {
        return Ok((StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response());
    }
    let changed = asked(header::IF_RANGE).is_some_and(|held| held != tag);
    let total = size.max(0) as u64;
    let range = if changed {
        RangeResult::Full
    } else {
        parse_range(headers, total)
    };
    let (start, end, status) = match range {
        RangeResult::Full => (0, total.saturating_sub(1), StatusCode::OK),
        RangeResult::Partial(s, e) => (s, e, StatusCode::PARTIAL_CONTENT),
        RangeResult::Unsatisfiable => {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{total}"))],
            )
                .into_response());
        }
    };
    let len = if total == 0 { 0 } else { end - start + 1 };
    f.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let stream = tokio_util::io::ReaderStream::new(f.take(len));
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, len)
        .header(header::ETAG, tag)
        .header(header::ACCEPT_RANGES, "bytes");
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total}"),
        );
    }
    builder
        .body(Body::from_stream(stream))
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// An `ETag` of a file's size and the time it was last written.
fn file_tag(file: &std::fs::Metadata) -> String {
    let changed = file.modified().unwrap_or(UNIX_EPOCH);
    let changed = changed.duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("\"{:x}-{:x}\"", file.len(), changed.as_nanos())
}

enum RangeResult {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

/// Single-range parser (`bytes=a-b`, `bytes=a-`, `bytes=-b`).
fn parse_range(headers: &HeaderMap, total: u64) -> RangeResult {
    let Some(value) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) else {
        return RangeResult::Full;
    };
    let Some(spec) = value.strip_prefix("bytes=") else {
        return RangeResult::Full;
    };
    if spec.contains(',') || total == 0 {
        return RangeResult::Unsatisfiable;
    }
    let (a, b) = spec.split_once('-').unwrap_or((spec, ""));
    if a.is_empty() {
        // Suffix range: last b bytes.
        let Ok(n) = b.parse::<u64>() else {
            return RangeResult::Unsatisfiable;
        };
        if n == 0 {
            return RangeResult::Unsatisfiable;
        }
        let start = total.saturating_sub(n);
        return RangeResult::Partial(start, total - 1);
    }
    let Ok(start) = a.parse::<u64>() else {
        return RangeResult::Unsatisfiable;
    };
    if start >= total {
        return RangeResult::Unsatisfiable;
    }
    let end = if b.is_empty() {
        total - 1
    } else {
        match b.parse::<u64>() {
            Ok(e) => e.min(total - 1),
            Err(_) => return RangeResult::Unsatisfiable,
        }
    };
    if end < start {
        return RangeResult::Unsatisfiable;
    }
    RangeResult::Partial(start, end)
}

// ---------------------------------------------------------------------
// P3: remux to HLS/fMP4 — and AB10's audio fallback, through the same
// runner: one ffmpeg per output folder, run once, its result kept on
// disk behind a `.ready` marker.

/// One cached ffmpeg output folder.
struct CacheJob {
    dir: PathBuf,
    /// What the output was made from. `.ready` holds it, and a folder
    /// whose `.ready` holds anything else is out of date and made
    /// again.
    stamp: String,
    args: Vec<String>,
    /// Renamed `(from, to)` inside `dir` once ffmpeg succeeds, so a
    /// half-written output is never under the served name.
    publish: Option<(&'static str, &'static str)>,
    /// T20: jobs that share a limit wait here for a slot before ffmpeg
    /// starts (the video remux: `MAX_REMUXES`).
    slots: Option<std::sync::Arc<tokio::sync::Semaphore>>,
    /// T20: empty the folder before ffmpeg starts. The video remux is
    /// served while it is written, so nothing of an older run may be
    /// left there to be served in its place.
    fresh: bool,
    /// T21: the bytes the output will take, room for which the cache
    /// manager makes before ffmpeg starts (the video remux: its file's
    /// size). 0 makes no room: an audio copy is small.
    reserve: u64,
    /// D146: it runs only while no viewer's video is being converted.
    yields: bool,
    /// D146: the arguments tried once when `args` fail.
    fallback: Option<Vec<String>>,
}

/// Where a job stands. Ready only when `.ready` holds the job's stamp;
/// otherwise this process's record, then a `.failed` left on disk.
fn job_status(app: &AppState, dir: &std::path::Path, stamp: &str) -> RemuxStatus {
    if std::fs::read_to_string(dir.join(".ready")).is_ok_and(|s| s == stamp) {
        return RemuxStatus::Ready;
    }
    if let Some((job_stamp, status)) = app.playback.remux.lock().unwrap().get(dir) {
        if job_stamp == stamp {
            return status.clone();
        }
    }
    if let Ok(msg) = std::fs::read_to_string(dir.join(".failed")) {
        return RemuxStatus::Failed(msg);
    }
    RemuxStatus::Running
}

/// Start the job unless its output is ready or it is already queued or
/// running. A job that failed stays failed until its source changes
/// (a new stamp) or the server restarts: a file ffmpeg can't read isn't
/// read again on every request (AB10; the video remux too since T20,
/// which until then started ffmpeg again on every poll).
fn ensure_job(app: &AppState, job: CacheJob) {
    if std::fs::read_to_string(job.dir.join(".ready")).is_ok_and(|s| s == job.stamp) {
        return; // finished in a previous run; cache is on disk
    }
    let permit = {
        let mut map = app.playback.remux.lock().unwrap();
        if let Some((stamp, status)) = map.get(&job.dir) {
            let same = *stamp == job.stamp;
            match status {
                // One ffmpeg per folder, whatever it was started for: a
                // copy of a since-changed source finishes first, and the
                // next request (still answered 503) starts the new one.
                RemuxStatus::Queued | RemuxStatus::Starting | RemuxStatus::Running => return,
                RemuxStatus::Failed(_) if same => return,
                // T21: kept until a viewer starts the video again
                // (`forget_no_room`), so the player hears why.
                RemuxStatus::NoRoom if same => return,
                // Ready without its `.ready`: the cache's clean-up, or
                // somebody by hand, took the copy away since (R25-14).
                _ => {}
            }
        }
        // A slot now, or the job waits for one (T20).
        let permit = job
            .slots
            .as_ref()
            .map(|s| s.clone().try_acquire_owned().ok());
        let status = match permit {
            Some(None) => RemuxStatus::Queued,
            _ => RemuxStatus::Starting,
        };
        map.insert(job.dir.clone(), (job.stamp.clone(), status));
        permit.flatten()
    };
    // T13 (R5): no sweep deletes the folder from now until the job ends.
    let claim = crate::cache::claim(app, &job.dir);
    app.playback.remux_asked(&job.dir);
    let map = app.playback.remux.clone();
    let ffmpeg = std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string());
    let app = app.clone();
    tokio::spawn(async move {
        let CacheJob {
            dir,
            stamp,
            mut args,
            publish,
            slots,
            fresh,
            reserve,
            yields,
            mut fallback,
        } = job;
        // A phone that is away still wants its download, so its copy
        // isn't given up like a video nobody watches.
        let gives_way = slots.is_some() && !crate::cache::is_download(&dir);
        // Held until ffmpeg is done, so the next queued job starts then.
        let _slot = match (permit, slots) {
            (Some(permit), _) => Some(permit),
            (None, Some(slots)) => slots.acquire_owned().await.ok(),
            (None, None) => None,
        };
        if yields {
            no_viewers(&app).await;
        }
        map.lock()
            .unwrap()
            .insert(dir.clone(), (stamp.clone(), RemuxStatus::Starting));
        // T21: room for the output first. A copy that can't fit on the
        // disk isn't started: filling the disk would harm more than this.
        let _claim = claim;
        if reserve > 0 && !crate::cache::make_room(&app, &dir, reserve, true).await {
            tracing::warn!(
                dir = %dir.display(),
                bytes = reserve,
                "no room on the cache's disk for this copy"
            );
            map.lock()
                .unwrap()
                .insert(dir, (stamp, RemuxStatus::NoRoom));
            return;
        }
        if fresh {
            let _ = tokio::fs::remove_dir_all(&dir).await;
        }
        let _ = tokio::fs::create_dir_all(&dir).await;
        let _ = tokio::fs::remove_file(dir.join(".failed")).await;
        let _ = tokio::fs::remove_file(dir.join(".ready")).await;
        // Only now is everything in the folder this run's: a playlist read
        // from it while it grows is this source's, not an older copy's.
        map.lock()
            .unwrap()
            .insert(dir.clone(), (stamp.clone(), RemuxStatus::Running));
        // Bare filenames + current_dir: the HLS muxer fails to
        // open the fMP4 init segment when given an absolute path
        // for -hls_fmp4_init_filename.
        // As the T1 runner (review 2026-12-13, R2): ffmpeg never reads
        // the server's terminal, and it stops with the server rather
        // than writing on into a folder the next run starts afresh.
        // T30: and it is stopped once it makes no progress for the
        // stall limit, so a read stuck on a dead mount frees its slot.
        use parlour_transcode::ffmpeg::{self as ff, Watched};
        // T12: a video remux nobody asks about any more gives its slot to
        // a queued one. Its FFmpeg is killed as dropped, and its folder
        // deleted: an event playlist can't be resumed.
        // D146: a download's conversion stops for a viewer who needs the
        // encoder, and starts again from the beginning once they are done.
        let result = loop {
            let command: Vec<String> = ff::PROGRESS_ARGS
                .iter()
                .map(|a| a.to_string())
                .chain(args.iter().cloned())
                .collect();
            let run = ff::run_watched(&ffmpeg, &command, &dir, app.playback.remux_stall, |_| {});
            tokio::pin!(run);
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
            let ended = loop {
                tokio::select! {
                    r = &mut run => break Some(r),
                    _ = tick.tick(), if gives_way || yields => {
                        let stop = match yields {
                            true => !app.transcodes.is_empty(),
                            false => app.playback.remux_abandoned(&dir),
                        };
                        if stop {
                            break None;
                        }
                    }
                }
            };
            let worked = matches!(&ended, Some(Ok(run))
                if matches!(run.end, Watched::Exited(s) if s.success()));
            if ended.is_none() && yields {
                tracing::info!(dir = %dir.display(), "download conversion stopped for a viewer");
            } else if let Some(other) = fallback.take_if(|_| ended.is_some() && !worked) {
                tracing::warn!(dir = %dir.display(), "download conversion failed; trying the CPU");
                args = other;
            } else {
                break ended;
            }
            no_viewers(&app).await;
        };
        let Some(result) = result else {
            tracing::info!(dir = %dir.display(), "remux abandoned: nobody asked for it, and another waits");
            let _ = tokio::fs::remove_dir_all(&dir).await;
            map.lock().unwrap().remove(&dir);
            app.playback.remux_asked.lock().unwrap().remove(&dir);
            return;
        };
        let mut status = match result {
            Ok(run) => {
                // Why it stopped, in FFmpeg's own last words when it left any.
                let why = |what: String| match run.stderr_tail.as_str() {
                    "" => what,
                    said => format!("{what}: {said}"),
                };
                match run.end {
                    Watched::Exited(s) if s.success() => RemuxStatus::Ready,
                    Watched::Exited(s) => RemuxStatus::Failed(why(format!("ffmpeg exited {s}"))),
                    Watched::Stalled(limit) => RemuxStatus::Failed(why(ff::stall_message(limit))),
                }
            }
            Err(e) => RemuxStatus::Failed(format!("ffmpeg {e}")),
        };
        if let (RemuxStatus::Ready, Some((from, to))) = (&status, publish) {
            if let Err(e) = tokio::fs::rename(dir.join(from), dir.join(to)).await {
                status = RemuxStatus::Failed(e.to_string());
            }
        }
        if status == RemuxStatus::Ready {
            if let Err(e) = tokio::fs::write(dir.join(".ready"), stamp.as_bytes()).await {
                status = RemuxStatus::Failed(e.to_string());
            }
        }
        if let RemuxStatus::Failed(msg) = &status {
            tracing::warn!(dir = %dir.display(), %msg, "cached ffmpeg job failed");
            let _ = tokio::fs::write(dir.join(".failed"), msg).await;
        }
        app.playback.remux_asked.lock().unwrap().remove(&dir);
        map.lock().unwrap().insert(dir, (stamp, status));
        // T21: the cache has grown; the sweeper checks it soon.
        crate::cache::wake(&app);
    });
}

/// Return once no viewer's video is being converted (D146).
async fn no_viewers(app: &AppState) {
    while !app.transcodes.is_empty() {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// T21: forget that the job in `dir` found no room, so the next
/// `ensure_job` starts it again. Only playback-info calls this, when a
/// viewer starts the video. If a playlist poll started it again, the
/// player would never hear why it can't play, and every poll would
/// sweep the cache.
fn forget_no_room(app: &AppState, dir: &std::path::Path) {
    let mut map = app.playback.remux.lock().unwrap();
    if matches!(map.get(dir), Some((_, RemuxStatus::NoRoom))) {
        map.remove(dir);
    }
}

/// T22: what a video remux does with the sound. Each has its own folder,
/// address and recipe, so one file can have both (once devices report
/// what they play, T23, one browser may play a file's sound and another
/// not) without one copy replacing the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemuxSound {
    /// Copied with the video (P3, T20): `remux/<file id>`, served at
    /// `…/hls/`.
    Copy,
    /// Converted to stereo AAC while the video is copied (T22, S-2):
    /// `remux-aac/<file id>`, served at `…/hls-aac/`.
    Aac,
}

impl RemuxSound {
    /// The copy's folder under the cache folder (the cache manager's
    /// `remux` kind, T21).
    pub(crate) fn folder(self) -> &'static str {
        match self {
            RemuxSound::Copy => "remux",
            RemuxSound::Aac => "remux-aac",
        }
    }

    /// Its part of the stream address: `/api/v1/stream/<file id>/<this>/`.
    fn route(self) -> &'static str {
        match self {
            RemuxSound::Copy => "hls",
            RemuxSound::Aac => "hls-aac",
        }
    }

    /// The recipe's version, in every stamp: changing a recipe's
    /// arguments makes its kept copies again.
    fn recipe(self) -> &'static str {
        match self {
            RemuxSound::Copy => REMUX_RECIPE,
            RemuxSound::Aac => REMUX_AAC_RECIPE,
        }
    }
}

/// A remux's folder. Each audio track has its own (D121): `<file id>` for
/// the first, `<file id>-a<place>` for another. Two viewers can then play
/// one file in two languages, and changing track doesn't wait for the
/// copy already running.
fn remux_dir(app: &AppState, file_id: Uuid, sound: RemuxSound, audio: usize) -> PathBuf {
    app.playback
        .cache_dir
        .join(sound.folder())
        .join(track_folder(file_id, audio))
}

fn track_folder(file_id: Uuid, audio: usize) -> String {
    match audio {
        0 => file_id.to_string(),
        n => format!("{file_id}-a{n}"),
    }
}

/// T20: how many video remuxes may run at once. Each is a stream copy
/// of the whole file, so the limit is the disks' (the source's and the
/// cache's), not the CPU's. A household watches a handful of streams
/// at a time; a fourth remux started at once waits for a slot.
pub const MAX_REMUXES: usize = 3;

/// T12: a running video remux nobody has asked about for this long is
/// stopped when another waits for its slot. A player asks for the
/// next segment every few seconds, and buffers a few minutes at most.
pub const REMUX_ABANDONED: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// T30 (D71): a cache job's ffmpeg that reports no progress for this
/// long is stopped, and the job fails. FFmpeg reports twice a second; a
/// slow mount that answers late still moves within two minutes, and one
/// that stopped answering holds a slot no longer than that.
pub const REMUX_STALL: std::time::Duration = std::time::Duration::from_secs(120);

/// The remux recipe's version, part of every remux stamp: changing the
/// arguments below makes every kept remux again. `remux-2` is T20's
/// (an event playlist, served while it grows; HEVC tagged `hvc1`).
const REMUX_RECIPE: &str = "remux-2";

/// The recipe of a remux whose sound is converted (T22): T20's, with
/// the sound as stereo AAC ([`AAC_SOUND`]).
const REMUX_AAC_RECIPE: &str = "remux-aac-1";

/// T22: how a remux converts the sound: AAC-LC, stereo ("stereo first";
/// a 5.1 rendition is STREAMING.md §5 item 9's later option), 48 kHz,
/// 192 kb/s. Every browser decodes it. A 5.1 or 7.1 source is mixed
/// down by ffmpeg's default matrix, and a 96 kHz one resampled.
const AAC_SOUND: [&str; 8] = ["-c:a", "aac", "-ac", "2", "-ar", "48000", "-b:a", "192k"];

/// What a remux was made from (T20): the recipe and the source's size
/// and mtime, so a file changed in place is remuxed again and a failed
/// remux is tried again once its file changes. `audio` is the sound it
/// carries, by its place among the file's audio streams (T2, review
/// M1). The first adds nothing, so copies made before T2 are kept;
/// another adds `:a<place>`.
pub fn remux_stamp(
    sound: RemuxSound,
    size_bytes: i64,
    mtime: DateTime<Utc>,
    audio: usize,
) -> String {
    let stamp = format!(
        "{}:{size_bytes}:{}",
        sound.recipe(),
        mtime.timestamp_micros()
    );
    match audio {
        0 => stamp,
        n => format!("{stamp}:a{n}"),
    }
}

/// The ffmpeg arguments for a file's remux: its first video stream, and
/// the audio stream at place `audio` among its audio streams, copied
/// into fMP4 HLS (subtitles travel as separate WebVTT tracks, and the
/// HLS muxer rejects copied subtitle streams).
///
/// - **The sound is the profile's language** (T2, review M1:
///   [`parlour_playback::pick_audio`]). The first stream is optional,
///   for a file with no sound; a later one is there, as the catalog
///   recorded it.
/// - **An event playlist** (T20). ffmpeg rewrites it after every
///   segment and adds `#EXT-X-ENDLIST` at the end, so a player can start
///   once the first segments exist rather than after the whole copy.
///   `temp_file` writes each segment and each version of the playlist
///   under a temporary name and renames it when complete, so nothing is
///   read half-written.
/// - **HEVC is tagged `hvc1`** (review M4). Otherwise ffmpeg writes
///   `hev1` for HEVC copied out of MKV, which Apple's players refuse.
/// - **The sound is copied, or converted to AAC** (T22, [`AAC_SOUND`])
///   when the client can't decode it. The video is always copied.
pub fn remux_args(
    src: &str,
    video_codec: Option<&str>,
    sound: RemuxSound,
    audio: usize,
) -> Vec<String> {
    let mut args = remux_streams(src, video_codec, sound, audio);
    args.extend(
        [
            "-f",
            "hls",
            "-hls_time",
            "6",
            "-hls_segment_type",
            "fmp4",
            "-hls_fmp4_init_filename",
            "init.mp4",
            "-hls_segment_filename",
            "seg-%05d.m4s",
            "-hls_playlist_type",
            "event",
            "-hls_flags",
            "temp_file",
            REMUX_PLAYLIST,
        ]
        .map(str::to_string),
    );
    args
}

/// A remux's input and streams: what it reads, copies and converts.
fn remux_streams(
    src: &str,
    video_codec: Option<&str>,
    sound: RemuxSound,
    audio: usize,
) -> Vec<String> {
    let audio_map = match audio {
        0 => "0:a:0?".to_string(),
        n => format!("0:a:{n}"),
    };
    let mut args: Vec<&str> = vec![
        "-y", "-v", "error", "-i", src, "-map", "0:v:0", "-map", &audio_map,
    ];
    match sound {
        RemuxSound::Copy => args.extend(["-c", "copy"]),
        RemuxSound::Aac => {
            args.extend(["-c:v", "copy"]);
            args.extend(AAC_SOUND);
        }
    }
    if video_codec.is_some_and(|c| c.eq_ignore_ascii_case("hevc")) {
        args.extend(["-tag:v", "hvc1"]);
    }
    args.into_iter().map(str::to_string).collect()
}

/// The recipe of a download's copy (D141), as [`REMUX_RECIPE`].
const DOWNLOAD_RECIPE: &str = "download-1";
const DOWNLOAD_FILE: &str = "video.mp4";
const DOWNLOAD_PART: &str = "video.part.mp4";

/// The ffmpeg arguments for a download's copy (D141): a remux's streams
/// in one MP4 file. Its index stays at the end. It is played from the
/// phone's own disk, and moving the index makes ffmpeg read and write the
/// whole file again without reporting progress, which on a large film
/// looks like a stall ([`REMUX_STALL`]).
pub fn download_args(
    src: &str,
    video_codec: Option<&str>,
    sound: RemuxSound,
    audio: usize,
) -> Vec<String> {
    let mut args = remux_streams(src, video_codec, sound, audio);
    // A source's chapters would become a text track of their own.
    args.extend(["-map_chapters", "-1", "-f", "mp4", DOWNLOAD_PART].map(str::to_string));
    args
}

fn download_job(app: &AppState, file: &FileRow, sound: RemuxSound, audio: usize) -> CacheJob {
    let folder = match sound {
        RemuxSound::Copy => crate::cache::DOWNLOAD_DIR,
        RemuxSound::Aac => crate::cache::DOWNLOAD_AAC_DIR,
    };
    CacheJob {
        dir: app
            .playback
            .cache_dir
            .join(folder)
            .join(track_folder(file.id, audio)),
        stamp: format!(
            "{DOWNLOAD_RECIPE}:{}",
            remux_stamp(sound, file.size_bytes, file.mtime, audio)
        ),
        args: download_args(&file.path, file.video_codec.as_deref(), sound, audio),
        publish: Some((DOWNLOAD_PART, DOWNLOAD_FILE)),
        slots: Some(app.playback.download_slot.clone()),
        fresh: true,
        reserve: u64::try_from(file.size_bytes).unwrap_or(0),
        yields: false,
        fallback: None,
    }
}

/// The recipe of a download whose picture is converted (D146), as
/// [`REMUX_RECIPE`]. The encoder isn't part of it: a copy stays good when
/// the server gets another card.
const CONVERT_RECIPE: &str = "download-h264-1";

/// A download's conversion. `args` and `fallback` as [`CacheJob`] has
/// them; empty to only find what was made.
fn convert_job(
    app: &AppState,
    file: &FileRow,
    audio: usize,
    args: Vec<String>,
    fallback: Option<Vec<String>>,
    reserve: u64,
) -> CacheJob {
    let source = remux_stamp(RemuxSound::Aac, file.size_bytes, file.mtime, audio);
    CacheJob {
        dir: app
            .playback
            .cache_dir
            .join(crate::cache::DOWNLOAD_H264_DIR)
            .join(track_folder(file.id, audio)),
        stamp: format!("{CONVERT_RECIPE}:{source}"),
        args,
        publish: Some((DOWNLOAD_PART, DOWNLOAD_FILE)),
        slots: Some(app.playback.convert_slot.clone()),
        fresh: true,
        reserve,
        yields: true,
        fallback,
    }
}

/// How a phone gets a video (D141).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// The library's own file.
    Original,
    /// A copy with the same picture, and its sound as this says.
    Copy(RemuxSound),
    /// A copy with the picture converted (D146).
    Convert,
}

/// What a phone fetches to keep a video (D141).
pub(crate) enum VideoFile {
    /// Where it is, its size, and whether it is a copy.
    Ready(PathBuf, i64, bool),
    /// Its copy is being made.
    Making,
    Failed,
    NoRoom,
    /// This server can't convert its picture (D146).
    Impossible,
}

impl VideoSource {
    pub(crate) fn file_id(&self) -> Uuid {
        self.file.id
    }

    pub(crate) fn path(&self) -> &str {
        &self.file.path
    }

    /// This video converted for a phone (D146): H.264 within
    /// [`crate::offline::MAX_DOWNLOAD_KBPS`], which is 720p at most, and
    /// stereo AAC, made as a stream of that size is. A card that fails is
    /// followed by the CPU. `None` when this server can't.
    fn conversion(&self, app: &AppState) -> Option<CacheJob> {
        use parlour_transcode::{hls, BackendKind};
        let source = parlour_transcode::SourceFacts {
            codec: self.video_facts.as_ref().and_then(|v| v.codec.clone()),
            bit_depth: self.video_facts.as_ref().and_then(|v| v.bit_depth),
            rotation: self.video_facts.as_ref().and_then(|v| v.rotation),
        };
        let args = |kind: BackendKind| {
            let mapper = app.transcoding.tonemapper(kind);
            // Planned as with a subtitle to draw in: that converts the
            // picture whatever the device plays.
            let video = parlour_playback::plan(
                &self.facts,
                &DeviceCaps::table(ClientKind::Web),
                Some(parlour_playback::Encoder {
                    name: kind.name(),
                    ladder: &parlour_core::ladder::H264_V1,
                    rungs: usize::MAX,
                }),
                None,
                true,
                mapper.is_some(),
            )
            .video?
            .ok()?;
            let limit = crate::offline::MAX_DOWNLOAD_KBPS;
            let rung = hls::rungs_out(&video.ladder, self.facts.frame_rate)
                .into_iter()
                .rfind(|r| i64::from(r.max_kbps + video.ladder.audio.kbps) <= limit)?;
            let kbps = u64::from(rung.max_kbps + video.ladder.audio.kbps);
            let out = hls::Output {
                rungs: vec![rung],
                start: 0,
                audio: self.audio_place.map(|i| (video.ladder.audio, i)),
                duration_ms: u64::try_from(self.file.duration_ms?).ok()?,
                burn: None,
                tonemap: parlour_playback::hdr_transfer(&self.facts)
                    .zip(mapper)
                    .map(|(transfer, mapper)| hls::ToneMap { transfer, mapper }),
            };
            let job = parlour_transcode::Job {
                src: &self.file.path,
                out: &out,
                start_segment: 0,
                run: 0,
                source: &source,
            };
            let args = parlour_transcode::backend(kind)?.file_args(&job, DOWNLOAD_PART);
            Some((args, kbps * out.duration_ms / 8))
        };
        let kind = app.transcoding.preferred()?;
        let (first, reserve) = args(kind)?;
        let spare = (kind != BackendKind::Software && app.transcoding.software_works())
            .then(|| args(BackendKind::Software))
            .flatten();
        Some(convert_job(
            app,
            &self.file,
            self.audio_place.unwrap_or(0),
            first,
            spare.map(|(args, _)| args),
            reserve,
        ))
    }

    /// The original, or the copy, which is started when it isn't there.
    pub(crate) fn download(&self, app: &AppState, delivery: Delivery) -> VideoFile {
        let job = match delivery {
            Delivery::Original => {
                return VideoFile::Ready(self.file.path.clone().into(), self.file.size_bytes, false)
            }
            Delivery::Copy(sound) => {
                download_job(app, &self.file, sound, self.audio_place.unwrap_or(0))
            }
            // Just started, the server is still testing its encoders.
            Delivery::Convert if app.transcoding.last().is_none() => return VideoFile::Making,
            Delivery::Convert => match self.conversion(app) {
                Some(job) => job,
                None => return VideoFile::Impossible,
            },
        };
        let dir = job.dir.clone();
        match copy_state(app, &job, DOWNLOAD_FILE) {
            CopyState::Ready(path) => match std::fs::metadata(&path) {
                Ok(m) => VideoFile::Ready(path, m.len() as i64, true),
                Err(_) => VideoFile::Making,
            },
            CopyState::Running => VideoFile::Making,
            CopyState::Failed => VideoFile::Failed,
            // Said once; asked again, it is tried again.
            CopyState::NoRoom => {
                forget_no_room(app, &dir);
                VideoFile::NoRoom
            }
            CopyState::NotStarted => {
                ensure_job(app, job);
                VideoFile::Making
            }
        }
    }

    /// Whether a phone can fetch the captions inside this video without a
    /// wait (D175). Until then they are being taken out, also while the
    /// phone is away. Those that can't be read keep nobody waiting.
    pub(crate) async fn captions_ready(&self, app: &AppState) -> Result<bool, AppError> {
        let turn = app.playback.caption_turn(self.file.id);
        let mut held = turn.lock().await;
        let run = match held.as_ref().map(|run| (run.state(), run)) {
            Some((Taking::Running, run)) => run.clone(),
            before => {
                let tracks = uncopied(app, self.file.id).await?;
                let failed = before.filter(|(state, _)| matches!(state, Taking::Failed(_)));
                let tried = |id: &Uuid| failed.is_some_and(|(_, run)| run.parts.contains_key(id));
                if tracks.iter().all(|(id, _)| tried(id)) {
                    return Ok(true);
                }
                let input = vec!["-i".into(), self.file.path.clone()];
                take_captions(app, input, &tracks)?
            }
        };
        *held = Some(run.clone());
        drop(held);
        // Goes on when the request ends, because the run stops once nobody
        // waits for it.
        let mut state = run.state.subscribe();
        let ended = tokio::spawn(async move {
            let _ = state.wait_for(|s| *s != Taking::Running).await;
        });
        Ok(tokio::time::timeout(CAPTIONS_PING, ended).await.is_ok())
    }

    /// The copy's address, without its token.
    pub(crate) fn download_url(&self, delivery: Delivery) -> String {
        let id = self.file.id;
        let name = match delivery {
            Delivery::Original => return format!("/api/v1/stream/{id}?"),
            Delivery::Copy(RemuxSound::Copy) => "download.mp4",
            Delivery::Copy(RemuxSound::Aac) => "download-aac.mp4",
            Delivery::Convert => "download-h264.mp4",
        };
        let audio = self.audio_place.unwrap_or(0);
        format!("/api/v1/stream/{id}/{name}?audio={audio}&")
    }

    /// What the player needs beside the file when the server is out of
    /// reach.
    pub(crate) async fn offline(
        &self,
        app: &AppState,
        profile_id: Uuid,
        token: &str,
        copy: bool,
    ) -> Result<OfflineVideo, AppError> {
        let (_, all, default_subtitle_id) =
            load_subtitles(app, self.file.id, &self.profile, token).await?;
        let (subtitles, pictures): (Vec<_>, Vec<_>) = all.into_iter().partition(|t| t.text);
        Ok(OfflineVideo {
            audio_stream_index: self.audio_place.map(|i| self.audio[i].stream_index),
            audio_streams: match self.audio_place {
                Some(i) if copy => vec![self.audio[i].clone()],
                _ => self.audio.clone(),
            },
            default_subtitle_id: default_subtitle_id
                .filter(|id| subtitles.iter().any(|t| t.id == *id)),
            subtitles,
            picture_subtitles_left_out: pictures.len(),
            segments: load_segments(app, &self.file).await?,
            segment_skip: self.profile.segment_skip.clone(),
            next_episode: crate::discover::next_episode(&app.pool, profile_id, self.file.item_id)
                .await?,
            autoplay_next: self.profile.autoplay_next,
        })
    }
}

/// playback-info's answers that a kept video needs too (D141).
#[derive(Serialize)]
pub(crate) struct OfflineVideo {
    /// The sound the original should play. A copy carries only this one.
    audio_stream_index: Option<i32>,
    /// The sounds in the file, in its order.
    audio_streams: Vec<AudioDto>,
    /// The text tracks. Picture tracks aren't kept, only counted.
    subtitles: Vec<SubtitleDto>,
    default_subtitle_id: Option<Uuid>,
    picture_subtitles_left_out: usize,
    segments: Vec<SegmentDto>,
    segment_skip: String,
    next_episode: Option<crate::discover::NextUpDto>,
    autoplay_next: bool,
}

/// `GET /api/v1/stream/{file_id}/download.mp4`: a download's copy, with
/// Range. Only the manifest starts one, so until it is there this is 404.
async fn stream_download(
    State(app): State<AppState>,
    headers: HeaderMap,
    user: MaybeUser,
    Path(file_id): Path<Uuid>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    serve_download(app, headers, user, file_id, q, Some(RemuxSound::Copy)).await
}

/// `GET /api/v1/stream/{file_id}/download-aac.mp4`: the same, with the
/// sound converted to AAC.
async fn stream_download_aac(
    State(app): State<AppState>,
    headers: HeaderMap,
    user: MaybeUser,
    Path(file_id): Path<Uuid>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    serve_download(app, headers, user, file_id, q, Some(RemuxSound::Aac)).await
}

/// `GET /api/v1/stream/{file_id}/download-h264.mp4`: the same, with the
/// picture converted (D146).
async fn stream_download_h264(
    State(app): State<AppState>,
    headers: HeaderMap,
    user: MaybeUser,
    Path(file_id): Path<Uuid>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    serve_download(app, headers, user, file_id, q, None).await
}

/// A download's copy with its sound as `sound` says, or the converted one.
async fn serve_download(
    app: AppState,
    headers: HeaderMap,
    user: MaybeUser,
    file_id: Uuid,
    q: TokenQuery,
    sound: Option<RemuxSound>,
) -> Result<Response, AppError> {
    authorise_media(&app, file_id, q.token.as_deref(), user.0.as_ref()).await?;
    let file = load_file(&app, file_id).await?;
    let audio = q.audio.unwrap_or(0);
    let job = match sound {
        Some(sound) => download_job(&app, &file, sound, audio),
        None => convert_job(&app, &file, audio, Vec::new(), None, 0),
    };
    let gone = || AppError::NotFound("file".into());
    let CopyState::Ready(path) = copy_state(&app, &job, DOWNLOAD_FILE) else {
        return Err(gone());
    };
    let size = tokio::fs::metadata(&path).await.map_err(|_| gone())?.len();
    serve_range(
        path.to_str().ok_or_else(gone)?,
        size as i64,
        &headers,
        "video/mp4",
    )
    .await
}

/// The remux's playlist, as ffmpeg writes it and the player asks for it.
const REMUX_PLAYLIST: &str = "playlist.m3u8";

/// The remux of `file` with its sound as `sound` says, carrying the
/// audio stream at place `audio` (T2), in that stream's own folder.
fn remux_job(app: &AppState, file: &FileRow, sound: RemuxSound, audio: usize) -> CacheJob {
    CacheJob {
        dir: remux_dir(app, file.id, sound, audio),
        stamp: remux_stamp(sound, file.size_bytes, file.mtime, audio),
        args: remux_args(&file.path, file.video_codec.as_deref(), sound, audio),
        publish: None,
        slots: Some(app.playback.remux_slots.clone()),
        fresh: true,
        // A stream copy is about the size of its file, and smaller with
        // its sound as AAC.
        reserve: u64::try_from(file.size_bytes).unwrap_or(0),
        yields: false,
        fallback: None,
    }
}

/// A remux playlist as served: with `#EXT-X-START:TIME-OFFSET=0` after
/// the header, so a player starts at the beginning. A playlist that is
/// still growing has no `#EXT-X-ENDLIST`, and players start one of those
/// near its end, as they would a live stream.
pub fn playlist_from_start(playlist: &str) -> String {
    if playlist.contains("#EXT-X-START:") {
        return playlist.to_string();
    }
    match playlist.split_once('\n') {
        Some((first, rest)) if first.trim_end() == "#EXTM3U" => {
            format!("{first}\n#EXT-X-START:TIME-OFFSET=0\n{rest}")
        }
        _ => playlist.to_string(),
    }
}

/// A playlist as served to a token holder: every address in it, segment
/// lines and `URI="…"` attributes, carries the token. A player resolves
/// a relative address without the playlist's own query, so a player
/// with no session cookie (the phone apps) was refused everything after
/// the first playlist.
pub(crate) fn tokened_playlist(playlist: &str, token: Option<&str>) -> String {
    // Only a token's own characters are echoed into the playlist.
    let Some(token) = token.filter(|t| {
        t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    }) else {
        return playlist.to_string();
    };
    with_query(playlist, &format!("token={token}"))
}

/// The playlist with `query` added to every address in it.
fn with_query(playlist: &str, query: &str) -> String {
    let tag = |uri: &str| {
        let join = if uri.contains('?') { '&' } else { '?' };
        format!("{uri}{join}{query}")
    };
    let mut out = String::with_capacity(playlist.len() + 256);
    for line in playlist.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            out.push_str(&tag(trimmed));
        } else if let Some((uri, tail)) = line
            .split_once("URI=\"")
            .and_then(|(head, rest)| Some((head, rest.split_once('"')?)))
            .map(|(head, (uri, tail))| (format!("{head}URI=\"{}\"", tag(uri)), tail))
        {
            out.push_str(&uri);
            out.push_str(tail);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// The playlist ffmpeg has written so far, once it lists a segment.
async fn remux_playlist(dir: &std::path::Path) -> Option<String> {
    let text = tokio::fs::read_to_string(dir.join(REMUX_PLAYLIST))
        .await
        .ok()?;
    (text.starts_with("#EXTM3U") && text.contains("#EXTINF")).then_some(text)
}

/// 503 with `Retry-After` while a remux has nothing to serve yet. The
/// JSON says whether it is waiting for a slot (`remux_queued`) or
/// writing its first segments (`remux_running`), so a player can say.
fn remux_not_yet(queued: bool) -> Response {
    let (code, message) = if queued {
        (
            "remux_queued",
            "waiting for another video to finish preparing",
        )
    } else {
        ("remux_running", "preparing the stream")
    };
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "2")],
        Json(serde_json::json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

/// `GET /api/v1/stream/{file_id}/hls/{asset}` — a remux (P3): its
/// playlist, its init segment and its media segments.
///
/// T20: the playlist request is the one that starts the remux (if
/// playback-info hasn't), and it is served as soon as ffmpeg has listed
/// a segment, growing until it ends with `#EXT-X-ENDLIST`. Until then
/// the answer is 503 with `Retry-After`. A remux that failed answers
/// `conversion_failed` until its file changes, and is not started again
/// on every poll. Segments are only ever read: the playlist that listed
/// them came first.
async fn stream_hls(
    State(app): State<AppState>,
    headers: HeaderMap,
    user: MaybeUser,
    Path((file_id, asset)): Path<(Uuid, String)>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    serve_remux(app, headers, user, file_id, asset, q, RemuxSound::Copy).await
}

/// `GET /api/v1/stream/{file_id}/hls-aac/{asset}` — T22: the same, for
/// the remux whose sound is converted to AAC, made and kept apart from
/// the plain one.
async fn stream_hls_aac(
    State(app): State<AppState>,
    headers: HeaderMap,
    user: MaybeUser,
    Path((file_id, asset)): Path<(Uuid, String)>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    serve_remux(app, headers, user, file_id, asset, q, RemuxSound::Aac).await
}

async fn serve_remux(
    app: AppState,
    headers: HeaderMap,
    user: MaybeUser,
    file_id: Uuid,
    asset: String,
    q: TokenQuery,
    sound: RemuxSound,
) -> Result<Response, AppError> {
    authorise_media(&app, file_id, q.token.as_deref(), user.0.as_ref()).await?;
    if asset.contains('/') || asset.contains('\\') || asset.starts_with('.') {
        return Err(AppError::NotFound("not found".into()));
    }
    let audio = q.audio.unwrap_or(0);
    let dir = remux_dir(&app, file_id, sound, audio);
    if asset != REMUX_PLAYLIST {
        // T13 (R7): streamed from disk with `Range`, never read whole.
        let file = dir.join(&asset);
        let size = tokio::fs::metadata(&file)
            .await
            .map_err(|_| AppError::NotFound("file".into()))?
            .len();
        // T21: a remux being watched is in use, segment by segment (the
        // player stops asking for a finished playlist).
        crate::cache::touch(&app, &dir);
        app.playback.remux_asked(&dir);
        let content_type = if asset.ends_with(".m4s") {
            "video/iso.segment"
        } else {
            "video/mp4"
        };
        // Not marked immutable, unlike a ladder's: a remux made again (a
        // changed file) reuses the names.
        return serve_range(
            file.to_str()
                .ok_or_else(|| AppError::NotFound("file".into()))?,
            i64::try_from(size).unwrap_or(i64::MAX),
            &headers,
            content_type,
        )
        .await;
    }

    let file = load_file(&app, file_id).await?;
    // T2: a place the file has, or a request made by hand would start a
    // copy that can only fail.
    if audio > 0 {
        let (streams,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM media_streams WHERE file_id = $1 AND kind = 'audio'",
        )
        .bind(file_id)
        .fetch_one(&app.pool)
        .await
        .map_err(AppError::from)?;
        if i64::try_from(audio).map_or(true, |a| a >= streams) {
            return Err(AppError::NotFound("audio stream".into()));
        }
    }
    let job = remux_job(&app, &file, sound, audio);
    let stamp = job.stamp.clone();
    app.playback.remux_asked(&dir);
    ensure_job(&app, job);
    let text = match job_status(&app, &dir, &stamp) {
        RemuxStatus::Ready => remux_playlist(&dir).await,
        RemuxStatus::Failed(_) => {
            return Err(AppError::ConversionFailed(
                "this video could not be prepared for the browser".into(),
            ))
        }
        RemuxStatus::NoRoom => {
            return Err(AppError::NoRoom(
                "there isn't enough free space on the server to prepare this video".into(),
            ))
        }
        RemuxStatus::Queued => return Ok(remux_not_yet(true)),
        // The folder may still hold an older copy's playlist.
        RemuxStatus::Starting => return Ok(remux_not_yet(false)),
        RemuxStatus::Running => {
            // Only a run for this source: an older one, still copying a
            // file since changed, writes a playlist that isn't this one.
            let current = matches!(
                app.playback.remux.lock().unwrap().get(&dir),
                Some((s, RemuxStatus::Running)) if *s == stamp
            );
            if !current {
                return Ok(remux_not_yet(false));
            }
            match remux_playlist(&dir).await {
                Some(text) => Some(text),
                None => return Ok(remux_not_yet(false)),
            }
        }
    };
    let text = text.ok_or_else(|| AppError::NotFound("file".into()))?;
    crate::cache::touch(&app, &dir);
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
            // A growing playlist must be asked for again, not reused.
            (header::CACHE_CONTROL, "no-cache"),
        ],
        // The track goes on every address, with or without a token.
        match audio {
            0 => tokened_playlist(&playlist_from_start(&text), q.token.as_deref()),
            n => tokened_playlist(
                &with_query(&playlist_from_start(&text), &format!("audio={n}")),
                q.token.as_deref(),
            ),
        },
    )
        .into_response())
}

// ---------------------------------------------------------------------
// AB10: the AAC fallback for a book track a client profile can't play

/// The recipe's version, part of every stamp: changing the arguments
/// below makes every kept copy again.
const AUDIO_FALLBACK_RECIPE: &str = "aac-1";
/// The served copy, and the name ffmpeg writes it under first.
const AUDIO_FALLBACK_FILE: &str = "audio.m4a";
const AUDIO_FALLBACK_PART: &str = "audio.part.m4a";
/// AAC bit rate per channel; mono books stay mono, more than two
/// channels are folded to stereo.
const AUDIO_FALLBACK_KBPS_PER_CHANNEL: i32 = 64;
/// ...and for a song (D147).
const MUSIC_KBPS_PER_CHANNEL: i32 = 128;

/// The ffmpeg arguments that turn `src`'s first audio stream into an
/// AAC-in-MP4 file with its index at the front (`+faststart`), so a
/// player seeks it by byte range from the first request. `copy` keeps
/// AAC as it is (only the container was the problem). Pictures, tags
/// and chapters are dropped: the book's chapters and cover come from
/// the catalog, not the stream.
pub fn audio_fallback_args(
    src: &str,
    copy: bool,
    channels: Option<i32>,
    music: bool,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "-y",
        "-v",
        "error",
        "-i",
        src,
        "-map",
        "0:a:0",
        "-vn",
        "-sn",
        "-dn",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
    ]
    .iter()
    .map(|a| a.to_string())
    .collect();
    if copy {
        args.extend(["-c:a".into(), "copy".into()]);
    } else {
        let channels = channels.filter(|c| *c > 0).unwrap_or(2);
        let out_channels = channels.min(2);
        args.extend(["-c:a".into(), "aac".into()]);
        if !music {
            // ffmpeg's faster AAC coder: ~1.5x the default's speed for
            // speech that doesn't need the slower search.
            args.extend(["-aac_coder".into(), "fast".into()]);
        }
        let per_channel = if music {
            MUSIC_KBPS_PER_CHANNEL
        } else {
            AUDIO_FALLBACK_KBPS_PER_CHANNEL
        };
        args.extend(["-b:a".into(), format!("{}k", per_channel * out_channels)]);
        if channels > 2 {
            args.extend(["-ac".into(), "2".into()]);
        }
    }
    args.extend([
        "-movflags".into(),
        "+faststart".into(),
        "-f".into(),
        "mp4".into(),
        AUDIO_FALLBACK_PART.into(),
    ]);
    args
}

/// What the stamp says a copy was made from: the recipe, and the
/// source's size and modification time as the last scan saw them.
pub fn audio_fallback_stamp(size_bytes: i64, mtime: DateTime<Utc>) -> String {
    format!(
        "{AUDIO_FALLBACK_RECIPE}:{size_bytes}:{}",
        mtime.timestamp_micros()
    )
}

#[derive(FromRow)]
pub(crate) struct AudioSource {
    id: Uuid,
    path: String,
    size_bytes: i64,
    mtime: DateTime<Utc>,
    codec: Option<String>,
    channels: Option<i32>,
    music: bool,
}

/// An available book track or song (the fallback is for audio items only: a
/// video file's sound is never converted this way).
pub(crate) async fn load_audio_source(
    app: &AppState,
    file_id: Uuid,
) -> Result<AudioSource, AppError> {
    sqlx::query_as::<_, AudioSource>(
        "SELECT f.id, f.path, f.size_bytes, f.mtime,
                s.codec, s.channels, i.kind = 'track' AS music
         FROM media_files f
         JOIN media_items i ON i.id = f.item_id
         LEFT JOIN LATERAL (
             SELECT codec, channels FROM media_streams
             WHERE file_id = f.id AND kind = 'audio'
             ORDER BY is_default DESC, stream_index LIMIT 1
         ) s ON true
         WHERE f.id = $1 AND f.available AND i.kind IN ('audiobook', 'track')",
    )
    .bind(file_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such audio track".into()))
}

fn audio_fallback_dir(app: &AppState, file_id: Uuid) -> PathBuf {
    app.playback
        .cache_dir
        .join("audio-aac")
        .join(file_id.to_string())
}

fn audio_fallback_job(app: &AppState, src: &AudioSource) -> CacheJob {
    let copy = src
        .codec
        .as_deref()
        .is_some_and(|c| c.eq_ignore_ascii_case(parlour_playback::FALLBACK_AUDIO_CODEC));
    CacheJob {
        dir: audio_fallback_dir(app, src.id),
        stamp: audio_fallback_stamp(src.size_bytes, src.mtime),
        args: audio_fallback_args(&src.path, copy, src.channels, src.music),
        publish: Some((AUDIO_FALLBACK_PART, AUDIO_FALLBACK_FILE)),
        slots: None,
        fresh: false,
        reserve: 0,
        yields: false,
        fallback: None,
    }
}

/// POD5: a downloaded podcast episode as a fallback source (AB10's
/// treatment, widened). Its stamp is the file's size and the time it
/// was downloaded, so a re-download after retention makes a new copy.
/// The episode's channel count isn't kept, so the copy keeps the
/// source's (AAC at 128 kb/s). `None` when the episode has no file.
pub(crate) async fn load_episode_audio_source(
    app: &AppState,
    episode_id: Uuid,
) -> Result<Option<AudioSource>, AppError> {
    sqlx::query_as::<_, AudioSource>(
        "SELECT id, file_path AS path, COALESCE(file_size_bytes, 0) AS size_bytes,
                downloaded_at AS mtime, file_codec AS codec, NULL::integer AS channels,
                false AS music
         FROM podcast_episodes
         WHERE id = $1 AND file_path IS NOT NULL AND downloaded_at IS NOT NULL",
    )
    .bind(episode_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)
}

/// Start making a track's AAC copy now, so it is ready (or nearly) by
/// the time the player asks: the book detail does this for the track a
/// profile will resume in, as playback-info starts a video's remux.
pub(crate) async fn prepare_audio_fallback(app: &AppState, file_id: Uuid) {
    if let Ok(src) = load_audio_source(app, file_id).await {
        prepare_audio_fallback_for(app, &src);
    }
}

/// Start making the AAC copy of a source already loaded (POD5's
/// episodes use this).
pub(crate) fn prepare_audio_fallback_for(app: &AppState, src: &AudioSource) {
    let job = audio_fallback_job(app, src);
    ensure_job(app, job);
}

/// CL5: where a copy stands, asked without starting it
/// (the download manifests start only a few at a time).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CopyState {
    /// Made from the source as it is now; where the copy is.
    Ready(PathBuf),
    /// An ffmpeg is at work in its folder (perhaps still on a copy of
    /// the source before it changed: the next start makes the new one).
    Running,
    /// Failed for the source as it is now; not retried until the source
    /// changes or the server restarts (AB10).
    Failed,
    /// It didn't fit on the cache's disk. An audio copy makes no room
    /// first, so this is a video's.
    NoRoom,
    NotStarted,
}

pub(crate) fn audio_copy(app: &AppState, src: &AudioSource) -> CopyState {
    copy_state(app, &audio_fallback_job(app, src), AUDIO_FALLBACK_FILE)
}

fn copy_state(app: &AppState, job: &CacheJob, file: &str) -> CopyState {
    if std::fs::read_to_string(job.dir.join(".ready")).is_ok_and(|s| s == job.stamp) {
        // T21: a manifest that offers the copy is about to have it
        // downloaded.
        crate::cache::touch(app, &job.dir);
        return CopyState::Ready(job.dir.join(file));
    }
    match app.playback.remux.lock().unwrap().get(&job.dir) {
        Some((_, RemuxStatus::Queued | RemuxStatus::Starting | RemuxStatus::Running)) => {
            CopyState::Running
        }
        Some((stamp, RemuxStatus::Failed(_))) if *stamp == job.stamp => CopyState::Failed,
        Some((stamp, RemuxStatus::NoRoom)) if *stamp == job.stamp => CopyState::NoRoom,
        // As `ensure_job` reads it: anything else (nothing in this run,
        // or a record for an older source) means a new copy is due.
        _ => CopyState::NotStarted,
    }
}

/// `GET /api/v1/stream/{file_id}/aac.m4a` — a book track as AAC in
/// MP4, with Range, authorised like the file itself (the same stream
/// token, so an admin stop revokes both). Made once and kept; until
/// it is ready the answer is 503 with `Retry-After`, as the video
/// remux's playlist is.
async fn stream_aac(
    State(app): State<AppState>,
    headers: HeaderMap,
    user: MaybeUser,
    Path(file_id): Path<Uuid>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    authorise_media(&app, file_id, q.token.as_deref(), user.0.as_ref()).await?;
    let src = load_audio_source(&app, file_id).await?;
    serve_audio_fallback(&app, &headers, &src).await
}

/// Serve a source's AAC copy with Range once it is made; 503 with
/// `Retry-After` until then. The caller has authorised the request.
pub(crate) async fn serve_audio_fallback(
    app: &AppState,
    headers: &HeaderMap,
    src: &AudioSource,
) -> Result<Response, AppError> {
    let job = audio_fallback_job(app, src);
    let (dir, stamp) = (job.dir.clone(), job.stamp.clone());
    ensure_job(app, job);
    match job_status(app, &dir, &stamp) {
        RemuxStatus::Ready => {}
        RemuxStatus::Failed(_) => {
            // CL6 reading 5: its own code, as the manifest's reason.
            return Err(AppError::ConversionFailed(
                "this file could not be converted to AAC".into(),
            ));
        }
        // T21: an audio copy makes no room first, so this doesn't happen
        // today; answered as the remux would be.
        RemuxStatus::NoRoom => {
            return Err(AppError::NoRoom(
                "there isn't enough free space on the server to convert this file".into(),
            ));
        }
        RemuxStatus::Queued | RemuxStatus::Starting | RemuxStatus::Running => {
            return Ok((
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::RETRY_AFTER, "2")],
                "converting to AAC",
            )
                .into_response());
        }
    }
    let out = dir.join(AUDIO_FALLBACK_FILE);
    let size = tokio::fs::metadata(&out)
        .await
        .map_err(|_| AppError::NotFound("file".into()))?
        .len();
    crate::cache::touch(app, &dir);
    serve_range(
        out.to_str().unwrap_or_default(),
        size as i64,
        headers,
        "audio/mp4",
    )
    .await
}

// ---------------------------------------------------------------------
// P4/P8: reporting + session registry

#[derive(Deserialize)]
struct ReportBody {
    transcode_id: Option<Uuid>,
    /// The item played. POD5: absent when `episode_id` names a podcast
    /// episode instead (the handlers then put the episode's id here).
    #[serde(default)]
    item_id: Uuid,
    /// POD5: the podcast episode listened to, instead of `item_id`.
    episode_id: Option<Uuid>,
    /// LTV6: the live channel watched, instead of `item_id`.
    channel_id: Option<Uuid>,
    file_id: Option<Uuid>,
    position_ms: Option<i64>,
    /// D173, videos only: false when the player still stands where it last
    /// reported. The saved place then stays as it is: another device may
    /// have moved on since.
    moved: Option<bool>,
    duration_ms: Option<i64>,
    /// The id `start` returned. Optional: without it the session
    /// is matched by profile + item.
    session_id: Option<Uuid>,
    /// Display-only self-description (start report).
    client_name: Option<String>,
    client_version: Option<String>,
    device_name: Option<String>,
    /// AB8, audiobooks only: listening time since the previous
    /// report, as the player measured it (pauses excluded).
    listened_ms: Option<i64>,
    /// T24 (D65), a video's stopped report only: what the playback
    /// measured (`crate::qoe::Qoe`). Read field by field and never a
    /// reason to refuse the report, so any JSON is taken here.
    qoe: Option<serde_json::Value>,
}

/// Whether something plays as `profile` on this browser session or device
/// (D173).
pub(crate) fn plays_as(state: &PlaybackState, credential: Credential, profile: Uuid) -> bool {
    let now = Utc::now();
    state.sessions.lock().unwrap().values().any(|s| {
        s.credential == credential
            && s.profile_id == profile
            && !s.stopped
            && (now - s.last_seen).num_seconds() <= SESSION_FORGET_SECS
    })
}

/// Find the session a report belongs to: by id when the client
/// sent one, else this profile's live session for the item (a
/// stopped one only if nothing live matches).
fn find_session<'a>(
    sessions: &'a mut HashMap<Uuid, SessionInfo>,
    profile_id: Uuid,
    body: &ReportBody,
) -> Option<&'a mut SessionInfo> {
    let id = match body.session_id {
        Some(id) => sessions
            .get(&id)
            .filter(|s| s.profile_id == profile_id && s.item_id == body.item_id)
            .map(|_| id),
        None => {
            let mut matches: Vec<(&Uuid, &SessionInfo)> = sessions
                .iter()
                .filter(|(_, s)| s.profile_id == profile_id && s.item_id == body.item_id)
                .collect();
            matches.sort_by_key(|(_, s)| (s.stopped, std::cmp::Reverse(s.last_seen)));
            matches.first().map(|(id, _)| **id)
        }
    }?;
    sessions.get_mut(&id)
}

/// The kind of what a report is about, when the profile can reach it
/// (404 otherwise): an item's own kind, or `podcast_episode` when the
/// report names `episode_id` (POD5) — whose id then stands in
/// `body.item_id` for the rest of the report's handling.
async fn report_kind(
    app: &AppState,
    user: &AuthUser,
    profile_id: Uuid,
    body: &mut ReportBody,
) -> Result<String, AppError> {
    if let Some(channel_id) = body.channel_id {
        if (!body.item_id.is_nil() && body.item_id != channel_id) || body.episode_id.is_some() {
            return Err(AppError::BadRequest(
                "send one of item_id, episode_id or channel_id".into(),
            ));
        }
        crate::livetv_play::require_channel(app, user.is_admin, profile_id, channel_id).await?;
        body.item_id = channel_id;
        return Ok(LIVETV_CHANNEL.to_string());
    }
    if let Some(episode_id) = body.episode_id {
        if !body.item_id.is_nil() && body.item_id != episode_id {
            return Err(AppError::BadRequest(
                "send item_id or episode_id, not both".into(),
            ));
        }
        crate::podcast_api::require_episode_access(app, profile_id, episode_id).await?;
        body.item_id = episode_id;
        return Ok(PODCAST_EPISODE.to_string());
    }
    if body.item_id.is_nil() {
        return Err(AppError::BadRequest("send item_id or episode_id".into()));
    }
    require_item_access(app, profile_id, body.item_id).await
}

/// What [`report_kind`] calls a podcast episode.
const PODCAST_EPISODE: &str = "podcast_episode";
/// ...and a live channel (LTV6).
pub(crate) const LIVETV_CHANNEL: &str = "livetv_channel";

/// What a report of this kind writes (LTV6's rule is the third).
#[derive(Debug, PartialEq, Eq)]
enum ReportTarget {
    /// A video item: `user_data` (position, play count, Continue
    /// Watching) and the registry.
    Video,
    /// A book or an episode: a listening session (AB8, POD5).
    Listen(crate::listening::Target),
    /// A live channel: the registry and Activity only. No watch state.
    Live,
    /// A song (D147): the registry, and a play counted when it stops. No
    /// position, and no Activity line for each song.
    Song,
}

fn report_target(kind: &str, id: Uuid) -> ReportTarget {
    if kind == LIVETV_CHANNEL {
        return ReportTarget::Live;
    }
    if kind == "track" {
        return ReportTarget::Song;
    }
    match listen_target(kind, id) {
        Some(t) => ReportTarget::Listen(t),
        None => ReportTarget::Video,
    }
}

/// A listening session's target for a report of this kind: a book or
/// an episode (AB8, POD5); `None` for a video item.
fn listen_target(kind: &str, id: Uuid) -> Option<crate::listening::Target> {
    match kind {
        "audiobook" => Some(crate::listening::Target::Book(id)),
        PODCAST_EPISODE => Some(crate::listening::Target::Episode(id)),
        _ => None,
    }
}

/// The item's kind, when the profile can reach it; 404 otherwise.
async fn require_item_access(
    app: &AppState,
    profile_id: Uuid,
    item_id: Uuid,
) -> Result<String, AppError> {
    let kind: Option<(String,)> = sqlx::query_as(
        "SELECT i.kind FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE i.id = $1",
    )
    .bind(item_id)
    .bind(profile_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    kind.map(|(k,)| k)
        .ok_or_else(|| AppError::NotFound("not found".into()))
}

/// Whether a video left at `position` counts as watched.
pub(crate) fn watched(position: i64, duration: Option<i64>) -> bool {
    duration.is_some_and(|d| d > 0 && position * 100 >= d * 90)
}

/// Whether a song that stopped here was played (D147): half of it, or 4
/// minutes, whichever comes first.
fn song_played(body: &ReportBody) -> bool {
    let at = body.position_ms.unwrap_or(0);
    at >= 240_000 || body.duration_ms.is_some_and(|d| d > 0 && at * 2 >= d)
}

async fn count_play(app: &AppState, profile_id: Uuid, item_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO user_data (profile_id, item_id, played, last_played_at, play_count, updated_at)
         VALUES ($1, $2, true, now(), 1, now())
         ON CONFLICT (profile_id, item_id) DO UPDATE SET
            played = true, last_played_at = now(),
            play_count = user_data.play_count + 1, updated_at = now()",
    )
    .bind(profile_id)
    .bind(item_id)
    .execute(&app.pool)
    .await
    .map_err(AppError::from)?;
    Ok(())
}

async fn upsert_position(
    app: &AppState,
    profile_id: Uuid,
    body: &ReportBody,
    bump_count: bool,
) -> Result<(), AppError> {
    let mut position = body
        .position_ms
        .filter(|_| body.moved != Some(false))
        .map(|p| p.max(0));
    if position.is_none() && !bump_count {
        return Ok(());
    }
    let mut duration = body.duration_ms;
    let mut played = position.is_some_and(|p| watched(p, duration));
    let mut bump_count = bump_count;
    // D159: a part reports its own place. The film's is saved.
    let parts = match body.file_id {
        Some(file) => load_parts(&app.pool, file).await?,
        None => Vec::new(),
    };
    if let Some(at) = parts.iter().position(|p| Some(p.id) == body.file_id) {
        bump_count &= at == 0;
        if let (Some(start), Some(total)) = (parts[at].start_ms, parts[at].total_ms) {
            position = position.map(|p| p + start);
            duration = Some(total);
            played = position.is_some_and(|p| watched(p, duration));
        } else {
            played &= at + 1 == parts.len();
        }
    }
    sqlx::query(
        "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, played, last_played_at, play_count, updated_at, position_at, file_id)
         VALUES ($1, $2, COALESCE($3, 0), $4, $5, now(), $6, now(), now(),
                 (SELECT id FROM media_files WHERE id = $7 AND item_id = $2))
         ON CONFLICT (profile_id, item_id) DO UPDATE SET
            position_ms = COALESCE($3, user_data.position_ms),
            duration_ms = COALESCE(EXCLUDED.duration_ms, user_data.duration_ms),
            played = user_data.played OR EXCLUDED.played,
            last_played_at = now(),
            play_count = user_data.play_count + $6,
            updated_at = now(),
            position_at = CASE WHEN $3 IS NULL THEN user_data.position_at ELSE now() END,
            file_id = CASE WHEN $3 IS NULL THEN user_data.file_id
                           ELSE COALESCE(EXCLUDED.file_id, user_data.file_id) END",
    )
    .bind(profile_id)
    .bind(body.item_id)
    .bind(position)
    .bind(duration)
    .bind(played)
    .bind(if bump_count { 1 } else { 0 })
    .bind(body.file_id)
    .execute(&app.pool)
    .await
    .map_err(AppError::from)?;
    Ok(())
}

fn active_profile(user: &AuthUser) -> Result<Uuid, AppError> {
    user.active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))
}

/// The display-only facts about a reporting client (UI3): what it
/// said about itself, its User-Agent, and where the request came from.
fn client_and_remote(
    app: &AppState,
    body: &ReportBody,
    ip: Option<std::net::IpAddr>,
    version: Version,
    headers: &HeaderMap,
) -> (ClientInfo, RemoteInfo) {
    let header_text = |name: header::HeaderName, max: usize| {
        clean_label(headers.get(name).and_then(|v| v.to_str().ok()), max)
    };
    let client = ClientInfo {
        name: clean_label(body.client_name.as_deref(), 80),
        version: clean_label(body.client_version.as_deref(), 40),
        device: clean_label(body.device_name.as_deref(), 80),
        user_agent: header_text(header::USER_AGENT, 300),
    };
    let remote = RemoteInfo {
        ip: ip.map(|a| a.to_string()),
        // First hop only: the address the proxy says it saw.
        forwarded_for: app
            .trusted_proxies
            .is_empty()
            .then(|| header_text(header::HeaderName::from_static("x-forwarded-for"), 200))
            .flatten()
            .and_then(|v| clean_label(v.split(',').next(), 64)),
        protocol: protocol_name(version),
    };
    (client, remote)
}

pub(crate) fn remote_copies(app: &AppState, settings: crate::uplink::Uplink) -> usize {
    let cutoff = Utc::now() - chrono::Duration::seconds(SESSION_LIVE_SECS);
    app.playback
        .sessions
        .lock()
        .unwrap()
        .values()
        .filter(|s| {
            !s.stopped && s.last_seen >= cutoff && s.copy_route.is_some_and(|r| settings.charges(r))
        })
        .count()
}

async fn report_start(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    UnreadableHop(unreadable): UnreadableHop,
    version: Version,
    headers: HeaderMap,
    Json(mut body): Json<ReportBody>,
) -> Result<Json<serde_json::Value>, AppError> {
    let profile_id = active_profile(&user)?;
    let kind = report_kind(&app, &user, profile_id, &mut body).await?;
    let (client, remote) = client_and_remote(&app, &body, ip, version, &headers);
    match report_target(&kind, body.item_id) {
        ReportTarget::Listen(target) => {
            return listen_start(&app, &user, profile_id, target, body, client, remote).await
        }
        ReportTarget::Live => {
            return live_start(&app, &user, profile_id, body, client, remote).await
        }
        ReportTarget::Video => upsert_position(&app, profile_id, &body, true).await?,
        ReportTarget::Song => {}
    }
    let song = kind == "track";
    let plan = body.file_id.and_then(|file_id| {
        app.playback
            .plans
            .lock()
            .unwrap()
            .get(&(profile_id, file_id))
            .cloned()
    });
    let now = Utc::now();
    let session_id = Uuid::new_v4();
    if let Some(id) = body.transcode_id {
        crate::transcode::report(&app, user.credential, id, session_id);
    }
    {
        let mut sessions = app.playback.sessions.lock().unwrap();
        sessions.retain(|_, s| (now - s.last_seen).num_seconds() <= SESSION_FORGET_SECS);
        sessions.insert(
            session_id,
            SessionInfo {
                // A song takes too little of the uplink to share it out.
                copy_route: (body.transcode_id.is_none() && !song).then_some(crate::uplink::Route(
                    crate::client_addr::network_of(ip),
                    unreadable,
                )),
                credential: user.credential,
                profile_id,
                item_id: body.item_id,
                file_id: body.file_id,
                started_at: now,
                last_seen: now,
                position_ms: body.position_ms.unwrap_or(0),
                duration_ms: body.duration_ms.filter(|d| *d > 0),
                plan,
                client,
                remote,
                stopped: false,
                book: false,
                episode: false,
                channel: false,
            },
        );
    }
    if song {
        return Ok(Json(serde_json::json!({"session_id": session_id})));
    }
    let title = crate::activity::item_label(&app.pool, body.item_id).await;
    crate::activity::record(
        &app.pool,
        crate::activity::Entry::by_user(
            "playback.start",
            user.user_id,
            &user.username,
            format!("{} started playing {title}", user.username),
        )
        .profile(profile_id)
        .item(body.item_id)
        .detail(serde_json::json!({ "session_id": session_id })),
    )
    .await;
    Ok(Json(serde_json::json!({"session_id": session_id})))
}

async fn report_progress(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    version: Version,
    headers: HeaderMap,
    Json(mut body): Json<ReportBody>,
) -> Result<Response, AppError> {
    let profile_id = active_profile(&user)?;
    let kind = report_kind(&app, &user, profile_id, &mut body).await?;
    match report_target(&kind, body.item_id) {
        ReportTarget::Listen(target) => {
            let (client, remote) = client_and_remote(&app, &body, ip, version, &headers);
            return listen_progress(&app, &user, profile_id, target, body, client, remote).await;
        }
        // LTV6: a live session keeps its place in Now Playing; nothing
        // is written.
        ReportTarget::Live | ReportTarget::Song => {}
        ReportTarget::Video => upsert_position(&app, profile_id, &body, false).await?,
    }
    let live = kind == LIVETV_CHANNEL;
    let mut sessions = app.playback.sessions.lock().unwrap();
    if let Some(s) = find_session(&mut sessions, profile_id, &body) {
        if s.stopped {
            // The position above is still saved; the client is
            // told so it can stop instead of fighting 401s.
            return Err(AppError::Conflict(
                "this playback session was stopped by an administrator".into(),
            ));
        }
        s.last_seen = Utc::now();
        if let (Some(id), Some(playback_id)) = (body.transcode_id, body.session_id) {
            crate::transcode::report(&app, user.credential, id, playback_id);
        }
        if !live {
            s.position_ms = body.position_ms.unwrap_or(s.position_ms);
            if let Some(d) = body.duration_ms.filter(|d| *d > 0) {
                s.duration_ms = Some(d);
            }
        }
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// T24: the registry's entry for the session a report names, when it
/// is this profile's, on this item.
fn named_session(app: &AppState, profile_id: Uuid, body: &ReportBody) -> Option<SessionInfo> {
    let id = body.session_id?;
    let sessions = app.playback.sessions.lock().unwrap();
    sessions
        .get(&id)
        .filter(|s| s.profile_id == profile_id && s.item_id == body.item_id)
        .cloned()
}

/// Remove the profile's registry sessions a stopped report ends: the
/// one it names, or without a name every one on the item. Returns
/// whether any of them was still playing.
fn end_registry_sessions(app: &AppState, profile_id: Uuid, body: &ReportBody) -> bool {
    let mut sessions = app.playback.sessions.lock().unwrap();
    let mine = |s: &SessionInfo| s.profile_id == profile_id && s.item_id == body.item_id;
    let ids: Vec<Uuid> = match body.session_id {
        // A client that names its session ends only that one.
        Some(id) => sessions
            .get(&id)
            .filter(|s| mine(s))
            .map(|_| vec![id])
            .unwrap_or_default(),
        None => sessions
            .iter()
            .filter(|(_, s)| mine(s))
            .map(|(id, _)| *id)
            .collect(),
    };
    let mut live = false;
    for id in ids {
        if let Some(s) = sessions.remove(&id) {
            live |= !s.stopped;
        }
    }
    live
}

async fn report_stopped(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    Json(mut body): Json<ReportBody>,
) -> Result<StatusCode, AppError> {
    let profile_id = active_profile(&user)?;
    let kind = report_kind(&app, &user, profile_id, &mut body).await?;
    match report_target(&kind, body.item_id) {
        ReportTarget::Listen(target) => {
            return listen_stopped(&app, profile_id, target, body).await
        }
        ReportTarget::Live => return live_stopped(&app, &user, profile_id, body).await,
        ReportTarget::Song => {
            if end_registry_sessions(&app, profile_id, &body) && song_played(&body) {
                count_play(&app, profile_id, body.item_id).await?;
            }
            return Ok(StatusCode::NO_CONTENT);
        }
        ReportTarget::Video => {}
    }
    upsert_position(&app, profile_id, &body, false).await?;
    if let Some(file) = body.file_id {
        crate::transcode::end_for(&app, user.credential, file, body.transcode_id);
    }
    // T24: the registry's entry for the session the report names, read
    // before the report ends it.
    let named = named_session(&app, profile_id, &body);
    // Whether a session that was still playing ended here. Players
    // can report `stopped` twice (ended, then page teardown), and a
    // session an admin stopped already has its own activity line.
    let ended_live = end_registry_sessions(&app, profile_id, &body);
    // T24 (D65): what the playback measured, for the session it names.
    // Never a reason to fail the report: its position is saved above.
    let qoe = body.qoe.as_ref().and_then(crate::qoe::Qoe::read);
    if let (Some(session_id), Some(qoe)) = (body.session_id, qoe) {
        let network = network_name(crate::client_addr::network_of(ip));
        if let Err(e) = crate::qoe::record(
            &app.pool,
            session_id,
            profile_id,
            body.item_id,
            named.as_ref(),
            &user,
            network,
            &qoe,
        )
        .await
        {
            tracing::warn!(error = %e, "could not record playback quality");
        }
    }
    if ended_live {
        let title = crate::activity::item_label(&app.pool, body.item_id).await;
        crate::activity::record(
            &app.pool,
            crate::activity::Entry::by_user(
                "playback.stop",
                user.user_id,
                &user.username,
                format!("{} stopped playing {title}", user.username),
            )
            .profile(profile_id)
            .item(body.item_id)
            .detail(serde_json::json!({
                "position_ms": body.position_ms,
                "duration_ms": body.duration_ms,
            })),
        )
        .await;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------
// AB8: listening sessions through the same reports

fn listen_beat(body: &ReportBody) -> crate::listening::Beat {
    crate::listening::Beat {
        position_ms: body.position_ms.unwrap_or(0).max(0),
        duration_ms: body.duration_ms.filter(|d| *d > 0),
        listened_ms: body.listened_ms,
    }
}

fn listen_labels(client: &ClientInfo) -> crate::listening::ClientLabels {
    crate::listening::ClientLabels {
        name: client.name.clone(),
        version: client.version.clone(),
        device: client.device.clone(),
    }
}

/// A book's (or POD5: an episode's) start report: open a listening
/// session (closing any the profile still had open on it) and put it in
/// the registry. No `user_data` write and no Activity line: a listen is
/// not a play (D29), and the Activity feed gets the session when it
/// closes.
async fn listen_start(
    app: &AppState,
    user: &AuthUser,
    profile_id: Uuid,
    target: crate::listening::Target,
    body: ReportBody,
    client: ClientInfo,
    remote: RemoteInfo,
) -> Result<Json<serde_json::Value>, AppError> {
    let beat = listen_beat(&body);
    let session_id = Uuid::new_v4();
    crate::listening::open(
        &app.pool,
        session_id,
        profile_id,
        target,
        beat.position_ms,
        beat.duration_ms,
        &listen_labels(&client),
    )
    .await?;
    let now = Utc::now();
    let mut sessions = app.playback.sessions.lock().unwrap();
    sessions.retain(|_, s| (now - s.last_seen).num_seconds() <= SESSION_FORGET_SECS);
    // The ones `open` replaced are closed now.
    sessions.retain(|_, s| !(s.book && s.profile_id == profile_id && s.item_id == body.item_id));
    sessions.insert(
        session_id,
        SessionInfo {
            credential: user.credential,
            profile_id,
            item_id: body.item_id,
            file_id: None,
            started_at: now,
            last_seen: now,
            position_ms: beat.position_ms,
            duration_ms: beat.duration_ms,
            plan: book_plan(&app.playback, profile_id, body.item_id),
            copy_route: None,
            client,
            remote,
            stopped: false,
            book: true,
            episode: matches!(target, crate::listening::Target::Episode(_)),
            channel: false,
        },
    );
    Ok(Json(serde_json::json!({ "session_id": session_id })))
}

/// A book's progress report: listening time and position onto the
/// open session. A session an admin stopped is answered 409, as for
/// video. When no open session matches — it was closed as stale after
/// an hour's silence, or the server restarted and swept it — a new one
/// opens here, and its id is in the answer (`{"session_id"}`) for the
/// player to use from then on.
async fn listen_progress(
    app: &AppState,
    user: &AuthUser,
    profile_id: Uuid,
    target: crate::listening::Target,
    body: ReportBody,
    client: ClientInfo,
    remote: RemoteInfo,
) -> Result<Response, AppError> {
    {
        let mut sessions = app.playback.sessions.lock().unwrap();
        if find_session(&mut sessions, profile_id, &body).is_some_and(|s| s.stopped) {
            return Err(AppError::Conflict(
                "this listening session was stopped by an administrator".into(),
            ));
        }
    }
    let beat = listen_beat(&body);
    let now = Utc::now();
    let session =
        match crate::listening::report(&app.pool, profile_id, target, body.session_id, beat, false)
            .await?
        {
            Some(session) => session,
            None => {
                let id = Uuid::new_v4();
                crate::listening::open(
                    &app.pool,
                    id,
                    profile_id,
                    target,
                    beat.position_ms,
                    beat.duration_ms,
                    &listen_labels(&client),
                )
                .await?;
                crate::listening::OpenSession {
                    id,
                    started_at: now,
                    position_ms: beat.position_ms,
                    duration_ms: beat.duration_ms,
                    client_name: client.name.clone(),
                    client_version: client.version.clone(),
                    device_name: client.device.clone(),
                }
            }
        };
    {
        let mut sessions = app.playback.sessions.lock().unwrap();
        if let Some(old) = body.session_id.filter(|old| *old != session.id) {
            sessions.remove(&old);
        }
        // After a restart the registry is empty: the session is the
        // database's, so it comes back into Now Playing here.
        let entry = sessions.entry(session.id).or_insert_with(|| SessionInfo {
            copy_route: None,
            credential: user.credential,
            profile_id,
            item_id: body.item_id,
            file_id: None,
            started_at: session.started_at,
            last_seen: now,
            position_ms: session.position_ms,
            duration_ms: session.duration_ms,
            plan: book_plan(&app.playback, profile_id, body.item_id),
            client: ClientInfo {
                name: session.client_name.clone(),
                version: session.client_version.clone(),
                device: session.device_name.clone(),
                user_agent: client.user_agent.clone(),
            },
            remote,
            stopped: false,
            book: true,
            episode: matches!(target, crate::listening::Target::Episode(_)),
            channel: false,
        });
        entry.last_seen = now;
        entry.position_ms = session.position_ms;
        entry.duration_ms = session.duration_ms;
    }
    Ok(Json(serde_json::json!({ "session_id": session.id })).into_response())
}

/// A book's stopped report: close the session where the player left
/// it (its Activity line is written by `listening`) and drop it from
/// the registry. A second stopped report finds nothing open and does
/// nothing.
async fn listen_stopped(
    app: &AppState,
    profile_id: Uuid,
    target: crate::listening::Target,
    body: ReportBody,
) -> Result<StatusCode, AppError> {
    let beat = listen_beat(&body);
    crate::listening::report(&app.pool, profile_id, target, body.session_id, beat, true).await?;
    end_registry_sessions(app, profile_id, &body);
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------
// LTV6: live TV sessions through the same reports

/// A live channel's start report: a session in the registry (Now
/// Playing) and a `playback.start` line in Activity naming the channel.
/// No `user_data`: a live session has no position and no Continue
/// Watching. The plan is the one the channel's playback-info handed
/// this profile.
async fn live_start(
    app: &AppState,
    user: &AuthUser,
    profile_id: Uuid,
    body: ReportBody,
    client: ClientInfo,
    remote: RemoteInfo,
) -> Result<Json<serde_json::Value>, AppError> {
    let channel_id = body.item_id;
    let now = Utc::now();
    let session_id = Uuid::new_v4();
    {
        let mut sessions = app.playback.sessions.lock().unwrap();
        sessions.retain(|_, s| (now - s.last_seen).num_seconds() <= SESSION_FORGET_SECS);
        sessions.insert(
            session_id,
            SessionInfo {
                credential: user.credential,
                profile_id,
                item_id: channel_id,
                file_id: None,
                started_at: now,
                last_seen: now,
                position_ms: 0,
                duration_ms: None,
                plan: book_plan(&app.playback, profile_id, channel_id),
                copy_route: None,
                client,
                remote,
                stopped: false,
                book: false,
                episode: false,
                channel: true,
            },
        );
    }
    let title = crate::livetv_play::channel_label(&app.pool, channel_id).await;
    crate::activity::record(
        &app.pool,
        crate::activity::Entry::by_user(
            "playback.start",
            user.user_id,
            &user.username,
            format!("{} started watching {title} (live TV)", user.username),
        )
        .profile(profile_id)
        .detail(serde_json::json!({ "session_id": session_id, "channel_id": channel_id })),
    )
    .await;
    Ok(Json(serde_json::json!({ "session_id": session_id })))
}

/// R25-52: `profile_id` left the channel on one device. Its run goes on
/// for the others, and for another device of the profile with a session.
pub(crate) fn left_channel(app: &AppState, profile_id: Uuid, channel_id: Uuid) {
    let cutoff = Utc::now() - chrono::Duration::seconds(SESSION_LIVE_SECS);
    let watching = app.playback.sessions.lock().unwrap().values().any(|s| {
        s.channel
            && s.item_id == channel_id
            && s.profile_id == profile_id
            && !s.stopped
            && s.last_seen > cutoff
    });
    if !watching {
        app.playback.live.leave(channel_id, profile_id);
    }
}

/// A live channel's stopped report: out of the registry, and one
/// `playback.stop` line when it was still playing. Nothing is written
/// for the profile.
async fn live_stopped(
    app: &AppState,
    user: &AuthUser,
    profile_id: Uuid,
    body: ReportBody,
) -> Result<StatusCode, AppError> {
    let ended = end_registry_sessions(app, profile_id, &body);
    left_channel(app, profile_id, body.item_id);
    if ended {
        let title = crate::livetv_play::channel_label(&app.pool, body.item_id).await;
        crate::activity::record(
            &app.pool,
            crate::activity::Entry::by_user(
                "playback.stop",
                user.user_id,
                &user.username,
                format!("{} stopped watching {title}", user.username),
            )
            .profile(profile_id)
            .detail(serde_json::json!({ "channel_id": body.item_id })),
        )
        .await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct SessionDto {
    session_id: Uuid,
    username: String,
    profile_name: String,
    item_id: Uuid,
    item_title: String,
    item_kind: String,
    /// Episodes only: the show, and where the episode sits in it.
    series_title: Option<String>,
    season_number: Option<i32>,
    episode_number: Option<i32>,
    episode_number_end: Option<i32>,
    aired_on: Option<chrono::NaiveDate>,
    /// The item whose poster to show (the series for an episode),
    /// or null when neither has one.
    /// A song's album (D147).
    album_id: Option<Uuid>,
    poster_item_id: Option<Uuid>,
    /// POD6: a podcast episode's show, for its page
    /// (`/podcast/{podcast_id}`), and the show's cached artwork.
    podcast_id: Option<Uuid>,
    artwork_url: Option<String>,
    /// LTV6: a live session's channel (its id is `item_id` too) and the
    /// channel's number; `artwork_url` is then its cached logo.
    channel_id: Option<Uuid>,
    channel_number: Option<String>,
    /// A live session's library kind: `livetv`, or `radio` for a
    /// station (review/fix loop, LTV10 discrepancy 2), so Now Playing
    /// can say "Listening · radio". Null for every other session.
    library_kind: Option<String>,
    started_at: DateTime<Utc>,
    last_seen: DateTime<Utc>,
    position_ms: i64,
    duration_ms: Option<i64>,
    client: ClientInfo,
    remote: RemoteInfo,
    plan: Option<StreamPlan>,
    /// T27: a video transcode's backend, and why it isn't the preferred
    /// one if it fell back; null for every other session.
    transcode: Option<crate::transcode::Converter>,
}

#[derive(FromRow)]
struct SessionRow {
    username: String,
    profile_name: String,
    item_title: String,
    item_kind: String,
    season_number: Option<i32>,
    episode_number: Option<i32>,
    episode_number_end: Option<i32>,
    aired_on: Option<chrono::NaiveDate>,
    series_title: Option<String>,
    #[sqlx(default)]
    album_id: Option<Uuid>,
    poster_item_id: Option<Uuid>,
    file_duration_ms: Option<i64>,
    podcast_id: Option<Uuid>,
    show_image_path: Option<String>,
    channel_number: Option<String>,
    logo_path: Option<String>,
    library_kind: Option<String>,
}

async fn list_sessions(
    State(app): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<Vec<SessionDto>>, AppError> {
    let cutoff = Utc::now() - chrono::Duration::seconds(SESSION_LIVE_SECS);
    let mut active: Vec<(Uuid, SessionInfo)> = app
        .playback
        .sessions
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, s)| !s.stopped && s.last_seen > cutoff)
        .map(|(id, s)| (*id, s.clone()))
        .collect();
    active.sort_by_key(|(id, s)| (s.started_at, *id));
    let mut out = Vec::new();
    for (session_id, s) in active {
        if s.channel {
            // LTV6: a live channel, by its name and number, with its logo.
            let row = sqlx::query_as::<_, SessionRow>(
                "SELECT u.username, p.name AS profile_name, c.name AS item_title,
                        'livetv_channel' AS item_kind, NULL::int AS season_number,
                        NULL::int AS episode_number, NULL::int AS episode_number_end, NULL::date AS aired_on, NULL::text AS series_title,
                        NULL::uuid AS poster_item_id, NULL::bigint AS file_duration_ms,
                        NULL::uuid AS podcast_id, NULL::text AS show_image_path,
                        c.number AS channel_number, c.logo_path,
                        l.kind AS library_kind
                 FROM profiles p
                 JOIN users u ON u.id = p.user_id
                 JOIN livetv_channels c ON c.id = $2
                 JOIN libraries l ON l.id = c.library_id
                 WHERE p.id = $1",
            )
            .bind(s.profile_id)
            .bind(s.item_id)
            .fetch_optional(&app.pool)
            .await
            .map_err(AppError::from)?;
            if let Some(row) = row {
                out.push(session_dto(session_id, s, row));
            }
            continue;
        }
        if s.episode {
            // POD5: a podcast episode's listen — the show stands where a
            // series would; POD6: with the show's cached artwork.
            let row = sqlx::query_as::<_, SessionRow>(
                "SELECT u.username, p.name AS profile_name, e.title AS item_title,
                        'podcast_episode' AS item_kind, e.season AS season_number,
                        e.episode_number, NULL::int AS episode_number_end, NULL::date AS aired_on, pc.title AS series_title,
                        NULL::uuid AS poster_item_id,
                        COALESCE(e.file_duration_ms, e.duration_ms) AS file_duration_ms,
                        pc.id AS podcast_id, pc.image_path AS show_image_path,
                        NULL::text AS channel_number, NULL::text AS logo_path,
                        NULL::text AS library_kind
                 FROM profiles p
                 JOIN users u ON u.id = p.user_id
                 JOIN podcast_episodes e ON e.id = $2
                 JOIN podcasts pc ON pc.id = e.podcast_id
                 WHERE p.id = $1",
            )
            .bind(s.profile_id)
            .bind(s.item_id)
            .fetch_optional(&app.pool)
            .await
            .map_err(AppError::from)?;
            if let Some(row) = row {
                out.push(session_dto(session_id, s, row));
            }
            continue;
        }
        // Episode -> season -> series; a movie has neither parent, and an
        // extra has its film or show. A song shows its artists where the
        // series goes, and its album's cover.
        let row = sqlx::query_as::<_, SessionRow>(
            "SELECT u.username, p.name AS profile_name, i.title AS item_title,
                    i.kind AS item_kind,
                    CASE WHEN i.kind <> 'track' THEN i.season_number END AS season_number,
                    CASE WHEN i.kind <> 'track' THEN i.episode_number END AS episode_number,
                    i.episode_number_end, i.aired_on,
                    COALESCE(sr.title, (SELECT string_agg(ar.name, ', ' ORDER BY ip.sort_order)
                                        FROM item_people ip JOIN people ar ON ar.id = ip.person_id
                                        WHERE ip.item_id = i.id AND ip.role = 'artist'))
                        AS series_title,
                    (SELECT c.id FROM media_items c
                      WHERE c.id IN (sr.id, i.id, al.id)
                        AND EXISTS (SELECT 1 FROM images im
                                     WHERE im.item_id = c.id AND im.kind = 'poster'
                                       AND im.path <> '' AND im.path NOT LIKE 'pending:%')
                      ORDER BY (c.id = sr.id) DESC LIMIT 1) AS poster_item_id,
                    al.id AS album_id,
                    (SELECT f.duration_ms FROM media_files f WHERE f.id = $3) AS file_duration_ms,
                    NULL::uuid AS podcast_id, NULL::text AS show_image_path,
                    NULL::text AS channel_number, NULL::text AS logo_path,
                        NULL::text AS library_kind
             FROM profiles p
             JOIN users u ON u.id = p.user_id
             JOIN media_items i ON i.id = $2
             LEFT JOIN media_items se ON se.id = i.parent_id AND i.kind = 'episode'
             LEFT JOIN media_items sr
               ON sr.id = CASE i.kind WHEN 'extra' THEN i.parent_id ELSE se.parent_id END
             LEFT JOIN media_items al ON al.id = i.parent_id AND i.kind = 'track'
             WHERE p.id = $1",
        )
        .bind(s.profile_id)
        .bind(s.item_id)
        .bind(s.file_id)
        .fetch_optional(&app.pool)
        .await
        .map_err(AppError::from)?;
        if let Some(row) = row {
            let mut dto = session_dto(session_id, s, row);
            dto.transcode = crate::transcode::converter(&app, session_id);
            out.push(dto);
        }
    }
    Ok(Json(out))
}

fn session_dto(session_id: Uuid, s: SessionInfo, row: SessionRow) -> SessionDto {
    let channel_id = s.channel.then_some(s.item_id);
    let logo = channel_id
        .and_then(|id| parlour_catalog::livetv_channels::logo_route(id, row.logo_path.as_deref()));
    SessionDto {
        session_id,
        username: row.username,
        profile_name: row.profile_name,
        item_id: s.item_id,
        item_title: row.item_title,
        item_kind: row.item_kind,
        series_title: row.series_title,
        season_number: row.season_number,
        episode_number: row.episode_number,
        episode_number_end: row.episode_number_end,
        aired_on: row.aired_on,
        album_id: row.album_id,
        poster_item_id: row.poster_item_id,
        artwork_url: row
            .podcast_id
            .and_then(|id| {
                parlour_catalog::podcast_artwork::artwork_route(id, row.show_image_path.as_deref())
            })
            .or(logo),
        podcast_id: row.podcast_id,
        channel_id,
        channel_number: row.channel_number,
        library_kind: row.library_kind,
        started_at: s.started_at,
        last_seen: s.last_seen,
        position_ms: s.position_ms,
        duration_ms: s.duration_ms.or(row.file_duration_ms),
        client: s.client,
        remote: s.remote,
        plan: s.plan,
        transcode: None,
    }
}

/// UI3 admin stop. The server can't call a player, so "stop" is
/// its own half of it: revoke the stream tokens this profile holds
/// for the file (the next segment or range request is refused) and
/// mark the session stopped (its next progress report is answered
/// 409 so the player can say why). Only a TV asks what to do, and
/// only on behalf of its own profile (`televisions`, D190).
async fn stop_session(
    State(app): State<AppState>,
    admin: AdminUser,
    Path(session_id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let target = {
        let mut sessions = app.playback.sessions.lock().unwrap();
        match sessions.get_mut(&session_id) {
            Some(s) if !s.stopped => {
                s.stopped = true;
                Some((
                    s.profile_id,
                    s.file_id,
                    s.item_id,
                    s.book,
                    s.episode,
                    s.channel,
                ))
            }
            _ => None,
        }
    };
    let Some((profile_id, file_id, item_id, book, episode, channel)) = target else {
        return Err(AppError::NotFound("no such session".into()));
    };
    crate::transcode::admin_stop(&app, session_id);
    if channel {
        // LTV6: the channel's stream token goes; its playlist and
        // segments are refused from the next request.
        revoke_tokens(&app.playback, profile_id, item_id);
        left_channel(&app, profile_id, item_id);
    } else if episode {
        // POD5: an episode's stream token is minted for the episode's
        // id. A stream redirected to the publisher can't be stopped
        // past the redirect; the next request for it is refused.
        revoke_tokens(&app.playback, profile_id, item_id);
    } else {
        // Every file of the title: a book plays track after track, a film
        // can have parts, and a player needn't say which one it plays
        // (R25-33).
        let files: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM media_files WHERE item_id = $1")
            .bind(item_id)
            .fetch_all(&app.pool)
            .await
            .unwrap_or_default();
        for file in files.into_iter().map(|(id,)| id).chain(file_id) {
            revoke_tokens(&app.playback, profile_id, file);
        }
    }
    if book || episode {
        crate::listening::close_by_admin(&app.pool, session_id).await;
    }
    let viewer: Option<(String,)> = sqlx::query_as(
        "SELECT u.username FROM profiles p JOIN users u ON u.id = p.user_id WHERE p.id = $1",
    )
    .bind(profile_id)
    .fetch_optional(&app.pool)
    .await
    .unwrap_or(None);
    let viewer = viewer
        .map(|(name,)| name)
        .unwrap_or_else(|| "someone".into());
    let title = if channel {
        crate::livetv_play::channel_label(&app.pool, item_id).await
    } else if episode {
        crate::listening::episode_label(&app.pool, item_id).await
    } else {
        crate::activity::item_label(&app.pool, item_id).await
    };
    let mut entry = crate::activity::Entry::by_user(
        "playback.stopped_by_admin",
        admin.0.user_id,
        &admin.0.username,
        format!(
            "{} stopped {viewer}'s playback of {title}",
            admin.0.username
        ),
    )
    .profile(profile_id);
    entry = if channel {
        entry.detail(serde_json::json!({ "session_id": session_id, "channel_id": item_id }))
    } else if episode {
        entry.detail(serde_json::json!({ "session_id": session_id, "episode_id": item_id }))
    } else {
        entry
            .item(item_id)
            .detail(serde_json::json!({ "session_id": session_id }))
    };
    crate::activity::record(&app.pool, entry).await;
    tracing::info!(%session_id, admin = %admin.0.username, "playback session stopped by admin");
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------
// P5: played / favourite marks

#[derive(Deserialize)]
struct MarkBody {
    played: Option<bool>,
    favorite: Option<bool>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct UserStateDto {
    pub played: bool,
    pub is_favorite: bool,
    /// Where Play goes on (D183).
    pub position_ms: i64,
    pub play_count: i32,
}

pub async fn load_user_state(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    item_id: Uuid,
) -> Result<Option<UserStateDto>, AppError> {
    let row = sqlx::query_as::<_, UserStateDto>(
        // A series or season is played once no episode is left (D163).
        "SELECT COALESCE(w.unwatched = 0, u.played, false) AS played,
                COALESCE(u.is_favorite, false) AS is_favorite,
                COALESCE(parlour_resume(u.played, u.position_ms, u.duration_ms), 0) AS position_ms,
                COALESCE(u.play_count, 0) AS play_count
         FROM (SELECT parlour_unwatched($2, $1) AS unwatched) w
         LEFT JOIN user_data u ON u.profile_id = $1 AND u.item_id = $2
         WHERE u.item_id IS NOT NULL OR w.unwatched = 0",
    )
    .bind(profile_id)
    .bind(item_id)
    .fetch_optional(pool)
    .await
    .map_err(AppError::from)?;
    Ok(row)
}

async fn mark(
    State(app): State<AppState>,
    user: AuthUser,
    Path(item_id): Path<Uuid>,
    Json(body): Json<MarkBody>,
) -> Result<Json<UserStateDto>, AppError> {
    let profile_id = active_profile(&user)?;
    require_item_access(&app, profile_id, item_id).await?;
    if let Some(played) = body.played {
        // A series or season is its episodes (D165).
        sqlx::query(
            "INSERT INTO user_data (profile_id, item_id, played, position_ms, updated_at, position_at)
             SELECT $1, i.id, $3, 0, now(), now() FROM media_items i
             WHERE (i.id = $2 AND i.kind NOT IN ('series', 'season'))
                OR (i.kind = 'episode' AND i.parent_id IN (
                      SELECT s.id FROM media_items s WHERE s.id = $2 OR s.parent_id = $2))
             ON CONFLICT (profile_id, item_id) DO UPDATE SET
                played = EXCLUDED.played,
                position_ms = 0,
                updated_at = now(),
                position_at = now()",
        )
        .bind(profile_id)
        .bind(item_id)
        .bind(played)
        .execute(&app.pool)
        .await
        .map_err(AppError::from)?;
    }
    if let Some(fav) = body.favorite {
        sqlx::query(
            "INSERT INTO user_data (profile_id, item_id, is_favorite, updated_at)
             VALUES ($1, $2, $3, now())
             ON CONFLICT (profile_id, item_id) DO UPDATE SET
                is_favorite = EXCLUDED.is_favorite, updated_at = now()",
        )
        .bind(profile_id)
        .bind(item_id)
        .bind(fav)
        .execute(&app.pool)
        .await
        .map_err(AppError::from)?;
    }
    let state = load_user_state(&app.pool, profile_id, item_id)
        .await?
        .unwrap_or(UserStateDto {
            played: false,
            is_favorite: false,
            position_ms: 0,
            play_count: 0,
        });
    Ok(Json(state))
}

// ---------------------------------------------------------------------
// P6: subtitle extraction to WebVTT

/// The longest a run may take. Taking captions out of a film reads all of
/// it: in an hour 60 GB, at 17 MB/s.
const CAPTIONS_LIMIT: std::time::Duration = std::time::Duration::from_secs(3600);
/// How long a run goes on that nobody waits for. A player that loads its
/// stream again asks again.
const CAPTIONS_GRACE: std::time::Duration = std::time::Duration::from_secs(60);
/// A run that failed isn't tried again for this long: a phone that keeps a
/// film asks for each of its tracks, and the film is read for every try.
const CAPTIONS_AGAIN: std::time::Duration = std::time::Duration::from_secs(600);
/// How long a request waits for the whole copy before it answers with what
/// there is, and how often it sends something from then on: a phone gives up
/// after 8 seconds without a byte.
const CAPTIONS_PING: std::time::Duration = std::time::Duration::from_secs(3);

/// D175: one FFmpeg run that takes captions out of a file. It makes the
/// copies of all its text tracks, because reading the file is what takes
/// the time.
#[derive(Clone)]
struct CaptionRun {
    /// Where each track's copy is being written.
    parts: std::sync::Arc<HashMap<Uuid, PathBuf>>,
    /// Whoever waits for the run holds a receiver.
    state: tokio::sync::watch::Sender<Taking>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taking {
    Running,
    Done,
    Failed(std::time::Instant),
    /// Ended because nobody waited for it.
    Left,
}

impl CaptionRun {
    fn state(&self) -> Taking {
        *self.state.borrow()
    }
}

type CaptionTurn = tokio::sync::Mutex<Option<CaptionRun>>;

/// Review L4 (D112): the input options for a sidecar whose bytes are not
/// UTF-8. FFmpeg refuses such a text subtitle, so it is read as
/// Windows-1252, the usual encoding of older Western SRT files. A file
/// with a UTF-16 byte order mark is left to FFmpeg, which reads it.
fn sidecar_charset(bytes: &[u8]) -> Option<[&'static str; 2]> {
    let utf16 = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    (!utf16 && std::str::from_utf8(bytes).is_err()).then_some(["-sub_charenc", "CP1252"])
}

/// Review L4 (D112): whether the copy at `cache_file` can be served: it
/// exists and, for a sidecar, was made after the sidecar last changed.
/// A sidecar that can't be read keeps the copy it had.
async fn subtitle_cached(cache_file: &std::path::Path, sidecar: Option<&str>) -> bool {
    let Ok(made) = tokio::fs::metadata(cache_file)
        .await
        .and_then(|m| m.modified())
    else {
        return false;
    };
    let Some(sidecar) = sidecar else {
        return true;
    };
    match tokio::fs::metadata(sidecar)
        .await
        .and_then(|m| m.modified())
    {
        Ok(changed) => made >= changed,
        Err(_) => true,
    }
}

/// Where a track's copy goes.
fn caption_copy(app: &AppState, track: Uuid) -> PathBuf {
    let dir = app.playback.cache_dir.join("subtitles");
    dir.join(format!("{track}.vtt"))
}

/// The text tracks inside a file that have no copy, each with its stream's
/// index.
async fn uncopied(app: &AppState, file_id: Uuid) -> Result<Vec<(Uuid, Option<i32>)>, AppError> {
    let tracks: Vec<(Uuid, Option<i32>, Option<String>)> = sqlx::query_as(
        "SELECT id, stream_index, format FROM subtitle_tracks
         WHERE file_id = $1 AND source = 'embedded' AND stream_index IS NOT NULL
         ORDER BY stream_index",
    )
    .bind(file_id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let mut missing = Vec::new();
    for (id, index, format) in tracks {
        if is_text_sub(format.as_deref()) && !subtitle_cached(&caption_copy(app, id), None).await {
            missing.push((id, index));
        }
    }
    Ok(missing)
}

/// Start the run that copies `tracks` from the file `input` opens: each
/// track's id, and its stream's index in a file of several.
fn take_captions(
    app: &AppState,
    input: Vec<String>,
    tracks: &[(Uuid, Option<i32>)],
) -> Result<CaptionRun, AppError> {
    // What can't be read of one track is left out. FFmpeg would end with an
    // error, and the others would go with it.
    let mut args = ["-y", "-v", "error", "-max_error_rate", "1"]
        .map(String::from)
        .to_vec();
    args.extend(input);
    let run = Uuid::new_v4().simple();
    let dir = app.playback.cache_dir.join("subtitles");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Internal(e.to_string()))?;
    let mut parts = HashMap::new();
    let mut copies = Vec::new();
    for (track, stream) in tracks {
        if let Some(index) = stream {
            args.extend(["-map".into(), format!("0:{index}")]);
        }
        // Written caption by caption, for the answers that follow it.
        args.extend(["-flush_packets", "1", "-f", "webvtt"].map(String::from));
        let part = format!("{track}.{run}.part");
        parts.insert(*track, dir.join(&part));
        copies.push((dir.join(&part), caption_copy(app, *track)));
        args.push(part);
    }
    // T13 (R5): no sweep deletes a copy between making and reading it.
    let claims: Vec<_> = copies
        .iter()
        .map(|(_, copy)| crate::cache::claim(app, copy))
        .collect();
    let ffmpeg = std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string());
    let state = tokio::sync::watch::Sender::new(Taking::Running);
    let taking = state.clone();
    tokio::spawn(async move {
        extract(&ffmpeg, &args, &dir, &copies, &taking, CAPTIONS_GRACE).await;
        drop(claims);
    });
    Ok(CaptionRun {
        parts: std::sync::Arc::new(parts),
        state,
    })
}

/// Run `program args` in `dir` and, only when it succeeds, move each part
/// file to its copy, so that a part is never served as if it were whole.
/// Then `run` says how it ended. When nobody has waited for `grace`, the
/// program is stopped. A server stopped mid-run leaves its parts to the
/// cache scan, which removes them once they are stale (T21).
async fn extract(
    program: &str,
    args: &[String],
    dir: &std::path::Path,
    copies: &[(PathBuf, PathBuf)],
    run: &tokio::sync::watch::Sender<Taking>,
    grace: std::time::Duration,
) {
    let status = tokio::process::Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .status();
    let mut ended = tokio::select! {
        status = tokio::time::timeout(CAPTIONS_LIMIT, status) => {
            let why = match status {
                Ok(Ok(s)) if s.success() => None,
                Ok(Ok(s)) => Some(format!("it exited {s}")),
                Ok(Err(e)) => Some(e.to_string()),
                Err(_) => Some("it took too long".into()),
            };
            if let Some(why) = &why {
                tracing::warn!(command = %args.join(" "), why, "captions could not be taken out");
            }
            why.map_or(Taking::Done, |_| Taking::Failed(std::time::Instant::now()))
        }
        () = nobody_waits(run, grace) => Taking::Left,
    };
    for (part, copy) in copies {
        if ended == Taking::Done && tokio::fs::rename(part, copy).await.is_err() {
            ended = Taking::Failed(std::time::Instant::now());
        }
        let _ = tokio::fs::remove_file(part).await;
    }
    run.send_replace(ended);
}

/// Return once nobody has waited for a run for `grace`.
async fn nobody_waits(run: &tokio::sync::watch::Sender<Taking>, grace: std::time::Duration) {
    loop {
        run.closed().await;
        tokio::time::sleep(grace).await;
        if run.is_closed() {
            return;
        }
    }
}

const UNREADABLE: &str = "the captions could not be read";

/// A copy while it is being made: each caption as it is written, and an
/// empty line, which WebVTT ignores, when there has been none for a while.
/// A run that fails breaks the answer off, so that nobody takes the first
/// captions for all of them.
fn follow(
    part: PathBuf,
    copy: PathBuf,
    state: tokio::sync::watch::Receiver<Taking>,
) -> impl IntoResponse {
    struct Follow {
        part: PathBuf,
        copy: PathBuf,
        state: tokio::sync::watch::Receiver<Taking>,
        file: Option<tokio::fs::File>,
        read: Vec<u8>,
        begun: bool,
    }
    const TITLE: &[u8] = b"WEBVTT\n";
    let follow = Follow {
        part,
        copy,
        state,
        file: None,
        read: Vec::new(),
        begun: false,
    };
    let body = futures_util::stream::try_unfold(follow, |mut f| async move {
        if !std::mem::replace(&mut f.begun, true) {
            return Ok(Some(([TITLE, b"\n"].concat(), f)));
        }
        let since = std::time::Instant::now();
        loop {
            // Asked before the file is read: a run writes nothing more once
            // it has ended.
            let state = *f.state.borrow_and_update();
            if matches!(state, Taking::Failed(_) | Taking::Left) {
                return Err(std::io::Error::other(UNREADABLE));
            }
            if f.file.is_none() {
                let done = state == Taking::Done;
                match tokio::fs::File::open(if done { &f.copy } else { &f.part }).await {
                    Ok(mut file) => {
                        // Its title is sent already.
                        file.seek(std::io::SeekFrom::Start(TITLE.len() as u64))
                            .await?;
                        f.file = Some(file);
                    }
                    Err(e) if done => return Err(e),
                    Err(_) => {}
                }
            }
            if let Some(file) = &mut f.file {
                file.read_to_end(&mut f.read).await?;
            }
            // Up to the last caption that an empty line ends.
            let whole = match state {
                Taking::Done => f.read.len(),
                _ => {
                    let end = f.read.windows(2).rposition(|two| two == b"\n\n");
                    end.map_or(0, |at| at + 2)
                }
            };
            if whole > 0 {
                let text = f.read.drain(..whole).collect();
                return Ok(Some((text, f)));
            }
            if state == Taking::Done {
                return Ok(None);
            }
            if since.elapsed() >= CAPTIONS_PING {
                return Ok(Some((b"\n".to_vec(), f)));
            }
            let wait = std::time::Duration::from_millis(200);
            let _ = tokio::time::timeout(wait, f.state.changed()).await;
        }
    });
    // nginx keeps an answer until it has some kilobytes, unless told not to.
    ([("x-accel-buffering", "no")], Body::from_stream(body))
}

async fn subtitle_vtt(
    State(app): State<AppState>,
    user: MaybeUser,
    Path(track_id): Path<Uuid>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    #[derive(FromRow)]
    struct TrackFile {
        file_id: Uuid,
        source: String,
        format: Option<String>,
        sub_path: Option<String>,
        media_path: String,
    }
    let track = sqlx::query_as::<_, TrackFile>(
        "SELECT t.file_id, t.source, t.format, t.path AS sub_path, f.path AS media_path
         FROM subtitle_tracks t JOIN media_files f ON f.id = t.file_id
         WHERE t.id = $1",
    )
    .bind(track_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("not found".into()))?;
    authorise_media(&app, track.file_id, q.token.as_deref(), user.0.as_ref()).await?;

    let vtt = [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")];
    let copy = caption_copy(&app, track_id);
    // T13 (R5): no sweep deletes it between making and reading it.
    let _claim = crate::cache::claim(&app, &copy);
    let sidecar = match track.source.as_str() {
        "sidecar" => Some(
            track
                .sub_path
                .clone()
                .ok_or_else(|| AppError::NotFound("not found".into()))?,
        ),
        _ => None,
    };
    // L4 (D112): a copy is made once, however many ask for it at a time.
    let turn = app
        .playback
        .caption_turn(sidecar.as_ref().map_or(track.file_id, |_| track_id));
    let mut held = turn.lock().await;
    // Asked before the copy is looked for: a run that ends in between has
    // made it. A sidecar is short, so one that failed is tried again.
    let making = held
        .as_ref()
        .filter(|run| match run.state() {
            Taking::Running => true,
            Taking::Failed(_) => sidecar.is_none(),
            Taking::Done | Taking::Left => false,
        })
        .filter(|run| run.parts.contains_key(&track_id));
    if !subtitle_cached(&copy, sidecar.as_deref()).await {
        let run = match (making, &sidecar) {
            (Some(run), _) => run.clone(),
            (None, Some(path)) => {
                let bytes = tokio::fs::read(path)
                    .await
                    .map_err(|_| AppError::NotFound("file".into()))?;
                let mut input: Vec<String> = sidecar_charset(&bytes)
                    .into_iter()
                    .flatten()
                    .map(String::from)
                    .collect();
                // L5 (D113): the scan read which text a `.sub` holds; FFmpeg
                // can't always tell from a short file.
                if let Some(f @ ("microdvd" | "subviewer")) = track.format.as_deref() {
                    input.extend(["-f".into(), f.into()]);
                }
                input.extend(["-i".into(), path.clone()]);
                take_captions(&app, input, &[(track_id, None)])?
            }
            (None, None) => {
                let tracks = uncopied(&app, track.file_id).await?;
                // A picture track.
                if !tracks.iter().any(|(id, _)| *id == track_id) {
                    return Err(AppError::NotFound("not found".into()));
                }
                let input = vec!["-i".into(), track.media_path.clone()];
                take_captions(&app, input, &tracks)?
            }
        };
        *held = Some(run.clone());
        let part = run.parts[&track_id].clone();
        let mut state = run.state.subscribe();
        drop(held);
        let ended = state.wait_for(|s| *s != Taking::Running);
        let ended = tokio::time::timeout(CAPTIONS_PING, ended).await;
        match ended.map(|s| s.map(|s| *s)) {
            Err(_) => return Ok((vtt, follow(part, copy, state)).into_response()),
            Ok(Ok(Taking::Done)) => {}
            Ok(_) => return Err(AppError::Internal(UNREADABLE.into())),
        }
    }
    let bytes = tokio::fs::read(&copy)
        .await
        .map_err(|_| AppError::NotFound("file".into()))?;
    crate::cache::touch(&app, &copy);
    Ok((vtt, bytes).into_response())
}

// ---------------------------------------------------------------------

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/items/{id}/playback-info",
            get(playback_info)
                .post(playback_info_reported)
                .layer(DefaultBodyLimit::max(CAPS_REPORT_BYTES)),
        )
        .route("/api/v1/stream/{file_id}", get(stream_file))
        .route("/api/v1/stream/{file_id}/hls/{asset}", get(stream_hls))
        .route(
            "/api/v1/stream/{file_id}/hls-aac/{asset}",
            get(stream_hls_aac),
        )
        .route("/api/v1/stream/{file_id}/aac.m4a", get(stream_aac))
        .route(
            "/api/v1/stream/{file_id}/download.mp4",
            get(stream_download),
        )
        .route(
            "/api/v1/stream/{file_id}/download-aac.mp4",
            get(stream_download_aac),
        )
        .route(
            "/api/v1/stream/{file_id}/download-h264.mp4",
            get(stream_download_h264),
        )
        .route("/api/v1/playback/start", post(report_start))
        .route("/api/v1/playback/progress", post(report_progress))
        .route("/api/v1/playback/stopped", post(report_stopped))
        .route("/api/v1/items/{id}/mark", post(mark))
        .route("/api/v1/subtitles/{track_id}", get(subtitle_vtt))
        .route("/api/v1/admin/sessions", get(list_sessions))
        .route("/api/v1/admin/sessions/{id}/stop", post(stop_session))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::watch;

    fn read_report(value: serde_json::Value) -> Result<Option<DeviceCaps>, String> {
        let report: CapsReport = serde_json::from_value(value).expect("the report's shape");
        caps_from_report(report)
    }

    /// T23: a report is read into the engine's caps, its names trimmed,
    /// in lower case and each once. Unknown fields are ignored.
    #[test]
    fn a_device_report_is_read() {
        let caps = read_report(serde_json::json!({
            "direct": [{"container": " MP4 ", "video": ["H264", "h264", "hevc"], "audio": ["aac"]}],
            "hls": {"video": ["h264"], "audio": ["aac", "opus"]},
            "ten_bit": ["hevc"],
            "hdr": ["hdr10", "dolby_vision"],
            "screen": "from a newer client"
        }))
        .unwrap()
        .expect("a report");
        assert_eq!(caps.source, CapsSource::Report);
        assert_eq!(
            caps.direct,
            vec![FileFormat {
                container: "mp4".into(),
                video: vec!["h264".into(), "hevc".into()],
                audio: vec!["aac".into()],
            }]
        );
        assert_eq!(caps.hls_video, ["h264"]);
        assert_eq!(caps.hls_audio, ["aac", "opus"]);
        assert_eq!(caps.ten_bit, ["hevc"]);
        assert_eq!(caps.hdr, ["hdr10", "dolby_vision"]);
        // Video named only under `direct` is enough.
        let direct_only = serde_json::json!({"direct": [{"container": "mp4", "video": ["h264"]}]});
        assert!(read_report(direct_only).unwrap().is_some());
    }

    /// T23: a report that names no video codec can't be a real player's,
    /// so the table stands in for it rather than everything being refused.
    #[test]
    fn a_report_with_no_video_codec_is_set_aside() {
        assert_eq!(read_report(serde_json::json!({})), Ok(None));
        assert_eq!(
            read_report(serde_json::json!({"hls": {"audio": ["aac"]}, "ten_bit": ["hevc"]})),
            Ok(None)
        );
        assert_eq!(
            read_report(serde_json::json!({"direct": [{"container": "mp4", "audio": ["aac"]}]})),
            Ok(None)
        );
    }

    /// T23: what isn't a codec or format name is refused, and so is a
    /// report longer than any real one.
    #[test]
    fn a_report_that_does_not_read_is_refused() {
        let many: Vec<String> = (0..=MAX_REPORT_NAMES).map(|i| format!("c{i}")).collect();
        let formats: Vec<serde_json::Value> = (0..=MAX_REPORT_FORMATS)
            .map(|_| serde_json::json!({"container": "mp4", "video": ["h264"]}))
            .collect();
        for bad in [
            serde_json::json!({"hls": {"video": ["h264\"; codecs"]}}),
            serde_json::json!({"hls": {"video": ["h264 "], "audio": [" "]}}),
            serde_json::json!({"hls": {"video": ["x".repeat(MAX_REPORT_NAME + 1)]}}),
            serde_json::json!({"direct": [{"container": "", "video": ["h264"]}]}),
            serde_json::json!({"hdr": ["hdr10+"]}),
            serde_json::json!({"ten_bit": many}),
            serde_json::json!({"direct": formats}),
        ] {
            let why = read_report(bad.clone()).expect_err(&bad.to_string());
            assert!(!why.is_empty(), "{bad}");
        }
        // The longest name that reads.
        let longest = "x".repeat(MAX_REPORT_NAME);
        assert!(read_report(serde_json::json!({"hls": {"video": [longest]}})).is_ok());
    }

    fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str())
    }

    /// `sh -c <script> <out>`: the output path is the script's `$0`.
    fn sh(script: &str) -> Vec<String> {
        vec!["-c".into(), script.into()]
    }

    /// A folder, a part in it with the copy it becomes, and a run's state.
    fn captions() -> (PathBuf, [(PathBuf, PathBuf); 1], watch::Sender<Taking>) {
        let dir = std::env::temp_dir().join(format!("parlour-vtt-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let copies = [(dir.join("part"), dir.join("track.vtt"))];
        (dir, copies, watch::Sender::new(Taking::Running))
    }

    #[tokio::test]
    async fn a_failed_extraction_leaves_nothing_in_the_cache() {
        let (dir, copies, run) = captions();
        let state = run.subscribe();
        // ffmpeg wrote half a file, then died.
        let half = sh("printf 'WEBVTT\\n\\n00:' > part; exit 1");
        extract("sh", &half, &dir, &copies, &run, CAPTIONS_GRACE).await;
        assert!(matches!(*state.borrow(), Taking::Failed(_)));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

        // A whole run lands at the copy's place, and only there.
        let whole = sh("printf 'WEBVTT\\n' > part");
        extract("sh", &whole, &dir, &copies, &run, CAPTIONS_GRACE).await;
        assert_eq!(*state.borrow(), Taking::Done);
        assert_eq!(std::fs::read_to_string(&copies[0].1).unwrap(), "WEBVTT\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Review L4: only a sidecar FFmpeg would refuse is given a charset.
    #[test]
    fn only_a_sidecar_that_is_not_utf8_gets_a_charset() {
        assert_eq!(sidecar_charset("Café crème".as_bytes()), None);
        assert_eq!(
            sidecar_charset(b"Caf\xe9 cr\xe8me"),
            Some(["-sub_charenc", "CP1252"])
        );
        // UTF-16 with its mark is not UTF-8, but FFmpeg reads it.
        assert_eq!(sidecar_charset(b"\xff\xfe1\x00\n\x00"), None);
        assert_eq!(sidecar_charset(b"\xfe\xff\x001\x00\n"), None);
    }

    /// D175: a run goes on while someone waits for it, and a moment longer
    /// for whoever asks again. Then it takes its program with it (review
    /// 2026-12-13, R2): nothing writes on afterwards.
    #[tokio::test]
    async fn a_run_nobody_waits_for_stops_its_program() {
        use std::time::Duration;
        let (dir, copies, run) = captions();
        let state = run.subscribe();
        // Bounded (about 15 s), so that a stray program ends by itself and
        // doesn't hold the test's output open for ever.
        let args = sh("i=0; while [ $i -lt 300 ]; do echo x >> log; i=$((i+1)); sleep 0.05; done");
        let written = || std::fs::metadata(dir.join("log")).map_or(0, |m| m.len());
        let grace = Duration::from_millis(300);
        let gone = async {
            tokio::time::sleep(Duration::from_millis(800)).await;
            assert_eq!(*state.borrow(), Taking::Running, "someone waits");
            drop(state);
            // Loaded again before the grace is over.
            tokio::time::sleep(Duration::from_millis(100)).await;
            let state = run.subscribe();
            tokio::time::sleep(Duration::from_millis(800)).await;
            assert_eq!(*state.borrow(), Taking::Running, "someone came back");
        };
        tokio::join!(extract("sh", &args, &dir, &copies, &run, grace), gone);
        assert_eq!(*run.borrow(), Taking::Left);
        let stopped_at = written();
        assert!(stopped_at > 0, "it never wrote");
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(written(), stopped_at, "it writes on");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// D175: an answer that follows a run sends whole captions as they come,
    /// says something at least every 8 seconds, and breaks off when the run
    /// fails.
    #[tokio::test]
    async fn an_answer_follows_the_captions_being_written() {
        use futures_util::StreamExt;
        use std::io::Write;
        let (dir, copies, run) = captions();
        let [(part, copy)] = copies;
        let answer = || {
            let response = follow(part.clone(), copy.clone(), run.subscribe()).into_response();
            let mut body = response.into_body().into_data_stream();
            async move { body.next().await.map(|c| (c.map(|c| c.to_vec()), body)) }
        };
        // Before FFmpeg has opened its file.
        let (first, mut body) = answer().await.unwrap();
        assert_eq!(first.unwrap(), b"WEBVTT\n\n");
        let asked = std::time::Instant::now();
        let quiet = body.next().await.unwrap().unwrap();
        assert_eq!(&quiet[..], b"\n");
        assert!(asked.elapsed() < std::time::Duration::from_secs(6));

        let mut file = std::fs::File::create(&part).unwrap();
        file.write_all(b"WEBVTT\n\n00:01.000 --> 00:02.000\nOne\n\n00:03.000 --> 00:")
            .unwrap();
        let one = body.next().await.unwrap().unwrap();
        assert_eq!(&one[..], b"\n00:01.000 --> 00:02.000\nOne\n\n");
        file.write_all(b"04.000\nTwo\n").unwrap();
        let (first, mut late) = answer().await.unwrap();
        assert_eq!(first.unwrap(), b"WEBVTT\n\n");
        std::fs::rename(&part, &copy).unwrap();
        run.send_replace(Taking::Done);
        let two = body.next().await.unwrap().unwrap();
        assert_eq!(&two[..], b"00:03.000 --> 00:04.000\nTwo\n");
        assert!(body.next().await.is_none(), "the end");
        // One that hadn't read any yet reads the copy.
        let both = late.next().await.unwrap().unwrap();
        assert_eq!(both.len(), one.len() + two.len());
        assert!(late.next().await.is_none());

        run.send_replace(Taking::Running);
        let (_, mut body) = answer().await.unwrap();
        run.send_replace(Taking::Failed(asked));
        assert!(body.next().await.unwrap().is_err(), "not the end");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_channel_token_opens_only_its_channel_and_a_file_token_only_its_file() {
        let state = PlaybackState::new();
        let (id, profile) = (Uuid::new_v4(), Uuid::new_v4());
        let channel = make_channel_token(&state, id, profile, None);
        let file = make_token(&state, id, profile, None);
        // Even for the same id, neither scope stands in for the other.
        assert!(matches!(
            verify_scoped(&state, &channel, id, Some(CHANNEL_SCOPE)),
            TokenCheck::Valid(p, None) if p == profile
        ));
        assert!(matches!(
            verify_token(&state, &channel, id),
            TokenCheck::Invalid
        ));
        assert!(matches!(
            verify_token(&state, &file, id),
            TokenCheck::Valid(..)
        ));
        assert!(matches!(
            verify_scoped(&state, &file, id, Some(CHANNEL_SCOPE)),
            TokenCheck::Invalid
        ));
        // Another channel, or a forged one: refused.
        assert!(matches!(
            verify_scoped(&state, &channel, Uuid::new_v4(), Some(CHANNEL_SCOPE)),
            TokenCheck::Invalid
        ));
        let other = PlaybackState::new();
        assert!(matches!(
            verify_scoped(&other, &channel, id, Some(CHANNEL_SCOPE)),
            TokenCheck::Invalid
        ));
        // An admin stop revokes the channel's tokens for that profile;
        // a token minted after it works.
        revoke_tokens(&state, profile, id);
        assert!(matches!(
            verify_scoped(&state, &channel, id, Some(CHANNEL_SCOPE)),
            TokenCheck::Revoked
        ));
        std::thread::sleep(std::time::Duration::from_millis(2));
        let fresh = make_channel_token(&state, id, profile, None);
        assert!(matches!(
            verify_scoped(&state, &fresh, id, Some(CHANNEL_SCOPE)),
            TokenCheck::Valid(..)
        ));
    }

    #[test]
    fn a_live_report_writes_no_watch_state() {
        let id = Uuid::new_v4();
        assert_eq!(report_target(LIVETV_CHANNEL, id), ReportTarget::Live);
        assert_eq!(report_target("movie", id), ReportTarget::Video);
        assert_eq!(report_target("episode", id), ReportTarget::Video);
        assert_eq!(
            report_target("audiobook", id),
            ReportTarget::Listen(crate::listening::Target::Book(id))
        );
        assert_eq!(
            report_target(PODCAST_EPISODE, id),
            ReportTarget::Listen(crate::listening::Target::Episode(id))
        );
        let body: ReportBody =
            serde_json::from_value(serde_json::json!({ "channel_id": id })).unwrap();
        assert_eq!(body.channel_id, Some(id));
        assert!(body.item_id.is_nil());
    }

    #[test]
    fn the_aac_fallback_recipe() {
        // Stereo (or unknown): 128 kb/s AAC, first audio stream only,
        // index at the front, written under the part name.
        let args = audio_fallback_args("/media/b/01.opus", false, Some(2), false);
        assert_eq!(after(&args, "-i"), Some("/media/b/01.opus"));
        assert_eq!(after(&args, "-map"), Some("0:a:0"));
        assert_eq!(after(&args, "-c:a"), Some("aac"));
        assert_eq!(after(&args, "-b:a"), Some("128k"));
        assert_eq!(after(&args, "-movflags"), Some("+faststart"));
        assert_eq!(after(&args, "-f"), Some("mp4"));
        assert_eq!(args.last().map(|s| s.as_str()), Some(AUDIO_FALLBACK_PART));
        assert!(!args.iter().any(|a| a == "-ac"));
        assert_eq!(
            after(&audio_fallback_args("x", false, None, false), "-b:a"),
            Some("128k")
        );
        // Mono stays mono, at half the rate; surround folds to stereo.
        let mono = audio_fallback_args("x", false, Some(1), false);
        assert_eq!(after(&mono, "-b:a"), Some("64k"));
        assert!(!mono.iter().any(|a| a == "-ac"));
        let surround = audio_fallback_args("x", false, Some(6), false);
        assert_eq!(after(&surround, "-b:a"), Some("128k"));
        assert_eq!(after(&surround, "-ac"), Some("2"));
        // AAC in the wrong container is copied, not re-encoded.
        let copy = audio_fallback_args("x.aac", true, Some(2), false);
        assert_eq!(after(&copy, "-c:a"), Some("copy"));
        assert!(!copy.iter().any(|a| a == "-b:a"));
        // A song is made at twice the rate, with the careful coder.
        let song = audio_fallback_args("x.flac", false, Some(2), true);
        assert_eq!(after(&song, "-b:a"), Some("256k"));
        assert!(!song.iter().any(|a| a == "-aac_coder"));
    }

    #[test]
    fn a_changed_source_or_recipe_changes_the_stamp() {
        let t = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let a = audio_fallback_stamp(1000, t);
        assert!(a.starts_with(AUDIO_FALLBACK_RECIPE));
        assert_ne!(a, audio_fallback_stamp(1001, t));
        assert_ne!(
            a,
            audio_fallback_stamp(1000, t + chrono::Duration::microseconds(1))
        );
        // Never the video remux's empty stamp.
        assert!(!a.is_empty());
    }

    /// CL5 (reading 3): the canonical names, the `firetv` alias, the
    /// audio profile each one decides with, and the 400 for the rest.
    #[test]
    fn audio_client_names_and_their_profiles() {
        let cases = [
            ("web", ClientKind::Web, "web", "web"),
            ("android", ClientKind::AndroidPhone, "android", "android"),
            ("androidtv", ClientKind::AndroidTv, "androidtv", "android"),
            ("firetv", ClientKind::AndroidTv, "androidtv", "android"),
            ("ios", ClientKind::Ios, "ios", "apple"),
            ("tvos", ClientKind::TvOs, "tvos", "apple"),
        ];
        for (name, kind, canonical, profile) in cases {
            let parsed = audio_client(Some(name)).unwrap();
            assert_eq!(parsed, Some(kind), "{name}");
            assert_eq!(client_name(kind), canonical, "{name}");
            assert_eq!(
                parlour_playback::audio_profile_for(kind).name,
                profile,
                "{name}"
            );
            assert!(CLIENT_NAMES.split(", ").any(|n| n == name), "{name}");
        }
        assert_eq!(CLIENT_NAMES.split(", ").count(), cases.len());
        // No name: AB3's answer. Anything else: refused, never guessed.
        assert_eq!(audio_client(None).unwrap(), None);
        for bad in ["", "IOS", "Android", "fire-tv", "apple", "roku", " ios"] {
            match audio_client(Some(bad)) {
                Err(AppError::BadRequest(msg)) => {
                    assert!(msg.contains(CLIENT_NAMES), "{msg}")
                }
                other => panic!("{bad:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn audio_plans_name_the_delivery_and_the_canonical_client() {
        let direct = AudioPlanDto::new(parlour_core::PlaybackPlan::direct(), ClientKind::Ios);
        assert_eq!(
            (
                direct.action.as_str(),
                direct.mode,
                direct.delivery,
                direct.client
            ),
            ("DirectPlay", "direct_play", "file", "ios")
        );
        let copy = AudioPlanDto::new(
            parlour_playback::decide_audio(Some("aac"), Some("aac"), ClientKind::AndroidTv),
            ClientKind::AndroidTv,
        );
        assert_eq!(
            (
                copy.action.as_str(),
                copy.reason.as_str(),
                copy.mode,
                copy.delivery,
                copy.client
            ),
            ("Remux", "ContainerUnsupported", "copy", "aac", "androidtv")
        );
        let convert = AudioPlanDto::new(
            parlour_playback::decide_audio(Some("flac"), Some("flac"), ClientKind::AndroidPhone),
            ClientKind::AndroidPhone,
        );
        assert_eq!(
            (
                convert.action.as_str(),
                convert.reason.as_str(),
                convert.mode,
                convert.delivery
            ),
            ("Transcode", "CodecUnsupported", "transcode", "aac")
        );
    }

    #[test]
    fn client_profile_names() {
        assert_eq!(parse_client(Some("web")), Some(ClientKind::Web));
        assert_eq!(parse_client(Some("firetv")), Some(ClientKind::AndroidTv));
        assert_eq!(parse_client(Some("androidtv")), Some(ClientKind::AndroidTv));
        assert_eq!(parse_client(Some("roku")), None);
        assert_eq!(parse_client(None), None);
        for c in [
            ClientKind::Web,
            ClientKind::AndroidPhone,
            ClientKind::AndroidTv,
            ClientKind::Ios,
            ClientKind::TvOs,
        ] {
            assert_eq!(parse_client(Some(client_name(c))), Some(c));
        }
    }

    #[test]
    fn a_remux_writes_an_event_playlist_and_tags_only_hevc_as_hvc1() {
        for sound in [RemuxSound::Copy, RemuxSound::Aac] {
            let h264 = remux_args("/media/a.mkv", Some("h264"), sound, 0);
            assert_eq!(after(&h264, "-i"), Some("/media/a.mkv"));
            assert_eq!(after(&h264, "-hls_playlist_type"), Some("event"));
            assert_eq!(after(&h264, "-hls_flags"), Some("temp_file"));
            assert_eq!(h264.last().map(String::as_str), Some(REMUX_PLAYLIST));
            assert_eq!(after(&h264, "-tag:v"), None);
            assert_eq!(
                after(&remux_args("/media/a.mkv", None, sound, 0), "-tag:v"),
                None
            );

            for codec in ["hevc", "HEVC"] {
                let hevc = remux_args("/media/b.mkv", Some(codec), sound, 0);
                assert_eq!(after(&hevc, "-tag:v"), Some("hvc1"), "{codec}");
                // An output option: after the input, before the muxer's.
                let at = |flag: &str| hevc.iter().position(|a| a == flag).unwrap();
                assert!(
                    at("-i") < at("-tag:v") && at("-tag:v") < at("-f"),
                    "{hevc:?}"
                );
            }
        }
    }

    /// T22: the plain remux copies both streams; the other copies the
    /// video and converts the sound to stereo AAC at 48 kHz.
    #[test]
    fn a_remux_copies_the_sound_or_converts_it_to_stereo_aac() {
        let copy = remux_args("/media/a.mkv", Some("h264"), RemuxSound::Copy, 0);
        assert_eq!(after(&copy, "-c"), Some("copy"));
        assert_eq!(after(&copy, "-c:a"), None);

        let aac = remux_args("/media/a.mkv", Some("h264"), RemuxSound::Aac, 0);
        assert_eq!(after(&aac, "-c"), None, "{aac:?}");
        assert_eq!(after(&aac, "-c:v"), Some("copy"));
        assert_eq!(after(&aac, "-c:a"), Some("aac"));
        assert_eq!(after(&aac, "-ac"), Some("2"));
        assert_eq!(after(&aac, "-ar"), Some("48000"));
        assert_eq!(after(&aac, "-b:a"), Some("192k"));
        // The same streams as the plain remux: the first video, and the
        // first sound if there is one.
        for args in [&copy, &aac] {
            let maps: Vec<&str> = args
                .iter()
                .enumerate()
                .filter(|(_, a)| *a == "-map")
                .map(|(i, _)| args[i + 1].as_str())
                .collect();
            assert_eq!(maps, ["0:v:0", "0:a:0?"], "{args:?}");
        }
    }

    #[test]
    fn each_remux_has_its_own_folder_address_and_stamp() {
        assert_eq!(RemuxSound::Copy.folder(), "remux");
        assert_eq!(RemuxSound::Aac.folder(), "remux-aac");
        assert_eq!(RemuxSound::Copy.route(), "hls");
        assert_eq!(RemuxSound::Aac.route(), "hls-aac");
        // The cache manager (T21) owns both folders, as video remuxes.
        let id = Uuid::new_v4();
        for sound in [RemuxSound::Copy, RemuxSound::Aac] {
            assert_eq!(
                crate::cache::parse_key(&format!("{}/{id}", sound.folder())),
                Some((crate::cache::Kind::Remux, id)),
                "{sound:?}"
            );
        }
        let t = Utc::now();
        assert_ne!(
            remux_stamp(RemuxSound::Copy, 1_000, t, 0),
            remux_stamp(RemuxSound::Aac, 1_000, t, 0)
        );
        assert!(remux_stamp(RemuxSound::Aac, 1_000, t, 0).starts_with(REMUX_AAC_RECIPE));
    }

    #[test]
    fn a_remux_stamp_changes_with_the_file() {
        let t = DateTime::parse_from_rfc3339("2026-12-12T08:00:00.123456Z")
            .unwrap()
            .with_timezone(&Utc);
        let stamp = remux_stamp(RemuxSound::Copy, 1_000, t, 0);
        assert!(stamp.starts_with(REMUX_RECIPE), "{stamp}");
        // T22 changes nothing for the plain remux: T20's copies are kept.
        assert_eq!(stamp, "remux-2:1000:1797062400123456");
        assert_eq!(stamp, remux_stamp(RemuxSound::Copy, 1_000, t, 0));
        assert_ne!(
            stamp,
            remux_stamp(RemuxSound::Copy, 1_001, t, 0),
            "a new size"
        );
        assert_ne!(
            stamp,
            remux_stamp(
                RemuxSound::Copy,
                1_000,
                t + chrono::Duration::microseconds(1),
                0
            ),
            "a new mtime"
        );
        // P3's remuxes were stamped with nothing, so they are made again.
        assert_ne!(stamp, "");
    }

    #[test]
    fn a_served_remux_playlist_starts_at_the_beginning() {
        let growing = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-PLAYLIST-TYPE:EVENT\n\
                       #EXTINF:6.000000,\nseg-00000.m4s\n";
        let served = playlist_from_start(growing);
        assert_eq!(
            served.lines().take(3).collect::<Vec<_>>(),
            ["#EXTM3U", "#EXT-X-START:TIME-OFFSET=0", "#EXT-X-VERSION:7"]
        );
        assert!(served.ends_with("seg-00000.m4s\n"), "{served}");
        // Once is enough, and anything that isn't a playlist is left be.
        assert_eq!(playlist_from_start(&served), served);
        assert_eq!(playlist_from_start("not a playlist"), "not a playlist");
    }

    #[test]
    fn a_served_playlist_carries_the_token_on_every_address() {
        let master = "#EXTM3U\n\
            #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",URI=\"audio/playlist.m3u8\",DEFAULT=YES\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"avc1.64001f,mp4a.40.2\",AUDIO=\"aud\"\n\
            720p/playlist.m3u8\n";
        let served = tokened_playlist(master, Some("ab-c.d_e"));
        assert!(
            served.contains("URI=\"audio/playlist.m3u8?token=ab-c.d_e\",DEFAULT=YES\n"),
            "{served}"
        );
        assert!(
            served.contains("\n720p/playlist.m3u8?token=ab-c.d_e\n"),
            "{served}"
        );
        // Other quoted attributes are left be.
        assert!(
            served.contains("CODECS=\"avc1.64001f,mp4a.40.2\""),
            "{served}"
        );

        let media = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:6.0,\nseg-00000.m4s?x=1\n";
        let served = tokened_playlist(media, Some("t.s"));
        assert!(
            served.contains("#EXT-X-MAP:URI=\"init.mp4?token=t.s\"\n"),
            "{served}"
        );
        assert!(
            served.contains("\nseg-00000.m4s?x=1&token=t.s\n"),
            "{served}"
        );

        assert_eq!(tokened_playlist(media, None), media);
        // A value that isn't a token's shape is never echoed back.
        assert_eq!(tokened_playlist(media, Some("a\"\nseg")), media);
    }

    #[test]
    fn a_films_place_opens_the_right_part() {
        let parts = |lengths: &[Option<i64>]| -> Vec<Part> {
            let known: Option<Vec<i64>> = lengths.iter().copied().collect();
            (0..lengths.len())
                .map(|i| Part {
                    id: Uuid::from_u128(i as u128),
                    part_index: i as i32 + 1,
                    available: true,
                    duration_ms: lengths[i],
                    start_ms: known.as_ref().map(|k| k[..i].iter().sum()),
                    total_ms: known.as_ref().map(|k| k.iter().sum()),
                })
                .collect()
        };
        let known = parts(&[Some(10_000), Some(20_000), Some(5_000)]);
        for (position, place) in [
            (0, (0, 0)),
            (7_999, (0, 7_999)),
            (8_000, (1, 0)),
            (10_000, (1, 0)),
            (17_000, (1, 7_000)),
            (28_500, (2, 0)),
            // The last part has no next one.
            (34_900, (2, 4_900)),
        ] {
            assert_eq!(place_in_parts(&known, None, position), place, "{position}");
        }
        // One length unknown: the place is in the file last played.
        let loose = parts(&[Some(10_000), None]);
        let file = |i: u128| Some(Uuid::from_u128(i));
        assert_eq!(place_in_parts(&loose, file(1), 3_000), (1, 3_000));
        assert_eq!(place_in_parts(&loose, file(0), 9_000), (1, 0));
        assert_eq!(place_in_parts(&loose, None, 3_000), (0, 3_000));
    }
}

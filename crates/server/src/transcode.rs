//! T3 (D74): video transcode sessions, on the CPU.
//!
//! A **session** is one viewer's playback of one file at one plan: its
//! own folder under the cache (`transcode/<session id>`), and at most one
//! FFmpeg at a time writing every rung and the sound into it
//! (`parlour_transcode::Software::build_args`).
//!
//! - **The playlists are the server's** (`parlour_transcode::hls`): the
//!   whole film, listed from its length, so a seek can go anywhere.
//! - **A segment** on disk is served. One just ahead of FFmpeg is waited
//!   for, up to [`WAIT_AHEAD`]. Any other (a seek) starts FFmpeg again at
//!   that segment; the run gives it the timestamps a run from the start
//!   would.
//! - **At most [`MAX_SESSIONS`] run FFmpeg at once.** A session started
//!   while both are taken waits, and its master playlist says so
//!   (`transcode_queued`), as a queued remux's does.
//! - **A session ends** with the stopped report, a newer playback-info
//!   for the same device and file, or [`IDLE`] without a request. Its
//!   FFmpeg is stopped and its folder deleted (until T13 keeps segments).
//! - FFmpeg runs as T30's cache jobs do (`run_watched`): stdin closed,
//!   `kill_on_drop`, stopped after [`STALL`] without progress, and its
//!   last stderr lines kept.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use tokio::time::Instant;
use uuid::Uuid;

use parlour_transcode::hls::{self, Output};
use parlour_transcode::{HwBackend, Job, Software};

use crate::auth::Credential;
use crate::error::AppError;
use crate::http::AppState;
use crate::playback::MaybeUser;

/// Provisional CPU limit (D74). T11 measures the real budget.
pub const MAX_SESSIONS: usize = 2;

/// How long a request for a segment just ahead of FFmpeg waits for it:
/// two segment durations.
pub const WAIT_AHEAD: Duration = Duration::from_secs(2 * hls::SEGMENT_SECS as u64);

/// How far ahead of FFmpeg's next segment a request still waits for it
/// rather than starting FFmpeg again there.
pub const AHEAD_SEGMENTS: u32 = 2;

/// A session with no request for this long ends: its viewer has gone
/// without a stopped report (a closed tab). Players ask every few
/// seconds while they play, and buffer a minute at most.
pub const IDLE: Duration = Duration::from_secs(120);

/// A run with no progress for this long is stopped (T30's rule).
pub const STALL: Duration = Duration::from_secs(60);

/// The sessions' folder under the cache folder.
pub const DIR: &str = "transcode";

/// One session.
struct Session {
    device: Credential,
    /// Now Playing's id, assigned by the start report.
    playback_id: Option<Uuid>,
    profile_id: Uuid,
    file_id: Uuid,
    src: String,
    out: Output,
    dir: PathBuf,
    /// The segment the session's first run starts at: where the viewer
    /// resumes. The playlists name it as the start.
    first: u32,
    /// The run writing now, if any: the segment it started at, and how
    /// to stop it.
    run: Option<Run>,
    /// A slot is held while a run is; `None` while waiting for one.
    slot: Option<tokio::sync::OwnedSemaphorePermit>,
    /// Why the last run failed, if it did: every later request is told.
    failed: Option<Failure>,
    last_request: Instant,
}

#[derive(Clone, Copy)]
enum Failure {
    NoRoom,
    Conversion,
}

impl From<Failure> for AppError {
    fn from(reason: Failure) -> Self {
        match reason {
            Failure::NoRoom => Self::NoRoom(
                "there isn't enough free space on the server to convert this video".into(),
            ),
            Failure::Conversion => {
                Self::ConversionFailed("this video could not be converted for the browser".into())
            }
        }
    }
}

struct Run {
    start: u32,
    next: u32,
    task: tokio::task::JoinHandle<()>,
    /// Bumped per run: a run that ends after a newer one began changes
    /// nothing.
    id: u64,
}

/// Every session, and the slots their runs share.
pub struct Sessions {
    sessions: Mutex<HashMap<Uuid, Session>>,
    slots: Arc<tokio::sync::Semaphore>,
    next_run: std::sync::atomic::AtomicU64,
    /// Tests shorten these.
    timings: Mutex<Timings>,
}

#[derive(Clone, Copy)]
struct Timings {
    idle: Duration,
    stall: Duration,
}

impl Sessions {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            slots: Arc::new(tokio::sync::Semaphore::new(MAX_SESSIONS)),
            next_run: std::sync::atomic::AtomicU64::new(1),
            timings: Mutex::new(Timings {
                idle: IDLE,
                stall: STALL,
            }),
        }
    }

    /// Tests: how long a session may go without a request, and a run
    /// without progress.
    pub fn set_timings(&self, idle: Duration, stall: Duration) {
        *self.timings.lock().unwrap() = Timings { idle, stall };
    }

    /// How many sessions there are, running or waiting.
    pub fn len(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for Sessions {
    fn default() -> Self {
        Self::new()
    }
}

fn ffmpeg_command() -> String {
    std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// Start a session for `profile_id` playing `file_id` from `start_ms`,
/// replacing any on this device for the same file. Its first run
/// starts at once if a slot is free, and otherwise when one frees.
pub(crate) fn start(
    app: &AppState,
    device: Credential,
    profile_id: Uuid,
    file_id: Uuid,
    src: String,
    out: Output,
    start_ms: i64,
) -> Uuid {
    let id = Uuid::new_v4();
    let last = hls::segment_count(out.duration_ms).saturating_sub(1);
    let seg_ms = i64::from(hls::SEGMENT_SECS) * 1000;
    let first = u32::try_from(start_ms.max(0) / seg_ms)
        .unwrap_or(0)
        .min(last);
    let dir = app.playback.cache_dir.join(DIR).join(id.to_string());
    {
        let mut sessions = app.transcodes.sessions.lock().unwrap();
        end_matching(&mut sessions, |_, s| {
            s.device == device && s.file_id == file_id
        });
        sessions.insert(
            id,
            Session {
                device,
                playback_id: None,
                profile_id,
                file_id,
                src,
                out,
                dir,
                first,
                run: None,
                slot: app.transcodes.slots.clone().try_acquire_owned().ok(),
                failed: None,
                last_request: Instant::now(),
            },
        );
        run_from(app, id, sessions.get_mut(&id).unwrap(), first);
    }
    tracing::info!(session = %id, file = %file_id, segment = first, "transcode session started");
    id
}

fn end_matching(sessions: &mut HashMap<Uuid, Session>, matches: impl Fn(Uuid, &Session) -> bool) {
    let ids: Vec<_> = sessions
        .iter()
        .filter_map(|(id, s)| matches(*id, s).then_some(*id))
        .collect();
    for id in ids {
        let session = sessions.remove(&id).unwrap();
        tokio::spawn(async move {
            if let Some(run) = session.run {
                run.task.abort();
                let _ = run.task.await;
            }
            drop(session.slot);
            let _ = tokio::fs::remove_dir_all(session.dir).await;
        });
    }
}

/// Bind a report only to the device that opened the stream. A recovery
/// reload can replace its transcode without a new start report.
pub(crate) fn report(app: &AppState, device: Credential, id: Uuid, playback_id: Uuid) {
    let mut sessions = app.transcodes.sessions.lock().unwrap();
    if let Some(s) = sessions.get_mut(&id).filter(|s| s.device == device) {
        s.playback_id = Some(playback_id);
        s.last_request = Instant::now();
    }
}

pub(crate) fn admin_stop(app: &AppState, playback_id: Uuid) {
    end_matching(&mut app.transcodes.sessions.lock().unwrap(), |_, s| {
        s.playback_id == Some(playback_id)
    });
}

/// A delayed stop from an older player must not end its replacement.
pub(crate) fn end_for(app: &AppState, device: Credential, file: Uuid, session: Option<Uuid>) {
    let mut sessions = app.transcodes.sessions.lock().unwrap();
    end_matching(&mut sessions, |id, s| {
        s.device == device && s.file_id == file && session.is_none_or(|v| v == id)
    });
}

/// Start the session's FFmpeg at `segment`, stopping the run it has.
/// Without a slot it takes one, waiting for it if need be.
fn run_from(app: &AppState, id: Uuid, s: &mut Session, segment: u32) {
    let run_id = app
        .transcodes
        .next_run
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let app2 = app.clone();
    let old = s.run.take();
    if let Some(run) = &old {
        run.task.abort();
    }
    let task = tokio::spawn(async move {
        if let Some(run) = old {
            let _ = run.task.await;
        }
        run_task(app2, id, segment, run_id).await
    });
    s.run = Some(Run {
        start: segment,
        next: segment,
        task,
        id: run_id,
    });
    s.failed = None;
}

async fn run_task(app: AppState, id: Uuid, segment: u32, run_id: u64) {
    // A slot first: the session's own, or a free one.
    let has_slot = app
        .transcodes
        .sessions
        .lock()
        .unwrap()
        .get(&id)
        .is_some_and(|s| s.slot.is_some());
    if !has_slot {
        let Ok(permit) = app.transcodes.slots.clone().acquire_owned().await else {
            return;
        };
        let mut sessions = app.transcodes.sessions.lock().unwrap();
        match sessions.get_mut(&id) {
            Some(s) if s.run.as_ref().is_some_and(|r| r.id == run_id) => s.slot = Some(permit),
            _ => return,
        }
    }
    let (src, out, dir) = {
        let sessions = app.transcodes.sessions.lock().unwrap();
        let Some(s) = sessions.get(&id) else { return };
        (s.src.clone(), s.out.clone(), s.dir.clone())
    };
    // T21: room for what the whole film's rungs and sound take, before
    // the first run writes anything.
    if !dir.exists() {
        let kbps: u64 = out.rungs.iter().map(|r| u64::from(r.max_kbps)).sum::<u64>()
            + out.audio.map_or(0, |(a, _)| u64::from(a.kbps));
        let bytes = kbps.saturating_mul(out.duration_ms) / 8;
        if !crate::cache::make_room(&app, &dir, bytes).await {
            finish(&app, id, run_id, Some(Failure::NoRoom));
            return;
        }
    }
    for folder in out
        .rungs
        .iter()
        .map(|r| r.name)
        .chain(out.audio.map(|_| hls::AUDIO_FOLDER))
    {
        if let Err(error) = tokio::fs::create_dir_all(dir.join(folder)).await {
            tracing::warn!(session = %id, %error, "could not create transcode folder");
            finish(&app, id, run_id, Some(Failure::Conversion));
            return;
        }
    }
    let job = Job {
        src: &src,
        out: &out,
        start_segment: segment,
    };
    let mut args: Vec<String> = parlour_transcode::ffmpeg::PROGRESS_ARGS
        .iter()
        .map(|a| a.to_string())
        .collect();
    args.extend(Software.build_args(&job));
    tracing::info!(session = %id, segment, command = %args.join(" "), "transcode run");
    let stall = app.transcodes.timings.lock().unwrap().stall;
    use parlour_transcode::ffmpeg::{self as ff, Watched};
    let result = ff::run_watched(&ffmpeg_command(), &args, &dir, stall).await;
    let why = match result {
        Ok(run) => {
            let said = |what: String| match run.stderr_tail.as_str() {
                "" => what,
                tail => format!("{what}: {tail}"),
            };
            match run.end {
                Watched::Exited(s) if s.success() => None,
                Watched::Exited(s) => Some(said(format!("ffmpeg exited {s}"))),
                Watched::Stalled(limit) => Some(said(ff::stall_message(limit))),
            }
        }
        Err(e) => Some(format!("ffmpeg {e}")),
    };
    if let Some(why) = &why {
        tracing::warn!(session = %id, %why, "transcode run failed");
    }
    finish(&app, id, run_id, why.map(|_| Failure::Conversion));
}

// Release the slot on both success and failure, never on behalf of a newer run.
fn finish(app: &AppState, id: Uuid, run_id: u64, failed: Option<Failure>) {
    let mut sessions = app.transcodes.sessions.lock().unwrap();
    if let Some(s) = sessions.get_mut(&id) {
        if s.run.as_ref().is_some_and(|r| r.id == run_id) {
            s.run = None;
            s.slot = None;
            s.failed = failed;
        }
    }
}

/// End the sessions nobody has asked anything of for the idle time.
fn reap(app: &AppState) {
    let idle = app.transcodes.timings.lock().unwrap().idle;
    let mut sessions = app.transcodes.sessions.lock().unwrap();
    end_matching(&mut sessions, |_, s| s.last_request.elapsed() > idle);
}

/// Spawn the reaper: every few seconds, the idle sessions end.
pub async fn start_reaper(app: AppState) {
    // No session survives a restart. This tree is outside the remux index.
    let _ = tokio::fs::remove_dir_all(app.playback.cache_dir.join(DIR)).await;
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            reap(&app);
        }
    });
}

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

/// What a session's address asks for, once checked.
enum Asset {
    Master,
    Playlist(usize),
    Init(usize),
    Segment(usize, u32),
}

/// The rendition named `folder`: a rung's place, or the sound's after
/// them.
fn rendition(out: &Output, folder: &str) -> Option<usize> {
    if let Some(i) = out.rungs.iter().position(|r| r.name == folder) {
        return Some(i);
    }
    (folder == hls::AUDIO_FOLDER && out.audio.is_some()).then_some(out.rungs.len())
}

fn parse_asset(out: &Output, path: &str) -> Option<Asset> {
    if path == "master.m3u8" {
        return Some(Asset::Master);
    }
    let (folder, name) = path.split_once('/')?;
    let place = rendition(out, folder)?;
    if name == "playlist.m3u8" {
        return Some(Asset::Playlist(place));
    }
    if name == hls::init_name(out, place) {
        return Some(Asset::Init(place));
    }
    let n: u32 = name
        .strip_prefix("seg-")?
        .strip_suffix(".m4s")?
        .parse()
        .ok()?;
    (n < hls::segment_count(out.duration_ms) && name == hls::segment_name(n))
        .then_some(Asset::Segment(place, n))
}

fn not_yet(queued: bool) -> Response {
    let (code, message) = if queued {
        (
            "transcode_queued",
            "waiting for another video to finish converting",
        )
    } else {
        ("transcode_running", "converting the video")
    };
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "2")],
        Json(serde_json::json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

fn playlist(text: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/vnd.apple.mpegurl"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        text,
    )
        .into_response()
}

/// `GET /api/v1/transcode/{session}/{*path}`: a session's master
/// playlist, its renditions' playlists, init segments and segments.
async fn serve(
    State(app): State<AppState>,
    user: MaybeUser,
    UrlPath((id, path)): UrlPath<(Uuid, String)>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    reap(&app);
    let file_id = app
        .transcodes
        .sessions
        .lock()
        .unwrap()
        .get(&id)
        .map(|s| s.file_id)
        .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
    let profile =
        crate::playback::authorise_media(&app, file_id, q.token.as_deref(), user.0.as_ref())
            .await?;
    let (out, dir, first) = {
        let mut sessions = app.transcodes.sessions.lock().unwrap();
        let s = sessions
            .get_mut(&id)
            .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
        if s.profile_id != profile {
            return Err(AppError::NotFound("transcode session".into()));
        }
        s.last_request = Instant::now();
        if let Some(reason) = s.failed {
            return Err(reason.into());
        }
        (s.out.clone(), s.dir.clone(), s.first)
    };
    let asset = parse_asset(&out, &path).ok_or_else(|| AppError::NotFound("not found".into()))?;
    let start_secs = first * hls::SEGMENT_SECS;
    match asset {
        Asset::Master => {
            // Served once the first run's first segment is there, so the
            // player's wait says what it waits for.
            let ready = out
                .rungs
                .iter()
                .all(|r| dir.join(r.name).join(hls::segment_name(first)).exists());
            if !ready {
                let queued = app
                    .transcodes
                    .sessions
                    .lock()
                    .unwrap()
                    .get(&id)
                    .is_some_and(|s| s.run.is_some() && s.slot.is_none());
                return Ok(not_yet(queued));
            }
            Ok(playlist(hls::master_playlist(&out)))
        }
        Asset::Playlist(place) => Ok(playlist(hls::media_playlist(
            out.duration_ms,
            &hls::init_name(&out, place),
            start_secs,
        ))),
        Asset::Init(place) => {
            let folder = folder_of(&out, place);
            let file = dir.join(folder).join(hls::init_name(&out, place));
            if !file.exists() {
                wait_for(&app, id, &file, first).await?;
            }
            serve_file(&file, None).await
        }
        Asset::Segment(place, n) => {
            let file = dir.join(folder_of(&out, place)).join(hls::segment_name(n));
            if !file.exists() {
                wait_for(&app, id, &file, n).await?;
            }
            serve_file(&file, Some(n)).await
        }
    }
}

fn folder_of(out: &Output, place: usize) -> &str {
    out.rungs.get(place).map_or(hls::AUDIO_FOLDER, |r| r.name)
}

/// The segment a run would write next: the first of its own not on
/// disk in every rendition.
fn next_segment(out: &Output, dir: &Path, from: u32) -> u32 {
    let count = hls::segment_count(out.duration_ms);
    (from..count)
        .find(|n| {
            !out.rungs
                .iter()
                .all(|r| dir.join(r.name).join(hls::segment_name(*n)).exists())
        })
        .unwrap_or(count)
}

/// Wait for `file`, segment `n`: when a run is writing towards it, up to
/// [`WAIT_AHEAD`]; otherwise (a seek, or no run) FFmpeg starts again at
/// `n` first.
async fn wait_for(app: &AppState, id: Uuid, file: &Path, n: u32) -> Result<(), AppError> {
    {
        let mut sessions = app.transcodes.sessions.lock().unwrap();
        let s = sessions
            .get_mut(&id)
            .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
        let restart = match &mut s.run {
            Some(run) if n >= run.start => {
                // Don't rescan the whole film under the registry lock.
                run.next = next_segment(&s.out, &s.dir, run.next);
                n > run.next.saturating_add(AHEAD_SEGMENTS)
            }
            _ => true,
        };
        if restart && !file.exists() {
            run_from(app, id, s, n);
        }
    }
    let deadline = Instant::now() + WAIT_AHEAD;
    loop {
        if file.exists() {
            return Ok(());
        }
        let failed = app
            .transcodes
            .sessions
            .lock()
            .unwrap()
            .get(&id)
            .ok_or_else(|| AppError::NotFound("transcode session".into()))?
            .failed;
        if let Some(reason) = failed {
            return Err(reason.into());
        }
        if Instant::now() >= deadline {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn serve_file(file: &Path, segment: Option<u32>) -> Result<Response, AppError> {
    match tokio::fs::read(file).await {
        Ok(mut bytes) => {
            let content_type = if let Some(n) = segment {
                hls::align_fragment(&mut bytes, n)
                    .ok_or_else(|| AppError::ConversionFailed("invalid video fragment".into()))?;
                "video/iso.segment"
            } else {
                "video/mp4"
            };
            Ok(([(header::CONTENT_TYPE, content_type)], bytes).into_response())
        }
        // Not there in time: the player asks again.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(not_yet(false)),
        Err(e) => {
            tracing::warn!(error = %e, "could not read transcode fragment");
            Err(Failure::Conversion.into())
        }
    }
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/transcode/{session}/{*path}", get(serve))
}

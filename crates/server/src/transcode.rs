//! T3 (D74) and T13 (D75): video transcode sessions, on the CPU, and the
//! converted ladders they share in the cache.
//!
//! - **A ladder** is one file converted at one plan: a folder in the
//!   cache, `hls/<file id>/<ladder key>/`, with a folder per rendition
//!   holding `init.mp4` and `seg-NNNNN.m4s`. The key ([`ladder_key`])
//!   hashes the source's stamp, the recipe's version, the backend and
//!   the renditions, so a copy made another way is never mixed in. A
//!   ladder stays when its viewers go; the cache manager keeps it within
//!   the cache's budget (`cache.rs`).
//! - **A session** is one viewer's playback of one file: its own address
//!   (`/api/v1/transcode/<session id>/`) over a ladder. Many sessions can
//!   share one ladder. Each claims its ladder's folder, so no sweep
//!   deletes it while it is watched.
//! - **A run** is one FFmpeg writing a ladder from one segment on
//!   (the ladder's backend's `build_args`: the first of NVENC, QSV,
//!   VA-API and software whose test passed, T26). A session asking for a
//!   segment a run is heading to (up to [`AHEAD_SEGMENTS`] past its
//!   next) joins that run. Any other missing segment starts a run at the
//!   first segment missing from there: a segment on disk is never made
//!   again. A run stops when nobody is attached to it, and when it
//!   reaches the segments a later run of the same ladder is making.
//! - **The ahead window (T12, D76)** ([`window`]): a run stops once it
//!   is more than [`AHEAD_WINDOW`] segments past the furthest segment
//!   its viewers last asked for, so FFmpeg never converts far beyond
//!   them. A viewer asking for a segment with fewer than
//!   [`RESUME_WITHIN`] made ahead of it starts a run at the first
//!   segment missing, before it is needed. Stopped means killed, never
//!   paused: a paused FFmpeg keeps its memory and its GPU sessions.
//! - **The playlists are the server's** (`parlour_transcode::hls`): the
//!   whole film, listed from its length, so a seek can go anywhere. A
//!   served fragment is aligned to the film's timeline once, on disk
//!   (`hls::align_fragment`), then streamed with `Range`.
//! - **Admission (T11, D81)** ([`admission`]): a new session converts
//!   only within its backend's budget (`parlour_transcode::budget`):
//!   NVENC's encoder sessions, or the pixels a second the others
//!   measured, each less its headroom. Over it, it gets fewer rungs, or
//!   none and is told the server is busy. A session joining a ladder a
//!   run is already making costs nothing.
//! - **At most [`MAX_RUNS`] software runs FFmpeg at once.** A run started
//!   while both are taken waits, and its viewers' master playlist says
//!   so (`transcode_queued`), as a queued remux's does. An NVIDIA card's
//!   run waits the same way for an encoder session a size (D191): the
//!   driver refuses one too many, and admission doesn't see a run that
//!   goes on after a pause or a seek.
//! - **A session ends** with the stopped report, a newer playback-info
//!   for the same device and file, or [`IDLE`] without a request.
//! - **Failover (T27, D78)** ([`fail_over`]): a run that ends in an
//!   error before it writes its first segment, its FFmpeg failing to
//!   start included, moves its viewers who haven't been served a byte of
//!   the ladder to the next backend whose test passed: that backend's
//!   ladder, at the same segment, under the same session address. A
//!   card's ladder has more sizes than the others make, and may be in
//!   HEVC, so the ladder keeps what they would make (D191). Why
//!   stays on the session, and Now Playing shows it. A backend failing
//!   [`STRIKES`](crate::transcoding::STRIKES) sessions in a row is put
//!   aside until the next test (`transcoding.rs`).
//! - FFmpeg runs as T30's cache jobs do (`run_watched`): stdin closed,
//!   `kill_on_drop`, stopped after [`STALL`] without progress, and its
//!   last stderr lines kept.

pub mod prewarm;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;
use tokio::time::Instant;
use uuid::Uuid;

use parlour_transcode::hls::{self, Output};
use parlour_transcode::{BackendKind, Job, SourceFacts};

use crate::auth::Credential;
use crate::error::AppError;
use crate::http::AppState;
use crate::playback::MaybeUser;

/// Provisional CPU limit (D74): software FFmpeg runs at once. T11's
/// admission ([`admission`]) decides which sessions convert; this stays
/// as the CPU's backstop until T3's timing check on the owner's host.
/// VA-API and QSV runs take no slot: their budget is T11's alone.
pub const MAX_RUNS: usize = 2;

/// How long a request for a segment just ahead of FFmpeg waits for it:
/// two segment durations.
pub const WAIT_AHEAD: Duration = Duration::from_secs(2 * hls::SEGMENT_SECS as u64);

/// How far ahead of a run's next segment a request still joins it
/// rather than starting another run there.
pub const AHEAD_SEGMENTS: u32 = 2;

/// A session with no request for this long ends: its viewer has gone
/// without a stopped report (a closed tab). Players ask every few
/// seconds while they play, and buffer a minute at most.
pub const IDLE: Duration = Duration::from_secs(120);

/// A run with no progress for this long is stopped (T30's rule).
pub const STALL: Duration = Duration::from_secs(60);

/// Only consecutive, measured slow samples count. The file clock is
/// independent: FFmpeg can report progress without publishing a segment.
#[derive(Default, Clone, Copy)]
struct Speed {
    since: Option<Instant>,
    behind: bool,
    /// The latest sample, for Now Playing (T8).
    last: Option<f64>,
}

impl Speed {
    fn sample(&mut self, now: Instant, speed: Option<f64>) {
        if speed.is_some_and(|s| s < 1.1) {
            let start = *self.since.get_or_insert(now);
            self.behind = now.duration_since(start) >= Duration::from_secs(20);
        } else {
            *self = Self::default();
        }
        self.last = speed;
    }
}

/// T12: a run stops once its next segment is more than this many past
/// the furthest one its viewers asked for: 2 minutes of video.
pub const AHEAD_WINDOW: u32 = 20;

/// T12: a viewer with fewer than this many segments made from the one
/// it asked for (that one included) starts a run at the first one
/// missing: a minute before it is needed.
pub const RESUME_WITHIN: u32 = 10;

/// What the ahead window decides for a ladder (T12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// A run carries on.
    RunOn,
    /// A run stops: it is far enough ahead.
    Stop,
    /// No run: start one at this segment, the first missing.
    Restart(u32),
    /// No run, and none needed yet.
    Wait,
}

/// The ahead window. `asked` is the furthest segment the viewers asked
/// for. `next` is the first segment from there not made: for a run, the
/// one it writes next. `count` is the film's segments: once all are
/// made, nothing starts or stops.
pub fn window(asked: u32, next: u32, count: u32, running: bool, ahead: u32, resume: u32) -> Window {
    if next >= count {
        return if running { Window::RunOn } else { Window::Wait };
    }
    match running {
        true if next > asked.saturating_add(ahead) => Window::Stop,
        true => Window::RunOn,
        false if next < asked.saturating_add(resume) => Window::Restart(next),
        false => Window::Wait,
    }
}

/// T3's per-session folders under the cache, from before T13: emptied
/// at start.
const OLD_DIR: &str = "transcode";

/// How often a run publishes its init segments and checks whether a
/// later run has overtaken it.
const RUN_TICK: Duration = Duration::from_millis(200);

/// A served segment's head, read to see whether it is aligned yet.
const HEAD_BYTES: u64 = 64 * 1024;

/// One session.
struct Session {
    device: Credential,
    /// Now Playing's id, assigned by the start report.
    playback_id: Option<Uuid>,
    profile_id: Uuid,
    file_id: Uuid,
    /// Its ladder's folder: the key into the ladders.
    ladder: PathBuf,
    /// The segment the viewer starts at: where they resume. The
    /// playlists name it as the start.
    first: u32,
    /// The segment it last asked for (T12's window).
    asked: u32,
    /// The run making what it asked for, if any.
    run: Option<u64>,
    /// Why its run failed, if it did: every later request is told.
    failed: Option<Failure>,
    /// T27: why it left the preferred backend's ladder, if it did.
    fallback: Option<String>,
    /// Whether an init segment or segment has been served to it: a
    /// session that has one stays on its backend (T27).
    served: bool,
    /// One retry per missing segment. Never loop on a dead encoder.
    retried: Option<u32>,
    /// Reduced runs use their own cache key. Keep the earlier segments
    /// of the surviving renditions readable until the viewer leaves.
    previous: Vec<(&'static str, PathBuf, crate::cache::Claim)>,
    route: crate::uplink::Route,
    last_request: Instant,
    /// No sweep deletes the ladder while this is held.
    _claim: crate::cache::Claim,
}

/// One ladder, while a session or a run uses it.
struct Ladder {
    src: String,
    /// The source's stamp, for another backend's key (T27).
    stamp: String,
    out: Output,
    /// What the next backend makes instead (T27), where that differs.
    spare: Option<Output>,
    /// The backend that makes it (T26), and what it decodes from.
    backend: BackendKind,
    source: SourceFacts,
    runs: Vec<Run>,
}

struct Run {
    id: u64,
    background: bool,
    start: u32,
    /// The first segment from `start` on missing from the ladder, last
    /// seen: where the run writes next.
    next: u32,
    /// Holds a slot; false while it waits for one.
    running: bool,
    behind: bool,
    /// T8: FFmpeg's latest `speed`, and the command, for Now Playing.
    speed: Option<f64>,
    command: Option<String>,
    task: tokio::task::JoinHandle<()>,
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

#[derive(Default)]
struct Registry {
    sessions: HashMap<Uuid, Session>,
    ladders: HashMap<PathBuf, Ladder>,
}

/// Every session and ladder, and the slots their runs share.
pub struct Sessions {
    registry: Mutex<Registry>,
    slots: Arc<tokio::sync::Semaphore>,
    /// An NVIDIA card's encoder sessions, less the headroom (D191).
    card: Arc<tokio::sync::Semaphore>,
    next_run: std::sync::atomic::AtomicU64,
    /// D151: live channels being converted.
    pub(crate) live: crate::live_convert::Conversions,
    /// Tests shorten these.
    timings: Mutex<Timings>,
}

#[derive(Clone, Copy)]
struct Timings {
    idle: Duration,
    stall: Duration,
    /// T12's window: [`AHEAD_WINDOW`] and [`RESUME_WITHIN`].
    ahead: u32,
    resume: u32,
}

impl Sessions {
    pub fn new() -> Self {
        Self {
            registry: Mutex::new(Registry::default()),
            slots: Arc::new(tokio::sync::Semaphore::new(MAX_RUNS)),
            card: Arc::new(tokio::sync::Semaphore::new(
                parlour_transcode::budget::usable(crate::transcoding::card_budget()) as usize,
            )),
            next_run: std::sync::atomic::AtomicU64::new(1),
            live: Default::default(),
            timings: Mutex::new(Timings {
                idle: IDLE,
                stall: STALL,
                ahead: AHEAD_WINDOW,
                resume: RESUME_WITHIN,
            }),
        }
    }

    /// Tests: how long a session may go without a request, and a run
    /// without progress.
    pub fn set_timings(&self, idle: Duration, stall: Duration) {
        let mut t = self.timings.lock().unwrap();
        (t.idle, t.stall) = (idle, stall);
    }

    /// Tests: T12's window, in segments ([`AHEAD_WINDOW`],
    /// [`RESUME_WITHIN`]).
    pub fn set_window(&self, ahead: u32, resume: u32) {
        let mut t = self.timings.lock().unwrap();
        (t.ahead, t.resume) = (ahead, resume);
    }

    /// How many sessions there are.
    pub fn len(&self) -> usize {
        self.registry.lock().unwrap().sessions.len()
    }

    /// Whether no viewer's video is being converted, a live channel's included.
    pub fn is_empty(&self) -> bool {
        self.len() == 0 && !self.live.encoding()
    }
}

impl Default for Sessions {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn ffmpeg_command() -> String {
    std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// A ladder's key (T13): what its segments were made from and how. The
/// source's `stamp` (its size and modification time), the recipe's
/// version, the backend, and every rendition with the sound and length.
/// The rung a player starts on isn't in it: it changes no segment.
pub fn ladder_key(stamp: &str, out: &Output, backend: BackendKind) -> String {
    let mut hash = Sha256::new();
    hash.update(format!(
        "{stamp}|recipe {}|{}|{:?}|{:?}|{}",
        parlour_transcode::RECIPE_VERSION,
        backend.name(),
        out.rungs,
        out.audio,
        out.duration_ms
    ));
    // T5: a burned subtitle makes other segments. Only then is it in the
    // key, so ladders without one keep the keys they had.
    if let Some(burn) = out.burn {
        hash.update(format!("|burn {burn:?}"));
    }
    // T4: so is a tone map, by the same rule.
    if let Some(tonemap) = out.tonemap {
        hash.update(format!("|tonemap {tonemap:?}"));
    }
    hash.finalize()[..crate::cache::LADDER_KEY_LEN / 2]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The rendition folders of `out`: the rungs', then the sound's.
fn folders(out: &Output) -> impl Iterator<Item = &str> {
    out.rungs
        .iter()
        .map(|r| r.name)
        .chain(out.audio.map(|_| hls::AUDIO_FOLDER))
}

/// The first segment from `from` on missing from any rendition of the
/// ladder in `dir`; the segment count when none is.
fn next_segment(out: &Output, dir: &Path, from: u32) -> u32 {
    let count = hls::segment_count(out.duration_ms);
    (from..count)
        .find(|n| !folders(out).all(|f| dir.join(f).join(hls::segment_name(*n)).exists()))
        .unwrap_or(count)
}

/// Start a session for `profile_id` playing `file_id` from `start_ms`,
/// replacing any on this device for the same file. A run starts at the
/// first segment from there the ladder lacks, if any: at once if a slot
/// is free, otherwise when one frees.
#[allow(clippy::too_many_arguments)]
pub(crate) fn start(
    app: &AppState,
    device: Credential,
    profile_id: Uuid,
    file_id: Uuid,
    src: String,
    stamp: &str,
    backend: BackendKind,
    source: SourceFacts,
    out: Output,
    spare: Option<Output>,
    start_ms: i64,
    route: crate::uplink::Route,
) -> Uuid {
    let id = Uuid::new_v4();
    let last = hls::segment_count(out.duration_ms).saturating_sub(1);
    let seg_ms = i64::from(hls::SEGMENT_SECS) * 1000;
    let first = u32::try_from(start_ms.max(0) / seg_ms)
        .unwrap_or(0)
        .min(last);
    let tonemap = out.tonemap;
    let dir = ladder_dir(app, file_id, stamp, &out, backend);
    let claim = crate::cache::claim(app, &dir);
    {
        let mut reg = app.transcodes.registry.lock().unwrap();
        end_matching(&mut reg, |_, s| s.device == device && s.file_id == file_id);
        reg.ladders.entry(dir.clone()).or_insert_with(|| Ladder {
            src,
            stamp: stamp.to_string(),
            out,
            spare,
            backend,
            source,
            runs: Vec::new(),
        });
        reg.sessions.insert(
            id,
            Session {
                device,
                playback_id: None,
                profile_id,
                file_id,
                ladder: dir.clone(),
                first,
                asked: first,
                run: None,
                failed: None,
                fallback: None,
                served: false,
                retried: None,
                previous: Vec::new(),
                route,
                last_request: Instant::now(),
                _claim: claim,
            },
        );
        attach(app, &mut reg, id, first, false);
    }
    crate::cache::touch(app, &dir);
    tracing::info!(
        session = %id,
        file = %file_id,
        segment = first,
        ladder = %dir.display(),
        // T4: logged per session.
        tonemap = tonemap.map(|t| format!("{} from {}", t.mapper.name(), t.transfer)),
        "transcode session started"
    );
    id
}

/// A new plan replaces the same device's transcode of this file. A
/// master request already has a seat, so doesn't add another one.
pub(crate) fn upload_share(
    app: &AppState,
    settings: crate::uplink::Uplink,
    route: crate::uplink::Route,
    replacing: Option<(Credential, Uuid)>,
) -> Option<u32> {
    let total = settings.total_kbps.filter(|_| settings.charges(route))?;
    let copies = crate::playback::remote_copies(app, settings);
    let reg = app.transcodes.registry.lock().unwrap();
    let encodes = reg
        .sessions
        .values()
        .filter(|s| {
            s.failed.is_none()
                && settings.charges(s.route)
                && replacing != Some((s.device, s.file_id))
        })
        .count();
    Some(crate::uplink::share(
        total,
        copies + encodes + usize::from(replacing.is_some()),
    ))
}

/// The folder of `file_id`'s ladder made as `out` by `backend`.
fn ladder_dir(
    app: &AppState,
    file_id: Uuid,
    stamp: &str,
    out: &Output,
    backend: BackendKind,
) -> PathBuf {
    app.playback
        .cache_dir
        .join(crate::cache::SEGMENTS_DIR)
        .join(file_id.to_string())
        .join(ladder_key(stamp, out, backend))
}

/// A rendition's cost to the budget (T11).
fn costs(out: &Output) -> Vec<parlour_transcode::budget::RungCost> {
    out.rungs
        .iter()
        .map(|r| parlour_transcode::budget::RungCost {
            width: r.width,
            height: r.height,
            fps: r.fps,
        })
        .collect()
}

/// T11 (D81): whether a new session of `device` playing `file_id` as
/// `out` through `backend` fits `budget`, beside the runs converting
/// now. Runs only this device's session of this file uses don't count:
/// starting the new one ends it. A ladder a run is making already
/// costs nothing more.
#[allow(clippy::too_many_arguments)]
pub(crate) fn admission(
    app: &AppState,
    device: Credential,
    file_id: Uuid,
    stamp: &str,
    backend: BackendKind,
    budget: parlour_transcode::budget::Budget,
    out: &Output,
) -> parlour_transcode::budget::Admission {
    use parlour_transcode::budget::{admit, usage, Admission};
    let dir = ladder_dir(app, file_id, stamp, out, backend);
    let live = live_usage(app, backend, budget);
    let mut reg = app.transcodes.registry.lock().unwrap();
    stop_background(&mut reg, Some(&dir));
    let replaced = |run: u64| {
        let mut viewers = reg.sessions.values().filter(|s| s.run == Some(run));
        viewers.clone().next().is_some()
            && viewers.all(|s| s.device == device && s.file_id == file_id)
    };
    if reg
        .ladders
        .get(&dir)
        .is_some_and(|l| l.runs.iter().any(|r| r.running && !replaced(r.id)))
    {
        return Admission::Whole;
    }
    let used: u64 = reg
        .ladders
        .values()
        .filter(|l| l.backend == backend)
        .map(|l| {
            let runs = l
                .runs
                .iter()
                .filter(|r| r.running && !replaced(r.id))
                .count() as u64;
            runs * usage(budget, &costs(&l.out))
        })
        .sum();
    admit(budget, used + live, &costs(out))
}

/// A viewer must not be refused for capacity we can give back: stop the
/// run made ahead for nobody yet, unless it is the ladder `wanted`.
fn stop_background(reg: &mut Registry, wanted: Option<&Path>) {
    if let Some((path, run)) = reg.ladders.iter_mut().find_map(|(path, ladder)| {
        ladder
            .runs
            .iter_mut()
            .find(|r| r.background && Some(path.as_path()) != wanted)
            .map(|r| (path.clone(), r))
    }) {
        run.background = false;
        prune(reg, &path);
    }
}

/// What converted live channels take of `backend`'s budget (D151).
fn live_usage(
    app: &AppState,
    backend: BackendKind,
    budget: parlour_transcode::budget::Budget,
) -> u64 {
    let costs: Vec<_> = app
        .transcodes
        .live
        .costs()
        .filter_map(|(b, cost)| (b == backend).then_some(cost))
        .collect();
    parlour_transcode::budget::usage(budget, &costs)
}

/// D151: room for converting one more live channel through `backend`, by
/// the rules films follow: the budget, and a slot or an encoder session,
/// which can't be waited for. `None` when there is none.
pub(crate) fn live_room(
    app: &AppState,
    backend: BackendKind,
    cost: parlour_transcode::budget::RungCost,
) -> Option<Option<tokio::sync::OwnedSemaphorePermit>> {
    use parlour_transcode::budget::{admit, usage, Admission};
    let budget = app.transcoding.budget(backend);
    let live = budget.map_or(0, |b| live_usage(app, backend, b));
    let mut reg = app.transcodes.registry.lock().unwrap();
    stop_background(&mut reg, None);
    if let Some(budget) = budget {
        let films: u64 = reg
            .ladders
            .values()
            .filter(|l| l.backend == backend)
            .map(|l| {
                let runs = l.runs.iter().filter(|r| r.running).count() as u64;
                runs * usage(budget, &costs(&l.out))
            })
            .sum();
        if admit(budget, films + live, &[cost]) != Admission::Whole {
            return None;
        }
    }
    let Some((slots, one)) = slots_for(app, backend, 1) else {
        return Some(None);
    };
    slots.try_acquire_many_owned(one).ok().map(Some)
}

/// What a run of `sizes` sizes through `backend` holds while it goes, and
/// how many: one of the CPU's slots (T3), or an NVIDIA card's encoder
/// session for each size (D191). The other cards' runs hold nothing.
fn slots_for(
    app: &AppState,
    backend: BackendKind,
    sizes: usize,
) -> Option<(Arc<tokio::sync::Semaphore>, u32)> {
    match backend {
        BackendKind::Software => Some((app.transcodes.slots.clone(), 1)),
        BackendKind::Nvenc => Some((app.transcodes.card.clone(), sizes as u32)),
        _ => None,
    }
}

/// End the sessions `matches` picks. Their runs stop unless another
/// session uses them; their ladders stay in the cache.
fn end_matching(reg: &mut Registry, matches: impl Fn(Uuid, &Session) -> bool) {
    let ids: Vec<_> = reg
        .sessions
        .iter()
        .filter_map(|(id, s)| matches(*id, s).then_some(*id))
        .collect();
    let mut ladders = HashSet::new();
    for id in ids {
        if let Some(s) = reg.sessions.remove(&id) {
            ladders.insert(s.ladder);
        }
    }
    for dir in ladders {
        prune(reg, &dir);
    }
}

/// Stop the ladder's runs no session is attached to, and forget the
/// ladder once nothing uses it.
fn prune(reg: &mut Registry, dir: &Path) {
    let attached: HashSet<u64> = reg
        .sessions
        .values()
        .filter(|s| s.ladder == dir)
        .filter_map(|s| s.run)
        .collect();
    let used = reg.sessions.values().any(|s| s.ladder == dir);
    if let Some(ladder) = reg.ladders.get_mut(dir) {
        ladder.runs.retain(|r| {
            let keep = r.background || attached.contains(&r.id);
            if !keep {
                // Dropping its FFmpeg kills it, and frees its slot.
                r.task.abort();
            }
            keep
        });
        if ladder.runs.is_empty() && !used {
            reg.ladders.remove(dir);
        }
    }
}

/// Attach the session to a run that will make segment `n`: one heading
/// there, or a new one at the first segment from `n` the ladder lacks
/// (at `n` itself when `force`: an init segment is wanted). Attached to
/// nothing when the ladder lacks nothing from `n` on.
fn attach(app: &AppState, reg: &mut Registry, id: Uuid, n: u32, force: bool) {
    let Some(s) = reg.sessions.get(&id) else {
        return;
    };
    let (dir, old) = (s.ladder.clone(), s.run);
    let Some(ladder) = reg.ladders.get_mut(&dir) else {
        return;
    };
    let count = hls::segment_count(ladder.out.duration_ms);
    let out = &ladder.out;
    let mut chosen = None;
    for run in ladder.runs.iter_mut().filter(|r| n >= r.start) {
        run.next = next_segment(out, &dir, run.next);
        if n <= run.next.saturating_add(AHEAD_SEGMENTS) {
            chosen = Some(run.id);
            break;
        }
    }
    if chosen.is_none() {
        let at = if force { n } else { next_segment(out, &dir, n) };
        if at < count {
            chosen = Some(spawn_run(app, &dir, ladder, at));
        }
    }
    if let Some(s) = reg.sessions.get_mut(&id) {
        s.run = chosen;
        s.failed = None;
    }
    if old != chosen {
        prune(reg, &dir);
    }
}

fn spawn_run(app: &AppState, dir: &Path, ladder: &mut Ladder, at: u32) -> u64 {
    let run_id = app
        .transcodes
        .next_run
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let slots = slots_for(app, ladder.backend, ladder.out.rungs.len());
    let permit = slots
        .as_ref()
        .and_then(|(slots, n)| slots.clone().try_acquire_many_owned(*n).ok());
    let running = slots.is_none() || permit.is_some();
    let task = tokio::spawn(run_task(
        app.clone(),
        dir.to_path_buf(),
        ladder.src.clone(),
        ladder.out.clone(),
        ladder.backend,
        ladder.source.clone(),
        run_id,
        at,
        slots,
        permit,
    ));
    ladder.runs.push(Run {
        id: run_id,
        background: false,
        start: at,
        next: at,
        running,
        behind: false,
        speed: None,
        command: None,
        task,
    });
    run_id
}

/// Bind a report only to the device that opened the stream. A recovery
/// reload can replace its transcode without a new start report.
pub(crate) fn report(app: &AppState, device: Credential, id: Uuid, playback_id: Uuid) {
    let mut reg = app.transcodes.registry.lock().unwrap();
    if let Some(s) = reg.sessions.get_mut(&id).filter(|s| s.device == device) {
        s.playback_id = Some(playback_id);
        s.last_request = Instant::now();
    }
}

pub(crate) fn admin_stop(app: &AppState, playback_id: Uuid) {
    end_matching(&mut app.transcodes.registry.lock().unwrap(), |_, s| {
        s.playback_id == Some(playback_id)
    });
}

/// A delayed stop from an older player must not end its replacement.
pub(crate) fn end_for(app: &AppState, device: Credential, file: Uuid, session: Option<Uuid>) {
    end_matching(&mut app.transcodes.registry.lock().unwrap(), |id, s| {
        s.device == device && s.file_id == file && session.is_none_or(|v| v == id)
    });
}

#[allow(clippy::too_many_arguments)]
async fn run_task(
    app: AppState,
    dir: PathBuf,
    src: String,
    out: Output,
    backend: BackendKind,
    source: SourceFacts,
    run_id: u64,
    start: u32,
    // What it needs of which slots, and those it holds if it got them.
    slots: Option<(Arc<tokio::sync::Semaphore>, u32)>,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
) {
    // Held until FFmpeg is done; dropped too when the run is stopped.
    let _slot = match (permit, slots) {
        (None, Some((slots, n))) => {
            let Ok(permit) = slots.acquire_many_owned(n).await else {
                return;
            };
            let mut reg = app.transcodes.registry.lock().unwrap();
            match reg
                .ladders
                .get_mut(&dir)
                .and_then(|l| l.runs.iter_mut().find(|r| r.id == run_id))
            {
                Some(run) => run.running = true,
                None => return,
            }
            Some(permit)
        }
        (permit, _) => permit,
    };
    // T21: room for the rest of the film from here. What the ladder
    // already holds stays.
    let kbps: u64 = out.rungs.iter().map(|r| u64::from(r.max_kbps)).sum::<u64>()
        + out.audio.map_or(0, |(a, _)| u64::from(a.kbps));
    let left_ms = out
        .duration_ms
        .saturating_sub(u64::from(start) * u64::from(hls::SEGMENT_SECS) * 1000);
    if !crate::cache::make_room(&app, &dir, kbps.saturating_mul(left_ms) / 8, false).await {
        finish(&app, &dir, run_id, Some(Failure::NoRoom));
        return;
    }
    for folder in folders(&out) {
        if let Err(error) = tokio::fs::create_dir_all(dir.join(folder)).await {
            tracing::warn!(ladder = %dir.display(), %error, "could not create transcode folder");
            finish(&app, &dir, run_id, Some(Failure::Conversion));
            return;
        }
    }
    // Publishes this run's init segments and removes its own copies
    // however the run ends, a stop (`abort`) included.
    let _files = RunFiles {
        out: out.clone(),
        dir: dir.clone(),
        run: run_id,
        start,
    };
    let job = Job {
        src: &src,
        out: &out,
        start_segment: start,
        run: run_id,
        source: &source,
    };
    let Some(encoder) = parlour_transcode::backend(backend) else {
        finish(&app, &dir, run_id, Some(Failure::Conversion));
        return;
    };
    let mut args: Vec<String> = parlour_transcode::ffmpeg::PROGRESS_ARGS
        .iter()
        .map(|a| a.to_string())
        .collect();
    args.extend(encoder.build_args(&job));
    tracing::info!(ladder = %dir.display(), run = run_id, backend = backend.name(), segment = start, command = %args.join(" "), "transcode run");
    let stall = app.transcodes.timings.lock().unwrap().stall;
    use parlour_transcode::ffmpeg::{self as ff, Watched};
    let bin = ffmpeg_command();
    // T8: what an admin copies to run this conversion by hand.
    if let Some(run) = app
        .transcodes
        .registry
        .lock()
        .unwrap()
        .ladders
        .get_mut(&dir)
        .and_then(|l| l.runs.iter_mut().find(|r| r.id == run_id))
    {
        run.command = Some(shell_command(&dir, &bin, &args));
    }
    // T27: what was there before, to tell when this run makes a segment.
    let had = next_segment(&out, &dir, start);
    let mut made = false;
    let mut next = had;
    let mut published = Instant::now();
    let speed = Mutex::new(Speed::default());
    let mut ffmpeg = Box::pin(ff::run_watched(&bin, &args, &dir, stall, |p| {
        speed.lock().unwrap().sample(Instant::now(), p.speed);
    }));
    let mut restart = None;
    let mut tick = tokio::time::interval(RUN_TICK);
    let result = loop {
        tokio::select! {
            r = &mut ffmpeg => break Ok(r),
            _ = tick.tick() => {
                publish_inits(&out, &dir, run_id, start);
                let boundary = next_segment(&out, &dir, next);
                let now = *speed.lock().unwrap();
                let slow = now.behind;
                if let Some(why) = should_stop(&app, &dir, run_id, boundary, now) {
                    break Err(why);
                }
                if boundary > next {
                    if !made {
                        made = true;
                        app.transcoding.made(backend);
                    }
                    next = boundary;
                    published = Instant::now();
                    if slow && out.rungs.len() > 1 && next < hls::segment_count(out.duration_ms) {
                        restart = Some(true);
                        break Err("dropping the highest rung");
                    }
                } else if published.elapsed() >= WAIT_AHEAD && next < hls::segment_count(out.duration_ms) {
                    restart = Some(false);
                    break Err("no complete segment for two segment durations");
                }
            }
        }
    };
    // A run stopped is stopped here: its FFmpeg is killed as dropped.
    drop(ffmpeg);
    if let Some(reduce) = restart {
        drop(_files);
        drop(_slot);
        if restart_run(&app, &dir, run_id, next, reduce) {
            return;
        }
        if !made {
            fail_over(&app, &dir, run_id, start, "no segment after retry");
        }
        finish(&app, &dir, run_id, Some(Failure::Conversion));
        return;
    }
    let why = match result {
        Err(stopped) => {
            tracing::info!(ladder = %dir.display(), run = run_id, "transcode run stopped: {stopped}");
            None
        }
        Ok(Ok(run)) => {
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
        Ok(Err(e)) => Some(format!("ffmpeg {e}")),
    };
    if let Some(why) = &why {
        tracing::warn!(ladder = %dir.display(), %why, "transcode run failed");
        made = made || next_segment(&out, &dir, had) > had;
        if !made {
            fail_over(&app, &dir, run_id, start, why);
        }
    }
    // A short encode can exit between ticks, before the init was linked.
    drop(_files);
    // The whole film made: a finished ladder, which never expires.
    if next_segment(&out, &dir, 0) >= hls::segment_count(out.duration_ms)
        && folders(&out).all(|f| dir.join(f).join(hls::INIT).exists())
    {
        let _ = tokio::fs::write(dir.join(crate::cache::LADDER_COMPLETE), b"").await;
    }
    finish(&app, &dir, run_id, why.map(|_| Failure::Conversion));
    crate::cache::touch(&app, &dir);
    crate::cache::wake(&app);
}

/// Replace just this run, preserving the session addresses and any
/// other viewers encoding elsewhere in the film. A second stall at
/// the same boundary goes through the ordinary failure path.
fn restart_run(app: &AppState, dir: &Path, run: u64, at: u32, reduce: bool) -> bool {
    let mut reg = app.transcodes.registry.lock().unwrap();
    let mut viewers = Vec::new();
    for (id, s) in reg.sessions.iter().filter(|(_, s)| s.run == Some(run)) {
        if !reduce && s.retried == Some(at) {
            return false;
        }
        viewers.push(*id);
    }
    if viewers.is_empty() {
        return false;
    }
    let ladder = reg.ladders.get_mut(dir).expect("attached ladder");
    ladder.runs.retain(|r| r.id != run);
    if reduce {
        let mut out = ladder.out.clone();
        let removed = out.rungs.pop().expect("multiple rungs").name;
        out.start = out.start.min(out.rungs.len() - 1);
        let to = dir.with_file_name(ladder_key(&ladder.stamp, &out, ladder.backend));
        let smaller = Ladder {
            out,
            spare: ladder.spare.clone(),
            stamp: ladder.stamp.clone(),
            src: ladder.src.clone(),
            backend: ladder.backend,
            source: ladder.source.clone(),
            runs: Vec::new(),
        };
        reg.ladders.entry(to.clone()).or_insert(smaller);
        for id in &viewers {
            let s = reg.sessions.get_mut(id).unwrap();
            let claim = std::mem::replace(&mut s._claim, crate::cache::claim(app, &to));
            s.previous.push((removed, s.ladder.clone(), claim));
            s.ladder = to.clone();
            s.first = at;
        }
        crate::cache::touch(app, &to);
    }
    for id in viewers {
        let s = reg.sessions.get_mut(&id).unwrap();
        s.run = None;
        s.retried = (!reduce).then_some(at);
        attach(app, &mut reg, id, at, false);
    }
    prune(&mut reg, dir);
    tracing::info!(
        run,
        segment = at,
        reduce,
        "restarted transcode at segment boundary"
    );
    true
}

/// The backend after `failed` in the runtime preference whose test
/// passed, if any (T27).
fn next_backend(app: &AppState, failed: BackendKind) -> Option<BackendKind> {
    parlour_transcode::backends()
        .iter()
        .map(|b| b.kind())
        .skip_while(|k| *k != failed)
        .skip(1)
        .find(|k| app.transcoding.works(*k))
}

/// T27: run `run_id` of the ladder in `dir` failed before its first
/// segment, saying `why`. Its sessions not yet served anything move to
/// the next backend's ladder, attached there at `start`; the others are
/// told it failed ([`finish`]).
fn fail_over(app: &AppState, dir: &Path, run_id: u64, start: u32, why: &str) {
    let mut reg = app.transcodes.registry.lock().unwrap();
    let Some(ladder) = reg.ladders.get(dir) else {
        return;
    };
    let failed = ladder.backend;
    let Some(next) = next_backend(app, failed) else {
        return;
    };
    let moving: Vec<Uuid> = reg
        .sessions
        .iter()
        .filter(|(_, s)| s.run == Some(run_id) && !s.served)
        .map(|(id, _)| *id)
        .collect();
    if moving.is_empty() {
        return;
    }
    let (src, stamp, mut out, source) = (
        ladder.src.clone(),
        ladder.stamp.clone(),
        ladder.spare.as_ref().unwrap_or(&ladder.out).clone(),
        ladder.source.clone(),
    );
    if let Some(map) = &mut out.tonemap {
        let Some(mapper) = app.transcoding.tonemapper(next) else {
            return;
        };
        map.mapper = mapper;
    }
    let Some(to) = dir.parent().map(|p| p.join(ladder_key(&stamp, &out, next))) else {
        return;
    };
    app.transcoding.strike(failed);
    // The last line FFmpeg wrote says most; the log has the rest.
    let said = why.lines().last().unwrap_or(why);
    let said: String = said.chars().take(240).collect();
    let reason = format!("{} failed before its first segment: {said}", failed.name());
    tracing::warn!(from = %dir.display(), to = %to.display(), sessions = moving.len(), backend = next.name(), "transcode failing over");
    reg.ladders.entry(to.clone()).or_insert_with(|| Ladder {
        src,
        stamp,
        out,
        spare: None,
        backend: next,
        source,
        runs: Vec::new(),
    });
    for id in moving {
        let claim = crate::cache::claim(app, &to);
        if let Some(s) = reg.sessions.get_mut(&id) {
            s.ladder = to.clone();
            s._claim = claim;
            s.run = None;
            s.fallback = Some(reason.clone());
            s.retried = None;
            // Earlier fragments belong to the failed backend's init.
            s.previous.clear();
        }
        attach(app, &mut reg, id, start, false);
    }
    // Gone before `prune`, which would otherwise stop this very run.
    if let Some(ladder) = reg.ladders.get_mut(dir) {
        ladder.runs.retain(|r| r.id != run_id);
    }
    prune(&mut reg, dir);
    drop(reg);
    crate::cache::touch(app, &to);
}

/// Now Playing (T27, T8): the backend converting a session's video,
/// why it isn't the preferred one if it isn't, the sizes it makes, and
/// its FFmpeg run now: how fast it goes and its command.
#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct Converter {
    pub backend: &'static str,
    pub fallback: Option<String>,
    pub behind: bool,
    /// The rungs' names, smallest first (`540p`).
    pub rungs: Vec<&'static str>,
    /// FFmpeg's latest `speed` (1.0 is real time); null between runs or
    /// before its first report.
    pub speed: Option<f64>,
    /// The run's command line, quoted for a POSIX shell; null between runs.
    pub command: Option<String>,
}

/// The converter of the transcode session Now Playing knows as
/// `playback_id`, if it has one.
pub(crate) fn converter(app: &AppState, playback_id: Uuid) -> Option<Converter> {
    let reg = app.transcodes.registry.lock().unwrap();
    let s = reg
        .sessions
        .values()
        .find(|s| s.playback_id == Some(playback_id))?;
    let ladder = reg.ladders.get(&s.ladder)?;
    let run = ladder.runs.iter().find(|r| Some(r.id) == s.run);
    Some(Converter {
        backend: ladder.backend.name(),
        fallback: s.fallback.clone(),
        behind: run.is_some_and(|r| r.behind),
        rungs: ladder.out.rungs.iter().map(|r| r.name).collect(),
        speed: run.and_then(|r| r.speed),
        command: run.and_then(|r| r.command.clone()),
    })
}

/// T8: `bin args…` run in `dir`, each word quoted for a POSIX shell
/// where it needs it, so an admin can paste it.
fn shell_command(dir: &Path, bin: &str, args: &[String]) -> String {
    fn quote(word: &str) -> String {
        let plain = !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_./:=+,%@".contains(c));
        if plain {
            word.to_string()
        } else {
            format!("'{}'", word.replace('\'', "'\\''"))
        }
    }
    let mut line = format!("cd {} && {}", quote(&dir.to_string_lossy()), quote(bin));
    for arg in args {
        line.push(' ');
        line.push_str(&quote(arg));
    }
    line
}

/// A run's own init segments, published and removed when it ends.
struct RunFiles {
    out: Output,
    dir: PathBuf,
    run: u64,
    start: u32,
}

impl Drop for RunFiles {
    fn drop(&mut self) {
        publish_inits(&self.out, &self.dir, self.run, self.start);
        for folder in folders(&self.out) {
            let name = hls::run_init_name(&self.out, self.run, folder);
            let _ = std::fs::remove_file(self.dir.join(folder).join(name));
        }
    }
}

/// Publish this run's init segment as a rendition's `init.mp4`, once the
/// run has written its first segment there (FFmpeg writes the init just
/// before). Every run's init is the same but for its name, so the first
/// one published stays.
fn publish_inits(out: &Output, dir: &Path, run: u64, start: u32) {
    for folder in folders(out) {
        let at = dir.join(folder);
        let init = at.join(hls::INIT);
        let mine = at.join(hls::run_init_name(out, run, folder));
        if !init.exists() && mine.exists() && at.join(hls::segment_name(start)).exists() {
            // A link never overwrites: two runs can't both publish.
            let _ = std::fs::hard_link(&mine, &init);
        }
    }
}

/// Why the run should stop now, if it should: a later run of the ladder
/// makes the segments it would write next (its viewers join that one),
/// or it is past T12's window ahead of its viewers.
fn should_stop(
    app: &AppState,
    dir: &Path,
    run_id: u64,
    next: u32,
    speed: Speed,
) -> Option<&'static str> {
    let t = *app.transcodes.timings.lock().unwrap();
    let mut reg = app.transcodes.registry.lock().unwrap();
    let Registry { sessions, ladders } = &mut *reg;
    let ladder = ladders.get_mut(dir)?;
    let i = ladder.runs.iter().position(|r| r.id == run_id)?;
    ladder.runs[i].behind = speed.behind && ladder.out.rungs.len() == 1;
    ladder.runs[i].speed = speed.last;
    ladder.runs[i].next = next;
    let start = ladder.runs[i].start;
    if ladder
        .runs
        .iter()
        .any(|r| r.id != run_id && r.start > start && r.start <= next)
    {
        return Some("it reached a later run's segments");
    }
    if ladder.runs[i].background {
        return None;
    }
    let asked = sessions
        .values()
        .filter(|s| s.run == Some(run_id))
        .map(|s| s.asked)
        .max()?;
    let count = hls::segment_count(ladder.out.duration_ms);
    (window(asked, next, count, true, t.ahead, t.resume) == Window::Stop)
        .then_some("it is far enough ahead of its viewers")
}

/// The run is over: its sessions are attached to nothing (told why, if
/// it failed), and the ladder is let go if nothing else uses it.
fn finish(app: &AppState, dir: &Path, run_id: u64, failed: Option<Failure>) {
    let mut reg = app.transcodes.registry.lock().unwrap();
    if let Some(ladder) = reg.ladders.get_mut(dir) {
        ladder.runs.retain(|r| r.id != run_id);
    }
    for s in reg.sessions.values_mut().filter(|s| s.run == Some(run_id)) {
        s.run = None;
        if failed.is_some() {
            s.failed = failed;
        }
    }
    prune(&mut reg, dir);
}

/// End the sessions nobody has asked anything of for the idle time.
fn reap(app: &AppState) {
    let idle = app.transcodes.timings.lock().unwrap().idle;
    let mut reg = app.transcodes.registry.lock().unwrap();
    end_matching(&mut reg, |_, s| s.last_request.elapsed() > idle);
}

/// Spawn the reaper: every few seconds, the idle sessions end.
pub async fn start_reaper(app: AppState) {
    // T3's per-session folders, from before T13. Outside the cache index.
    let _ = tokio::fs::remove_dir_all(app.playback.cache_dir.join(OLD_DIR)).await;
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
    Playlist,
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
        return Some(Asset::Playlist);
    }
    if name == hls::INIT {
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

/// A request in flight may name a surviving rendition. Never cache
/// its 410: the same segment can be ready after the master reload.
fn reload_master() -> Response {
    (StatusCode::GONE, [(header::CACHE_CONTROL, "no-store")]).into_response()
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
    headers: HeaderMap,
    user: MaybeUser,
    UrlPath((id, path)): UrlPath<(Uuid, String)>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    reap(&app);
    let file_id = app
        .transcodes
        .registry
        .lock()
        .unwrap()
        .sessions
        .get(&id)
        .map(|s| s.file_id)
        .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
    let profile =
        crate::playback::authorise_media(&app, file_id, q.token.as_deref(), user.0.as_ref())
            .await?;
    let (out, dir, first, route, previous) = {
        let mut reg = app.transcodes.registry.lock().unwrap();
        let Registry { sessions, ladders } = &mut *reg;
        let s = sessions
            .get_mut(&id)
            .filter(|s| s.profile_id == profile)
            .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
        s.last_request = Instant::now();
        if let Some(reason) = s.failed {
            return Err(reason.into());
        }
        let ladder = ladders
            .get(&s.ladder)
            .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
        if path
            .split_once('/')
            .is_some_and(|(name, _)| s.previous.iter().any(|(removed, _, _)| name == *removed))
        {
            return Ok(reload_master());
        }
        let previous = s
            .previous
            .iter()
            .rev()
            .map(|(_, dir, _)| dir.clone())
            .collect::<Vec<_>>();
        (
            ladder.out.clone(),
            s.ladder.clone(),
            s.first,
            s.route,
            previous,
        )
    };
    crate::cache::touch(&app, &dir);
    let asset = parse_asset(&out, &path).ok_or_else(|| AppError::NotFound("not found".into()))?;
    let start_secs = first * hls::SEGMENT_SECS;
    match asset {
        Asset::Master => {
            // Served once the viewer's first segment and the init
            // segments are there, so the player's wait says what it
            // waits for.
            let ready = out
                .rungs
                .iter()
                .all(|r| dir.join(r.name).join(hls::segment_name(first)).exists())
                && folders(&out).all(|f| dir.join(f).join(hls::INIT).exists());
            if ready {
                // T6 (D82): a remote session lists only the rungs that
                // fit its share of the uplink budget, as it stands now.
                let uplink = crate::uplink::uplink(&app.pool).await?;
                let listed = match upload_share(&app, uplink, route, None) {
                    Some(k) => hls::within_share(&out, k).ok_or_else(crate::uplink::no_share)?,
                    _ => out,
                };
                return Ok(playlist(crate::playback::tokened_playlist(
                    &hls::master_playlist(&listed),
                    q.token.as_deref(),
                )));
            }
            let mut reg = app.transcodes.registry.lock().unwrap();
            if reg.sessions.get(&id).is_some_and(|s| s.run.is_none()) {
                attach(&app, &mut reg, id, first, true);
            }
            let run = reg.sessions.get(&id).and_then(|s| s.run);
            let queued = reg
                .ladders
                .get(&dir)
                .and_then(|l| l.runs.iter().find(|r| Some(r.id) == run))
                .is_some_and(|r| !r.running);
            Ok(not_yet(queued))
        }
        Asset::Playlist => Ok(playlist(crate::playback::tokened_playlist(
            &hls::media_playlist(out.duration_ms, hls::INIT, start_secs),
            q.token.as_deref(),
        ))),
        Asset::Init(place) => {
            let file = dir.join(folder_of(&out, place)).join(hls::INIT);
            if !file.exists() && !wait_for(&app, id, &file, first, true).await? {
                return Ok(reload_master());
            }
            served(&app, id, &file);
            serve_cached(&file, &headers, "video/mp4").await
        }
        Asset::Segment(place, n) => {
            let relative = Path::new(folder_of(&out, place)).join(hls::segment_name(n));
            let mut file = dir.join(&relative);
            if n < first && !file.exists() {
                if let Some(old) = previous
                    .iter()
                    .map(|p| p.join(&relative))
                    .find(|p| p.exists())
                {
                    file = old;
                }
            }
            ahead_of(&app, id, &out, &dir, n);
            if !file.exists() && !wait_for(&app, id, &file, n, false).await? {
                return Ok(reload_master());
            }
            if !file.exists() {
                // Not there in time: the player asks again.
                return Ok(not_yet(false));
            }
            align_on_disk(&file, n).await?;
            served(&app, id, &file);
            serve_cached(&file, &headers, "video/iso.segment").await
        }
    }
}

/// T12: the session asked for segment `n`. Without a run, it starts one
/// at the first segment missing once fewer than the window's few are
/// made ahead of it.
fn ahead_of(app: &AppState, id: Uuid, out: &Output, dir: &Path, n: u32) {
    let resume = app.transcodes.timings.lock().unwrap().resume;
    let mut reg = app.transcodes.registry.lock().unwrap();
    let Some(s) = reg.sessions.get_mut(&id) else {
        return;
    };
    s.asked = n;
    if s.run.is_some() {
        return;
    }
    // Only as far as the window looks: no scan of the whole film.
    let count = hls::segment_count(out.duration_ms);
    let next = (n..count.min(n.saturating_add(resume)))
        .find(|m| !folders(out).all(|f| dir.join(f).join(hls::segment_name(*m)).exists()))
        .unwrap_or(n.saturating_add(resume));
    if let Window::Restart(at) = window(n, next, count, false, u32::MAX, resume) {
        attach(app, &mut reg, id, at, false);
    }
}

/// T27: the session is served `file`, so it stays on its backend.
fn served(app: &AppState, id: Uuid, file: &Path) {
    if file.exists() {
        if let Some(s) = app
            .transcodes
            .registry
            .lock()
            .unwrap()
            .sessions
            .get_mut(&id)
        {
            s.served = true;
        }
    }
}

fn folder_of(out: &Output, place: usize) -> &str {
    out.rungs.get(place).map_or(hls::AUDIO_FOLDER, |r| r.name)
}

/// Wait for `file`, of segment `n`, up to [`WAIT_AHEAD`], attaching the
/// session to a run that makes it (see [`attach`]). False means the
/// session changed ladders during the wait: reload its master now.
async fn wait_for(
    app: &AppState,
    id: Uuid,
    file: &Path,
    n: u32,
    force: bool,
) -> Result<bool, AppError> {
    {
        let mut reg = app.transcodes.registry.lock().unwrap();
        let s = reg
            .sessions
            .get(&id)
            .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
        if !file.starts_with(&s.ladder) {
            return Ok(false);
        }
        if !file.exists() {
            attach(app, &mut reg, id, n, force);
        }
    }
    let deadline = Instant::now() + WAIT_AHEAD;
    loop {
        if file.exists() {
            return Ok(true);
        }
        {
            let reg = app.transcodes.registry.lock().unwrap();
            let s = reg
                .sessions
                .get(&id)
                .ok_or_else(|| AppError::NotFound("transcode session".into()))?;
            if let Some(reason) = s.failed {
                return Err(reason.into());
            }
            if !file.starts_with(&s.ladder) {
                return Ok(false);
            }
        }
        if Instant::now() >= deadline {
            return Ok(true);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Align segment `n`'s fragment to the film's timeline on disk, once: a
/// fragment from a run that started part way is rewritten, under a
/// temporary name and renamed, so it can then stream with `Range`.
async fn align_on_disk(file: &Path, n: u32) -> Result<(), AppError> {
    let invalid = || AppError::ConversionFailed("invalid video fragment".into());
    let mut head = Vec::new();
    if let Ok(f) = tokio::fs::File::open(file).await {
        let _ = f.take(HEAD_BYTES).read_to_end(&mut head).await;
    }
    if hls::align_fragment(&mut head, n) == Some(false) {
        return Ok(());
    }
    let mut bytes = match tokio::fs::read(file).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            tracing::warn!(error = %e, "could not read transcode fragment");
            return Err(Failure::Conversion.into());
        }
    };
    if !hls::align_fragment(&mut bytes, n).ok_or_else(invalid)? {
        return Ok(());
    }
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", Uuid::new_v4().simple()));
    let tmp = PathBuf::from(tmp);
    let written = match tokio::fs::write(&tmp, &bytes).await {
        Ok(()) => tokio::fs::rename(&tmp, file).await,
        Err(e) => Err(e),
    };
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(&tmp).await;
        tracing::warn!(error = %e, "could not write an aligned transcode fragment");
        return Err(Failure::Conversion.into());
    }
    Ok(())
}

/// A cached init segment or segment, streamed from disk with `Range`.
/// Its address names one session's fixed content, so the browser may
/// keep it; `private`, as the address carries a token.
async fn serve_cached(
    file: &Path,
    headers: &HeaderMap,
    content_type: &'static str,
) -> Result<Response, AppError> {
    let (Some(path), Ok(meta)) = (file.to_str(), tokio::fs::metadata(file).await) else {
        return Ok(not_yet(false));
    };
    let size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
    let mut response = crate::playback::serve_range(path, size, headers, content_type).await?;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(crate::playback::IMMUTABLE),
    );
    Ok(response)
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/transcode/{session}/{*path}", get(serve))
}

#[cfg(test)]
mod tests {
    use super::*;
    use parlour_core::ladder::{SourceVideo, H264_V1};

    fn output() -> Output {
        let plan = H264_V1
            .plan(&SourceVideo {
                width: 1920,
                height: 1080,
                kbps: None,
            })
            .unwrap();
        let rungs = hls::rungs_out(&plan, Some(24.0));
        Output {
            rungs: vec![rungs[2].clone(), rungs[4].clone()],
            start: 0,
            audio: Some((H264_V1.audio, 0)),
            duration_ms: 60_000,
            burn: None,
            tonemap: None,
        }
    }

    /// T8: the command an admin pastes runs the same words, whatever a
    /// title puts in a path.
    #[test]
    fn a_command_line_quotes_what_a_shell_would_split() {
        let args = ["-i", "Movie (2020).mkv", "it's", "-map", "0:v", ""].map(String::from);
        assert_eq!(
            shell_command(Path::new("/cache/a b"), "ffmpeg", &args),
            r#"cd '/cache/a b' && ffmpeg -i 'Movie (2020).mkv' 'it'\''s' -map 0:v ''"#
        );
    }

    /// D151, D191: a channel holds one of a card's encoders while it is
    /// converted, so that a film that goes on meanwhile waits for another.
    #[tokio::test]
    async fn a_converted_channel_holds_an_encoder() {
        let pool = parlour_db::connect_lazy("postgres://parlour:parlour@127.0.0.1:1/parlour");
        let app = AppState::new(pool.unwrap(), None, false);
        let free = || app.transcodes.card.available_permits();
        let before = free();
        let cost = parlour_transcode::budget::RungCost {
            width: 1280,
            height: 720,
            fps: None,
        };
        let channel = live_room(&app, BackendKind::Nvenc, cost).expect("room for one");
        assert_eq!(free(), before - 1);
        drop(channel);
        assert_eq!(free(), before);
    }

    #[test]
    fn only_sustained_slow_samples_count() {
        let start = Instant::now();
        let mut speed = Speed::default();
        for (secs, value, behind) in [
            (0, Some(1.09), false),
            (19, Some(0.7), false),
            (20, Some(1.1), false),
            (21, Some(1.0), false),
            (41, None, false),
            (42, Some(0.9), false),
            (61, Some(1.0), false),
            (62, Some(1.09), true),
            (63, Some(1.2), false),
        ] {
            speed.sample(start + Duration::from_secs(secs), value);
            assert_eq!(speed.behind, behind, "at {secs}s");
        }
    }

    #[test]
    fn the_ahead_window() {
        use Window::*;
        let w = |asked, next, running| window(asked, next, 100, running, 20, 10);
        // A run: on up to 20 ahead of the furthest asked, stopped past it.
        assert_eq!(w(0, 0, true), RunOn);
        assert_eq!(w(0, 20, true), RunOn);
        assert_eq!(w(0, 21, true), Stop);
        assert_eq!(w(30, 50, true), RunOn);
        assert_eq!(w(30, 51, true), Stop);
        // Behind the viewer (a seek forward): on.
        assert_eq!(w(40, 12, true), RunOn);
        // No run: one starts at the first missing once fewer than 10
        // are made ahead, not before.
        assert_eq!(w(30, 51, false), Wait);
        assert_eq!(w(30, 40, false), Wait);
        assert_eq!(w(30, 39, false), Restart(39));
        assert_eq!(w(30, 30, false), Restart(30));
        // The film all made: nothing to stop or start.
        assert_eq!(w(0, 100, true), RunOn);
        assert_eq!(w(95, 100, false), Wait);
        // Near the end, the same rule (the last segment is 99).
        assert_eq!(window(70, 99, 100, true, 20, 10), Stop);
        assert_eq!(window(79, 99, 100, true, 20, 10), RunOn);
    }

    #[test]
    fn a_ladder_key_names_what_its_segments_are_made_from() {
        let out = output();
        let key = ladder_key("100:5", &out, BackendKind::Software);
        assert!(crate::cache::is_ladder_key(&key), "{key}");
        assert_eq!(key, ladder_key("100:5", &out, BackendKind::Software));
        // The rung a player starts on changes no segment.
        let mut other_start = out.clone();
        other_start.start = 1;
        assert_eq!(
            key,
            ladder_key("100:5", &other_start, BackendKind::Software)
        );
        // A changed source, another sound track, or other rungs do.
        assert_ne!(key, ladder_key("100:6", &out, BackendKind::Software));
        let mut track = out.clone();
        track.audio = Some((H264_V1.audio, 1));
        assert_ne!(key, ladder_key("100:5", &track, BackendKind::Software));
        let mut one = out.clone();
        one.rungs.pop();
        assert_ne!(key, ladder_key("100:5", &one, BackendKind::Software));
        // T26: the card's segments are never mixed with the CPU's.
        assert_ne!(key, ladder_key("100:5", &out, BackendKind::Nvenc));
    }
}

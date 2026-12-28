//! LTV6 (D44): the live runner. One ffmpeg per watched channel copies
//! the channel's stream into a live, sliding-window HLS stream that
//! every viewer of the channel shares. It is separate from the VOD
//! remux cache (`crate::playback`'s `CacheJob`s) but follows its
//! conventions: scratch space under the cache dir, bare file names with
//! ffmpeg run in its folder, and `kill_on_drop` so a server that stops
//! takes its ffmpegs with it.
//!
//! - **One run per channel** ([`LiveRuns::ensure`]). A run is
//!   `Starting`, `Live`, `Failed` or `Ended`; a viewer joins a run that
//!   is starting or live, and only a failed or ended one is started
//!   again. Its scratch folder is `<cache>/live/<channel>/<run>`,
//!   emptied before each attempt and removed when the run ends; the
//!   whole `<cache>/live` is cleared when the server starts.
//! - **Failover.** A run tries the channel's streams in its failover
//!   order (LTV4's `livetv_channel_streams.position`), skipping
//!   unavailable ones and a tuner's copy-protected (`drm`, LTV8) ones. A stream that can't be opened, answers anything
//!   but 2xx, or doesn't give a first playlist within
//!   [`START_TIMEOUT`] is given up, and the next one is tried.
//! - **Limits.** A source's `max_streams` (0 = none; an HDHomeRun's is
//!   its `TunerCount`, LTV8) caps the runs using its streams at once. A
//!   stream whose source is full is skipped as busy, and so is one whose
//!   server answers 503, or any status with an `X-HDHomeRun-Error: 805`
//!   ("All Tuners In Use"). A run that found nothing but busy streams
//!   fails as [`Failure::Busy`], which the viewer reads as "all tuners
//!   / connections in use".
//! - **The upstream is opened by Parlour**, not by ffmpeg: the stream's
//!   own User-Agent and Referer (`#EXTVLCOPT`), else its source's
//!   User-Agent, else Parlour's. Parlour reads the status itself (so
//!   503 and 805 can be told apart from a dead link), then pipes an
//!   MPEG-TS (or any non-HLS) body into ffmpeg's stdin: one connection,
//!   so one tuner, and the address never reaches ffmpeg's command line.
//!   An HLS upstream (the body starts `#EXTM3U`) is handed to ffmpeg by
//!   address, since ffmpeg must fetch its segments itself.
//! - **The command** is logged in full with the address and the Referer
//!   replaced by `<address>` / `<referrer>`. ffmpeg's own output is read
//!   for the input's codecs and never logged (it can quote the address).
//! - **Idle.** A live run whose HLS hasn't been asked for in the idle
//!   grace ([`DEFAULT_IDLE_SECS`], set per server) is stopped, and its
//!   upstream closed. An upstream that ends ends the run, and so does
//!   one that stalls (no new segment in [`STALL_TIMEOUT`]); the next
//!   playback-info starts a new one.
//! - **Leaving (R25-52).** A run knows the profiles on it: one gets on by
//!   asking for the channel or its HLS, and off by [`LiveRuns::leave`]. A
//!   run everyone left goes on for a sixth of the idle grace, for whoever
//!   comes back, and ends at once when another channel wants its source.
//!   That one opens its connection when this one's is closed, because a
//!   provider may allow fewer than the source says. A busy stream is asked
//!   for again for a few seconds: who changes channel leaves the old one at
//!   about the same moment.
//!
//! - **Radio (LTV10).** A radio library's station is a channel with no
//!   picture. Its run maps only the first audio stream (`-vn`: an MP3
//!   stream's ID3 cover art reaches ffmpeg as a video stream), and asks
//!   the upstream for ICY metadata (`Icy-MetaData: 1`; TV streams are
//!   never asked). When the answer names an `icy-metaint`, the feeder
//!   takes the metadata blocks out of the body before ffmpeg reads it
//!   (`parlour_catalog::radio::IcyDemux`) and keeps the latest
//!   `StreamTitle` on the run ([`LiveRuns::now_playing`]): in memory
//!   only, never logged or stored.
//!
//! Secrets (TODO.md Phase 13, reading 5): an [`Attempt`]'s address is
//! never logged, put in an error or shown. Nothing here derives `Debug`
//! over one, and every failure is a fixed sentence.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::Notify;
use uuid::Uuid;

/// The folder under the cache dir that holds the runs' scratch space.
pub const LIVE_DIR: &str = "live";
/// The playlist every run writes, and the only playlist served.
pub const PLAYLIST: &str = "playlist.m3u8";
/// Seconds of media per segment, and segments in the window: a
/// 24-second window, the most a viewer can pause or rewind (D42).
const HLS_TIME_SECS: u32 = 4;
const HLS_LIST_SIZE: u32 = 6;
/// The window's length, as playback-info tells the player.
pub const WINDOW_SECS: u32 = HLS_TIME_SECS * HLS_LIST_SIZE;
/// How long a live run keeps going with nobody asking for it.
pub const DEFAULT_IDLE_SECS: u64 = 60;
/// How often a busy stream is asked for, and how long apart.
const BUSY_TRIES: u32 = 4;
const BUSY_PAUSE: Duration = Duration::from_secs(1);
/// How long to wait for a run that was ended to close its connection.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// How long opening one stream may take, to its response's headers.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// How long one stream has, from being opened, to give a first
/// playlist before the next is tried.
pub const START_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a live run may go without a new segment before it is
/// stopped as stalled: an upstream that stops sending without closing
/// would otherwise hold its connection while viewers poll a frozen
/// playlist, and the idle grace would never come.
pub const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// What is read of a body to tell HLS from a stream.
const SNIFF_BYTES: usize = 64;

// ------------------------------------------------------------- attempts

/// One stream a run may try, as the channel's failover order has it.
/// Holds the address: never `Debug`, never logged.
#[derive(Clone)]
pub struct Attempt {
    pub stream_id: Uuid,
    pub source_id: Uuid,
    pub source_name: String,
    /// The source's limit; 0 is none.
    pub max_streams: i32,
    pub url: String,
    pub user_agent: Option<String>,
    pub referrer: Option<String>,
    /// LTV10: a radio station: audio only, and ICY metadata asked for.
    pub radio: bool,
}

/// A channel's stream as read from the database, before the failover
/// order is made from it.
#[derive(Clone, sqlx::FromRow)]
pub struct Candidate {
    pub stream_id: Uuid,
    pub source_id: Uuid,
    pub source_name: String,
    pub max_streams: i32,
    pub position: i32,
    pub available: bool,
    /// LTV8: a tuner tags it `drm`; it can't be played.
    pub drm: bool,
    pub url: String,
    pub stream_user_agent: Option<String>,
    pub source_user_agent: Option<String>,
    pub referrer: Option<String>,
    /// LTV10: the channel is a radio library's station.
    pub radio: bool,
}

/// The order a run tries a channel's streams in: by the channel's
/// failover position, leaving out a stream the last refresh didn't
/// list (D43 (d)), a tuner's copy-protected one (LTV8) and one that
/// isn't an http(s) address. The stream's
/// own User-Agent wins over its source's.
pub fn failover_order(mut candidates: Vec<Candidate>) -> Vec<Attempt> {
    candidates.sort_by_key(|c| c.position);
    candidates
        .into_iter()
        .filter(|c| c.available && !c.drm && parlour_catalog::livetv_channels::is_fetchable(&c.url))
        .map(|c| Attempt {
            stream_id: c.stream_id,
            source_id: c.source_id,
            source_name: c.source_name,
            max_streams: c.max_streams,
            url: c.url.trim().to_string(),
            user_agent: c
                .stream_user_agent
                .filter(|v| !v.trim().is_empty())
                .or(c.source_user_agent.filter(|v| !v.trim().is_empty())),
            referrer: c.referrer.filter(|v| !v.trim().is_empty()),
            radio: c.radio,
        })
        .collect()
}

/// LTV8: the refusal for a channel whose every available stream is
/// copy-protected (a tuner's `drm` tag): there is something to play,
/// but nothing Parlour can. `None` when any other stream may play, or
/// when nothing is available at all (that is [`Failure::NoStream`]).
pub fn drm_refusal(candidates: &[Candidate]) -> Option<&'static str> {
    let available: Vec<&Candidate> = candidates.iter().filter(|c| c.available).collect();
    (!available.is_empty() && available.iter().all(|c| c.drm)).then_some(DRM_REFUSAL)
}

/// What a viewer is told of a copy-protected channel.
pub const DRM_REFUSAL: &str = "This channel is copy-protected (DRM) on its tuner, and Parlour \
     can't play copy-protected channels.";

/// Whether a source with this limit is full with `running` runs on it.
pub fn source_full(max_streams: i32, running: usize) -> bool {
    max_streams > 0 && running >= max_streams as usize
}

/// What a stream's answer means for a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Open,
    /// The tuner or the account has no connection to spare.
    Busy,
    Failed,
}

/// Read a stream's HTTP status and its `X-HDHomeRun-Error` header: an
/// HDHomeRun says "805 All Tuners In Use" there, with a 503; any 503
/// is read the same way.
pub fn classify(status: u16, hdhomerun_error: Option<&str>) -> Answer {
    if hdhomerun_error.is_some_and(|e| e.trim_start().starts_with("805")) || status == 503 {
        Answer::Busy
    } else if (200..300).contains(&status) {
        Answer::Open
    } else {
        Answer::Failed
    }
}

/// Whether a body's first bytes are an HLS playlist.
pub fn looks_like_hls(head: &[u8]) -> bool {
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let start = head
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(head.len());
    head[start..].starts_with(b"#EXTM3U")
}

/// Whether a station's sound can't be copied into MPEG-TS: Vorbis or
/// FLAC, by its first bytes. Of what Ogg carries, only Opus can be.
fn needs_aac(head: &[u8]) -> bool {
    head.starts_with(b"fLaC")
        || (head.starts_with(b"OggS") && !head.windows(8).any(|w| w == b"OpusHead"))
}

// --------------------------------------------------------------- ffmpeg

/// Where ffmpeg reads the channel from.
pub enum Input {
    /// The body Parlour opened, on stdin.
    Pipe,
    /// An HLS upstream, by address.
    Url {
        url: String,
        user_agent: String,
        referrer: Option<String>,
    },
}

/// The full ffmpeg command for a run: copy the first video and first
/// audio stream into a sliding-window HLS stream of MPEG-TS segments in
/// the current folder. `-loglevel info` so the input's codecs can be
/// read; `-nostats` so the output is only what is needed. A radio
/// station (`audio_only`, LTV10) copies its first audio stream alone, or
/// has it made AAC (`to_aac`, D151).
pub fn ffmpeg_args(input: &Input, audio_only: bool, to_aac: bool) -> Vec<String> {
    let mut args: Vec<String> = ["-hide_banner", "-nostats", "-loglevel", "info"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    match input {
        Input::Pipe => args.extend(["-i".to_string(), "pipe:0".to_string()]),
        Input::Url {
            url,
            user_agent,
            referrer,
        } => {
            args.extend([
                "-nostdin".to_string(),
                "-user_agent".into(),
                user_agent.clone(),
            ]);
            if let Some(r) = referrer {
                args.extend(["-headers".to_string(), format!("Referer: {r}\r\n")]);
            }
            args.extend(["-i".to_string(), url.clone()]);
        }
    }
    if audio_only {
        args.extend(["-map", "0:a:0", "-vn"].iter().map(|a| a.to_string()));
    } else {
        args.extend(
            ["-map", "0:v:0?", "-map", "0:a:0?"]
                .iter()
                .map(|a| a.to_string()),
        );
    }
    if to_aac {
        args.extend(parlour_transcode::sound_args(
            &parlour_core::ladder::H264_V1.audio,
        ));
    } else {
        args.extend(["-c", "copy"].map(String::from));
    }
    args.extend(["-sn", "-dn"].map(String::from));
    args.extend(hls_args());
    args
}

/// The sliding window a run writes into the current folder, and so does
/// its conversion (`crate::live_convert`).
pub fn hls_args() -> Vec<String> {
    [
        "-f",
        "hls",
        "-hls_time",
        &HLS_TIME_SECS.to_string(),
        "-hls_list_size",
        &HLS_LIST_SIZE.to_string(),
        "-hls_flags",
        "delete_segments",
        "-hls_segment_type",
        "mpegts",
        "-hls_segment_filename",
        "seg-%05d.ts",
        PLAYLIST,
    ]
    .map(String::from)
    .to_vec()
}

/// The command as it is logged: the address and the Referer header
/// replaced, everything else as run.
pub fn command_line(ffmpeg: &str, args: &[String], input: &Input) -> String {
    let mut out = vec![ffmpeg.to_string()];
    let mut after_headers = false;
    for arg in args {
        let shown = match input {
            Input::Url { url, .. } if arg == url => "<address>".to_string(),
            Input::Url {
                referrer: Some(_), ..
            } if after_headers => "'Referer: <referrer>'".to_string(),
            _ if arg.contains(' ') || arg.is_empty() => format!("'{arg}'"),
            _ => arg.clone(),
        };
        after_headers = arg == "-headers";
        out.push(shown);
    }
    out.join(" ")
}

/// What ffmpeg said about its input: the container, and the first video
/// and audio streams (the ones `-map` copies).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputFacts {
    pub container: Option<String>,
    pub video: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub fps: Option<f64>,
    /// An HDR picture's transfer.
    pub hdr: Option<&'static str>,
    pub audio: Option<String>,
    pub audio_channels: Option<i32>,
    /// The input's stream list is over (the output's has begun).
    done: bool,
}

impl InputFacts {
    /// Take one line of ffmpeg's output into account.
    pub fn read_line(&mut self, line: &str) {
        let line = line.trim();
        if self.done {
            return;
        }
        if line.starts_with("Output #0") || line.starts_with("Stream mapping:") {
            self.done = true;
            return;
        }
        if let Some(rest) = line.strip_prefix("Input #0, ") {
            self.container = rest
                .split(',')
                .next()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty());
            return;
        }
        if !line.starts_with("Stream #0:") {
            return;
        }
        if let Some((_, rest)) = line.split_once(": Video: ") {
            if self.video.is_none() {
                self.video = codec_of(rest);
                self.fps = rest
                    .split(',')
                    .find_map(|part| part.trim().strip_suffix(" fps")?.parse().ok());
                self.hdr = ["smpte2084", "arib-std-b67"]
                    .into_iter()
                    .find(|t| rest.contains(t));
                let size = rest.split(',').map(str::trim).find_map(|part| {
                    let wh = part.split_whitespace().next()?;
                    let (w, h) = wh.split_once('x')?;
                    Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?))
                });
                if let Some((w, h)) = size {
                    self.width = Some(w);
                    self.height = Some(h);
                }
            }
        } else if let Some((_, rest)) = line.split_once(": Audio: ") {
            if self.audio.is_none() {
                self.audio = codec_of(rest);
                self.audio_channels = rest.split(',').map(str::trim).find_map(channels_of);
            }
        }
    }
}

fn codec_of(rest: &str) -> Option<String> {
    let codec: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!codec.is_empty()).then_some(codec)
}

fn channels_of(part: &str) -> Option<i32> {
    let layout = part.split('(').next().unwrap_or(part).trim();
    match layout {
        "mono" => Some(1),
        "stereo" => Some(2),
        "2.1" | "3.0" => Some(3),
        "quad" | "4.0" => Some(4),
        "5.0" => Some(5),
        "5.1" => Some(6),
        "6.1" => Some(7),
        "7.1" => Some(8),
        _ => layout
            .strip_suffix(" channels")
            .and_then(|n| n.trim().parse().ok()),
    }
}

// ----------------------------------------------------------------- runs

/// Why a run found nothing to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The channel has no available stream.
    NoStream,
    /// Every stream that could have played was busy: its source at its
    /// limit, or the server answered 503 / HDHomeRun error 805.
    Busy,
    /// No stream could be started.
    Unreachable,
}

impl Failure {
    /// The viewer's answer. A fixed sentence: never a source's address.
    pub fn message(self) -> &'static str {
        match self {
            Failure::NoStream => "This channel has no stream to play.",
            Failure::Busy => {
                "All tuners / connections for this channel are in use. Try again when someone \
                 stops watching."
            }
            Failure::Unreachable => {
                "None of this channel's streams could be started. Its provider may be down."
            }
        }
    }
}

/// LTV10: what a radio station's stream says it is playing, from its
/// ICY `StreamTitle`, and since when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub since: DateTime<Utc>,
}

/// A live run's facts once its first playlist is written.
#[derive(Clone, Debug)]
pub struct LiveFacts {
    pub stream_id: Uuid,
    pub source_id: Uuid,
    pub input: InputFacts,
    pub started_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub enum RunState {
    Starting,
    Live(LiveFacts),
    Failed(Failure),
    Ended,
}

impl RunState {
    /// A run in this state is joined, not started again.
    pub fn joinable(&self) -> bool {
        matches!(self, RunState::Starting | RunState::Live(_))
    }
}

struct Run {
    id: u64,
    dir: PathBuf,
    state: RunState,
    last_access: Instant,
    /// The profiles on this run, and when each last asked for it.
    viewers: HashMap<Uuid, Instant>,
    stop: Arc<Notify>,
    /// LTV10: the station's latest ICY title.
    now_playing: Option<NowPlaying>,
}

impl Run {
    /// Nobody is on it: each viewer left, or went quiet for the idle grace.
    fn left(&self, idle: Duration) -> bool {
        self.viewers.values().all(|asked| asked.elapsed() > idle)
    }
}

/// Every channel's run, and how runs are made. Cheap to clone: the
/// runs are shared.
#[derive(Clone)]
pub struct LiveRuns {
    root: PathBuf,
    idle: Duration,
    start_timeout: Duration,
    stall: Duration,
    ffmpeg: String,
    http: reqwest::Client,
    runs: Arc<Mutex<HashMap<Uuid, Run>>>,
    /// The source each run has a connection of, by the run's id: counted
    /// against its limit until the connection is closed.
    held: Arc<Mutex<HashMap<u64, Uuid>>>,
    next_id: Arc<AtomicU64>,
}

impl LiveRuns {
    pub fn new(cache_dir: &Path) -> Self {
        Self {
            root: cache_dir.join(LIVE_DIR),
            idle: Duration::from_secs(DEFAULT_IDLE_SECS),
            start_timeout: START_TIMEOUT,
            stall: STALL_TIMEOUT,
            ffmpeg: std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string()),
            http: reqwest::Client::builder()
                .user_agent(parlour_metadata::books::user_agent())
                .connect_timeout(OPEN_TIMEOUT)
                .redirect(reqwest::redirect::Policy::limited(5))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            runs: Arc::new(Mutex::new(HashMap::new())),
            held: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Point the runs at `cache_dir` and clear what a previous server
    /// left there.
    pub fn configure(&mut self, cache_dir: &Path) {
        self.root = cache_dir.join(LIVE_DIR);
        let _ = std::fs::remove_dir_all(&self.root);
    }

    /// How long without a new segment ends a run (tests shorten it).
    pub fn set_stall(&mut self, stall: Duration) {
        self.stall = stall;
    }

    /// The idle grace (tests shorten it).
    pub fn set_idle(&mut self, idle: Duration) {
        self.idle = idle;
    }

    /// The ffmpeg to run (tests point it at a stand-in).
    pub fn set_ffmpeg(&mut self, ffmpeg: impl Into<String>) {
        self.ffmpeg = ffmpeg.into();
    }

    pub fn idle(&self) -> Duration {
        self.idle
    }

    /// Put `profile_id` on the channel's run when it is starting or live,
    /// else on a new one over `attempts`. The run's id.
    pub fn ensure(&self, channel_id: Uuid, profile_id: Uuid, attempts: Vec<Attempt>) -> u64 {
        let now = Instant::now();
        let mut runs = self.runs.lock().unwrap();
        if let Some(run) = runs.get_mut(&channel_id).filter(|r| r.state.joinable()) {
            run.viewers.insert(profile_id, now);
            run.last_access = now;
            return run.id;
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let dir = self.root.join(channel_id.to_string()).join(id.to_string());
        let stop = Arc::new(Notify::new());
        runs.insert(
            channel_id,
            Run {
                id,
                dir: dir.clone(),
                state: RunState::Starting,
                last_access: now,
                viewers: HashMap::from([(profile_id, now)]),
                stop: stop.clone(),
                now_playing: None,
            },
        );
        drop(runs);
        tokio::spawn(self.clone().drive(channel_id, id, dir, attempts, stop));
        id
    }

    /// The channel's current run: its id and state.
    pub fn state(&self, channel_id: Uuid) -> Option<(u64, RunState)> {
        let runs = self.runs.lock().unwrap();
        runs.get(&channel_id).map(|r| (r.id, r.state.clone()))
    }

    /// Wait until run `id` is no longer starting, up to `timeout`. Its
    /// state then; `Starting` when the wait ran out.
    pub async fn settle(&self, channel_id: Uuid, id: u64, timeout: Duration) -> RunState {
        let until = Instant::now() + timeout;
        loop {
            match self.state(channel_id) {
                Some((now_id, state)) if now_id == id => {
                    if !matches!(state, RunState::Starting) {
                        return state;
                    }
                }
                // Replaced: the run it waited for is over.
                _ => return RunState::Ended,
            }
            if Instant::now() >= until {
                return RunState::Starting;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The channels `profile_id` is on.
    pub fn channels_of(&self, profile_id: Uuid) -> Vec<Uuid> {
        let runs = self.runs.lock().unwrap();
        runs.iter()
            .filter(|(_, r)| r.viewers.contains_key(&profile_id))
            .map(|(channel_id, _)| *channel_id)
            .collect()
    }

    /// Take `profile_id` off the channel's run. Asking for the HLS puts it
    /// back.
    pub fn leave(&self, channel_id: Uuid, profile_id: Uuid) {
        if let Some(run) = self.runs.lock().unwrap().get_mut(&channel_id) {
            run.viewers.remove(&profile_id);
        }
    }

    /// `profile_id`, or the channel's conversion (`None`), asked for the
    /// channel's HLS: the live run's folder, its idle clock reset.
    /// `Err(true)` while it is starting, `Err(false)` when nothing is
    /// playing.
    pub fn touch(&self, channel_id: Uuid, profile_id: Option<Uuid>) -> Result<PathBuf, bool> {
        let mut runs = self.runs.lock().unwrap();
        match runs.get_mut(&channel_id) {
            Some(run) if matches!(run.state, RunState::Live(_)) => {
                run.last_access = Instant::now();
                if let Some(profile_id) = profile_id {
                    run.viewers.insert(profile_id, run.last_access);
                }
                Ok(run.dir.clone())
            }
            Some(run) if matches!(run.state, RunState::Starting) => Err(true),
            _ => Err(false),
        }
    }

    /// LTV10: what the channel's live run says it is playing (its ICY
    /// title); `None` when it isn't live or says nothing.
    pub fn now_playing(&self, channel_id: Uuid) -> Option<NowPlaying> {
        let runs = self.runs.lock().unwrap();
        runs.get(&channel_id)
            .filter(|r| matches!(r.state, RunState::Live(_)))
            .and_then(|r| r.now_playing.clone())
    }

    /// Keep run `id`'s latest title: an empty one clears it, and the
    /// same one again keeps its time.
    fn set_now_playing(&self, channel_id: Uuid, id: u64, title: String) {
        let mut runs = self.runs.lock().unwrap();
        if let Some(run) = runs.get_mut(&channel_id).filter(|r| r.id == id) {
            if title.is_empty() {
                run.now_playing = None;
            } else if run.now_playing.as_ref().is_none_or(|n| n.title != title) {
                run.now_playing = Some(NowPlaying {
                    title,
                    since: Utc::now(),
                });
            }
        }
    }

    /// How many connections of `source_id` the runs have now.
    pub fn running_on(&self, source_id: Uuid) -> usize {
        let held = self.held.lock().unwrap();
        held.values().filter(|s| **s == source_id).count()
    }

    /// Take a connection of the attempt's source for run `id`, unless
    /// the source is full. The runs everyone left let go of theirs first.
    async fn reserve(&self, id: u64, attempt: &Attempt) -> bool {
        let until = Instant::now() + CLOSE_TIMEOUT;
        while self.close_left(attempt.source_id) && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let mut held = self.held.lock().unwrap();
        let running = held.values().filter(|s| **s == attempt.source_id).count();
        if source_full(attempt.max_streams, running) {
            return false;
        }
        held.insert(id, attempt.source_id);
        true
    }

    /// End the runs on `source_id` that everyone left. Whether an ended
    /// run still has a connection of it.
    fn close_left(&self, source_id: Uuid) -> bool {
        let mut runs = self.runs.lock().unwrap();
        let held = self.held.lock().unwrap();
        let mut on_source: HashSet<u64> = held
            .iter()
            .filter(|(_, s)| **s == source_id)
            .map(|(id, _)| *id)
            .collect();
        for run in runs.values_mut().filter(|r| r.state.joinable()) {
            if on_source.contains(&run.id) && run.left(self.idle) {
                run.state = RunState::Ended;
                run.stop.notify_one();
            } else {
                on_source.remove(&run.id);
            }
        }
        !on_source.is_empty()
    }

    /// A run that ended stays so: a later viewer gets a new one.
    fn set_state(&self, channel_id: Uuid, id: u64, state: RunState) {
        let mut runs = self.runs.lock().unwrap();
        let run = runs.get_mut(&channel_id).filter(|r| r.id == id);
        if let Some(run) = run.filter(|r| r.state.joinable()) {
            if matches!(state, RunState::Live(_)) {
                run.last_access = Instant::now();
            }
            run.state = state;
        }
    }

    /// End live run `id` when nobody is watching it. Why, when it ended.
    fn end_unwatched(&self, channel_id: Uuid, id: u64) -> Option<&'static str> {
        let mut runs = self.runs.lock().unwrap();
        let Some(run) = runs.get_mut(&channel_id).filter(|r| r.id == id) else {
            return Some("stopped");
        };
        let unasked = run.last_access.elapsed();
        let why = if unasked > self.idle {
            "nobody watching for the idle grace"
        } else if unasked > self.idle / 6 && run.left(self.idle) {
            "everyone left"
        } else {
            return None;
        };
        run.state = RunState::Ended;
        Some(why)
    }

    /// The run itself: play the channel until that ends, then remove its
    /// scratch space.
    async fn drive(
        self,
        channel_id: Uuid,
        id: u64,
        dir: PathBuf,
        attempts: Vec<Attempt>,
        stop: Arc<Notify>,
    ) {
        let ended = self.play(channel_id, id, &dir, &attempts, &stop).await;
        self.set_state(channel_id, id, ended);
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    /// Try each stream in turn until one goes live, and the busy ones a
    /// few times; keep it going until it ends, goes idle or is stopped.
    /// The state that leaves the run in.
    async fn play(
        &self,
        channel_id: Uuid,
        id: u64,
        dir: &Path,
        attempts: &[Attempt],
        stop: &Notify,
    ) -> RunState {
        if attempts.is_empty() {
            tracing::info!(%channel_id, "live channel has no stream to play");
            return RunState::Failed(Failure::NoStream);
        }
        let mut next: Vec<&Attempt> = attempts.iter().collect();
        for tried in 0..BUSY_TRIES {
            if tried > 0 {
                tokio::select! {
                    _ = tokio::time::sleep(BUSY_PAUSE) => {}
                    _ = stop.notified() => return RunState::Ended,
                }
            }
            let mut busy = Vec::new();
            for attempt in next {
                if !self.reserve(id, attempt).await {
                    tracing::info!(%channel_id, source = %attempt.source_name,
                        stream_id = %attempt.stream_id, "live stream skipped: its source is at its limit");
                    busy.push(attempt);
                    continue;
                }
                let _ = tokio::fs::remove_dir_all(dir).await;
                if tokio::fs::create_dir_all(dir).await.is_err() {
                    tracing::warn!(%channel_id, dir = %dir.display(), "live scratch folder could not be made");
                    return RunState::Failed(Failure::Unreachable);
                }
                let outcome = self.attempt(channel_id, id, dir, attempt, stop).await;
                self.held.lock().unwrap().remove(&id);
                match outcome {
                    Outcome::Busy => {
                        tracing::info!(%channel_id, source = %attempt.source_name,
                            stream_id = %attempt.stream_id, "live stream busy: all tuners / connections in use");
                        busy.push(attempt);
                    }
                    Outcome::Failed(why) => {
                        tracing::warn!(%channel_id, source = %attempt.source_name,
                            stream_id = %attempt.stream_id, why, "live stream failed to start; trying the next");
                    }
                    Outcome::Ended(why) => {
                        tracing::info!(%channel_id, why, "live run ended");
                        return RunState::Ended;
                    }
                }
            }
            if busy.is_empty() {
                return RunState::Failed(Failure::Unreachable);
            }
            next = busy;
        }
        RunState::Failed(Failure::Busy)
    }

    /// Try one stream: open it, start ffmpeg on it, wait for the first
    /// playlist, then keep the run going.
    async fn attempt(
        &self,
        channel_id: Uuid,
        id: u64,
        dir: &Path,
        attempt: &Attempt,
        stop: &Notify,
    ) -> Outcome {
        let user_agent = attempt
            .user_agent
            .clone()
            .unwrap_or_else(parlour_metadata::books::user_agent);
        let mut req = self
            .http
            .get(&attempt.url)
            .header(reqwest::header::USER_AGENT, &user_agent);
        if let Some(r) = &attempt.referrer {
            req = req.header(reqwest::header::REFERER, r);
        }
        if attempt.radio {
            req = req.header("icy-metadata", "1");
        }
        let opened = tokio::select! {
            r = tokio::time::timeout(OPEN_TIMEOUT, req.send()) => r,
            _ = stop.notified() => return Outcome::Ended("stopped while starting"),
        };
        // reqwest's error text holds the address: never shown.
        let mut resp = match opened {
            Ok(Ok(resp)) => resp,
            Ok(Err(_)) => return Outcome::Failed("the stream could not be reached"),
            Err(_) => return Outcome::Failed("the stream did not answer in time"),
        };
        let hdhr = resp
            .headers()
            .get("x-hdhomerun-error")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        match classify(resp.status().as_u16(), hdhr.as_deref()) {
            Answer::Open => {}
            Answer::Busy => return Outcome::Busy,
            Answer::Failed => return Outcome::Failed("the stream answered with an error status"),
        }
        // LTV10: a station that interleaves ICY metadata says how often.
        let mut icy = if attempt.radio {
            parlour_catalog::radio::IcyDemux::from_header(
                resp.headers()
                    .get("icy-metaint")
                    .and_then(|v| v.to_str().ok()),
            )
        } else {
            None
        };
        let mut head: Vec<u8> = Vec::new();
        let sniff = async {
            while head.len() < SNIFF_BYTES {
                match resp.chunk().await {
                    Ok(Some(chunk)) => head.extend_from_slice(&chunk),
                    _ => break,
                }
            }
        };
        let sniffed = tokio::select! {
            r = tokio::time::timeout(OPEN_TIMEOUT, sniff) => r,
            _ = stop.notified() => return Outcome::Ended("stopped while starting"),
        };
        if sniffed.is_err() || head.is_empty() {
            return Outcome::Failed("the stream sent nothing");
        }
        let mut body = Some(resp);
        let input = if looks_like_hls(&head) {
            body = None;
            Input::Url {
                url: attempt.url.clone(),
                user_agent,
                referrer: attempt.referrer.clone(),
            }
        } else {
            Input::Pipe
        };
        let to_aac = attempt.radio && needs_aac(&head);
        let args = ffmpeg_args(&input, attempt.radio, to_aac);
        tracing::info!(%channel_id, source = %attempt.source_name, stream_id = %attempt.stream_id,
            command = %command_line(&self.ffmpeg, &args, &input), "live runner starting ffmpeg");
        let mut cmd = tokio::process::Command::new(&self.ffmpeg);
        cmd.current_dir(dir)
            .args(&args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .stdin(match input {
                Input::Pipe => std::process::Stdio::piped(),
                Input::Url { .. } => std::process::Stdio::null(),
            });
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(_) => return Outcome::Failed("ffmpeg could not be started"),
        };
        // The body goes to ffmpeg as it comes; the task is aborted when
        // the run ends, which closes the upstream.
        // A station's ICY blocks are taken out on the way, and its title
        // kept on the run (LTV10).
        let runs = self.clone();
        let feeder = child.stdin.take().zip(body).map(|(mut stdin, mut resp)| {
            tokio::spawn(async move {
                let mut audio: Vec<u8> = Vec::new();
                let mut pass = |bytes: &[u8], audio: &mut Vec<u8>| {
                    audio.clear();
                    let title = match icy.as_mut() {
                        Some(demux) => demux.feed(bytes, audio),
                        None => {
                            audio.extend_from_slice(bytes);
                            None
                        }
                    };
                    if let Some(title) = title {
                        runs.set_now_playing(channel_id, id, title);
                    }
                };
                pass(&head, &mut audio);
                if stdin.write_all(&audio).await.is_err() {
                    return;
                }
                while let Ok(Some(chunk)) = resp.chunk().await {
                    pass(&chunk, &mut audio);
                    if stdin.write_all(&audio).await.is_err() {
                        return;
                    }
                }
            })
        });
        let facts = Arc::new(Mutex::new(InputFacts::default()));
        if let Some(stderr) = child.stderr.take() {
            let facts = facts.clone();
            tokio::spawn(async move {
                let mut reader = tokio::io::BufReader::new(stderr);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match reader.read_until(b'\n', &mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => facts
                            .lock()
                            .unwrap()
                            .read_line(&String::from_utf8_lossy(&line)),
                    }
                }
            });
        }
        let outcome = self
            .watch(channel_id, id, dir, attempt, &mut child, &facts, stop)
            .await;
        let _ = child.start_kill();
        let _ = child.wait().await;
        if let Some(feeder) = feeder {
            feeder.abort();
            let _ = feeder.await;
        }
        outcome
    }

    /// Wait for the first playlist, then for the run's end.
    #[allow(clippy::too_many_arguments)]
    async fn watch(
        &self,
        channel_id: Uuid,
        id: u64,
        dir: &Path,
        attempt: &Attempt,
        child: &mut tokio::process::Child,
        facts: &Mutex<InputFacts>,
        stop: &Notify,
    ) -> Outcome {
        let started = Instant::now();
        let playlist = dir.join(PLAYLIST);
        loop {
            tokio::select! {
                _ = child.wait() => return Outcome::Failed("ffmpeg stopped before the first segment"),
                _ = stop.notified() => return Outcome::Ended("stopped while starting"),
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
            if tokio::fs::try_exists(&playlist).await.unwrap_or(false) {
                break;
            }
            if started.elapsed() > self.start_timeout {
                return Outcome::Failed("no first segment in time");
            }
        }
        let mut input = facts.lock().unwrap().clone();
        if attempt.radio {
            // LTV10: a station's run copies no picture (`-vn`), so an
            // MP3's cover art isn't a video stream the viewer is judged by.
            input.video = None;
            input.width = None;
            input.height = None;
            if matches!(input.audio.as_deref(), Some("vorbis" | "flac")) {
                // `needs_aac`: what the run makes of it.
                input.audio = Some("aac".into());
                input.audio_channels = Some(2);
            }
        }
        tracing::info!(%channel_id, source = %attempt.source_name, stream_id = %attempt.stream_id,
            container = ?input.container, video = ?input.video, audio = ?input.audio,
            "live channel is live");
        self.set_state(
            channel_id,
            id,
            RunState::Live(LiveFacts {
                stream_id: attempt.stream_id,
                source_id: attempt.source_id,
                input,
                started_at: Utc::now(),
            }),
        );
        let tick = Duration::from_millis(500)
            .min(self.idle / 2)
            .max(Duration::from_millis(50));
        loop {
            tokio::select! {
                _ = child.wait() => return Outcome::Ended("the channel's stream ended"),
                _ = stop.notified() => return Outcome::Ended("stopped"),
                _ = tokio::time::sleep(tick) => {}
            }
            if let Some(why) = self.end_unwatched(channel_id, id) {
                return Outcome::Ended(why);
            }
            let fresh = tokio::fs::metadata(&playlist)
                .await
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok());
            if fresh.is_none_or(|age| age > self.stall) {
                return Outcome::Ended("no new segment: the channel's stream stalled");
            }
        }
    }
}

enum Outcome {
    Busy,
    Failed(&'static str),
    Ended(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: &str = "http://iptv.example.test:8080/live/u/fake-feed-token/101.ts";

    fn candidate(position: i32, available: bool, url: &str) -> Candidate {
        Candidate {
            stream_id: Uuid::new_v4(),
            source_id: Uuid::nil(),
            source_name: "Harbour IPTV".into(),
            max_streams: 0,
            position,
            available,
            drm: false,
            url: url.into(),
            stream_user_agent: None,
            source_user_agent: Some("SourceAgent/1".into()),
            referrer: None,
            radio: false,
        }
    }

    #[test]
    fn failover_follows_the_channels_order_and_skips_what_cant_play() {
        let mut a = candidate(2, true, "http://a.example.test/a.ts");
        a.stream_user_agent = Some("StreamAgent/2".into());
        let b = candidate(0, true, "https://b.example.test/b.m3u8");
        let gone = candidate(1, false, "http://gone.example.test/c.ts");
        let udp = candidate(3, true, "udp://239.0.0.1:1234");
        let order = failover_order(vec![a.clone(), gone, udp, b.clone()]);
        let ids: Vec<Uuid> = order.iter().map(|x| x.stream_id).collect();
        assert_eq!(ids, vec![b.stream_id, a.stream_id]);
        // The stream's own User-Agent wins; else the source's.
        assert_eq!(order[0].user_agent.as_deref(), Some("SourceAgent/1"));
        assert_eq!(order[1].user_agent.as_deref(), Some("StreamAgent/2"));
    }

    #[test]
    fn a_drm_stream_is_skipped_and_a_drm_only_channel_is_refused() {
        let mut drm = candidate(0, true, "http://192.168.1.50:5004/auto/v8.1");
        drm.drm = true;
        let clear = candidate(1, true, "http://192.168.1.50:5004/auto/v5.1");
        // Failover passes over the copy-protected stream.
        let order = failover_order(vec![drm.clone(), clear.clone()]);
        let ids: Vec<Uuid> = order.iter().map(|x| x.stream_id).collect();
        assert_eq!(ids, vec![clear.stream_id]);
        assert_eq!(drm_refusal(&[drm.clone(), clear.clone()]), None);
        // Only copy-protected streams available: refused, with the reason.
        let gone = candidate(1, false, "http://192.168.1.50:5004/auto/v5.1");
        assert_eq!(drm_refusal(&[drm.clone(), gone.clone()]), Some(DRM_REFUSAL));
        assert!(failover_order(vec![drm.clone()]).is_empty());
        // Nothing available at all is "no stream", not a DRM refusal.
        assert_eq!(drm_refusal(&[gone]), None);
        assert_eq!(drm_refusal(&[]), None);
        assert!(!DRM_REFUSAL.contains("192.168"));
    }

    #[test]
    fn a_source_is_full_at_its_limit_and_zero_is_none() {
        assert!(!source_full(0, 99));
        assert!(!source_full(2, 1));
        assert!(source_full(2, 2));
        assert!(source_full(1, 1));
    }

    #[test]
    fn busy_reads_503_and_hdhomerun_805_alike() {
        assert_eq!(classify(200, None), Answer::Open);
        assert_eq!(classify(206, None), Answer::Open);
        assert_eq!(classify(503, None), Answer::Busy);
        assert_eq!(classify(503, Some("805 All Tuners In Use")), Answer::Busy);
        assert_eq!(classify(200, Some("805 All Tuners In Use")), Answer::Busy);
        assert_eq!(classify(404, None), Answer::Failed);
        assert_eq!(classify(500, Some("807 No Video Data")), Answer::Failed);
        assert!(Failure::Busy.message().contains("All tuners / connections"));
    }

    #[test]
    fn hls_is_told_from_a_stream_by_its_first_bytes() {
        assert!(looks_like_hls(b"#EXTM3U\n#EXT-X-VERSION:3"));
        assert!(looks_like_hls(b"\xEF\xBB\xBF\r\n#EXTM3U"));
        assert!(!looks_like_hls(b"\x47\x40\x00\x10"));
        assert!(!looks_like_hls(b""));
    }

    #[test]
    fn a_stations_sound_is_told_by_its_first_bytes() {
        let ogg = |codec: &[u8]| [b"OggS\0\x02".as_slice(), &[0; 22], codec].concat();
        assert!(needs_aac(b"fLaC\0\0\0\x22"));
        assert!(needs_aac(&ogg(b"\x01vorbis")));
        assert!(needs_aac(&ogg(b"\x7fFLAC")));
        assert!(!needs_aac(&ogg(b"OpusHead")));
        assert!(!needs_aac(b"ID3\x04"));
    }

    #[test]
    fn the_logged_command_never_holds_the_address() {
        let piped = ffmpeg_args(&Input::Pipe, false, false);
        assert!(piped.windows(2).any(|w| w == ["-map", "0:v:0?"]));
        // LTV10: a station copies its sound alone.
        let radio = ffmpeg_args(&Input::Pipe, true, false);
        assert!(
            radio.windows(3).any(|w| w == ["-map", "0:a:0", "-vn"]),
            "{radio:?}"
        );
        assert!(!radio.iter().any(|a| a.starts_with("0:v")), "{radio:?}");
        let line = command_line("ffmpeg", &piped, &Input::Pipe);
        assert!(line.contains("-i pipe:0"), "{line}");
        assert!(line.contains("-c copy"), "{line}");
        assert!(line.contains("-hls_list_size 6"), "{line}");
        assert!(line.contains("-hls_flags delete_segments"), "{line}");
        let input = Input::Url {
            url: ADDRESS.into(),
            user_agent: "Agent/1".into(),
            referrer: Some("http://ref.example.test/?k=fake-feed-token".into()),
        };
        let args = ffmpeg_args(&input, false, false);
        assert!(args.iter().any(|a| a == ADDRESS), "ffmpeg is given it");
        let line = command_line("/usr/bin/ffmpeg", &args, &input);
        assert!(!line.contains("fake-feed-token"), "{line}");
        assert!(!line.contains("example.test"), "{line}");
        assert!(line.contains("-i <address>"), "{line}");
        assert!(line.contains("-headers 'Referer: <referrer>'"), "{line}");
        assert!(line.starts_with("/usr/bin/ffmpeg -hide_banner"), "{line}");
    }

    #[test]
    fn ffmpegs_input_streams_are_read_and_its_output_ignored() {
        let mut facts = InputFacts::default();
        for line in [
            "Input #0, mpegts, from 'pipe:0':",
            "  Duration: N/A, start: 1.400000, bitrate: N/A",
            "  Program 1 ",
            "  Stream #0:0[0x100]: Video: h264 (High) ([27][0][0][0] / 0x001B), yuv420p(progressive), 320x180 [SAR 1:1 DAR 16:9], 25 fps, 25 tbr, 90k tbn",
            "  Stream #0:1[0x101](und): Audio: aac (LC) ([15][0][0][0] / 0x000F), 48000 Hz, stereo, fltp, 130 kb/s",
            "  Stream #0:2[0x102](eng): Audio: ac3 ([129][0][0][0] / 0x0081), 48000 Hz, 5.1(side), fltp, 384 kb/s",
            "Stream mapping:",
            "  Stream #0:0 -> #0:0 (copy)",
            "Output #0, hls, to 'playlist.m3u8':",
            "  Stream #0:0: Video: mpeg2video, yuv420p, 1920x1080",
        ] {
            facts.read_line(line);
        }
        assert_eq!(facts.container.as_deref(), Some("mpegts"));
        assert_eq!((facts.fps, facts.hdr), (Some(25.0), None));
        assert_eq!(facts.video.as_deref(), Some("h264"));
        assert_eq!((facts.width, facts.height), (Some(320), Some(180)));
        assert_eq!(facts.audio.as_deref(), Some("aac"));
        assert_eq!(facts.audio_channels, Some(2));

        let mut ota = InputFacts::default();
        ota.read_line("  Stream #0:0[0x31]: Video: mpeg2video (Main) ([2][0][0][0] / 0x0002), yuv420p(tv, top first), 1920x1080 [SAR 1:1 DAR 16:9], 29.97 fps");
        ota.read_line("  Stream #0:1[0x34](eng): Audio: ac3 (AC-3 / 0x332D4341), 48000 Hz, 5.1(side), fltp, 384 kb/s");
        assert_eq!(ota.video.as_deref(), Some("mpeg2video"));
        assert_eq!(ota.height, Some(1080));
        assert_eq!(ota.audio.as_deref(), Some("ac3"));
        assert_eq!(ota.audio_channels, Some(6));
    }

    /// A stand-in ffmpeg: writes a playlist after a moment and then
    /// reads its input until it is killed, or exits at once when asked
    /// to fail.
    fn stand_in(dir: &Path, fail: bool) -> String {
        let path = dir.join(if fail {
            "ffmpeg-fail.sh"
        } else {
            "ffmpeg-ok.sh"
        });
        let body = if fail {
            "#!/bin/sh\necho 'Input #0, mpegts, from pipe:0:' >&2\nexit 1\n"
        } else {
            "#!/bin/sh\necho 'Input #0, mpegts, from pipe:0:' >&2\n\
             echo '  Stream #0:0[0x100]: Video: h264 (High), yuv420p, 320x180, 25 fps' >&2\n\
             echo '  Stream #0:1[0x101]: Audio: aac (LC), 48000 Hz, stereo' >&2\n\
             sleep 0.3\nprintf '#EXTM3U\\n' > playlist.m3u8.tmp && mv playlist.m3u8.tmp playlist.m3u8\n\
             exec cat > /dev/null\n"
        };
        std::fs::write(&path, body).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string_lossy().into_owned()
    }

    /// A local upstream: `/ok` streams TS-looking packets without end,
    /// `/busy` answers 503 with HDHomeRun's 805, `/gone` 404.
    async fn upstream() -> String {
        use axum::http::StatusCode;
        use axum::response::IntoResponse;
        use axum::routing::get;
        let ok = || async {
            let (mut tx, rx) = tokio::io::duplex(4096);
            tokio::spawn(async move {
                let mut packet = vec![0u8; 188];
                packet[0] = 0x47;
                while tx.write_all(&packet).await.is_ok() {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            });
            axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(rx)).into_response()
        };
        let app = axum::Router::new()
            .route("/ok", get(ok))
            .route(
                "/busy",
                get(|| async {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        [("x-hdhomerun-error", "805 All Tuners In Use")],
                        "",
                    )
                        .into_response()
                }),
            )
            .route("/gone", get(|| async { StatusCode::NOT_FOUND }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    fn attempt(base: &str, path: &str, source_id: Uuid, max: i32) -> Attempt {
        Attempt {
            stream_id: Uuid::new_v4(),
            source_id,
            source_name: "Harbour IPTV".into(),
            max_streams: max,
            url: format!("{base}{path}"),
            user_agent: None,
            referrer: None,
            radio: false,
        }
    }

    fn lab() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("parlour-live-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn runs(lab: &Path, fail: bool, idle_ms: u64) -> LiveRuns {
        let mut runs = LiveRuns::new(lab);
        runs.configure(lab);
        runs.set_ffmpeg(stand_in(lab, fail));
        runs.set_idle(Duration::from_millis(idle_ms));
        runs
    }

    const WAIT: Duration = Duration::from_secs(15);

    #[tokio::test]
    async fn a_run_fails_over_goes_live_and_stops_when_idle() {
        let lab = lab();
        let base = upstream().await;
        let runs = runs(&lab, false, 600);
        let (channel, ann, ben) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let source = Uuid::new_v4();
        let ok = attempt(&base, "/ok", source, 0);
        let id = runs.ensure(
            channel,
            ann,
            vec![
                attempt(&base, "/busy", Uuid::new_v4(), 0),
                attempt(&base, "/gone", Uuid::new_v4(), 0),
                attempt("http://dead.example.test", "/x.ts", Uuid::new_v4(), 0),
                ok.clone(),
            ],
        );
        // A second viewer joins the same run.
        assert_eq!(runs.ensure(channel, ben, vec![]), id);
        let RunState::Live(facts) = runs.settle(channel, id, WAIT).await else {
            panic!("not live: {:?}", runs.state(channel));
        };
        assert_eq!(facts.stream_id, ok.stream_id, "the fourth stream played");
        assert_eq!(facts.input.video.as_deref(), Some("h264"));
        assert_eq!(facts.input.audio.as_deref(), Some("aac"));
        assert_eq!(runs.running_on(source), 1);
        let dir = runs.touch(channel, Some(ann)).expect("live");
        assert!(dir.join(PLAYLIST).exists());
        assert!(dir.starts_with(lab.join(LIVE_DIR)));
        // Asked for within the grace, it keeps going.
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            assert!(runs.touch(channel, Some(ann)).is_ok());
        }
        // Then nobody asks: it stops, frees its source and is cleared.
        tokio::time::sleep(Duration::from_millis(2000)).await;
        assert!(matches!(runs.state(channel), Some((_, RunState::Ended))));
        assert_eq!(runs.touch(channel, Some(ann)), Err(false));
        assert_eq!(runs.running_on(source), 0);
        assert!(!dir.exists(), "scratch space removed");
        // A later viewer starts a new run.
        let again = runs.ensure(channel, ann, vec![ok]);
        assert_ne!(again, id);
        assert!(matches!(
            runs.settle(channel, again, WAIT).await,
            RunState::Live(_)
        ));
        let _ = std::fs::remove_dir_all(&lab);
    }

    #[tokio::test]
    async fn a_full_source_or_a_busy_tuner_reads_as_busy() {
        let lab = lab();
        let base = upstream().await;
        let runs = runs(&lab, false, 60_000);
        let source = Uuid::new_v4();
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let (ann, ben) = (Uuid::new_v4(), Uuid::new_v4());
        let first = runs.ensure(one, ann, vec![attempt(&base, "/ok", source, 1)]);
        assert!(matches!(
            runs.settle(one, first, WAIT).await,
            RunState::Live(_)
        ));
        // The source's one connection is taken; the HDHomeRun says 805.
        let second = runs.ensure(
            two,
            ben,
            vec![
                attempt(&base, "/ok", source, 1),
                attempt(&base, "/busy", Uuid::new_v4(), 0),
            ],
        );
        assert!(matches!(
            runs.settle(two, second, WAIT).await,
            RunState::Failed(Failure::Busy)
        ));
        // Its viewer leaves: the source is free for the next to ask.
        runs.leave(one, ann);
        let third = runs.ensure(two, ben, vec![attempt(&base, "/ok", source, 1)]);
        assert!(matches!(
            runs.settle(two, third, WAIT).await,
            RunState::Live(_)
        ));
        assert!(matches!(runs.state(one), Some((_, RunState::Ended))));
        assert_eq!(runs.running_on(source), 1);
        // A run someone else is on isn't taken.
        assert_eq!(runs.ensure(two, ann, vec![]), third);
        runs.leave(two, ben);
        let fourth = runs.ensure(one, ben, vec![attempt(&base, "/ok", source, 1)]);
        assert!(matches!(
            runs.settle(one, fourth, WAIT).await,
            RunState::Failed(Failure::Busy)
        ));
        assert!(runs.touch(two, Some(ann)).is_ok());
        let _ = std::fs::remove_dir_all(&lab);
    }

    #[tokio::test]
    async fn a_run_everyone_left_waits_a_moment_for_someone_to_come_back() {
        let lab = lab();
        let base = upstream().await;
        let runs = runs(&lab, false, 9_000);
        let (channel, ann, source) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let id = runs.ensure(channel, ann, vec![attempt(&base, "/ok", source, 0)]);
        assert!(matches!(
            runs.settle(channel, id, WAIT).await,
            RunState::Live(_)
        ));
        // A page that is loaded again joins what goes on.
        runs.leave(channel, ann);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(runs.ensure(channel, ann, vec![]), id);
        tokio::time::sleep(Duration::from_millis(2_500)).await;
        assert!(runs.touch(channel, Some(ann)).is_ok());
        // Nobody comes back: long before the idle grace it is over.
        runs.leave(channel, ann);
        tokio::time::sleep(Duration::from_millis(3_000)).await;
        assert!(matches!(runs.state(channel), Some((_, RunState::Ended))));
        assert_eq!(runs.running_on(source), 0);
        let _ = std::fs::remove_dir_all(&lab);
    }

    #[tokio::test]
    async fn a_stalled_stream_ends_its_run_though_viewers_poll() {
        let lab = lab();
        let base = upstream().await;
        // The stand-in writes one playlist and never another: a stall.
        let mut runs = runs(&lab, false, 60_000);
        runs.set_stall(Duration::from_millis(800));
        let (channel, ann, source) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let id = runs.ensure(channel, ann, vec![attempt(&base, "/ok", source, 0)]);
        assert!(matches!(
            runs.settle(channel, id, WAIT).await,
            RunState::Live(_)
        ));
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if runs.touch(channel, Some(ann)).is_err() {
                break;
            }
        }
        assert!(matches!(runs.state(channel), Some((_, RunState::Ended))));
        assert_eq!(runs.running_on(source), 0);
        let _ = std::fs::remove_dir_all(&lab);
    }

    #[tokio::test]
    async fn nothing_to_play_and_nothing_that_starts_fail_plainly() {
        let lab = lab();
        let base = upstream().await;
        let runs = runs(&lab, true, 60_000);
        let (channel, ann) = (Uuid::new_v4(), Uuid::new_v4());
        let id = runs.ensure(channel, ann, vec![]);
        assert!(matches!(
            runs.settle(channel, id, WAIT).await,
            RunState::Failed(Failure::NoStream)
        ));
        let id = runs.ensure(
            channel,
            ann,
            vec![
                attempt(&base, "/gone", Uuid::new_v4(), 0),
                attempt(&base, "/ok", Uuid::new_v4(), 0),
            ],
        );
        assert!(matches!(
            runs.settle(channel, id, WAIT).await,
            RunState::Failed(Failure::Unreachable)
        ));
        assert!(!lab
            .join(LIVE_DIR)
            .join(channel.to_string())
            .join(id.to_string())
            .exists());
        let _ = std::fs::remove_dir_all(&lab);
    }
}

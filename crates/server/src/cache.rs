//! T21 (D58): the streaming cache's budget. One manager for everything
//! playback writes to disk, so the cache can't fill it.
//!
//! **What it manages**, under `PARLOUR_CACHE_DIR`:
//! - `remux/<media_files.id>/`: a video's remux (P3, T20), and
//!   `remux-aac/<media_files.id>/`: one whose sound is converted to AAC
//!   (T22). One carrying another audio track than the first has
//!   `-a<place>` after the id (D121);
//! - `download/<media_files.id>/` and `download-aac/<media_files.id>/`: the
//!   same as one MP4 file, for a phone to keep (D141). Counted as remuxes;
//! - `audio-aac/<id>/`: an AAC copy (AB10) of a book track (a
//!   `media_files.id`) or of a downloaded podcast episode (a
//!   `podcast_episodes.id`, POD5);
//! - `subtitles/<subtitle_tracks.id>.vtt`: an extracted subtitle (P6);
//! - `hls/<media_files.id>/<ladder key>/`: a video's converted ladder
//!   (T3, T13), one copy per ladder, however much of it is made.
//!
//! Everything else in the folder is left alone: live runs (`live/`),
//! T3's old per-session folders (`transcode/`), export and import
//! bundles, and any name that isn't one of the above.
//!
//! **Claims (T13, R5).** Every job that writes into the cache claims its
//! folder or file first ([`claim`]): remuxes, audio copies, subtitle
//! extractions and transcode ladders. A sweep never deletes a claimed
//! copy. It checks the claims and moves the copy aside (`.trash/`) under
//! one lock, so a job can't claim a copy between the check and the
//! delete.
//!
//! **The index (D9)** is the `cache_entries` table: one row per copy,
//! with its size and when it was last used. Serving a copy marks it
//! used ([`touch`], written at most once a minute per copy). A sweep
//! starts by measuring the folders and bringing the rows in line with
//! them. A copy deleted by hand loses its row. A copy the index hasn't
//! seen yet joins it as last used when its newest file was written.
//!
//! **A sweep** ([`sweep`]):
//! 1. deletes the copies whose row is gone: the file, track or episode
//!    was removed, or the episode's download was;
//! 2. while the cache is over its size (an admin setting, 50 GB by
//!    default) or its disk has less than 10% free, deletes the least
//!    recently used of the rest;
//! 3. keeps the copies of titles someone is partway through (D9's
//!    pinning, by the rules of the Continue watching and Continue
//!    listening rows). The exception is a disk still under 10% free
//!    once everything else is gone: then they go too, least recently
//!    used first, and Activity says so (D62). A download's copy is kept
//!    the same way for a day after its last use;
//! 4. never deletes a copy in use: one claimed, or one served in the
//!    last 15 minutes;
//! 5. deletes a ladder nobody finished converting once it has gone
//!    unused for 7 days, unless its title is pinned (T13).
//!
//! When even that leaves the disk under 10% free, a notice says so
//! (`cache_floor`). It clears once the floor is met again.
//!
//! Sweeps run 30 s after the server starts and every 10 minutes. They
//! also run a few seconds after a cache job finishes, and when an admin
//! saves the size or asks for one. Before a video remux starts, a
//! sweep makes room for the file's size ([`make_room`]). If the copy
//! can't fit on the disk even then, the remux isn't started and the
//! player says why (`cache_full`, a 507). Starting the video again
//! tries again.
//!
//! - `GET /api/v1/admin/cache`: the size setting, the disk and the last
//!   sweep
//! - `PUT /api/v1/admin/cache` `{max_gb}`: set the size; a sweep follows
//! - `POST /api/v1/admin/cache/sweep`: sweep now

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::AdminUser;
use crate::error::AppError;
use crate::http::AppState;
use crate::notices::Severity;

/// The cache's size until an admin sets one (D58), in GB.
pub const DEFAULT_MAX_GB: i32 = 50;
/// The largest size the setting takes, in GB (100 TB).
pub const MAX_MAX_GB: i32 = 100_000;
/// A GB as the setting counts it: decimal, as the web UI shows sizes.
pub const GB: u64 = 1_000_000_000;
/// Eviction also starts when the cache's disk has less than this share
/// free, in percent (D58).
pub const FLOOR_PERCENT: u64 = 10;
/// A copy served this recently is in use, and no sweep deletes it.
pub const IN_USE: Duration = Duration::from_secs(15 * 60);
/// A phone that asked for a copy may fetch it much later, so the copy is
/// kept this long after its last use, like a title someone is partway
/// through (D141).
pub const DOWNLOAD_KEPT: Duration = Duration::from_secs(24 * 60 * 60);
/// A remux starts only if the disk would keep this much free beside
/// its copy: D16's error threshold.
pub const HEADROOM: u64 = crate::notices::DISK_ERROR_BYTES;
/// A copy's use is written to the index at most this often.
const TOUCH_EVERY: Duration = Duration::from_secs(60);
/// Past this many remembered uses, those older than `IN_USE` are
/// forgotten.
const TOUCHED_MAX: usize = 4096;
/// The first sweep after the server starts.
const FIRST_SWEEP: Duration = Duration::from_secs(30);
/// Sweeps run this often besides.
const SWEEP_EVERY: Duration = Duration::from_secs(10 * 60);
/// A woken sweeper waits this long, so jobs that finish together share
/// one sweep.
const WAKE_SETTLE: Duration = Duration::from_secs(5);
/// A subtitle extraction's temporary file left this long is the
/// leftover of a run cut short (a restart).
const PART_STALE: Duration = Duration::from_secs(60 * 60);
/// The notice raised while the floor can't be met.
const FLOOR_NOTICE: &str = "cache_floor";
/// T13: a ladder not converted to its end goes once unused this long,
/// unless pinned.
pub const UNFINISHED_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// T13: a converted ladder's folder holds this once every segment of
/// every rendition is there.
pub const LADDER_COMPLETE: &str = ".complete";
/// The length of a ladder's key: lowercase hex.
pub const LADDER_KEY_LEN: usize = 16;

const REMUX_DIR: &str = "remux";
/// T22: remuxes whose sound is converted to AAC, kept apart from the
/// plain ones (`playback::RemuxSound`).
const REMUX_AAC_DIR: &str = "remux-aac";
/// Copies made for a phone to keep (D141), one MP4 file each: with the
/// sound copied, or converted to AAC, or with the picture converted too
/// (D146).
pub const DOWNLOAD_DIR: &str = "download";
pub const DOWNLOAD_AAC_DIR: &str = "download-aac";
pub const DOWNLOAD_H264_DIR: &str = "download-h264";
const AUDIO_DIR: &str = "audio-aac";
const SUBTITLE_DIR: &str = "subtitles";
/// T13: converted ladders, `hls/<file id>/<ladder key>/`.
pub const SEGMENTS_DIR: &str = "hls";
/// T28: scrub thumbnails, `trickplay/<file id>/<key>/`.
pub const TRICKPLAY_DIR: &str = "trickplay";
/// Copies a sweep deletes are moved here first, then deleted.
const TRASH_DIR: &str = ".trash";

// ---------------------------------------------------------------------
// What a copy is

/// What a cached copy is, and so what row it is a copy of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A video's remux, by `media_files.id`: with its sound copied, or
    /// converted to AAC (T22).
    Remux,
    /// An AAC copy, by `media_files.id` or `podcast_episodes.id`.
    Audio,
    /// An extracted subtitle, by `subtitle_tracks.id`.
    Subtitle,
    /// A converted ladder (T13), by `media_files.id`.
    Segments,
    /// A file's scrub thumbnails (T28), by `media_files.id`.
    Trickplay,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Remux => "remux",
            Kind::Audio => "audio",
            Kind::Subtitle => "subtitle",
            Kind::Segments => "segments",
            Kind::Trickplay => "trickplay",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "remux" => Some(Kind::Remux),
            "audio" => Some(Kind::Audio),
            "subtitle" => Some(Kind::Subtitle),
            "segments" => Some(Kind::Segments),
            "trickplay" => Some(Kind::Trickplay),
            _ => None,
        }
    }
}

/// The kind of the copy at `key` (its path under the cache folder, with
/// `/` between the parts) and the id of the row it is a copy of. `None`
/// for anything the manager doesn't own, including an id not written
/// the way the server writes one.
pub fn parse_key(key: &str) -> Option<(Kind, Uuid)> {
    let (folder, name) = key.split_once('/')?;
    let (kind, id) = match folder {
        REMUX_DIR | REMUX_AAC_DIR | DOWNLOAD_DIR | DOWNLOAD_AAC_DIR | DOWNLOAD_H264_DIR => {
            (Kind::Remux, remux_file(name)?)
        }
        AUDIO_DIR => (Kind::Audio, name),
        SUBTITLE_DIR => (Kind::Subtitle, name.strip_suffix(".vtt")?),
        SEGMENTS_DIR => {
            let (id, ladder) = name.split_once('/')?;
            is_ladder_key(ladder).then_some((Kind::Segments, id))?
        }
        TRICKPLAY_DIR => {
            let (id, key) = name.split_once('/')?;
            is_ladder_key(key).then_some((Kind::Trickplay, id))?
        }
        _ => return None,
    };
    let parsed = Uuid::parse_str(id).ok()?;
    (parsed.to_string() == id).then_some((kind, parsed))
}

/// Whether the copy at `path`, whole or under the cache folder, was made
/// for a phone to keep.
pub(crate) fn is_download(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .is_some_and(|f| f == DOWNLOAD_DIR || f == DOWNLOAD_AAC_DIR || f == DOWNLOAD_H264_DIR)
}

/// The file id in a remux folder's name: `<id>`, or `<id>-a<place>` for
/// an audio track other than the first (D121).
fn remux_file(name: &str) -> Option<&str> {
    let Some((id, place)) = name.rsplit_once("-a").filter(|(id, _)| id.len() == 36) else {
        return Some(name);
    };
    let n: usize = place.parse().ok()?;
    (n > 0 && n.to_string() == place).then_some(id)
}

/// A ladder's key as the server writes it: [`LADDER_KEY_LEN`] lowercase
/// hex digits.
pub fn is_ladder_key(s: &str) -> bool {
    s.len() == LADDER_KEY_LEN && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The key of `path` under the cache folder `root`, when it is a copy
/// the manager owns.
fn key_of(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for part in rel.components() {
        match part {
            Component::Normal(p) => parts.push(p.to_str()?),
            _ => return None,
        }
    }
    let key = parts.join("/");
    parse_key(&key).map(|_| key)
}

// ---------------------------------------------------------------------
// Measuring the folders

/// One copy on disk, as a sweep measures it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub key: String,
    pub kind: Kind,
    pub owner: Uuid,
    /// The bytes its files hold (their length, as the web UI counts).
    pub bytes: u64,
    /// When its newest file was written.
    pub modified: DateTime<Utc>,
}

/// Measure the copies under the cache folder `root`. Blocking. A
/// subtitle extraction's temporary file that has sat for an hour is
/// deleted on the way: a run cut short leaves one behind.
pub fn scan(root: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    for folder in [
        REMUX_DIR,
        REMUX_AAC_DIR,
        DOWNLOAD_DIR,
        DOWNLOAD_AAC_DIR,
        DOWNLOAD_H264_DIR,
        AUDIO_DIR,
        SUBTITLE_DIR,
        SEGMENTS_DIR,
        TRICKPLAY_DIR,
    ] {
        let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // A link is measured as itself, never followed.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if folder == SUBTITLE_DIR && name.ends_with(".part") {
                if meta.is_file() && age(&meta) > PART_STALE {
                    let _ = std::fs::remove_file(entry.path());
                }
                continue;
            }
            if folder == SEGMENTS_DIR || folder == TRICKPLAY_DIR {
                // One level more: a file's ladders.
                let Ok(ladders) = std::fs::read_dir(entry.path()) else {
                    continue;
                };
                for ladder in ladders.flatten() {
                    let (Ok(key), Ok(meta)) = (ladder.file_name().into_string(), ladder.metadata())
                    else {
                        continue;
                    };
                    found.extend(found_at(
                        format!("{folder}/{name}/{key}"),
                        &ladder.path(),
                        &meta,
                    ));
                }
                continue;
            }
            found.extend(found_at(format!("{folder}/{name}"), &entry.path(), &meta));
        }
    }
    found.sort_by(|a, b| a.key.cmp(&b.key));
    found
}

/// The copy at `key`, if the manager owns it and it is what its kind
/// is: a file for a subtitle, a folder otherwise.
fn found_at(key: String, path: &Path, meta: &std::fs::Metadata) -> Option<Found> {
    let (kind, owner) = parse_key(&key)?;
    let (bytes, newest) = match kind {
        Kind::Subtitle if meta.is_file() => (meta.len(), modified(meta)),
        Kind::Remux | Kind::Audio | Kind::Segments | Kind::Trickplay if meta.is_dir() => {
            measure_dir(path, modified(meta))
        }
        _ => return None,
    };
    Some(Found {
        key,
        kind,
        owner,
        bytes,
        modified: DateTime::<Utc>::from(newest),
    })
}

fn modified(meta: &std::fs::Metadata) -> SystemTime {
    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)
}

fn age(meta: &std::fs::Metadata) -> Duration {
    SystemTime::now()
        .duration_since(modified(meta))
        .unwrap_or_default()
}

/// The bytes under `dir` and the newest modification time there (`own`
/// is the folder's own).
fn measure_dir(dir: &Path, own: SystemTime) -> (u64, SystemTime) {
    let mut bytes = 0u64;
    let mut newest = own;
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            newest = newest.max(modified(&meta));
            if meta.is_dir() {
                folders.push(entry.path());
            } else {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    (bytes, newest)
}

// ---------------------------------------------------------------------
// Deciding what goes

/// A copy as the planner sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub bytes: u64,
    pub last_used: DateTime<Utc>,
    /// Someone is partway through its title (D9's pinning).
    pub pinned: bool,
    /// Its file, track or episode is gone.
    pub orphan: bool,
    /// Claimed, or served within `IN_USE`.
    pub in_use: bool,
    /// A ladder nobody finished, unused for [`UNFINISHED_TTL`] and not
    /// pinned (T13).
    pub expired: bool,
}

/// Why a copy is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Its row is gone.
    Orphan,
    /// A ladder left unfinished too long (T13).
    Expired,
    /// The cache is over its size.
    OverSize,
    /// The disk is under the floor.
    LowSpace,
    /// The disk is under the floor with every unpinned copy gone (D62).
    LowSpacePinned,
}

/// What a sweep works to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_bytes: u64,
    /// The cache disk's free and total bytes; `None` when it can't be
    /// measured, and then only the size applies.
    pub disk: Option<(u64, u64)>,
    /// Room wanted for a copy about to be made ([`make_room`]): it
    /// counts against both the size and the floor.
    pub reserve: u64,
}

/// What [`plan`] decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Positions in the candidates, in the order they go.
    pub evict: Vec<(usize, Why)>,
    /// The copies kept, with the reserve, fit the size.
    pub size_met: bool,
    /// The disk keeps 10% free, beside the reserve, once these are
    /// gone; true when the disk can't be measured.
    pub floor_met: bool,
}

/// 10% of a disk of `total` bytes (D58).
pub fn floor_of(total: u64) -> u64 {
    (u128::from(total) * u128::from(FLOOR_PERCENT) / 100) as u64
}

/// Decide what goes (the module comment's order): copies of rows that
/// are gone, and ladders left unfinished too long; then the least recently used unpinned copies while the
/// cache is over its size or the disk under its floor; then pinned
/// copies, least recently used first, while the disk is still under its
/// floor. Nothing in use goes. Ties go in the candidates' order.
pub fn plan(candidates: &[Candidate], limits: Limits) -> Plan {
    /// What is left as copies go.
    struct Tally<'a> {
        candidates: &'a [Candidate],
        used: u64,
        free: Option<u64>,
        evict: Vec<(usize, Why)>,
    }
    impl Tally<'_> {
        fn take(&mut self, i: usize, why: Why) {
            let bytes = self.candidates[i].bytes;
            self.used = self.used.saturating_sub(bytes);
            self.free = self.free.map(|free| free.saturating_add(bytes));
            self.evict.push((i, why));
        }
    }

    let floor = limits.disk.map(|(_, total)| floor_of(total));
    let over_size = |used: u64| used.saturating_add(limits.reserve) > limits.max_bytes;
    let under_floor = |free: Option<u64>| match (free, floor) {
        (Some(free), Some(floor)) => free < floor.saturating_add(limits.reserve),
        _ => false,
    };
    // The copies a size or the floor may take, pinned or not, oldest
    // first: not in use, and their row still there (a copy whose row is
    // gone goes first anyway, or waits while it is in use).
    let oldest_first = |pinned: bool| {
        let mut order: Vec<usize> = (0..candidates.len())
            .filter(|&i| {
                let c = &candidates[i];
                !c.orphan && !c.expired && !c.in_use && c.pinned == pinned
            })
            .collect();
        order.sort_by_key(|&i| (candidates[i].last_used, i));
        order
    };
    let mut tally = Tally {
        candidates,
        used: candidates.iter().map(|c| c.bytes).sum(),
        free: limits.disk.map(|(free, _)| free),
        evict: Vec::new(),
    };

    for (i, c) in candidates.iter().enumerate() {
        if c.orphan && !c.in_use {
            tally.take(i, Why::Orphan);
        } else if c.expired && !c.in_use {
            tally.take(i, Why::Expired);
        }
    }
    for i in oldest_first(false) {
        let why = if over_size(tally.used) {
            Why::OverSize
        } else if under_floor(tally.free) {
            Why::LowSpace
        } else {
            break;
        };
        tally.take(i, why);
    }
    for i in oldest_first(true) {
        if !under_floor(tally.free) {
            break;
        }
        tally.take(i, Why::LowSpacePinned);
    }
    Plan {
        size_met: !over_size(tally.used),
        floor_met: !under_floor(tally.free),
        evict: tally.evict,
    }
}

// ---------------------------------------------------------------------
// State

/// The cache manager's state, kept in `PlaybackState`.
pub struct CacheState {
    /// When each copy was last served, by key: for `touch`'s once a
    /// minute, and the freshest word on what is in use.
    touched: Mutex<HashMap<String, Instant>>,
    /// One sweep at a time.
    sweeping: tokio::sync::Mutex<()>,
    /// What the last sweep found and did.
    last: Mutex<Option<SweepReport>>,
    /// Wakes the sweeper early: a cache job finished.
    wake: tokio::sync::Notify,
    /// Tests: the disk as the floor sees it, instead of measuring it.
    fake_disk: Mutex<Option<(u64, u64)>>,
    /// The claimed copies (T13, R5), by path, with how many claims each
    /// has.
    claims: std::sync::Arc<Mutex<HashMap<PathBuf, usize>>>,
}

impl CacheState {
    pub fn new() -> Self {
        Self {
            touched: Mutex::new(HashMap::new()),
            sweeping: tokio::sync::Mutex::new(()),
            last: Mutex::new(None),
            wake: tokio::sync::Notify::new(),
            fake_disk: Mutex::new(None),
            claims: std::sync::Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Claim the copy at `path`: see [`claim`].
    pub fn claim(&self, path: &Path) -> Claim {
        *self
            .claims
            .lock()
            .unwrap()
            .entry(path.to_path_buf())
            .or_insert(0) += 1;
        Claim {
            claims: self.claims.clone(),
            path: path.to_path_buf(),
        }
    }

    fn claimed(&self, path: &Path) -> bool {
        self.claims.lock().unwrap().contains_key(path)
    }

    /// Move the copy at `path` into the cache folder `root`'s trash,
    /// unless it is claimed, under the claims' lock: a job claiming it
    /// meanwhile waits, then finds it gone and starts afresh. The place
    /// in the trash, to delete; `None` when claimed or already gone.
    fn take(&self, root: &Path, path: &Path) -> std::io::Result<Option<PathBuf>> {
        let claims = self.claims.lock().unwrap();
        if claims.contains_key(path) {
            return Ok(None);
        }
        let trash = root.join(TRASH_DIR);
        std::fs::create_dir_all(&trash)?;
        let to = trash.join(Uuid::new_v4().to_string());
        match std::fs::rename(path, &to) {
            Ok(()) => Ok(Some(to)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Tests: take the cache's disk to have `free` of `total` bytes
    /// (`Some((free, total))`) instead of measuring it; `None` measures
    /// it again. The floor depends on the real disk otherwise.
    pub fn fake_disk(&self, reading: Option<(u64, u64)>) {
        *self.fake_disk.lock().unwrap() = reading;
    }

    /// What the last sweep found and did; `None` until one has run.
    pub fn last_sweep(&self) -> Option<SweepReport> {
        self.last.lock().unwrap().clone()
    }

    /// Remember that the copy at `key` was served at `now`. True when
    /// that should be written to the index: the first use, or the first
    /// in `TOUCH_EVERY`.
    fn note_use(&self, key: &str, now: Instant) -> bool {
        let mut touched = self.touched.lock().unwrap();
        if touched
            .get(key)
            .is_some_and(|t| now.saturating_duration_since(*t) < TOUCH_EVERY)
        {
            return false;
        }
        if touched.len() >= TOUCHED_MAX {
            touched.retain(|_, t| now.saturating_duration_since(*t) < IN_USE);
        }
        touched.insert(key.to_string(), now);
        true
    }

    /// Served within `IN_USE`, as far as this process knows.
    fn recently_used(&self, key: &str) -> bool {
        self.touched
            .lock()
            .unwrap()
            .get(key)
            .is_some_and(|t| t.elapsed() < IN_USE)
    }

    /// The disk the cache folder `root` is on: its free and total
    /// bytes. A folder not made yet is measured at its nearest parent
    /// that exists.
    pub(crate) fn disk(&self, root: &Path) -> Option<(u64, u64)> {
        if let Some(reading) = *self.fake_disk.lock().unwrap() {
            return Some(reading);
        }
        let mut at = root.to_path_buf();
        loop {
            if at.as_os_str().is_empty() {
                at = PathBuf::from(".");
            }
            if at.exists() {
                return crate::notices::disk_space(&at);
            }
            if !at.pop() {
                return None;
            }
        }
    }
}

impl Default for CacheState {
    fn default() -> Self {
        Self::new()
    }
}

/// A claim on a copy in the cache: while it is held, no sweep deletes
/// the copy. Released when dropped.
pub struct Claim {
    claims: std::sync::Arc<Mutex<HashMap<PathBuf, usize>>>,
    path: PathBuf,
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut claims = self.claims.lock().unwrap();
        if let Some(n) = claims.get_mut(&self.path) {
            *n -= 1;
            if *n == 0 {
                claims.remove(&self.path);
            }
        }
    }
}

/// Claim the copy at `path` (a folder or a subtitle's file) before
/// writing to it or reading it, and hold the claim until done (R5). The
/// copy may have been deleted just before: write it afresh then.
pub fn claim(app: &AppState, path: &Path) -> Claim {
    app.playback.cache.claim(path)
}

/// Mark the copy at `path` (a remux or audio copy's folder, or a
/// subtitle's file) as used now. Called whenever a copy is served; the
/// index is written at most once a minute per copy, in the background.
pub fn touch(app: &AppState, path: &Path) {
    let Some(key) = key_of(&app.playback.cache_dir, path) else {
        return;
    };
    let Some((kind, owner)) = parse_key(&key) else {
        return;
    };
    if !app.playback.cache.note_use(&key, Instant::now()) {
        return;
    }
    let pool = app.pool.clone();
    tokio::spawn(async move {
        let result = sqlx::query(
            "INSERT INTO cache_entries (path, kind, owner_id, last_used_at)
             VALUES ($1, $2, $3, now())
             ON CONFLICT (path) DO UPDATE SET last_used_at = now()",
        )
        .bind(&key)
        .bind(kind.as_str())
        .bind(owner)
        .execute(&pool)
        .await;
        if let Err(e) = result {
            tracing::warn!(error = %e, %key, "could not mark a cached copy used");
        }
    });
}

/// Ask for a sweep soon: a cache job finished, so the cache has grown.
pub fn wake(app: &AppState) {
    app.playback.cache.wake.notify_one();
}

/// Run the sweeper: 30 s after start, then every 10 minutes, and a few
/// seconds after each [`wake`].
pub fn spawn(app: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_SWEEP).await;
        let mut reason = "start";
        loop {
            if let Err(e) = sweep(&app, reason).await {
                tracing::warn!(error = %e, "cache sweep failed");
            }
            reason = tokio::select! {
                () = tokio::time::sleep(SWEEP_EVERY) => "timer",
                () = app.playback.cache.wake.notified() => {
                    tokio::time::sleep(WAKE_SETTLE).await;
                    "job"
                }
            };
        }
    });
}

// ---------------------------------------------------------------------
// The sweep

/// What a sweep found and did (Server → Streaming shows the last one).
#[derive(Debug, Clone, Serialize)]
pub struct SweepReport {
    pub at: DateTime<Utc>,
    /// What started it: `start`, `timer`, `job`, `settings`, `admin`,
    /// or `remux` (making room for one).
    pub reason: &'static str,
    /// The copies it kept, their bytes, and each kind's share.
    pub entries: usize,
    pub bytes: u64,
    pub kinds: Vec<KindUsage>,
    /// Of those, the copies of titles someone is partway through.
    pub pinned_entries: usize,
    pub pinned_bytes: u64,
    /// Of those, the copies in use.
    pub in_use_entries: usize,
    /// What it deleted, of which how many for a row gone and how many
    /// pinned.
    pub evicted_entries: usize,
    pub evicted_bytes: u64,
    pub evicted_orphans: usize,
    pub evicted_pinned: usize,
    /// The size it worked to, and whether the copies kept fit it.
    pub max_bytes: u64,
    pub size_met: bool,
    /// The disk has 10% free after it; true when the disk can't be
    /// measured.
    pub floor_met: bool,
}

/// One kind's share of the cache.
#[derive(Debug, Clone, Serialize)]
pub struct KindUsage {
    pub kind: Kind,
    pub entries: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, FromRow)]
struct Saved {
    max_gb: i32,
    updated_at: DateTime<Utc>,
    updated_by: Option<String>,
}

/// The size an admin saved, if one has.
async fn saved(pool: &parlour_db::PgPool) -> Result<Option<Saved>, sqlx::Error> {
    sqlx::query_as::<_, Saved>(
        "SELECT s.max_gb, s.updated_at, u.username AS updated_by
         FROM cache_settings s LEFT JOIN users u ON u.id = s.updated_by",
    )
    .fetch_optional(pool)
    .await
}

/// The cache's size in force, in bytes.
pub async fn max_bytes(pool: &parlour_db::PgPool) -> Result<u64, sqlx::Error> {
    let gb = saved(pool).await?.map_or(DEFAULT_MAX_GB, |s| s.max_gb);
    Ok(u64::try_from(gb).unwrap_or(1).saturating_mul(GB))
}

/// One row of the index, with what the sweep needs to know of its owner.
#[derive(Debug, FromRow)]
struct IndexRow {
    path: String,
    kind: String,
    bytes: i64,
    last_used_at: DateTime<Utc>,
    /// Its file, track or (downloaded) episode still exists.
    owned: bool,
    /// Someone is partway through its title.
    pinned: bool,
}

/// Sweep now: see the module comment. `reason` is the report's.
pub async fn sweep(app: &AppState, reason: &'static str) -> Result<SweepReport, sqlx::Error> {
    Ok(run(app, reason, None).await?.0)
}

/// Make room for `bytes` more about to be written in `dir`. When
/// `replaces`, the folder's old contents go first, so they don't count
/// (a remux made again); otherwise they stay (a ladder's next run).
/// Whether the copy fits on the disk with [`HEADROOM`] to spare. A sweep
/// that fails doesn't stop the copy.
pub async fn make_room(app: &AppState, dir: &Path, bytes: u64, replaces: bool) -> bool {
    match run(app, "remux", Some((dir, bytes, replaces))).await {
        Ok((_, fits)) => fits,
        Err(e) => {
            tracing::warn!(error = %e, "cache sweep before a remux failed");
            true
        }
    }
}

async fn run(
    app: &AppState,
    reason: &'static str,
    making: Option<(&Path, u64, bool)>,
) -> Result<(SweepReport, bool), sqlx::Error> {
    let cache = &app.playback.cache;
    let _one_at_a_time = cache.sweeping.lock().await;
    let root = app.playback.cache_dir.clone();
    // What the last sweep moved aside and couldn't delete (a restart).
    let _ = tokio::fs::remove_dir_all(root.join(TRASH_DIR)).await;
    let found = {
        let root = root.clone();
        tokio::task::spawn_blocking(move || scan(&root))
            .await
            .unwrap_or_default()
    };

    // The index follows the disk: rows for copies gone go, and copies
    // not seen before join, as last used when last written.
    let keys: Vec<String> = found.iter().map(|f| f.key.clone()).collect();
    let kinds: Vec<String> = found.iter().map(|f| f.kind.as_str().to_string()).collect();
    let owners: Vec<Uuid> = found.iter().map(|f| f.owner).collect();
    let sizes: Vec<i64> = found
        .iter()
        .map(|f| i64::try_from(f.bytes).unwrap_or(i64::MAX))
        .collect();
    let written: Vec<DateTime<Utc>> = found.iter().map(|f| f.modified).collect();
    sqlx::query("DELETE FROM cache_entries WHERE NOT (path = ANY($1))")
        .bind(&keys)
        .execute(&app.pool)
        .await?;
    sqlx::query(
        "INSERT INTO cache_entries (path, kind, owner_id, bytes, last_used_at)
         SELECT * FROM UNNEST($1::text[], $2::text[], $3::uuid[], $4::bigint[], $5::timestamptz[])
         ON CONFLICT (path) DO UPDATE SET bytes = EXCLUDED.bytes",
    )
    .bind(&keys)
    .bind(&kinds)
    .bind(&owners)
    .bind(&sizes)
    .bind(&written)
    .execute(&app.pool)
    .await?;

    // Each copy's owner: still there? On someone's Continue watching or
    // Continue listening row (the rules those rows use)?
    let rows: Vec<IndexRow> = sqlx::query_as(
        "WITH pinned_items AS (
             SELECT item_id FROM user_data WHERE parlour_resume(played, position_ms, duration_ms) > 0
             UNION
             SELECT item_id FROM book_progress
             WHERE item_id IS NOT NULL AND position_ms > 0 AND NOT finished AND NOT hidden
         ),
         pinned_episodes AS (
             SELECT DISTINCT episode_id FROM book_progress
             WHERE episode_id IS NOT NULL AND position_ms > 0 AND NOT finished AND NOT hidden
         )
         SELECT c.path, c.kind, c.bytes, c.last_used_at,
                (f.id IS NOT NULL OR p.id IS NOT NULL) AS owned,
                (pi.item_id IS NOT NULL OR pe.episode_id IS NOT NULL) AS pinned
         FROM cache_entries c
         LEFT JOIN subtitle_tracks t ON c.kind = 'subtitle' AND t.id = c.owner_id
         LEFT JOIN media_files f
                ON f.id = CASE WHEN c.kind = 'subtitle' THEN t.file_id ELSE c.owner_id END
         LEFT JOIN podcast_episodes p
                ON c.kind = 'audio' AND p.id = c.owner_id AND p.file_path IS NOT NULL
         LEFT JOIN pinned_items pi ON pi.item_id = f.item_id
         LEFT JOIN pinned_episodes pe ON pe.episode_id = p.id
         ORDER BY c.path",
    )
    .fetch_all(&app.pool)
    .await?;

    let max_bytes = max_bytes(&app.pool).await?;
    let disk = cache.disk(&root);
    let now = Utc::now();
    let window = chrono::Duration::from_std(IN_USE).unwrap_or(chrono::Duration::MAX);
    let download_kept = chrono::Duration::from_std(DOWNLOAD_KEPT).unwrap_or(chrono::Duration::MAX);
    let unfinished = chrono::Duration::from_std(UNFINISHED_TTL).unwrap_or(chrono::Duration::MAX);
    let making_key = making.and_then(|(dir, _, _)| key_of(&root, dir));
    // The folder a job is about to fill is never a candidate. A remux's
    // old copy goes with the job, so it isn't counted as used either.
    let mut making_bytes = 0u64;
    let mut entries: Vec<(String, Kind, Candidate)> = Vec::new();
    for row in rows {
        let bytes = u64::try_from(row.bytes).unwrap_or(0);
        if making_key.as_deref() == Some(row.path.as_str()) {
            if making.is_some_and(|(_, _, replaces)| replaces) {
                making_bytes = bytes;
            }
            continue;
        }
        let Some(kind) = Kind::parse(&row.kind) else {
            continue;
        };
        let in_use = cache.claimed(&root.join(&row.path))
            || cache.recently_used(&row.path)
            || now - row.last_used_at < window;
        let pinned = row.pinned
            || (is_download(Path::new(&row.path)) && now - row.last_used_at < download_kept);
        let expired = kind == Kind::Segments
            && !pinned
            && now - row.last_used_at > unfinished
            && !root.join(&row.path).join(LADDER_COMPLETE).exists();
        entries.push((
            row.path,
            kind,
            Candidate {
                bytes,
                last_used: row.last_used_at,
                pinned,
                orphan: !row.owned,
                in_use,
                expired,
            },
        ));
    }
    let candidates: Vec<Candidate> = entries.iter().map(|(_, _, c)| c.clone()).collect();
    let reserve = making.map_or(0, |(_, bytes, _)| bytes);
    let disk_for_plan = disk.map(|(free, total)| (free.saturating_add(making_bytes), total));
    let decided = plan(
        &candidates,
        Limits {
            max_bytes,
            disk: disk_for_plan,
            reserve,
        },
    );

    let mut deleted = vec![false; entries.len()];
    let mut deleted_keys: Vec<String> = Vec::new();
    let (mut evicted_bytes, mut evicted_orphans, mut evicted_pinned) = (0u64, 0usize, 0usize);
    for &(i, why) in &decided.evict {
        let (key, kind, candidate) = &entries[i];
        let path = root.join(key);
        // Put to use since the plan was made: kept.
        if cache.recently_used(key) {
            continue;
        }
        let trash = match cache.take(&root, &path) {
            Ok(Some(trash)) => trash,
            // Claimed since: kept.
            Ok(None) if cache.claimed(&path) => continue,
            Ok(None) => path,
            Err(e) => {
                tracing::warn!(error = %e, path = %path.display(), "could not delete a cached copy");
                continue;
            }
        };
        let _ = match kind {
            Kind::Subtitle => tokio::fs::remove_file(&trash).await,
            Kind::Remux | Kind::Audio | Kind::Segments | Kind::Trickplay => {
                tokio::fs::remove_dir_all(&trash).await
            }
        };
        deleted[i] = true;
        deleted_keys.push(key.clone());
        evicted_bytes = evicted_bytes.saturating_add(candidate.bytes);
        match why {
            Why::Orphan => evicted_orphans += 1,
            Why::LowSpacePinned => evicted_pinned += 1,
            Why::OverSize | Why::LowSpace | Why::Expired => {}
        }
    }
    if !deleted_keys.is_empty() {
        sqlx::query("DELETE FROM cache_entries WHERE path = ANY($1)")
            .bind(&deleted_keys)
            .execute(&app.pool)
            .await?;
    }

    // What is left.
    let mut kinds: Vec<KindUsage> = [
        Kind::Remux,
        Kind::Audio,
        Kind::Subtitle,
        Kind::Segments,
        Kind::Trickplay,
    ]
    .into_iter()
    .map(|kind| KindUsage {
        kind,
        entries: 0,
        bytes: 0,
    })
    .collect();
    let (mut left, mut left_bytes, mut pinned, mut pinned_bytes, mut in_use) =
        (0usize, 0u64, 0usize, 0u64, 0usize);
    for (i, (_, kind, c)) in entries.iter().enumerate() {
        if deleted[i] {
            continue;
        }
        left += 1;
        left_bytes = left_bytes.saturating_add(c.bytes);
        if let Some(usage) = kinds.iter_mut().find(|k| k.kind == *kind) {
            usage.entries += 1;
            usage.bytes = usage.bytes.saturating_add(c.bytes);
        }
        if c.pinned {
            pinned += 1;
            pinned_bytes = pinned_bytes.saturating_add(c.bytes);
        }
        if c.in_use {
            in_use += 1;
        }
    }
    let free_after = disk.map(|(free, total)| (free.saturating_add(evicted_bytes), total));
    let floor_met = free_after.is_none_or(|(free, total)| free >= floor_of(total));
    let fits = match (making, free_after) {
        (Some((_, bytes, _)), Some((free, _))) => {
            free.saturating_add(making_bytes) >= bytes.saturating_add(HEADROOM)
        }
        _ => true,
    };
    let report = SweepReport {
        at: now,
        reason,
        entries: left,
        bytes: left_bytes,
        kinds,
        pinned_entries: pinned,
        pinned_bytes,
        in_use_entries: in_use,
        evicted_entries: deleted_keys.len(),
        evicted_bytes,
        evicted_orphans,
        evicted_pinned,
        max_bytes,
        size_met: left_bytes <= max_bytes,
        floor_met,
    };
    if report.evicted_entries > 0 {
        tracing::info!(
            reason,
            evicted = report.evicted_entries,
            bytes = report.evicted_bytes,
            orphans = evicted_orphans,
            pinned = evicted_pinned,
            "cache sweep deleted copies"
        );
    }
    if evicted_pinned > 0 {
        let summary = if evicted_pinned == 1 {
            "Deleted the cached copy of 1 partly watched or downloading title to keep 10% of the cache's disk free"
                .to_string()
        } else {
            format!(
                "Deleted the cached copies of {evicted_pinned} partly watched or downloading titles to keep 10% of the cache's disk free"
            )
        };
        crate::activity::record(
            &app.pool,
            crate::activity::Entry::system("playback.cache_cleared", summary).detail(
                serde_json::json!({ "copies": evicted_pinned, "bytes_freed": evicted_bytes }),
            ),
        )
        .await;
    }
    match free_after {
        Some((free, total)) if !floor_met => {
            crate::notices::raise(
                &app.pool,
                FLOOR_NOTICE,
                FLOOR_NOTICE,
                Severity::Warning,
                &format!(
                    "The streaming cache's disk has {} free, under {FLOOR_PERCENT}%, \
                     and the cache has nothing more it may delete",
                    crate::notices::human_size(free)
                ),
                serde_json::json!({
                    "free_bytes": free,
                    "total_bytes": total,
                    "floor_bytes": floor_of(total),
                    "cache_bytes": left_bytes,
                    "in_use_entries": in_use,
                }),
            )
            .await?;
        }
        _ => crate::notices::resolve(&app.pool, FLOOR_NOTICE).await?,
    }
    *cache.last.lock().unwrap() = Some(report.clone());
    Ok((report, fits))
}

// ---------------------------------------------------------------------
// Admin API

/// `GET /api/v1/admin/cache`.
#[derive(Debug, Serialize)]
struct CacheView {
    /// The size in force, in GB.
    max_gb: i32,
    default_gb: i32,
    max_allowed_gb: i32,
    /// `saved`: set on Server → Streaming. `default`: nothing saved.
    source: &'static str,
    updated_at: Option<DateTime<Utc>>,
    updated_by: Option<String>,
    floor_percent: u64,
    /// The cache's disk now; `null` when it can't be measured.
    disk: Option<DiskView>,
    /// The last sweep; `null` until one has run.
    last_sweep: Option<SweepReport>,
}

#[derive(Debug, Serialize)]
struct DiskView {
    free_bytes: u64,
    total_bytes: u64,
    floor_bytes: u64,
}

async fn view(app: &AppState) -> Result<CacheView, AppError> {
    let saved = saved(&app.pool).await?;
    let disk = app
        .playback
        .cache
        .disk(&app.playback.cache_dir)
        .map(|(free, total)| DiskView {
            free_bytes: free,
            total_bytes: total,
            floor_bytes: floor_of(total),
        });
    Ok(CacheView {
        max_gb: saved.as_ref().map_or(DEFAULT_MAX_GB, |s| s.max_gb),
        default_gb: DEFAULT_MAX_GB,
        max_allowed_gb: MAX_MAX_GB,
        source: if saved.is_some() { "saved" } else { "default" },
        updated_at: saved.as_ref().map(|s| s.updated_at),
        updated_by: saved.and_then(|s| s.updated_by),
        floor_percent: FLOOR_PERCENT,
        disk,
        last_sweep: app.playback.cache.last_sweep(),
    })
}

async fn get_cache(
    State(app): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<CacheView>, AppError> {
    Ok(Json(view(&app).await?))
}

/// `PUT /api/v1/admin/cache`: the size an admin sets. Strict.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveCache {
    /// Whole GB, 1 to [`MAX_MAX_GB`].
    max_gb: i64,
}

async fn save_cache(
    State(app): State<AppState>,
    admin: AdminUser,
    Json(body): Json<SaveCache>,
) -> Result<Json<CacheView>, AppError> {
    let max_gb = i32::try_from(body.max_gb)
        .ok()
        .filter(|gb| (1..=MAX_MAX_GB).contains(gb))
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "the cache size must be a whole number of GB from 1 to {MAX_MAX_GB}"
            ))
        })?;
    let before = saved(&app.pool).await?.map_or(DEFAULT_MAX_GB, |s| s.max_gb);
    sqlx::query(
        "INSERT INTO cache_settings (id, max_gb, updated_at, updated_by)
         VALUES (true, $1, now(), $2)
         ON CONFLICT (id) DO UPDATE
             SET max_gb = EXCLUDED.max_gb, updated_at = now(),
                 updated_by = EXCLUDED.updated_by",
    )
    .bind(max_gb)
    .bind(admin.0.user_id)
    .execute(&app.pool)
    .await?;
    crate::activity::record(
        &app.pool,
        crate::activity::Entry::by_user(
            "playback.cache_settings",
            admin.0.user_id,
            &admin.0.username,
            format!("Streaming cache size set to {max_gb} GB"),
        )
        .detail(serde_json::json!({ "max_gb": max_gb, "before_gb": before })),
    )
    .await;
    sweep(&app, "settings").await?;
    Ok(Json(view(&app).await?))
}

/// `POST /api/v1/admin/cache/sweep`: sweep now.
async fn sweep_now(
    State(app): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<CacheView>, AppError> {
    sweep(&app, "admin").await?;
    Ok(Json(view(&app).await?))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/cache", get(get_cache).put(save_cache))
        .route("/api/v1/admin/cache/sweep", post(sweep_now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(minute: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 12, 12, 0, 0).unwrap() + chrono::Duration::minutes(minute)
    }

    fn copy(bytes: u64, minute: i64) -> Candidate {
        Candidate {
            bytes,
            last_used: at(minute),
            pinned: false,
            orphan: false,
            in_use: false,
            expired: false,
        }
    }

    fn limits(max_bytes: u64, disk: Option<(u64, u64)>) -> Limits {
        Limits {
            max_bytes,
            disk,
            reserve: 0,
        }
    }

    #[test]
    fn keys_are_the_three_kinds_as_the_server_names_them() {
        let id = Uuid::new_v4();
        assert_eq!(parse_key(&format!("remux/{id}")), Some((Kind::Remux, id)));
        // T22: a remux whose sound is AAC is a remux too.
        assert_eq!(
            parse_key(&format!("remux-aac/{id}")),
            Some((Kind::Remux, id))
        );
        // D121: and so is one carrying another audio track; D141: and one
        // for a phone to keep.
        for folder in [
            "remux",
            "remux-aac",
            "download",
            "download-aac",
            "download-h264",
        ] {
            assert_eq!(
                parse_key(&format!("{folder}/{id}-a12")),
                Some((Kind::Remux, id))
            );
        }
        assert_eq!(
            parse_key(&format!("audio-aac/{id}")),
            Some((Kind::Audio, id))
        );
        assert_eq!(
            parse_key(&format!("subtitles/{id}.vtt")),
            Some((Kind::Subtitle, id))
        );
        // T13: a converted ladder, by its file and its key.
        assert_eq!(
            parse_key(&format!("hls/{id}/0123456789abcdef")),
            Some((Kind::Segments, id))
        );
        // T28: scrub thumbnails, the same way.
        assert_eq!(
            parse_key(&format!("trickplay/{id}/0123456789abcdef")),
            Some((Kind::Trickplay, id))
        );
        assert_eq!(parse_key(&format!("trickplay/{id}")), None);
        let upper = id.to_string().to_uppercase();
        for other in [
            format!("hls/{id}"),
            format!("hls/{id}/0123456789ABCDEF"),
            format!("hls/{id}/0123456789abcde"),
            format!("hls/{id}/0123456789abcdef/540p"),
            format!("transcode/{id}"),
            format!("remux/{upper}"),
            format!("remux/{}", id.simple()),
            format!("remux/{{{id}}}"),
            format!("remux/{id}/seg-00001.m4s"),
            format!("remux-aac/{upper}"),
            format!("remux/{id}-a0"),
            format!("remux/{id}-a01"),
            format!("remux/{id}-a"),
            format!("remux/{id}-b1"),
            format!("audio-aac/{id}-a1"),
            format!("subtitles/{id}"),
            format!("subtitles/{id}.vtt.0123.part"),
            format!("live/{id}"),
            format!("exports/{id}"),
            "remux/not-an-id".to_string(),
            "remux".to_string(),
        ] {
            assert_eq!(parse_key(&other), None, "{other}");
        }
    }

    #[test]
    fn a_path_is_keyed_under_the_cache_folder_only() {
        let root = Path::new("/cache");
        let id = Uuid::new_v4();
        assert_eq!(
            key_of(root, &root.join("remux").join(id.to_string())),
            Some(format!("remux/{id}"))
        );
        assert_eq!(
            key_of(root, &root.join("subtitles").join(format!("{id}.vtt"))),
            Some(format!("subtitles/{id}.vtt"))
        );
        assert_eq!(
            key_of(root, &Path::new("/elsewhere/remux").join(id.to_string())),
            None
        );
        assert_eq!(
            key_of(root, &root.join("remux/../remux").join(id.to_string())),
            None
        );
        assert_eq!(key_of(root, &root.join("live").join(id.to_string())), None);
    }

    #[test]
    fn the_floor_is_a_tenth_of_the_disk() {
        assert_eq!(floor_of(1_000), 100);
        assert_eq!(floor_of(0), 0);
        assert_eq!(floor_of(u64::MAX), u64::MAX / 10);
    }

    #[test]
    fn nothing_goes_while_the_cache_fits_and_the_disk_has_room() {
        let copies = [copy(10, 0), copy(20, 1)];
        let p = plan(&copies, limits(100, Some((500, 1_000))));
        assert_eq!(p.evict, vec![]);
        assert!(p.size_met && p.floor_met);
    }

    #[test]
    fn copies_of_rows_gone_always_go_unless_in_use() {
        let mut gone = copy(10, 5);
        gone.orphan = true;
        let mut gone_in_use = copy(10, 0);
        gone_in_use.orphan = true;
        gone_in_use.in_use = true;
        let p = plan(&[copy(1, 0), gone, gone_in_use], limits(100, None));
        assert_eq!(p.evict, vec![(1, Why::Orphan)]);
    }

    #[test]
    fn over_the_size_the_least_recently_used_go_first_until_it_fits() {
        // 100 bytes in four copies, a size of 60: the two oldest go.
        let copies = [copy(25, 3), copy(25, 1), copy(25, 4), copy(25, 2)];
        let p = plan(&copies, limits(60, None));
        assert_eq!(p.evict, vec![(1, Why::OverSize), (3, Why::OverSize)]);
        assert!(p.size_met);
    }

    #[test]
    fn ties_go_in_order() {
        let copies = [copy(10, 0), copy(10, 0), copy(10, 0)];
        let p = plan(&copies, limits(15, None));
        assert_eq!(p.evict, vec![(0, Why::OverSize), (1, Why::OverSize)]);
    }

    #[test]
    fn pinned_and_in_use_copies_are_kept_over_the_size() {
        let mut pinned = copy(50, 0);
        pinned.pinned = true;
        let mut busy = copy(50, 1);
        busy.in_use = true;
        let copies = [pinned, busy, copy(50, 2)];
        let p = plan(&copies, limits(60, Some((900, 1_000))));
        assert_eq!(p.evict, vec![(2, Why::OverSize)]);
        assert!(!p.size_met, "pinned and in-use copies alone are over");
        assert!(p.floor_met);
    }

    #[test]
    fn under_the_floor_unpinned_copies_go_whatever_the_size() {
        // 1000-byte disk, 60 free: the floor is 100, so 40 must go.
        let copies = [copy(30, 2), copy(30, 1), copy(30, 3)];
        let p = plan(&copies, limits(1_000, Some((60, 1_000))));
        assert_eq!(p.evict, vec![(1, Why::LowSpace), (0, Why::LowSpace)]);
        assert!(p.floor_met && p.size_met);
    }

    #[test]
    fn under_the_floor_with_only_pinned_left_pinned_copies_go_oldest_first() {
        let mut old = copy(30, 0);
        old.pinned = true;
        let mut new = copy(30, 5);
        new.pinned = true;
        let copies = [new, copy(20, 9), old];
        // 50 free of 1000: 50 short; the unpinned 20 then the oldest pinned 30.
        let p = plan(&copies, limits(1_000, Some((50, 1_000))));
        assert_eq!(p.evict, vec![(1, Why::LowSpace), (2, Why::LowSpacePinned)]);
        assert!(p.floor_met);
    }

    #[test]
    fn an_expired_ladder_goes_unless_in_use() {
        let mut old = copy(10, 0);
        old.expired = true;
        let mut watched = copy(10, 1);
        watched.expired = true;
        watched.in_use = true;
        let p = plan(&[copy(1, 2), old, watched], limits(100, None));
        assert_eq!(p.evict, vec![(1, Why::Expired)]);
    }

    #[test]
    fn a_claimed_copy_is_never_taken() {
        let tmp = TempDir::new();
        let state = CacheState::new();
        let dir = tmp.0.join("hls").join("x");
        std::fs::create_dir_all(&dir).unwrap();
        let claim = state.claim(&dir);
        let second = state.claim(&dir);
        assert_eq!(state.take(&tmp.0, &dir).unwrap(), None);
        drop(claim);
        // Still claimed by the other.
        assert_eq!(state.take(&tmp.0, &dir).unwrap(), None);
        assert!(dir.exists());
        drop(second);
        let trash = state.take(&tmp.0, &dir).unwrap().unwrap();
        assert!(!dir.exists() && trash.exists());
        assert_eq!(state.take(&tmp.0, &dir).unwrap(), None, "already gone");
    }

    #[test]
    fn pinned_copies_never_go_for_the_size_alone() {
        let mut pinned = copy(80, 0);
        pinned.pinned = true;
        let p = plan(&[pinned], limits(10, Some((900, 1_000))));
        assert_eq!(p.evict, vec![]);
        assert!(!p.size_met && p.floor_met);
    }

    #[test]
    fn a_floor_out_of_reach_is_reported() {
        let mut busy = copy(500, 0);
        busy.in_use = true;
        let copies = [busy, copy(10, 1)];
        let p = plan(&copies, limits(1_000, Some((20, 1_000))));
        assert_eq!(p.evict, vec![(1, Why::LowSpace)]);
        assert!(!p.floor_met, "only an in-use copy is left");
    }

    #[test]
    fn a_reserve_counts_against_the_size_and_the_floor() {
        let copies = [copy(40, 0), copy(40, 1)];
        // Size 100, 80 used: a 30-byte copy needs one to go.
        let p = plan(
            &copies,
            Limits {
                max_bytes: 100,
                disk: None,
                reserve: 30,
            },
        );
        assert_eq!(p.evict, vec![(0, Why::OverSize)]);
        // Floor 100 of 1000 with 150 free: a 90-byte copy needs 40 more.
        let p = plan(
            &copies,
            Limits {
                max_bytes: 1_000,
                disk: Some((150, 1_000)),
                reserve: 90,
            },
        );
        assert_eq!(p.evict, vec![(0, Why::LowSpace)]);
        assert!(p.floor_met);
    }

    #[test]
    fn an_unmeasured_disk_leaves_only_the_size() {
        let copies = [copy(10, 0)];
        let p = plan(&copies, limits(100, None));
        assert_eq!(p.evict, vec![]);
        assert!(p.floor_met);
    }

    #[test]
    fn use_is_written_once_a_minute_and_remembered_for_the_in_use_window() {
        let state = CacheState::new();
        let t0 = Instant::now();
        assert!(state.note_use("remux/a", t0));
        assert!(!state.note_use("remux/a", t0 + Duration::from_secs(59)));
        assert!(state.note_use("remux/b", t0 + Duration::from_secs(1)));
        assert!(state.note_use("remux/a", t0 + Duration::from_secs(61)));
        assert!(state.recently_used("remux/a"));
        assert!(!state.recently_used("remux/c"));
    }

    #[test]
    fn the_remembered_uses_stay_bounded() {
        let state = CacheState::new();
        let old = Instant::now();
        for n in 0..TOUCHED_MAX {
            state.note_use(&format!("remux/{n}"), old);
        }
        // Past the in-use window, the old uses are forgotten at the next one.
        state.note_use("remux/new", old + IN_USE + Duration::from_secs(1));
        assert_eq!(state.touched.lock().unwrap().len(), 1);
    }

    /// A fresh folder under the system temp dir, removed on drop.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("parlour-cache-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, bytes: usize, mtime: SystemTime) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    #[test]
    fn a_scan_measures_each_copy_and_leaves_the_rest() {
        let tmp = TempDir::new();
        let root = &tmp.0;
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let (remux, audio, sub) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let remux_dir = root.join("remux").join(remux.to_string());
        write(&remux_dir.join("init.mp4"), 100, base);
        write(
            &remux_dir.join("seg-00000.m4s"),
            1_000,
            base + Duration::from_secs(60),
        );
        write(
            &remux_dir.join(".ready"),
            10,
            base + Duration::from_secs(30),
        );
        write(
            &root
                .join("audio-aac")
                .join(audio.to_string())
                .join("audio.m4a"),
            500,
            base,
        );
        write(&root.join("subtitles").join(format!("{sub}.vtt")), 42, base);
        // T22: the same file's remux with its sound as AAC, apart.
        write(
            &root
                .join("remux-aac")
                .join(remux.to_string())
                .join("seg-00000.m4s"),
            900,
            base,
        );
        // Not the manager's: left alone.
        write(&root.join("remux").join("stray.txt"), 7, base);
        write(
            &root.join("live").join(Uuid::new_v4().to_string()).join("a"),
            7,
            base,
        );
        write(&root.join("exports").join("bundle.zip"), 7, base);
        // T13: a ladder, measured as one copy; a stray name beside it isn't.
        let film = Uuid::new_v4();
        let ladder = root
            .join("hls")
            .join(film.to_string())
            .join("00112233aabbccdd");
        write(&ladder.join("540p").join("init.mp4"), 30, base);
        write(&ladder.join("audio").join("seg-00000.m4s"), 70, base);
        write(
            &root
                .join("hls")
                .join(film.to_string())
                .join("stray")
                .join("a"),
            7,
            base,
        );
        // A subtitle extraction cut short long ago, and one under way.
        let stale = root.join("subtitles").join(format!("{sub}.vtt.0a1b.part"));
        write(
            &stale,
            5,
            SystemTime::now() - Duration::from_secs(2 * 60 * 60),
        );
        let fresh = root.join("subtitles").join(format!("{sub}.vtt.2c3d.part"));
        write(&fresh, 5, SystemTime::now());

        let found = scan(root);
        // The folders' own times are now, as they were just written to,
        // so a folder's newest time is at least its newest file's.
        let by_key: HashMap<&str, &Found> = found.iter().map(|f| (f.key.as_str(), f)).collect();
        assert_eq!(found.len(), 5, "{found:?}");
        let h = by_key[format!("hls/{film}/00112233aabbccdd").as_str()];
        assert_eq!((h.kind, h.owner, h.bytes), (Kind::Segments, film, 100));
        let r = by_key[format!("remux/{remux}").as_str()];
        assert_eq!((r.kind, r.owner, r.bytes), (Kind::Remux, remux, 1_110));
        assert!(r.modified >= DateTime::<Utc>::from(base + Duration::from_secs(60)));
        let r = by_key[format!("remux-aac/{remux}").as_str()];
        assert_eq!((r.kind, r.owner, r.bytes), (Kind::Remux, remux, 900));
        let a = by_key[format!("audio-aac/{audio}").as_str()];
        assert_eq!((a.kind, a.owner, a.bytes), (Kind::Audio, audio, 500));
        let s = by_key[format!("subtitles/{sub}.vtt").as_str()];
        assert_eq!((s.kind, s.owner, s.bytes), (Kind::Subtitle, sub, 42));
        assert_eq!(s.modified, DateTime::<Utc>::from(base));
        assert!(!stale.exists(), "a stale part file is removed");
        assert!(fresh.exists(), "a part file being written is kept");
        assert!(root.join("remux").join("stray.txt").exists());
        assert!(root.join("exports").join("bundle.zip").exists());
    }

    #[test]
    fn a_missing_cache_folder_scans_as_empty() {
        let tmp = TempDir::new();
        assert_eq!(scan(&tmp.0.join("not-made-yet")), vec![]);
    }

    #[test]
    fn the_disk_is_measured_at_the_nearest_folder_that_exists() {
        let tmp = TempDir::new();
        let state = CacheState::new();
        assert!(state.disk(&tmp.0.join("not").join("made")).is_some());
        state.fake_disk(Some((5, 50)));
        assert_eq!(state.disk(&tmp.0), Some((5, 50)));
        state.fake_disk(None);
        assert_ne!(state.disk(&tmp.0), Some((5, 50)));
    }
}

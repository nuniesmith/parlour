//! A Live TV source's refresh (LTV3, D43): fetch its playlist with a
//! conditional GET, read it with LTV2's parser (`livetv_m3u`), and
//! bring the source's `livetv_streams` rows, and the channels they
//! feed, in line with it. The refresh state (`last_checked_at`,
//! `last_error`, `consecutive_failures`) and the validators are kept
//! on `livetv_sources`, as POD2 keeps them on a podcast. An uploaded
//! playlist file goes through the same parse-and-apply path.
//!
//! What a refresh does (D43; the rules are written in TODO.md,
//! Phase 13, LTV3 and its readings):
//! - **The guard (C8's rule).** A failed fetch, a file that isn't an
//!   M3U (`M3uError::NotM3u`, or an HLS stream playlist) and an empty
//!   playlist change no stream and no channel. They only stamp the
//!   source and count the failure. A 304 changes nothing either, and
//!   is a success.
//! - **Identity (D43 (b)).** An entry is a stored stream when their
//!   identity keys match (`tvg-id`, else the name within its group;
//!   `livetv_m3u::identity_key`). Failing that, when the URL matches a
//!   stream no other entry claimed. See [`plan_refresh`].
//! - **New entries (D43 (c)).** Each gets a stream row. In `all` mode
//!   each also gets a channel (with its one `livetv_channel_streams`
//!   row); in `chosen` mode it stays unpicked, listed as new. (LTV4:
//!   in `all` mode any other available stream on no channel, such as
//!   one that returned unpicked, gets one too; see
//!   `livetv_channels::backfill_in`.)
//! - **Removed entries (D43 (d)).** A stream the playlist no longer
//!   lists is marked unavailable and kept, with every pick on it, so
//!   its channel keeps its number, name, guide link and place. It is
//!   available again when the entry returns. Nothing is deleted.
//! - **Changed entries.** The stream row takes the playlist's values.
//!   A channel whose first stream changed its name or group follows
//!   it, unless the channel's own name or group was already something
//!   else. A changed URL is only stored (D43 (e)): whatever is playing
//!   keeps running, and the next start uses the new address.
//!
//! - **Tuners (LTV8).** An `hdhomerun` source reads its
//!   `discover.json` and its lineup (`crate::livetv_hdhomerun`); the
//!   lineup is applied by every rule above. The tuner count becomes
//!   `max_streams` on each refresh, even one whose lineup then fails.
//!   Lineup entries tagged `drm` are kept as streams (`drm`), listed
//!   as unplayable, and never carried (`livetv_channels::backfill_in`).
//!
//! The schedule is the source's own cron (`refresh_schedule`, daily at
//! 09:00 UTC by default, D43 (a)). After [`MAX_FAILED_REFRESHES`]
//! failures in a row the source is no longer due on its schedule; a
//! refresh that succeeds (asked for by hand) resets the count and the
//! schedule resumes.
//!
//! Secrets (TODO Phase 13, reading 5): a source's address and its
//! streams' URLs may carry the account's credentials. Nothing here
//! logs them or puts them in an error: every failure is one of a fixed
//! set of sentences ([`FetchError`], [`M3uError`], [`EMPTY_PLAYLIST`]),
//! and reqwest's own errors are read only for their kind.

use std::collections::{HashMap, HashSet};
use std::io::Read;

use chrono::{DateTime, Utc};
use parlour_jobs::cron::CronSchedule;
use serde::Serialize;
use uuid::Uuid;

use crate::livetv_m3u::{parse_m3u_bytes, M3uEntry, M3uError, M3uPlaylist};
use crate::podcasts::Fetched;

/// POD2's number (D32): after this many failed refreshes in a row a
/// source's schedule stops. A refresh asked for by hand still runs.
pub const MAX_FAILED_REFRESHES: i32 = crate::podcasts::MAX_FAILED_CHECKS;
/// LTV1's default schedule (D43 (a): daily, 09:00 UTC), used when a
/// source's own can't be read.
pub const DEFAULT_SCHEDULE: &str = "0 9 * * *";
/// The largest playlist read, before and after gzip: a podcast feed's
/// cap.
pub const MAX_PLAYLIST_BYTES: usize = crate::podcasts::MAX_FEED_BYTES;
/// How long one playlist fetch may take, all told: a feed's.
pub const FETCH_TIMEOUT: std::time::Duration = crate::podcasts::FETCH_TIMEOUT;
/// The failure an empty playlist records (LTV2 reading 4).
pub const EMPTY_PLAYLIST: &str = "the playlist lists no channels; nothing was changed";

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum FetchError {
    #[error("the source's address isn't an http or https address")]
    Address,
    #[error("the source's User-Agent can't be sent as a header")]
    UserAgent,
    #[error("could not fetch the playlist: {0}")]
    Request(&'static str),
    #[error("the playlist's address answered HTTP {0}")]
    Status(u16),
    #[error("the playlist is larger than {} MB", MAX_PLAYLIST_BYTES / (1024 * 1024))]
    TooLarge,
    #[error("the playlist's gzip data can't be read")]
    Gzip,
    #[error("the playlist came in an encoding Parlour doesn't read")]
    Encoding,
}

/// reqwest's error, read only for its kind: its text can name the
/// address (or a redirect's), so none of it is kept.
fn request_error(e: &reqwest::Error) -> FetchError {
    FetchError::Request(if e.is_timeout() {
        "it took too long"
    } else if e.is_connect() {
        "could not connect"
    } else if e.is_redirect() {
        "too many redirects"
    } else if e.is_body() || e.is_decode() {
        "the answer was cut off"
    } else {
        "the request failed"
    })
}

/// Is this gzip data (its magic number)?
fn is_gzip(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1f, 0x8b])
}

/// A playlist's bytes as text bytes: gzip is unpacked (a
/// `.m3u.gz`, or a body sent `Content-Encoding: gzip`), up to the cap.
pub fn unpack(bytes: Vec<u8>) -> Result<Vec<u8>, FetchError> {
    unpack_capped(bytes, MAX_PLAYLIST_BYTES)
}

fn unpack_capped(bytes: Vec<u8>, cap: usize) -> Result<Vec<u8>, FetchError> {
    if !is_gzip(&bytes) {
        return Ok(bytes);
    }
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes.as_slice())
        .take(cap as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| FetchError::Gzip)?;
    if out.len() > cap {
        return Err(FetchError::TooLarge);
    }
    Ok(out)
}

/// What one kind of fetch allows: a playlist's (LTV3) or a guide's
/// (LTV5).
#[derive(Debug, Clone, Copy)]
pub struct FetchLimits {
    pub accept: &'static str,
    /// The cap on the wire (the caller caps the unpacked text).
    pub max_bytes: usize,
    pub timeout: std::time::Duration,
}

/// A playlist's limits: POD2's numbers.
pub const PLAYLIST_LIMITS: FetchLimits = FetchLimits {
    accept: "application/x-mpegurl, audio/x-mpegurl, audio/mpegurl, */*;q=0.5",
    max_bytes: MAX_PLAYLIST_BYTES,
    timeout: FETCH_TIMEOUT,
};

/// GET a playlist: the source's User-Agent (else Parlour's), gzip
/// accepted, the stored validators sent back as `If-None-Match` /
/// `If-Modified-Since`, and a size cap on the wire and unpacked. Only
/// a 200 or a 304 is an answer; anything else is a failure.
pub async fn fetch_playlist(
    http: &reqwest::Client,
    address: &str,
    user_agent: Option<&str>,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> Result<Fetched, FetchError> {
    fetch_capped(
        http,
        address,
        user_agent,
        etag,
        last_modified,
        PLAYLIST_LIMITS,
    )
    .await
}

/// [`fetch_playlist`]'s conditional GET with other limits (LTV5's
/// guides). [`FetchError::TooLarge`] means `limits.max_bytes`.
pub async fn fetch_capped(
    http: &reqwest::Client,
    address: &str,
    user_agent: Option<&str>,
    etag: Option<&str>,
    last_modified: Option<&str>,
    limits: FetchLimits,
) -> Result<Fetched, FetchError> {
    use reqwest::header::{
        HeaderValue, ACCEPT, ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, ETAG,
        IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, USER_AGENT,
    };
    let url = reqwest::Url::parse(address).map_err(|_| FetchError::Address)?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(FetchError::Address);
    }
    let mut req = http
        .get(url)
        .timeout(limits.timeout)
        .header(ACCEPT, limits.accept)
        .header(ACCEPT_ENCODING, "gzip");
    if let Some(ua) = user_agent.map(str::trim).filter(|v| !v.is_empty()) {
        let ua = HeaderValue::from_str(ua).map_err(|_| FetchError::UserAgent)?;
        req = req.header(USER_AGENT, ua);
    }
    for (name, value) in [(IF_NONE_MATCH, etag), (IF_MODIFIED_SINCE, last_modified)] {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            // A stored validator that isn't a valid header is not sent.
            if let Ok(v) = HeaderValue::from_str(v) {
                req = req.header(name, v);
            }
        }
    }
    let mut res = req.send().await.map_err(|e| request_error(&e))?;
    let status = res.status().as_u16();
    if status == 304 {
        return Ok(Fetched::NotModified);
    }
    if status != 200 {
        return Err(FetchError::Status(status));
    }
    let header = |name| {
        res.headers()
            .get(name)
            .and_then(|v: &HeaderValue| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    let etag = header(ETAG);
    let last_modified = header(LAST_MODIFIED);
    match header(CONTENT_ENCODING).map(|v| v.to_ascii_lowercase()) {
        None => {}
        Some(v) if v == "identity" || v == "gzip" || v == "x-gzip" => {}
        Some(_) => return Err(FetchError::Encoding),
    }
    let cap = limits.max_bytes;
    let declared = header(CONTENT_LENGTH).and_then(|v| v.parse::<usize>().ok());
    if declared.is_some_and(|n| n > cap) {
        return Err(FetchError::TooLarge);
    }
    let mut bytes: Vec<u8> = Vec::with_capacity(declared.unwrap_or(0).min(cap));
    while let Some(chunk) = res.chunk().await.map_err(|e| request_error(&e))? {
        if bytes.len() + chunk.len() > cap {
            return Err(FetchError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Fetched::Body {
        bytes,
        etag,
        last_modified,
    })
}

/// Read a playlist's bytes (gzip unpacked) as the guard sees them: an
/// error, or a playlist with at least one entry. The message quotes
/// nothing from the file.
pub fn read_playlist(bytes: Vec<u8>) -> Result<M3uPlaylist, String> {
    let bytes = unpack(bytes).map_err(|e| e.to_string())?;
    let playlist = parse_m3u_bytes(&bytes).map_err(|e: M3uError| e.to_string())?;
    if playlist.entries.is_empty() {
        return Err(EMPTY_PLAYLIST.to_string());
    }
    Ok(playlist)
}

// ------------------------------------------------------------ the plan

/// A stored stream, as the matching sees it: its id, whether it is
/// available, and its playlist values in the parser's shape (the
/// duration, which has no column, is `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStream {
    pub id: Uuid,
    pub available: bool,
    pub entry: M3uEntry,
}

/// A playlist entry that is a stored stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamMatch {
    pub stream_id: Uuid,
    /// The entry, by index into the playlist's entries.
    pub entry: usize,
    /// Its playlist values differ from the stored ones (the position
    /// alone doesn't count: one new entry moves every one after it).
    pub changed: bool,
    /// It was unavailable and is back.
    pub returned: bool,
}

/// What a playlist changes in a source's stream rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefreshPlan {
    pub matched: Vec<StreamMatch>,
    /// Entries (by index) that are new streams.
    pub inserts: Vec<usize>,
    /// Available streams the playlist no longer lists: they are marked
    /// unavailable, never deleted.
    pub gone: Vec<Uuid>,
}

/// Do the playlist values differ, the position aside?
fn differs(a: &M3uEntry, b: &M3uEntry) -> bool {
    a.identity_key != b.identity_key
        || a.tvg_id != b.tvg_id
        || a.tvg_name != b.tvg_name
        || a.tvg_chno != b.tvg_chno
        || a.tvg_logo != b.tvg_logo
        || a.group_title != b.group_title
        || a.name != b.name
        || a.url != b.url
        || a.user_agent != b.user_agent
        || a.referrer != b.referrer
        || a.drm != b.drm
        || a.favorite != b.favorite
}

/// Match a playlist against a source's stored streams (D43 (b)).
///
/// The identity key comes first. It isn't unique (an HD and an SD
/// entry often share a `tvg-id`), so among the streams with an
/// entry's key, the one with the same URL is taken first, then the one
/// with the same name (available ones before unavailable ones, then by
/// position). When both are new, the key alone does only if no other entry
/// or stream has it: some lists give unrelated channels one filler id
/// (R25-47). Each pass runs over the entries in playlist order, and a
/// stream is claimed once.
///
/// The URL is the second match: an entry no key matched takes an
/// unclaimed stream with the same URL, written as listed (LTV2 reading
/// 9), whatever its key. That keeps a renamed entry without a
/// `tvg-id`, or one that gained a `tvg-id`, on its channel.
///
/// Everything else is new. Available streams left unclaimed are gone.
pub fn plan_refresh(stored: &[StoredStream], entries: &[M3uEntry]) -> RefreshPlan {
    // Stored order: available first, then by position, then by id.
    let mut order: Vec<usize> = (0..stored.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&stored[a], &stored[b]);
        b.available
            .cmp(&a.available)
            .then(a.entry.position.cmp(&b.entry.position))
            .then(a.id.cmp(&b.id))
    });
    let mut by_key: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut by_url_index: HashMap<&str, Vec<usize>> = HashMap::new();
    for &si in &order {
        let s = &stored[si].entry;
        by_key.entry(s.identity_key.as_str()).or_default().push(si);
        by_url_index.entry(s.url.as_str()).or_default().push(si);
    }

    let mut listed: HashMap<&str, usize> = HashMap::new();
    for entry in entries {
        *listed.entry(entry.identity_key.as_str()).or_default() += 1;
    }
    let alone = |key: &str| listed[key] == 1 && by_key.get(key).is_some_and(|s| s.len() == 1);

    let mut claimed: HashSet<usize> = HashSet::new();
    let mut matched: Vec<Option<usize>> = vec![None; entries.len()];
    // One pass: each entry not yet matched takes the first unclaimed
    // candidate under its lookup that `accept` allows.
    let mut pass = |by_url: bool, accept: &dyn Fn(&M3uEntry, &M3uEntry) -> bool| {
        for (ei, entry) in entries.iter().enumerate() {
            if matched[ei].is_some() {
                continue;
            }
            let candidates = if by_url {
                by_url_index.get(entry.url.as_str())
            } else {
                by_key.get(entry.identity_key.as_str())
            };
            let Some(candidates) = candidates else {
                continue;
            };
            if let Some(&si) = candidates
                .iter()
                .find(|&&si| !claimed.contains(&si) && accept(entry, &stored[si].entry))
            {
                claimed.insert(si);
                matched[ei] = Some(si);
            }
        }
    };
    // 1. The key, with the same URL; then the same name; then by itself.
    pass(false, &|e, s| e.url == s.url);
    pass(false, &|e, s| e.name == s.name);
    pass(false, &|e, _| alone(&e.identity_key));
    // 2. The URL, among the streams still unclaimed.
    pass(true, &|_, _| true);

    let mut plan = RefreshPlan::default();
    for (ei, entry) in entries.iter().enumerate() {
        match matched[ei] {
            Some(si) => plan.matched.push(StreamMatch {
                stream_id: stored[si].id,
                entry: ei,
                changed: differs(&stored[si].entry, entry),
                returned: !stored[si].available,
            }),
            None => plan.inserts.push(ei),
        }
    }
    plan.gone = order
        .iter()
        .filter(|&&si| stored[si].available && !claimed.contains(&si))
        .map(|&si| stored[si].id)
        .collect();
    plan
}

/// `tvg-chno` as a channel number, when it has LTV1's form (`N` or
/// `N.N`, up to 6 and 4 digits). Anything else leaves a new channel
/// unnumbered.
pub fn channel_number(chno: &str) -> Option<&str> {
    let digits = |s: &str, max: usize| {
        !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit())
    };
    let ok = match chno.split_once('.') {
        Some((major, minor)) => digits(major, 6) && digits(minor, 4),
        None => digits(chno, 6),
    };
    ok.then_some(chno)
}

// ------------------------------------------------------------ the apply

/// The entries the parser dropped, by reason (LTV2's `M3uSkipped`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SkippedEntries {
    pub not_http: usize,
    pub unnamed: usize,
    pub no_url: usize,
}

/// What an applied playlist changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ApplyReport {
    /// Entries the playlist lists (kept by the parser).
    pub entries: usize,
    /// New streams.
    pub new: usize,
    /// Streams whose playlist values changed.
    pub changed: usize,
    /// Streams marked unavailable.
    pub gone: usize,
    /// Unavailable streams that are back.
    pub returned: usize,
    /// Channels made for new streams (`all` mode).
    pub channels_added: usize,
    /// Channels that followed their first stream's new name or group.
    pub channels_updated: usize,
    pub skipped: SkippedEntries,
    /// A tuner's `TunerCount` as this refresh read it (LTV8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tuners: Option<i32>,
}

/// How one refresh ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RefreshOutcome {
    /// 304: the playlist hasn't changed since the last one read.
    NotModified,
    /// 200: the playlist was read and applied.
    Applied(ApplyReport),
    /// The fetch failed, or the playlist was unreadable or empty:
    /// nothing changed but the source's refresh state.
    Failed {
        error: String,
        consecutive_failures: i32,
        /// This failure was the 24th in a row: the source's schedule
        /// has stopped.
        schedule_stopped: bool,
    },
    /// A kind of source this server doesn't refresh.
    Unsupported,
}

/// How an upload ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadOutcome {
    Applied(ApplyReport),
    /// The file was refused (unreadable, not an M3U, empty) or the
    /// source takes no file; nothing changed. The reason quotes
    /// nothing from the file.
    Refused(String),
}

/// A source, as a refresh reads it. Its `Debug` never shows the
/// address.
#[derive(Clone, sqlx::FromRow)]
pub struct SourceRow {
    pub id: Uuid,
    pub library_id: Uuid,
    pub kind: String,
    pub name: String,
    pub address: String,
    pub user_agent: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl std::fmt::Debug for SourceRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceRow")
            .field("id", &self.id)
            .field("library_id", &self.library_id)
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("address", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl SourceRow {
    pub async fn load(
        pool: &parlour_db::PgPool,
        id: Uuid,
    ) -> Result<Option<SourceRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, library_id, kind, name, COALESCE(address, '') AS address, user_agent,
                    etag, last_modified
             FROM livetv_sources WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
    }
}

/// The source's schedule, or the default when it can't be read.
pub fn schedule_of(expr: &str) -> CronSchedule {
    CronSchedule::parse(expr).unwrap_or_else(|_| {
        CronSchedule::parse(DEFAULT_SCHEDULE).expect("the default schedule parses")
    })
}

/// Sources (playlists and, since LTV8, tuners) whose scheduled
/// refresh is due at `now`: fewer than
/// [`MAX_FAILED_REFRESHES`] failures in a row, and the schedule has
/// fired since the last refresh, or there hasn't been one.
/// (id, name), by name.
pub async fn due_sources(
    pool: &parlour_db::PgPool,
    now: DateTime<Utc>,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    let rows: Vec<(Uuid, String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT id, name, refresh_schedule, last_checked_at FROM livetv_sources
         WHERE kind IN ('m3u', 'hdhomerun') AND consecutive_failures < $1
         ORDER BY name, id",
    )
    .bind(MAX_FAILED_REFRESHES)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|(id, _, schedule, last)| {
            if CronSchedule::parse(schedule).is_err() {
                tracing::warn!(source_id = %id, "unreadable refresh schedule; using daily");
            }
            schedule_of(schedule).is_due(*last, now)
        })
        .map(|(id, name, _, _)| (id, name))
        .collect())
}

/// Refresh one source now, whatever its schedule says. `None` when
/// there is no such source. Only a database error is an `Err`; the
/// playlist's own trouble is a `Failed` outcome, recorded on the
/// source. A tuner (`hdhomerun`, LTV8) reads its `discover.json` and
/// its lineup; see [`refresh_tuner`].
pub async fn refresh_source(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    source_id: Uuid,
) -> Result<Option<RefreshOutcome>, sqlx::Error> {
    let Some(source) = SourceRow::load(pool, source_id).await? else {
        return Ok(None);
    };
    match source.kind.as_str() {
        "m3u" => {}
        "hdhomerun" => return refresh_tuner(pool, http, &source).await,
        _ => return Ok(Some(RefreshOutcome::Unsupported)),
    }
    let fetched = fetch_playlist(
        http,
        &source.address,
        source.user_agent.as_deref(),
        source.etag.as_deref(),
        source.last_modified.as_deref(),
    )
    .await;
    match fetched {
        Err(e) => record_failure(pool, source_id, &e.to_string()).await,
        Ok(Fetched::NotModified) => record_not_modified(pool, source_id).await,
        Ok(Fetched::Body {
            bytes,
            etag,
            last_modified,
        }) => {
            let read = tokio::task::spawn_blocking(move || read_playlist(bytes))
                .await
                .unwrap_or_else(|_| Err("the playlist reader stopped".to_string()));
            match read {
                // The validators are not kept for a playlist that
                // wasn't applied: a 304 must never hide a broken one.
                Err(e) => record_failure(pool, source_id, &e).await,
                Ok(playlist) => {
                    apply_fetched(pool, source_id, &playlist, etag, last_modified, None).await
                }
            }
        }
    }
}

/// A 304: a success that changes nothing.
async fn record_not_modified(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
) -> Result<Option<RefreshOutcome>, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE livetv_sources SET last_checked_at = now(), last_error = NULL,
                consecutive_failures = 0
         WHERE id = $1",
    )
    .bind(source_id)
    .execute(pool)
    .await?;
    Ok((done.rows_affected() == 1).then_some(RefreshOutcome::NotModified))
}

/// Apply a fetched list that passed the guard, and keep its validators.
async fn apply_fetched(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
    playlist: &M3uPlaylist,
    etag: Option<String>,
    last_modified: Option<String>,
    tuners: Option<i32>,
) -> Result<Option<RefreshOutcome>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let Some(mut report) = apply_in(&mut tx, source_id, playlist).await? else {
        return Ok(None);
    };
    report.tuners = tuners;
    sqlx::query(
        "UPDATE livetv_sources SET etag = $2, last_modified = $3,
                last_checked_at = now(), last_error = NULL,
                consecutive_failures = 0
         WHERE id = $1",
    )
    .bind(source_id)
    .bind(etag.as_deref())
    .bind(last_modified.as_deref())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(RefreshOutcome::Applied(report)))
}

/// Keep what a tuner's `discover.json` says (LTV8): its `TunerCount`
/// is the source's `max_streams` (LTV6 reading 6), and its `DeviceID`
/// is shown to the admin. Kept whatever the lineup then does, since it
/// is the tuner's own answer.
pub async fn keep_tuner_facts<'e, E>(
    executor: E,
    source_id: Uuid,
    discover: &crate::livetv_hdhomerun::Discover,
) -> Result<(), sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query(
        "UPDATE livetv_sources SET max_streams = $2, device_id = $3,
                updated_at = CASE WHEN max_streams <> $2 OR device_id IS DISTINCT FROM $3
                                  THEN now() ELSE updated_at END
         WHERE id = $1",
    )
    .bind(source_id)
    .bind(discover.tuner_count)
    .bind(discover.device_id.as_deref())
    .execute(executor)
    .await?;
    Ok(())
}

/// A tuner's refresh (LTV8): read `discover.json` (the tuner count and
/// where the lineup is), then the lineup with a conditional GET, and
/// apply it as a playlist is applied. A tuner that doesn't answer, an
/// answer that isn't a tuner's or a lineup's, and an empty lineup are
/// failures that change no stream and no channel (LTV3's guard).
pub async fn refresh_tuner(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    source: &SourceRow,
) -> Result<Option<RefreshOutcome>, sqlx::Error> {
    use crate::livetv_hdhomerun as hdhr;
    let user_agent = source.user_agent.as_deref();
    let discover = match hdhr::probe(http, &source.address, user_agent).await {
        Ok(d) => d,
        Err(e) => return record_failure(pool, source.id, &e.to_string()).await,
    };
    keep_tuner_facts(pool, source.id, &discover).await?;
    let Some(url) = hdhr::lineup_url(&source.address, &discover) else {
        return record_failure(pool, source.id, &hdhr::TunerError::Address.to_string()).await;
    };
    let fetched = hdhr::fetch_lineup(
        http,
        &url,
        user_agent,
        source.etag.as_deref(),
        source.last_modified.as_deref(),
    )
    .await;
    match fetched {
        Err(e) => record_failure(pool, source.id, &e.to_string()).await,
        Ok(Fetched::NotModified) => record_not_modified(pool, source.id).await,
        Ok(Fetched::Body {
            bytes,
            etag,
            last_modified,
        }) => match read_lineup(&bytes) {
            Err(e) => record_failure(pool, source.id, &e).await,
            Ok(lineup) => {
                apply_fetched(
                    pool,
                    source.id,
                    &lineup,
                    etag,
                    last_modified,
                    Some(discover.tuner_count),
                )
                .await
            }
        },
    }
}

/// A lineup's bytes as the guard sees them: an error, or a lineup with
/// at least one entry.
pub fn read_lineup(bytes: &[u8]) -> Result<M3uPlaylist, String> {
    let lineup = crate::livetv_hdhomerun::parse_lineup(bytes).map_err(|e| e.to_string())?;
    if lineup.entries.is_empty() {
        return Err(crate::livetv_hdhomerun::EMPTY_LINEUP.to_string());
    }
    Ok(lineup)
}

/// Apply an uploaded playlist file to a source, as a fetched one is
/// applied. A refused file changes nothing. An applied one leaves the
/// refresh state alone (it says nothing about the address) but clears
/// the validators, so the next fetch reads the whole playlist again
/// rather than a 304 keeping the upload's listing. `None` when there
/// is no such source.
pub async fn apply_upload(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
    bytes: Vec<u8>,
) -> Result<Option<UploadOutcome>, sqlx::Error> {
    let Some(source) = SourceRow::load(pool, source_id).await? else {
        return Ok(None);
    };
    if source.kind != "m3u" {
        return Ok(Some(UploadOutcome::Refused(
            "only an M3U source takes a playlist file".to_string(),
        )));
    }
    let read = tokio::task::spawn_blocking(move || read_playlist(bytes))
        .await
        .unwrap_or_else(|_| Err("the playlist reader stopped".to_string()));
    let playlist = match read {
        Ok(p) => p,
        Err(e) => return Ok(Some(UploadOutcome::Refused(e))),
    };
    let mut tx = pool.begin().await?;
    let Some(report) = apply_in(&mut tx, source_id, &playlist).await? else {
        return Ok(None);
    };
    sqlx::query("UPDATE livetv_sources SET etag = NULL, last_modified = NULL WHERE id = $1")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(UploadOutcome::Applied(report)))
}

/// A failed refresh: stamp it, keep the reason, count it. The 24th in
/// a row stops the schedule (the source is no longer due, see
/// [`due_sources`]).
async fn record_failure(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
    error: &str,
) -> Result<Option<RefreshOutcome>, sqlx::Error> {
    let row: Option<(i32,)> = sqlx::query_as(
        "UPDATE livetv_sources SET
             last_checked_at = now(),
             last_error = $2,
             consecutive_failures = consecutive_failures + 1
         WHERE id = $1
         RETURNING consecutive_failures",
    )
    .bind(source_id)
    .bind(error)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(count,)| RefreshOutcome::Failed {
        error: error.to_string(),
        consecutive_failures: count,
        schedule_stopped: count == MAX_FAILED_REFRESHES,
    }))
}

type StreamRow = (
    Uuid,
    bool,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
    i32,
    bool,
    bool,
);

/// Column arrays for a bulk write, one element per stream.
#[derive(Default)]
struct Columns {
    ids: Vec<Uuid>,
    identity_key: Vec<String>,
    tvg_id: Vec<Option<String>>,
    tvg_name: Vec<Option<String>>,
    tvg_chno: Vec<Option<String>>,
    tvg_logo: Vec<Option<String>>,
    group_title: Vec<Option<String>>,
    name: Vec<String>,
    url: Vec<String>,
    user_agent: Vec<Option<String>>,
    referrer: Vec<Option<String>>,
    position: Vec<i32>,
    drm: Vec<bool>,
    favorite: Vec<bool>,
    changed: Vec<bool>,
}

impl Columns {
    fn push(&mut self, id: Uuid, e: &M3uEntry, changed: bool) {
        self.ids.push(id);
        self.identity_key.push(e.identity_key.clone());
        self.tvg_id.push(e.tvg_id.clone());
        self.tvg_name.push(e.tvg_name.clone());
        self.tvg_chno.push(e.tvg_chno.clone());
        self.tvg_logo.push(e.tvg_logo.clone());
        self.group_title.push(e.group_title.clone());
        self.name.push(e.name.clone());
        self.url.push(e.url.clone());
        self.user_agent.push(e.user_agent.clone());
        self.referrer.push(e.referrer.clone());
        self.position.push(e.position);
        self.drm.push(e.drm);
        self.favorite.push(e.favorite);
        self.changed.push(changed);
    }
}

/// Streams whose name or group changed, with the old and new values,
/// for their channels to follow.
#[derive(Default)]
struct Renames {
    stream: Vec<Uuid>,
    old_name: Vec<String>,
    new_name: Vec<String>,
    old_group: Vec<Option<String>>,
    new_group: Vec<Option<String>>,
}

/// Apply a playlist that passed the guard, inside the caller's
/// transaction. The source's library row is locked first, so two
/// applies in one library (a refresh and an upload) take turns over
/// its channel numbers. `None` when the source is gone.
async fn apply_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    source_id: Uuid,
    playlist: &M3uPlaylist,
) -> Result<Option<ApplyReport>, sqlx::Error> {
    let Some((library_id,)): Option<(Uuid,)> =
        sqlx::query_as("SELECT library_id FROM livetv_sources WHERE id = $1")
            .bind(source_id)
            .fetch_optional(&mut **tx)
            .await?
    else {
        return Ok(None);
    };
    sqlx::query("SELECT 1 FROM libraries WHERE id = $1 FOR NO KEY UPDATE")
        .bind(library_id)
        .execute(&mut **tx)
        .await?;
    let Some((mode,)): Option<(String,)> =
        sqlx::query_as("SELECT selection_mode FROM livetv_sources WHERE id = $1 FOR UPDATE")
            .bind(source_id)
            .fetch_optional(&mut **tx)
            .await?
    else {
        return Ok(None);
    };

    let rows: Vec<StreamRow> = sqlx::query_as(
        "SELECT id, available, identity_key, tvg_id, tvg_name, tvg_chno, tvg_logo,
                group_title, name, url, user_agent, referrer, position, drm, favorite
         FROM livetv_streams WHERE source_id = $1
         ORDER BY position, id
         FOR UPDATE",
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await?;
    let stored: Vec<StoredStream> = rows
        .into_iter()
        .map(|r| StoredStream {
            id: r.0,
            available: r.1,
            entry: M3uEntry {
                identity_key: r.2,
                tvg_id: r.3,
                tvg_name: r.4,
                tvg_chno: r.5,
                tvg_logo: r.6,
                group_title: r.7,
                name: r.8,
                url: r.9,
                user_agent: r.10,
                referrer: r.11,
                duration: None,
                position: r.12,
                drm: r.13,
                favorite: r.14,
            },
        })
        .collect();
    let entries = &playlist.entries;
    let plan = plan_refresh(&stored, entries);
    let by_id: HashMap<Uuid, &StoredStream> = stored.iter().map(|s| (s.id, s)).collect();

    let mut report = ApplyReport {
        entries: entries.len(),
        new: plan.inserts.len(),
        gone: plan.gone.len(),
        skipped: SkippedEntries {
            not_http: playlist.skipped.not_http,
            unnamed: playlist.skipped.unnamed,
            no_url: playlist.skipped.no_url,
        },
        ..ApplyReport::default()
    };

    // 1. Matched streams take the playlist's values, and are seen.
    let mut seen = Columns::default();
    let mut renamed = Renames::default();
    for m in &plan.matched {
        let entry = &entries[m.entry];
        seen.push(m.stream_id, entry, m.changed);
        report.changed += usize::from(m.changed);
        report.returned += usize::from(m.returned);
        let old = &by_id[&m.stream_id].entry;
        if old.name != entry.name || old.group_title != entry.group_title {
            renamed.stream.push(m.stream_id);
            renamed.old_name.push(old.name.clone());
            renamed.new_name.push(entry.name.clone());
            renamed.old_group.push(old.group_title.clone());
            renamed.new_group.push(entry.group_title.clone());
        }
    }
    if !seen.ids.is_empty() {
        sqlx::query(
            "UPDATE livetv_streams s SET
                 identity_key = u.identity_key, tvg_id = u.tvg_id, tvg_name = u.tvg_name,
                 tvg_chno = u.tvg_chno, tvg_logo = u.tvg_logo, group_title = u.group_title,
                 name = u.name, url = u.url, user_agent = u.user_agent,
                 referrer = u.referrer, position = u.position,
                 drm = u.drm, favorite = u.favorite,
                 available = true, last_seen_at = now(),
                 updated_at = CASE WHEN u.changed OR NOT s.available
                                   THEN now() ELSE s.updated_at END
             FROM UNNEST($1::uuid[], $2::text[], $3::text[], $4::text[], $5::text[],
                         $6::text[], $7::text[], $8::text[], $9::text[], $10::text[],
                         $11::text[], $12::int4[], $13::bool[], $15::bool[], $16::bool[])
                  AS u(id, identity_key, tvg_id, tvg_name, tvg_chno, tvg_logo,
                       group_title, name, url, user_agent, referrer, position, changed,
                       drm, favorite)
             WHERE s.id = u.id AND s.source_id = $14",
        )
        .bind(&seen.ids)
        .bind(&seen.identity_key)
        .bind(&seen.tvg_id)
        .bind(&seen.tvg_name)
        .bind(&seen.tvg_chno)
        .bind(&seen.tvg_logo)
        .bind(&seen.group_title)
        .bind(&seen.name)
        .bind(&seen.url)
        .bind(&seen.user_agent)
        .bind(&seen.referrer)
        .bind(&seen.position)
        .bind(&seen.changed)
        .bind(source_id)
        .bind(&seen.drm)
        .bind(&seen.favorite)
        .execute(&mut **tx)
        .await?;
    }

    // 2. A channel follows its first stream's new name or group, unless
    //    its own was already something else (the admin's).
    if !renamed.stream.is_empty() {
        let done = sqlx::query(
            "UPDATE livetv_channels c SET
                 name = CASE WHEN c.name = u.old_name THEN u.new_name ELSE c.name END,
                 group_name = CASE WHEN c.group_name IS NOT DISTINCT FROM u.old_group
                                   THEN u.new_group ELSE c.group_name END,
                 updated_at = now()
             FROM livetv_channel_streams cs,
                  UNNEST($1::uuid[], $2::text[], $3::text[], $4::text[], $5::text[])
                  AS u(stream_id, old_name, new_name, old_group, new_group)
             WHERE cs.stream_id = u.stream_id AND c.id = cs.channel_id
               AND cs.position = (SELECT min(f.position) FROM livetv_channel_streams f
                                  WHERE f.channel_id = c.id)
               AND ((c.name = u.old_name AND u.new_name <> u.old_name)
                    OR (c.group_name IS NOT DISTINCT FROM u.old_group
                        AND u.new_group IS DISTINCT FROM u.old_group))",
        )
        .bind(&renamed.stream)
        .bind(&renamed.old_name)
        .bind(&renamed.new_name)
        .bind(&renamed.old_group)
        .bind(&renamed.new_group)
        .execute(&mut **tx)
        .await?;
        report.channels_updated = done.rows_affected() as usize;
    }

    // 3. Streams gone from the playlist: unavailable, kept, picks and
    //    all (D43 (d)).
    if !plan.gone.is_empty() {
        sqlx::query(
            "UPDATE livetv_streams SET available = false, updated_at = now()
             WHERE id = ANY($1) AND source_id = $2 AND available",
        )
        .bind(&plan.gone)
        .bind(source_id)
        .execute(&mut **tx)
        .await?;
    }

    // 4. New streams.
    let mut fresh = Columns::default();
    for &ei in &plan.inserts {
        fresh.push(Uuid::new_v4(), &entries[ei], false);
    }
    if !fresh.ids.is_empty() {
        sqlx::query(
            "INSERT INTO livetv_streams
                 (id, source_id, identity_key, tvg_id, tvg_name, tvg_chno, tvg_logo,
                  group_title, name, url, user_agent, referrer, position, drm, favorite)
             SELECT u.id, $1, u.identity_key, u.tvg_id, u.tvg_name, u.tvg_chno, u.tvg_logo,
                    u.group_title, u.name, u.url, u.user_agent, u.referrer, u.position,
                    u.drm, u.favorite
             FROM UNNEST($2::uuid[], $3::text[], $4::text[], $5::text[], $6::text[],
                         $7::text[], $8::text[], $9::text[], $10::text[], $11::text[],
                         $12::text[], $13::int4[], $14::bool[], $15::bool[])
                  AS u(id, identity_key, tvg_id, tvg_name, tvg_chno, tvg_logo,
                       group_title, name, url, user_agent, referrer, position, drm, favorite)",
        )
        .bind(source_id)
        .bind(&fresh.ids)
        .bind(&fresh.identity_key)
        .bind(&fresh.tvg_id)
        .bind(&fresh.tvg_name)
        .bind(&fresh.tvg_chno)
        .bind(&fresh.tvg_logo)
        .bind(&fresh.group_title)
        .bind(&fresh.name)
        .bind(&fresh.url)
        .bind(&fresh.user_agent)
        .bind(&fresh.referrer)
        .bind(&fresh.position)
        .bind(&fresh.drm)
        .bind(&fresh.favorite)
        .execute(&mut **tx)
        .await?;
    }

    // 5. In `all` mode every available stream on no channel gets one
    //    (D43 (c)): the new ones, and (LTV4) any that returned unpicked.
    //    It is numbered by its `tvg-chno` when that is a free number of
    //    LTV1's form. In `chosen` mode a new stream waits, unpicked.
    if mode == "all" {
        report.channels_added =
            crate::livetv_channels::backfill_in(tx, library_id, source_id).await?;
    }
    // 6. LTV5: new channels, and streams with a new `tvg-id` or name,
    //    are matched to the library's guides.
    crate::livetv_guide::match_library_in(tx, library_id).await?;
    Ok(Some(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::livetv_m3u::{identity_key, parse_m3u};

    fn entry(tvg_id: Option<&str>, group: Option<&str>, name: &str, url: &str) -> M3uEntry {
        M3uEntry {
            identity_key: identity_key(tvg_id, group, name),
            tvg_id: tvg_id.map(str::to_string),
            group_title: group.map(str::to_string),
            name: name.to_string(),
            url: url.to_string(),
            ..M3uEntry::default()
        }
    }

    /// Entries with dense positions, as the parser gives them.
    fn listed(mut entries: Vec<M3uEntry>) -> Vec<M3uEntry> {
        for (i, e) in entries.iter_mut().enumerate() {
            e.position = i as i32;
        }
        entries
    }

    /// Stored rows from entries, ids 1.., all available.
    fn stored(entries: &[M3uEntry]) -> Vec<StoredStream> {
        entries
            .iter()
            .enumerate()
            .map(|(i, e)| StoredStream {
                id: Uuid::from_u128(i as u128 + 1),
                available: true,
                entry: e.clone(),
            })
            .collect()
    }

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// (stream, entry) pairs of a plan.
    fn pairs(plan: &RefreshPlan) -> Vec<(Uuid, usize)> {
        plan.matched
            .iter()
            .map(|m| (m.stream_id, m.entry))
            .collect()
    }

    const NEWS_HD: &str = "https://iptv.example.test/live/news-hd.m3u8";
    const NEWS_SD: &str = "https://iptv.example.test/live/news-sd.ts";
    const SPORTS: &str = "https://iptv.example.test/live/sports.m3u8";
    const KIDS: &str = "https://iptv.example.test/live/kids.m3u8";

    fn base() -> Vec<M3uEntry> {
        listed(vec![
            entry(Some("news.example"), Some("News"), "News HD", NEWS_HD),
            entry(Some("news.example"), Some("News"), "News SD", NEWS_SD),
            entry(Some("sports.example"), Some("Sports"), "Sports", SPORTS),
            entry(None, Some("Kids"), "Meadow Kids", KIDS),
        ])
    }

    #[test]
    fn the_same_playlist_matches_every_stream_and_changes_nothing() {
        let list = base();
        let plan = plan_refresh(&stored(&list), &list);
        assert_eq!(
            pairs(&plan),
            vec![(id(1), 0), (id(2), 1), (id(3), 2), (id(4), 3)]
        );
        assert!(plan.matched.iter().all(|m| !m.changed && !m.returned));
        assert!(plan.inserts.is_empty());
        assert!(plan.gone.is_empty());
    }

    #[test]
    fn a_shared_tvg_id_pairs_by_url_then_by_name_whatever_the_order() {
        let old = base();
        // The provider swapped HD and SD round.
        let mut list = vec![
            old[1].clone(),
            old[0].clone(),
            old[2].clone(),
            old[3].clone(),
        ];
        list = listed(list);
        let plan = plan_refresh(&stored(&old), &list);
        assert_eq!(
            pairs(&plan),
            vec![(id(2), 0), (id(1), 1), (id(3), 2), (id(4), 3)]
        );
        // Only the positions moved: not a change.
        assert!(plan.matched.iter().all(|m| !m.changed));

        // Both URLs rotated (a new token): the names still pair them.
        let mut list = base();
        list.swap(0, 1);
        list[0].url = "https://iptv.example.test/live/v2/news-sd.ts".into();
        list[1].url = "https://iptv.example.test/live/v2/news-hd.m3u8".into();
        let list = listed(list);
        let plan = plan_refresh(&stored(&old), &list);
        assert_eq!(pairs(&plan)[..2], [(id(2), 0), (id(1), 1)]);
        assert!(plan.matched[0].changed && plan.matched[1].changed);
    }

    #[test]
    fn a_new_channel_takes_no_unrelated_one_over() {
        // One filler id for channels that have nothing else in common.
        let live = |name: &str| {
            let url = format!("https://iptv.example.test/{name}");
            entry(Some("24.7.Dummy.us"), Some("24/7"), name, &url)
        };
        let old = listed(vec![live("Friends"), live("Late Night"), live("SpongeBob")]);
        for new in [vec!["Horror"], vec!["Horror", "Paw Patrol"]] {
            let mut list = vec![live("Friends")];
            list.extend(new.iter().map(|name| live(name)));
            let plan = plan_refresh(&stored(&old), &listed(list));
            assert_eq!(pairs(&plan), [(id(1), 0)]);
            assert_eq!(plan.inserts.len(), new.len());
            assert_eq!(plan.gone, [id(2), id(3)]);
        }
        // An id of its own keeps a channel that has a new name and address.
        let mut list = base();
        list[2].name = "Sports 1".into();
        list[2].url = "https://iptv.example.test/v2/sports.m3u8".into();
        let plan = plan_refresh(&stored(&base()), &list);
        assert_eq!(pairs(&plan)[2], (id(3), 2));
        assert!(plan.inserts.is_empty() && plan.gone.is_empty());
    }

    #[test]
    fn the_url_is_the_second_match() {
        let old = base();
        let mut list = base();
        // No tvg-id, renamed: its key changed, its URL didn't.
        list[3] = entry(None, Some("Kids"), "Meadow Kids HD", KIDS);
        // Gained a tvg-id.
        list[2] = entry(Some("sports.example.v2"), Some("Sports"), "Sports", SPORTS);
        let list = listed(list);
        let plan = plan_refresh(&stored(&old), &list);
        assert_eq!(
            pairs(&plan),
            vec![(id(1), 0), (id(2), 1), (id(3), 2), (id(4), 3)]
        );
        assert!(!plan.matched[0].changed);
        assert!(plan.matched[2].changed && plan.matched[3].changed);
        assert!(plan.inserts.is_empty() && plan.gone.is_empty());
    }

    #[test]
    fn the_key_wins_over_the_url() {
        // An entry whose key is one stream's and whose URL is another's
        // is the first stream (D43 (b): the URL is only the second
        // match).
        let old = listed(vec![
            entry(Some("a.example"), None, "A", "https://iptv.example.test/1"),
            entry(Some("b.example"), None, "B", "https://iptv.example.test/2"),
        ]);
        let list = listed(vec![entry(
            Some("a.example"),
            None,
            "A",
            "https://iptv.example.test/2",
        )]);
        let plan = plan_refresh(&stored(&old), &list);
        assert_eq!(pairs(&plan), vec![(id(1), 0)]);
        assert_eq!(plan.gone, vec![id(2)]);
    }

    #[test]
    fn new_and_removed_entries() {
        let old = base();
        let mut list = base();
        list.remove(2); // Sports is gone.
        list.push(entry(
            Some("weather.example"),
            Some("News"),
            "Weather",
            "https://iptv.example.test/live/weather.m3u8",
        ));
        let list = listed(list);
        let plan = plan_refresh(&stored(&old), &list);
        assert_eq!(pairs(&plan), vec![(id(1), 0), (id(2), 1), (id(4), 2)]);
        assert_eq!(plan.inserts, vec![3]);
        assert_eq!(plan.gone, vec![id(3)]);
    }

    #[test]
    fn an_unavailable_stream_comes_back_and_is_not_gone_twice() {
        let old = base();
        let mut rows = stored(&old);
        rows[2].available = false; // Sports went missing last time.
        rows[3].available = false; // so did Kids, and it still is.
        let mut list = base();
        list.remove(3);
        let list = listed(list);
        let plan = plan_refresh(&rows, &list);
        let sports = plan.matched.iter().find(|m| m.stream_id == id(3)).unwrap();
        assert!(sports.returned && !sports.changed);
        assert!(plan.matched.iter().filter(|m| m.returned).count() == 1);
        // Kids was already unavailable: not counted as gone again.
        assert!(plan.gone.is_empty());
    }

    #[test]
    fn an_available_stream_is_preferred_over_an_unavailable_twin() {
        // Two stored rows share a key; the unavailable one is listed
        // first. A single entry with a new URL takes the available one.
        let old = listed(vec![
            entry(
                Some("x.example"),
                None,
                "X",
                "https://iptv.example.test/old",
            ),
            entry(
                Some("x.example"),
                None,
                "X",
                "https://iptv.example.test/now",
            ),
        ]);
        let mut rows = stored(&old);
        rows[0].available = false;
        let list = listed(vec![entry(
            Some("x.example"),
            None,
            "X",
            "https://iptv.example.test/next",
        )]);
        let plan = plan_refresh(&rows, &list);
        assert_eq!(pairs(&plan), vec![(id(2), 0)]);
        assert!(plan.gone.is_empty());
    }

    #[test]
    fn duplicate_entries_each_claim_one_stream() {
        let old = listed(vec![entry(
            None,
            None,
            "Same",
            "https://iptv.example.test/s",
        )]);
        let list = listed(vec![
            entry(None, None, "Same", "https://iptv.example.test/s"),
            entry(None, None, "Same", "https://iptv.example.test/s"),
        ]);
        let plan = plan_refresh(&stored(&old), &list);
        assert_eq!(pairs(&plan), vec![(id(1), 0)]);
        assert_eq!(plan.inserts, vec![1]);
    }

    #[test]
    fn every_playlist_value_but_the_position_is_a_change() {
        let old = base();
        let changes: [fn(&mut M3uEntry); 6] = [
            |e: &mut M3uEntry| e.tvg_logo = Some("https://logos.example.test/n.png".into()),
            |e: &mut M3uEntry| e.tvg_chno = Some("7".into()),
            |e: &mut M3uEntry| e.tvg_name = Some("News".into()),
            |e: &mut M3uEntry| e.user_agent = Some("ParlourTest/1.0".into()),
            |e: &mut M3uEntry| e.referrer = Some("https://portal.example.test/".into()),
            |e: &mut M3uEntry| e.url = "https://iptv.example.test/live/news-hd-2.m3u8".into(),
        ];
        for change in changes {
            let mut list = base();
            change(&mut list[0]);
            let plan = plan_refresh(&stored(&old), &list);
            assert_eq!(plan.matched[0].stream_id, id(1));
            assert!(plan.matched[0].changed);
            assert!(plan.matched[1..].iter().all(|m| !m.changed));
        }
    }

    #[test]
    fn an_empty_store_makes_everything_new() {
        let list = base();
        let plan = plan_refresh(&[], &list);
        assert!(plan.matched.is_empty() && plan.gone.is_empty());
        assert_eq!(plan.inserts, vec![0, 1, 2, 3]);
    }

    #[test]
    fn the_guard_refuses_what_must_change_nothing() {
        // Not an M3U (an HTML error page), an HLS stream playlist, an
        // empty playlist, and one whose entries were all dropped.
        let html = b"<!doctype html><title>502</title>".to_vec();
        assert_eq!(
            read_playlist(html).unwrap_err(),
            M3uError::NotM3u.to_string()
        );
        let hls = b"#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXTINF:6,\nseg1.ts\n".to_vec();
        assert_eq!(
            read_playlist(hls).unwrap_err(),
            M3uError::HlsPlaylist.to_string()
        );
        assert_eq!(
            read_playlist(b"#EXTM3U\n".to_vec()).unwrap_err(),
            EMPTY_PLAYLIST
        );
        let dropped = b"#EXTM3U\n#EXTINF:-1,Radio\nudp://239.0.0.1:1234\n".to_vec();
        assert_eq!(read_playlist(dropped).unwrap_err(), EMPTY_PLAYLIST);
        assert_eq!(
            read_playlist(Vec::new()).unwrap_err(),
            M3uError::NotM3u.to_string()
        );
        // A real one passes.
        let ok = b"#EXTM3U\n#EXTINF:-1,One\nhttps://iptv.example.test/1\n".to_vec();
        assert_eq!(read_playlist(ok).unwrap().entries.len(), 1);
    }

    #[test]
    fn gzip_is_unpacked_and_capped() {
        use std::io::Write;
        let text = "#EXTM3U\n#EXTINF:-1,One\nhttps://iptv.example.test/1\n";
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(text.as_bytes()).unwrap();
        let packed = gz.finish().unwrap();
        assert_eq!(unpack(packed.clone()).unwrap(), text.as_bytes());
        assert_eq!(read_playlist(packed).unwrap().entries.len(), 1);
        // Plain text passes through untouched.
        assert_eq!(unpack(text.as_bytes().to_vec()).unwrap(), text.as_bytes());
        // Damaged gzip is an error that quotes nothing.
        assert_eq!(
            unpack(vec![0x1f, 0x8b, 0, 1, 2]).unwrap_err(),
            FetchError::Gzip
        );
        // A bomb stops at the cap (a small one here, so the test is
        // quick; the real one is MAX_PLAYLIST_BYTES).
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(&vec![0u8; 1024 * 1024]).unwrap();
        let bomb = gz.finish().unwrap();
        assert!(bomb.len() < 4096);
        assert_eq!(
            unpack_capped(bomb.clone(), 64 * 1024).unwrap_err(),
            FetchError::TooLarge
        );
        assert_eq!(unpack_capped(bomb, 1024 * 1024).unwrap().len(), 1024 * 1024);
    }

    #[test]
    fn channel_numbers_take_ltv1s_form_only() {
        for ok in ["1", "101", "999999", "5.1", "5.10", "123456.1234", "007"] {
            assert_eq!(channel_number(ok), Some(ok), "{ok}");
        }
        for bad in [
            "", "1234567", "5.", ".1", "5.12345", "5.1.1", "A1", "5 1", "-1", "５",
        ] {
            assert_eq!(channel_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_fixture_playlist_plans_as_four_new_streams() {
        let text = include_str!("../tests/fixtures/livetv/playlist.m3u");
        let list = parse_m3u(text).unwrap();
        let plan = plan_refresh(&[], &list.entries);
        assert_eq!(plan.inserts.len(), 4);
        // Re-reading it changes nothing.
        let again = plan_refresh(&stored(&list.entries), &list.entries);
        assert_eq!(again.matched.len(), 4);
        assert!(again.matched.iter().all(|m| !m.changed));
    }

    #[test]
    fn errors_never_quote_an_address() {
        for e in [
            FetchError::Address,
            FetchError::UserAgent,
            FetchError::Request("could not connect"),
            FetchError::Status(503),
            FetchError::TooLarge,
            FetchError::Gzip,
            FetchError::Encoding,
        ] {
            let text = e.to_string();
            assert!(!text.contains("://") && !text.contains("example"), "{text}");
        }
    }

    #[tokio::test]
    async fn a_fetch_error_never_carries_the_address() {
        // Nothing listens on port 9 of the loopback; the address
        // carries the fixture token.
        let http = crate::podcasts::http_client();
        let address = "http://127.0.0.1:9/get.php?type=m3u&token=fake-feed-token";
        let err = fetch_playlist(&http, address, None, None, None)
            .await
            .unwrap_err();
        let text = err.to_string();
        assert!(
            !text.contains("fake-feed-token") && !text.contains("127.0.0.1"),
            "{text}"
        );
        assert_eq!(
            fetch_playlist(&http, "ftp://iptv.example.test/list.m3u", None, None, None)
                .await
                .unwrap_err(),
            FetchError::Address
        );
        assert_eq!(
            fetch_playlist(
                &http,
                "https://iptv.example.test/x",
                Some("bad\nagent"),
                None,
                None
            )
            .await
            .unwrap_err(),
            FetchError::UserAgent
        );
    }
}

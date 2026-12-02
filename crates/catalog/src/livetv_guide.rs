//! A Live TV guide source's refresh (LTV5, D43), the kept window's
//! pruning, and matching a library's channels to guide channels.
//!
//! A guide source (`livetv_guide_sources`) is an XMLTV guide's address,
//! added by the admin (D42 (f): a playlist's `url-tvg` is offered, never
//! added by itself). It feeds the guide, never channels. Its refresh
//! follows LTV3's playlist refresh (`livetv_refresh`):
//! - **The fetch.** A conditional GET with the source's User-Agent
//!   (else Parlour's), gzip accepted, [`MAX_GUIDE_BYTES`] on the wire and
//!   `livetv_xmltv::MAX_GUIDE_TEXT_BYTES` unpacked, [`GUIDE_FETCH_TIMEOUT`]
//!   all told. Validators are kept only from a 200 that was applied.
//! - **The guard (C8's rule).** A failed fetch, a file that isn't XMLTV,
//!   broken or cut-off XML and a guide that lists no channel change no
//!   row. They stamp the source and count the failure. A 304 is a
//!   success that changes nothing.
//! - **The apply** runs in one transaction under the library's row lock
//!   (LTV3 reading 14). Guide channels are matched by XMLTV id: a listed
//!   one is available and takes the file's display names and icon; one
//!   the file no longer lists is marked unavailable and kept, so a
//!   channel's guide link survives (LTV1 reading 7). For each channel
//!   the file has programmes for, the stored programmes from the first
//!   new start on are replaced by the file's ([`replaced_from`]); what
//!   aired before it stays until the tick prunes it. A channel with no
//!   programme in the file keeps its old ones (they age out).
//! - **The window.** About 6 hours back to 14 days ahead
//!   (`livetv_xmltv::Window`); the 15-minute tick deletes programmes that
//!   ended before it ([`prune_programmes`]).
//! - **Matching** follows every apply ([`match_library_in`]).
//!
//! The schedule is the source's cron (`refresh_schedule`, daily at
//! 09:30 UTC by default, D43 (a) / LTV1 reading 4). After
//! [`MAX_FAILED_REFRESHES`] failures in a row a source isn't due on its
//! schedule; "refresh now" still runs, and a success resets the count.
//!
//! **Matching** (TODO Phase 13, LTV5). Each channel not linked by hand
//! is matched against the available guide channels of its library's
//! guide sources, in priority order (lower first, then by name):
//! 1. a stream's `tvg-id` (any of the channel's streams, in failover
//!    order) equal to the XMLTV channel id, ignoring case;
//! 2. else a name: the channel's name, then its streams' `tvg-name`s
//!    and names, equal to a display name once both are normalised
//!    ([`normalise_name`]: case, punctuation, spacing and quality
//!    suffixes such as `HD` and `FHD` ignored).
//!
//! A `tvg-id` match in any source beats a name match in a higher one.
//! A channel that matches nothing keeps a link to a guide channel that
//! is only unavailable (it may come back); otherwise it is unlinked and
//! listed as unmatched. A link set by hand (`guide_match = 'manual'`,
//! the guide channel or "no guide") is never touched.
//!
//! Secrets (TODO Phase 13, reading 5): a guide's address may carry the
//! account's credentials. Nothing here logs it or puts it in an error;
//! every failure is a fixed sentence ([`fetch_error_text`],
//! `XmltvError`, [`EMPTY_GUIDE`]).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use parlour_jobs::cron::CronSchedule;
use serde::Serialize;
use uuid::Uuid;

use crate::livetv_refresh::{fetch_capped, FetchError, FetchLimits};
use crate::livetv_xmltv::{parse_xmltv_bytes, Window, XmltvGuide, XmltvSkipped};
use crate::podcasts::Fetched;

/// POD2's number (D32), as for playlists.
pub const MAX_FAILED_REFRESHES: i32 = crate::podcasts::MAX_FAILED_CHECKS;
/// LTV1's default guide schedule (D43 (a): daily, 09:30 UTC, after the
/// playlists at 09:00).
pub const DEFAULT_GUIDE_SCHEDULE: &str = "30 9 * * *";
/// The largest guide taken on the wire. A guide is far larger than a
/// playlist; most are sent gzipped.
pub const MAX_GUIDE_BYTES: usize = 256 * 1024 * 1024;
/// How long one guide fetch may take, all told.
pub const GUIDE_FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);
/// The failure a guide with no channel records.
pub const EMPTY_GUIDE: &str = "the guide lists no channels; nothing was changed";
/// Programmes written per statement.
const PROGRAMME_BATCH: usize = 5000;

pub const GUIDE_LIMITS: FetchLimits = FetchLimits {
    accept: "application/xml, text/xml, application/gzip, */*;q=0.5",
    max_bytes: MAX_GUIDE_BYTES,
    timeout: GUIDE_FETCH_TIMEOUT,
};

/// A fetch failure, in the guide's words. Fixed sentences: no address.
pub fn fetch_error_text(e: &FetchError) -> String {
    match e {
        FetchError::Address => "the guide's address isn't an http or https address".into(),
        FetchError::UserAgent => "the guide source's User-Agent can't be sent as a header".into(),
        FetchError::Request(why) => format!("could not fetch the guide: {why}"),
        FetchError::Status(n) => format!("the guide's address answered HTTP {n}"),
        FetchError::TooLarge => format!(
            "the guide is larger than {} MB",
            MAX_GUIDE_BYTES / (1024 * 1024)
        ),
        FetchError::Gzip => "the guide's gzip data can't be read".into(),
        FetchError::Encoding => "the guide came in an encoding Parlour doesn't read".into(),
    }
}

/// Read a guide's bytes as the guard sees them: an error, or a guide
/// with at least one channel. The message quotes nothing from the file.
pub fn read_guide(bytes: &[u8], now: DateTime<Utc>) -> Result<XmltvGuide, String> {
    let guide = parse_xmltv_bytes(bytes, Window::around(now)).map_err(|e| e.to_string())?;
    if guide.channels.is_empty() {
        return Err(EMPTY_GUIDE.to_string());
    }
    Ok(guide)
}

// ------------------------------------------------------------ names

/// Trailing words that only name a feed's quality, ignored by the name
/// match.
const QUALITY_WORDS: &[&str] = &[
    "hd", "fhd", "uhd", "sd", "hq", "lq", "4k", "8k", "hevc", "h264", "h265", "x264", "x265",
    "720p", "1080p", "1080i", "2160p", "50fps", "60fps", "raw",
];

/// A name as the match compares it: lower case, punctuation as
/// spaces, quality words at the end dropped (`BBC One HD`, `bbc one
/// [FHD]` and `BBC-One` all read `bbcone`), then the spaces removed.
/// A name made only of quality words keeps them (`HD` stays `hd`).
pub fn normalise_name(name: &str) -> String {
    let lowered = name.to_lowercase();
    let spaced: String = lowered
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let mut words: Vec<&str> = spaced.split_whitespace().collect();
    let all = words.clone();
    while words.last().is_some_and(|w| QUALITY_WORDS.contains(w)) {
        words.pop();
    }
    if words.is_empty() {
        words = all;
    }
    words.concat()
}

// ------------------------------------------------------------ matching

/// A channel, as the match sees it.
#[derive(Debug, Clone, Default)]
pub struct MatchChannel {
    pub id: Uuid,
    pub name: String,
    /// Its streams' `tvg-id`s, `tvg-name`s and names, in failover order.
    pub tvg_ids: Vec<String>,
    pub stream_names: Vec<String>,
}

/// A guide channel the match may link to.
#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct MatchCandidate {
    pub id: Uuid,
    pub xmltv_id: String,
    pub display_names: Vec<String>,
    pub available: bool,
    pub priority: i32,
    pub source_name: String,
    pub source_id: Uuid,
}

/// How an automatic link was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    TvgId,
    Name,
}

impl MatchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchKind::TvgId => "tvg_id",
            MatchKind::Name => "name",
        }
    }
}

/// The candidates, indexed for the match: priority order, then lookups
/// by lower-cased XMLTV id and by normalised display name.
pub struct MatchIndex<'a> {
    by_id: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
    ordered: Vec<&'a MatchCandidate>,
}

impl<'a> MatchIndex<'a> {
    /// Only available candidates take part. Order: priority (lower
    /// first), then the source's name and id, then the XMLTV id.
    pub fn new(candidates: &'a [MatchCandidate]) -> MatchIndex<'a> {
        let mut ordered: Vec<&MatchCandidate> = candidates.iter().filter(|c| c.available).collect();
        ordered.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| a.source_name.cmp(&b.source_name))
                .then(a.source_id.cmp(&b.source_id))
                .then_with(|| a.xmltv_id.cmp(&b.xmltv_id))
        });
        let mut by_id = HashMap::new();
        let mut by_name = HashMap::new();
        for (i, c) in ordered.iter().enumerate() {
            by_id.entry(c.xmltv_id.trim().to_lowercase()).or_insert(i);
            for n in &c.display_names {
                let n = normalise_name(n);
                if !n.is_empty() {
                    by_name.entry(n).or_insert(i);
                }
            }
        }
        MatchIndex {
            by_id,
            by_name,
            ordered,
        }
    }

    /// The best guide channel for `channel`, and how it matched.
    pub fn best(&self, channel: &MatchChannel) -> Option<(Uuid, MatchKind)> {
        let by_id = channel
            .tvg_ids
            .iter()
            .filter_map(|t| self.by_id.get(&t.trim().to_lowercase()))
            .min();
        if let Some(&i) = by_id {
            return Some((self.ordered[i].id, MatchKind::TvgId));
        }
        let by_name = std::iter::once(&channel.name)
            .chain(channel.stream_names.iter())
            .map(|n| normalise_name(n))
            .filter(|n| !n.is_empty())
            .filter_map(|n| self.by_name.get(&n))
            .min();
        by_name.map(|&i| (self.ordered[i].id, MatchKind::Name))
    }
}

/// A channel's link as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentLink {
    pub guide_channel_id: Option<Uuid>,
    /// `guide_match`, `None` when automatic and unmatched.
    pub manual: bool,
    pub kind: Option<MatchKind>,
}

/// What the match decides for one channel: `None` leaves it as it is.
pub fn decide(
    index: &MatchIndex<'_>,
    unavailable: &HashSet<Uuid>,
    channel: &MatchChannel,
    current: CurrentLink,
) -> Option<(Option<Uuid>, Option<MatchKind>)> {
    if current.manual {
        return None;
    }
    let next = match index.best(channel) {
        Some((id, kind)) => (Some(id), Some(kind)),
        // Nothing matches: a link to a guide channel that is only
        // unavailable is kept; anything else is cleared.
        None => match current.guide_channel_id {
            Some(id) if unavailable.contains(&id) => return None,
            _ => (None, None),
        },
    };
    (next != (current.guide_channel_id, current.kind)).then_some(next)
}

/// What a match pass found, over the library's channels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct MatchReport {
    pub channels: usize,
    pub by_tvg_id: usize,
    pub by_name: usize,
    pub manual: usize,
    pub unmatched: usize,
    /// Links this pass set, changed or cleared.
    pub changed: usize,
}

type ChannelLinkRow = (Uuid, String, Option<Uuid>, Option<String>);

/// Match a library's channels to its guides (the rules are the module
/// comment's). The caller holds the library's lock.
pub async fn match_library_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
) -> Result<MatchReport, sqlx::Error> {
    let rows: Vec<ChannelLinkRow> = sqlx::query_as(
        "SELECT id, name, guide_channel_id, guide_match FROM livetv_channels
         WHERE library_id = $1 ORDER BY id",
    )
    .bind(library_id)
    .fetch_all(&mut **tx)
    .await?;
    let streams: Vec<(Uuid, Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT cs.channel_id, t.tvg_id, t.tvg_name, t.name
         FROM livetv_channel_streams cs
         JOIN livetv_channels c ON c.id = cs.channel_id
         JOIN livetv_streams t ON t.id = cs.stream_id
         WHERE c.library_id = $1
         ORDER BY cs.channel_id, cs.position",
    )
    .bind(library_id)
    .fetch_all(&mut **tx)
    .await?;
    let candidates: Vec<MatchCandidate> = sqlx::query_as(
        "SELECT g.id, g.xmltv_id, g.display_names, g.available, s.priority,
                s.name AS source_name, s.id AS source_id
         FROM livetv_guide_channels g
         JOIN livetv_guide_sources s ON s.id = g.guide_source_id
         WHERE s.library_id = $1",
    )
    .bind(library_id)
    .fetch_all(&mut **tx)
    .await?;
    let unavailable: HashSet<Uuid> = candidates
        .iter()
        .filter(|c| !c.available)
        .map(|c| c.id)
        .collect();
    let index = MatchIndex::new(&candidates);

    let mut by_channel: HashMap<Uuid, MatchChannel> = HashMap::new();
    for (channel, tvg_id, tvg_name, name) in streams {
        let c = by_channel.entry(channel).or_default();
        if let Some(t) = tvg_id {
            c.tvg_ids.push(t);
        }
        if let Some(n) = tvg_name {
            c.stream_names.push(n);
        }
        c.stream_names.push(name);
    }

    let mut report = MatchReport::default();
    let (mut ids, mut links, mut kinds): (Vec<Uuid>, Vec<Option<Uuid>>, Vec<Option<String>>) =
        Default::default();
    for (id, name, guide_channel_id, guide_match) in rows {
        report.channels += 1;
        let mut channel = by_channel.remove(&id).unwrap_or_default();
        channel.id = id;
        channel.name = name;
        let current = CurrentLink {
            guide_channel_id,
            manual: guide_match.as_deref() == Some("manual"),
            kind: match guide_match.as_deref() {
                Some("tvg_id") => Some(MatchKind::TvgId),
                Some("name") => Some(MatchKind::Name),
                _ => None,
            },
        };
        let (link, kind) = match decide(&index, &unavailable, &channel, current) {
            Some(next) => {
                ids.push(id);
                links.push(next.0);
                kinds.push(next.1.map(|k| k.as_str().to_string()));
                report.changed += 1;
                next
            }
            None => (current.guide_channel_id, current.kind),
        };
        if current.manual {
            report.manual += 1;
        } else {
            match (link, kind) {
                (Some(_), Some(MatchKind::TvgId)) => report.by_tvg_id += 1,
                (Some(_), Some(MatchKind::Name)) => report.by_name += 1,
                _ => report.unmatched += 1,
            }
        }
    }
    if !ids.is_empty() {
        sqlx::query(
            "UPDATE livetv_channels c SET guide_channel_id = u.link, guide_match = u.kind,
                    updated_at = now()
             FROM UNNEST($1::uuid[], $2::uuid[], $3::text[]) AS u(id, link, kind)
             WHERE c.id = u.id AND c.library_id = $4
               AND c.guide_match IS DISTINCT FROM 'manual'",
        )
        .bind(&ids)
        .bind(&links)
        .bind(&kinds)
        .bind(library_id)
        .execute(&mut **tx)
        .await?;
    }
    Ok(report)
}

/// [`match_library_in`] in a transaction of its own, under the
/// library's lock.
pub async fn match_library(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
) -> Result<MatchReport, sqlx::Error> {
    let mut tx = pool.begin().await?;
    crate::livetv_channels::lock_library(&mut tx, library_id).await?;
    let report = match_library_in(&mut tx, library_id).await?;
    tx.commit().await?;
    Ok(report)
}

// ------------------------------------------------------------ the window

/// Delete the programmes that ended before the window (about 6 hours
/// back). Run by the 15-minute tick; returns how many went.
pub async fn prune_programmes(
    pool: &parlour_db::PgPool,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM livetv_programmes WHERE ends_at <= $1")
        .bind(Window::around(now).from)
        .execute(pool)
        .await?;
    Ok(done.rows_affected())
}

/// Where a refresh starts replacing a guide channel's programmes: the
/// first new programme's start. A stored programme that ends after it
/// is replaced; one that ended at or before it stays (it aired).
pub fn replaced_from(new_starts: &[DateTime<Utc>]) -> Option<DateTime<Utc>> {
    new_starts.iter().min().copied()
}

// ------------------------------------------------------------ sources

/// A guide source, as a refresh reads it. Its `Debug` never shows the
/// address.
#[derive(Clone, sqlx::FromRow)]
pub struct GuideSourceRow {
    pub id: Uuid,
    pub library_id: Uuid,
    pub name: String,
    pub address: String,
    pub user_agent: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl std::fmt::Debug for GuideSourceRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuideSourceRow")
            .field("id", &self.id)
            .field("library_id", &self.library_id)
            .field("name", &self.name)
            .field("address", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl GuideSourceRow {
    pub async fn load(
        pool: &parlour_db::PgPool,
        id: Uuid,
    ) -> Result<Option<GuideSourceRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT id, library_id, name, address, user_agent, etag, last_modified
             FROM livetv_guide_sources WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
    }
}

/// Guide sources whose scheduled refresh is due at `now`: fewer than
/// [`MAX_FAILED_REFRESHES`] failures in a row, and the schedule has
/// fired since the last refresh, or there hasn't been one. (id, name),
/// by priority then name.
pub async fn due_guide_sources(
    pool: &parlour_db::PgPool,
    now: DateTime<Utc>,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    let rows: Vec<(Uuid, String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT id, name, refresh_schedule, last_checked_at FROM livetv_guide_sources
         WHERE consecutive_failures < $1
         ORDER BY priority, name, id",
    )
    .bind(MAX_FAILED_REFRESHES)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|(id, _, schedule, last)| {
            if CronSchedule::parse(schedule).is_err() {
                tracing::warn!(guide_source_id = %id, "unreadable guide schedule; using daily");
            }
            guide_schedule_of(schedule).is_due(*last, now)
        })
        .map(|(id, name, _, _)| (id, name))
        .collect())
}

/// The source's schedule, or the default when it can't be read.
pub fn guide_schedule_of(expr: &str) -> CronSchedule {
    CronSchedule::parse(expr).unwrap_or_else(|_| {
        CronSchedule::parse(DEFAULT_GUIDE_SCHEDULE).expect("the default schedule parses")
    })
}

// ------------------------------------------------------------ the refresh

/// What an applied guide changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GuideReport {
    /// Channels the guide lists.
    pub channels: usize,
    pub new_channels: usize,
    /// Guide channels the guide no longer lists (kept, unavailable).
    pub gone_channels: usize,
    pub returned_channels: usize,
    /// Programmes written (those in the window).
    pub programmes: usize,
    /// Stored programmes the new ones replaced.
    pub programmes_replaced: usize,
    /// Every `<programme>` the file lists.
    pub programmes_listed: usize,
    pub skipped: XmltvSkipped,
    /// The library's channels, matched again after the apply.
    pub matching: MatchReport,
}

/// How one refresh ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum GuideOutcome {
    NotModified,
    Applied(GuideReport),
    /// Nothing changed but the source's refresh state.
    Failed {
        error: String,
        consecutive_failures: i32,
        schedule_stopped: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuideUploadOutcome {
    Applied(GuideReport),
    /// The file was refused; nothing changed. The reason quotes nothing
    /// from the file.
    Refused(String),
}

/// Refresh one guide source now, whatever its schedule says. `None`
/// when there is no such source. Only a database error is an `Err`.
pub async fn refresh_guide(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    source_id: Uuid,
) -> Result<Option<GuideOutcome>, sqlx::Error> {
    let Some(source) = GuideSourceRow::load(pool, source_id).await? else {
        return Ok(None);
    };
    let fetched = fetch_capped(
        http,
        &source.address,
        source.user_agent.as_deref(),
        source.etag.as_deref(),
        source.last_modified.as_deref(),
        GUIDE_LIMITS,
    )
    .await;
    match fetched {
        Err(e) => record_failure(pool, source_id, &fetch_error_text(&e)).await,
        Ok(Fetched::NotModified) => {
            let done = sqlx::query(
                "UPDATE livetv_guide_sources SET last_checked_at = now(), last_error = NULL,
                        consecutive_failures = 0
                 WHERE id = $1",
            )
            .bind(source_id)
            .execute(pool)
            .await?;
            Ok((done.rows_affected() == 1).then_some(GuideOutcome::NotModified))
        }
        Ok(Fetched::Body {
            bytes,
            etag,
            last_modified,
        }) => {
            let now = Utc::now();
            let read = tokio::task::spawn_blocking(move || read_guide(&bytes, now))
                .await
                .unwrap_or_else(|_| Err("the guide reader stopped".to_string()));
            match read {
                Err(e) => record_failure(pool, source_id, &e).await,
                Ok(guide) => {
                    let mut tx = pool.begin().await?;
                    let Some(report) = apply_in(&mut tx, source_id, &guide).await? else {
                        return Ok(None);
                    };
                    sqlx::query(
                        "UPDATE livetv_guide_sources SET etag = $2, last_modified = $3,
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
                    Ok(Some(GuideOutcome::Applied(report)))
                }
            }
        }
    }
}

/// Apply an uploaded guide file, as a fetched one is applied. A refused
/// file changes nothing. An applied one leaves the refresh state alone
/// and clears the validators (LTV3 reading 9). `None` when there is no
/// such source.
pub async fn apply_guide_upload(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
    bytes: Vec<u8>,
) -> Result<Option<GuideUploadOutcome>, sqlx::Error> {
    if GuideSourceRow::load(pool, source_id).await?.is_none() {
        return Ok(None);
    }
    let now = Utc::now();
    let read = tokio::task::spawn_blocking(move || read_guide(&bytes, now))
        .await
        .unwrap_or_else(|_| Err("the guide reader stopped".to_string()));
    let guide = match read {
        Ok(g) => g,
        Err(e) => return Ok(Some(GuideUploadOutcome::Refused(e))),
    };
    let mut tx = pool.begin().await?;
    let Some(report) = apply_in(&mut tx, source_id, &guide).await? else {
        return Ok(None);
    };
    sqlx::query("UPDATE livetv_guide_sources SET etag = NULL, last_modified = NULL WHERE id = $1")
        .bind(source_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(GuideUploadOutcome::Applied(report)))
}

async fn record_failure(
    pool: &parlour_db::PgPool,
    source_id: Uuid,
    error: &str,
) -> Result<Option<GuideOutcome>, sqlx::Error> {
    let row: Option<(i32,)> = sqlx::query_as(
        "UPDATE livetv_guide_sources SET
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
    Ok(row.map(|(count,)| GuideOutcome::Failed {
        error: error.to_string(),
        consecutive_failures: count,
        schedule_stopped: count == MAX_FAILED_REFRESHES,
    }))
}

/// Lists as one text per row, for an UNNEST: the parts joined by the
/// unit separator, which XML 1.0 text can't hold.
const SEP: char = '\u{1f}';

fn joined(parts: &[String]) -> String {
    parts
        .iter()
        .map(|p| p.replace(SEP, " "))
        .collect::<Vec<_>>()
        .join(&SEP.to_string())
}

/// Apply a guide that passed the guard, inside the caller's
/// transaction. `None` when the source is gone.
async fn apply_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    source_id: Uuid,
    guide: &XmltvGuide,
) -> Result<Option<GuideReport>, sqlx::Error> {
    let Some((library_id,)): Option<(Uuid,)> =
        sqlx::query_as("SELECT library_id FROM livetv_guide_sources WHERE id = $1")
            .bind(source_id)
            .fetch_optional(&mut **tx)
            .await?
    else {
        return Ok(None);
    };
    crate::livetv_channels::lock_library(tx, library_id).await?;
    if sqlx::query("SELECT 1 FROM livetv_guide_sources WHERE id = $1 FOR UPDATE")
        .bind(source_id)
        .fetch_optional(&mut **tx)
        .await?
        .is_none()
    {
        return Ok(None);
    }

    let stored: Vec<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT id, xmltv_id, available FROM livetv_guide_channels
         WHERE guide_source_id = $1 FOR UPDATE",
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await?;
    let before: HashMap<&str, bool> = stored
        .iter()
        .map(|(_, x, available)| (x.as_str(), *available))
        .collect();
    let listed: HashSet<&str> = guide.channels.iter().map(|c| c.id.as_str()).collect();

    let mut report = GuideReport {
        channels: guide.channels.len(),
        programmes_listed: guide.programmes_listed,
        skipped: guide.skipped,
        ..GuideReport::default()
    };
    for c in &guide.channels {
        match before.get(c.id.as_str()) {
            None => report.new_channels += 1,
            Some(false) => report.returned_channels += 1,
            Some(true) => {}
        }
    }
    report.gone_channels = stored
        .iter()
        .filter(|(_, x, available)| *available && !listed.contains(x.as_str()))
        .count();

    // 1. The listed channels: new rows, or the file's values and
    //    available again.
    let xmltv_ids: Vec<String> = guide.channels.iter().map(|c| c.id.clone()).collect();
    let names: Vec<String> = guide
        .channels
        .iter()
        .map(|c| joined(&c.display_names))
        .collect();
    let icons: Vec<Option<String>> = guide.channels.iter().map(|c| c.icon.clone()).collect();
    let ids: Vec<(Uuid, String)> = sqlx::query_as(
        "INSERT INTO livetv_guide_channels (guide_source_id, xmltv_id, display_names, icon_url)
         SELECT $1, u.xmltv_id, string_to_array(u.names, chr(31)), u.icon
         FROM UNNEST($2::text[], $3::text[], $4::text[]) AS u(xmltv_id, names, icon)
         ON CONFLICT (guide_source_id, xmltv_id) DO UPDATE SET
             display_names = EXCLUDED.display_names,
             icon_url = EXCLUDED.icon_url,
             available = true,
             last_seen_at = now(),
             updated_at = CASE
                 WHEN livetv_guide_channels.display_names IS DISTINCT FROM EXCLUDED.display_names
                   OR livetv_guide_channels.icon_url IS DISTINCT FROM EXCLUDED.icon_url
                   OR NOT livetv_guide_channels.available
                 THEN now() ELSE livetv_guide_channels.updated_at END
         RETURNING id, xmltv_id",
    )
    .bind(source_id)
    .bind(&xmltv_ids)
    .bind(&names)
    .bind(&icons)
    .fetch_all(&mut **tx)
    .await?;
    let id_of: HashMap<String, Uuid> = ids.into_iter().map(|(id, x)| (x, id)).collect();

    // 2. Channels the file no longer lists: unavailable, kept.
    sqlx::query(
        "UPDATE livetv_guide_channels SET available = false, updated_at = now()
         WHERE guide_source_id = $1 AND available AND NOT (xmltv_id = ANY($2))",
    )
    .bind(source_id)
    .bind(&xmltv_ids)
    .execute(&mut **tx)
    .await?;

    // 3. Programmes: for each channel with new ones, the stored ones
    //    from the first new start on are replaced.
    let mut starts: HashMap<Uuid, Vec<DateTime<Utc>>> = HashMap::new();
    for p in &guide.programmes {
        if let Some(&id) = id_of.get(&p.channel) {
            starts.entry(id).or_default().push(p.start);
        }
    }
    let (cut_ids, cuts): (Vec<Uuid>, Vec<DateTime<Utc>>) = starts
        .iter()
        .filter_map(|(id, s)| replaced_from(s).map(|cut| (*id, cut)))
        .unzip();
    if !cut_ids.is_empty() {
        let done = sqlx::query(
            "DELETE FROM livetv_programmes p
             USING UNNEST($1::uuid[], $2::timestamptz[]) AS u(id, cut)
             WHERE p.guide_channel_id = u.id AND p.ends_at > u.cut",
        )
        .bind(&cut_ids)
        .bind(&cuts)
        .execute(&mut **tx)
        .await?;
        report.programmes_replaced = done.rows_affected() as usize;
    }
    for batch in guide.programmes.chunks(PROGRAMME_BATCH) {
        let mut channel: Vec<Uuid> = Vec::with_capacity(batch.len());
        let mut start: Vec<DateTime<Utc>> = Vec::with_capacity(batch.len());
        let mut stop: Vec<DateTime<Utc>> = Vec::with_capacity(batch.len());
        let mut title: Vec<String> = Vec::with_capacity(batch.len());
        let mut subtitle: Vec<Option<String>> = Vec::with_capacity(batch.len());
        let mut desc: Vec<Option<String>> = Vec::with_capacity(batch.len());
        let mut categories: Vec<String> = Vec::with_capacity(batch.len());
        let mut episode: Vec<Option<String>> = Vec::with_capacity(batch.len());
        let mut icon: Vec<Option<String>> = Vec::with_capacity(batch.len());
        for p in batch {
            let Some(&id) = id_of.get(&p.channel) else {
                continue;
            };
            channel.push(id);
            start.push(p.start);
            stop.push(p.stop);
            title.push(p.title.clone());
            subtitle.push(p.subtitle.clone());
            desc.push(p.description.clone());
            categories.push(joined(&p.categories));
            episode.push(p.episode_num.clone());
            icon.push(p.icon.clone());
        }
        let done = sqlx::query(
            "INSERT INTO livetv_programmes
                 (guide_channel_id, starts_at, ends_at, title, subtitle, description,
                  categories, episode_num, icon_url)
             SELECT u.channel, u.start, u.stop, u.title, u.subtitle, u.description,
                    string_to_array(u.categories, chr(31)), u.episode, u.icon
             FROM UNNEST($1::uuid[], $2::timestamptz[], $3::timestamptz[], $4::text[],
                         $5::text[], $6::text[], $7::text[], $8::text[], $9::text[])
                  AS u(channel, start, stop, title, subtitle, description, categories,
                       episode, icon)
             ON CONFLICT (guide_channel_id, starts_at) DO UPDATE SET
                 ends_at = EXCLUDED.ends_at, title = EXCLUDED.title,
                 subtitle = EXCLUDED.subtitle, description = EXCLUDED.description,
                 categories = EXCLUDED.categories, episode_num = EXCLUDED.episode_num,
                 icon_url = EXCLUDED.icon_url",
        )
        .bind(&channel)
        .bind(&start)
        .bind(&stop)
        .bind(&title)
        .bind(&subtitle)
        .bind(&desc)
        .bind(&categories)
        .bind(&episode)
        .bind(&icon)
        .execute(&mut **tx)
        .await?;
        report.programmes += done.rows_affected() as usize;
    }

    // 4. The library's channels follow the guide.
    report.matching = match_library_in(tx, library_id).await?;
    Ok(Some(report))
}

// ------------------------------------------------------------ suggestions

/// A guide address a playlist's header names (`url-tvg` / `x-tvg-url`),
/// offered to the admin and never added by itself (D42 (f)). The
/// address stays on the server: a page sees the source it came from,
/// its host and a key to add it by.
#[derive(Clone, Serialize)]
pub struct Suggestion {
    pub source_id: Uuid,
    pub source: String,
    /// The first 16 hex digits of the address's SHA-256.
    pub key: String,
    pub host: Option<String>,
    pub credentials: bool,
    /// A guide source of the library already has this address.
    pub added: bool,
    #[serde(skip)]
    pub address: String,
}

impl std::fmt::Debug for Suggestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Suggestion")
            .field("source", &self.source)
            .field("key", &self.key)
            .field("host", &self.host)
            .field("address", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// A playlist that couldn't be read for suggestions, by name.
#[derive(Debug, Clone, Serialize)]
pub struct SuggestionError {
    pub source_id: Uuid,
    pub source: String,
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Suggestions {
    pub suggestions: Vec<Suggestion>,
    pub errors: Vec<SuggestionError>,
}

/// The key a suggested address is added by.
pub fn suggestion_key(address: &str) -> String {
    crate::livetv_channels::logo_key(address)
}

/// Read each of the library's M3U playlists (LTV3 reading 13: the
/// header's guide addresses aren't stored) for the guides it names.
/// A playlist that fails is listed by name with a fixed sentence.
pub async fn guide_suggestions(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    library_id: Uuid,
    only_source: Option<Uuid>,
) -> Result<Suggestions, sqlx::Error> {
    let sources: Vec<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, name, address, user_agent FROM livetv_sources
         WHERE library_id = $1 AND kind = 'm3u' AND ($2::uuid IS NULL OR id = $2)
         ORDER BY name, id",
    )
    .bind(library_id)
    .bind(only_source)
    .fetch_all(pool)
    .await?;
    let added: Vec<(String,)> =
        sqlx::query_as("SELECT address FROM livetv_guide_sources WHERE library_id = $1")
            .bind(library_id)
            .fetch_all(pool)
            .await?;
    let added: HashSet<String> = added.into_iter().map(|(a,)| a.trim().to_string()).collect();
    let mut out = Suggestions::default();
    let mut seen: HashSet<String> = HashSet::new();
    for (source_id, source, address, user_agent) in sources {
        let fetched = crate::livetv_refresh::fetch_playlist(
            http,
            &address,
            user_agent.as_deref(),
            None,
            None,
        )
        .await;
        let bytes = match fetched {
            Ok(Fetched::Body { bytes, .. }) => bytes,
            Ok(Fetched::NotModified) => {
                out.errors.push(SuggestionError {
                    source_id,
                    source,
                    error: "the playlist's address answered HTTP 304".into(),
                });
                continue;
            }
            Err(e) => {
                out.errors.push(SuggestionError {
                    source_id,
                    source,
                    error: e.to_string(),
                });
                continue;
            }
        };
        let parsed = tokio::task::spawn_blocking(move || {
            crate::livetv_refresh::unpack(bytes)
                .map_err(|e| e.to_string())
                .and_then(|b| {
                    crate::livetv_m3u::parse_m3u_bytes(&b)
                        .map(|p| p.guide_urls)
                        .map_err(|e| e.to_string())
                })
        })
        .await
        .unwrap_or_else(|_| Err("the playlist reader stopped".to_string()));
        match parsed {
            Err(error) => out.errors.push(SuggestionError {
                source_id,
                source,
                error,
            }),
            Ok(urls) => {
                for url in urls {
                    if !seen.insert(url.clone()) {
                        continue;
                    }
                    let summary = crate::livetv_channels::address_summary(&url);
                    out.suggestions.push(Suggestion {
                        source_id,
                        source: source.clone(),
                        key: suggestion_key(&url),
                        host: summary.host,
                        credentials: summary.credentials,
                        added: added.contains(url.trim()),
                        address: url,
                    });
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn candidate(
        n: u128,
        xmltv_id: &str,
        names: &[&str],
        priority: i32,
        source: &str,
    ) -> MatchCandidate {
        MatchCandidate {
            id: id(n),
            xmltv_id: xmltv_id.to_string(),
            display_names: names.iter().map(|s| s.to_string()).collect(),
            available: true,
            priority,
            source_name: source.to_string(),
            source_id: id(1000 + priority as u128),
        }
    }

    fn channel(name: &str, tvg_ids: &[&str]) -> MatchChannel {
        MatchChannel {
            id: id(500),
            name: name.to_string(),
            tvg_ids: tvg_ids.iter().map(|s| s.to_string()).collect(),
            stream_names: Vec::new(),
        }
    }

    #[test]
    fn names_normalise_case_punctuation_and_quality() {
        for (raw, want) in [
            ("BBC One HD", "bbcone"),
            ("bbc one [FHD]", "bbcone"),
            ("BBC-One", "bbcone"),
            ("BBC.One.UHD.4K", "bbcone"),
            ("  Harbour   News  ", "harbournews"),
            ("Channel 4 +1", "channel41"),
            ("Fútbol TV HEVC", "fútboltv"),
            ("HD", "hd"),
            ("SD HD", "sdhd"),
            ("HD Movies", "hdmovies"),
            ("", ""),
        ] {
            assert_eq!(normalise_name(raw), want, "{raw}");
        }
    }

    #[test]
    fn tvg_id_comes_first_then_a_name() {
        let candidates = vec![
            candidate(1, "harbournews.example", &["Harbour News"], 0, "Main"),
            candidate(2, "other.example", &["Lighthouse Sports HD"], 0, "Main"),
        ];
        let index = MatchIndex::new(&candidates);
        // The tvg-id, ignoring case, even with a different name.
        assert_eq!(
            index.best(&channel("Something Else", &["HarbourNews.Example"])),
            Some((id(1), MatchKind::TvgId))
        );
        // No tvg-id match: the name, normalised.
        assert_eq!(
            index.best(&channel("LIGHTHOUSE SPORTS", &["nope.example"])),
            Some((id(2), MatchKind::Name))
        );
        // A stream's name counts too.
        let mut c = channel("Renamed by the admin", &[]);
        c.stream_names = vec!["Harbour News FHD".into()];
        assert_eq!(index.best(&c), Some((id(1), MatchKind::Name)));
        assert_eq!(index.best(&channel("Meadow Kids", &[])), None);
    }

    #[test]
    fn priority_orders_sources_lower_first_but_tvg_id_beats_name() {
        let candidates = vec![
            candidate(1, "news.backup", &["Harbour News"], 5, "Backup"),
            candidate(2, "news.main", &["Harbour News"], 1, "Main"),
            candidate(3, "harbournews.example", &["Something"], 9, "Last"),
        ];
        let index = MatchIndex::new(&candidates);
        // By name: the lower priority number wins.
        assert_eq!(
            index.best(&channel("Harbour News", &[])),
            Some((id(2), MatchKind::Name))
        );
        // A tvg-id match in the last source beats a name match in the
        // first.
        assert_eq!(
            index.best(&channel("Harbour News", &["harbournews.example"])),
            Some((id(3), MatchKind::TvgId))
        );
        // The same XMLTV id in two sources: the higher one (lower
        // number) wins; a tie goes by the source's name.
        let candidates = vec![
            candidate(1, "x.example", &[], 2, "Zeta"),
            candidate(2, "x.example", &[], 2, "Alpha"),
            candidate(3, "x.example", &[], 3, "First by name"),
        ];
        let index = MatchIndex::new(&candidates);
        assert_eq!(
            index.best(&channel("X", &["x.example"])),
            Some((id(2), MatchKind::TvgId))
        );
    }

    #[test]
    fn unavailable_guide_channels_dont_match_but_keep_their_links() {
        let mut gone = candidate(1, "harbournews.example", &["Harbour News"], 0, "Main");
        gone.available = false;
        let candidates = vec![gone, candidate(2, "sports.example", &["Sports"], 0, "Main")];
        let index = MatchIndex::new(&candidates);
        let unavailable: HashSet<Uuid> = [id(1)].into();
        let c = channel("Harbour News", &["harbournews.example"]);
        assert_eq!(index.best(&c), None);
        let linked = CurrentLink {
            guide_channel_id: Some(id(1)),
            manual: false,
            kind: Some(MatchKind::TvgId),
        };
        // Kept: its guide channel may come back.
        assert_eq!(decide(&index, &unavailable, &c, linked), None);
        // A link to an available guide channel that no longer matches
        // is cleared.
        let stale = CurrentLink {
            guide_channel_id: Some(id(2)),
            manual: false,
            kind: Some(MatchKind::Name),
        };
        assert_eq!(decide(&index, &unavailable, &c, stale), Some((None, None)));
        // A link by hand is never touched, even to "no guide".
        let manual = CurrentLink {
            guide_channel_id: None,
            manual: true,
            kind: None,
        };
        let sports = channel("Sports", &[]);
        assert_eq!(decide(&index, &unavailable, &sports, manual), None);
        // An unchanged match changes nothing.
        let same = CurrentLink {
            guide_channel_id: Some(id(2)),
            manual: false,
            kind: Some(MatchKind::Name),
        };
        assert_eq!(decide(&index, &unavailable, &sports, same), None);
        let none = CurrentLink {
            guide_channel_id: None,
            manual: false,
            kind: None,
        };
        assert_eq!(
            decide(&index, &unavailable, &sports, none),
            Some((Some(id(2)), Some(MatchKind::Name)))
        );
    }

    #[test]
    fn the_window_and_its_replacement_point() {
        let at = |s: &str| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let w = Window::around(at("2026-12-01T12:00:00Z"));
        assert_eq!(w.from, at("2026-12-01T06:00:00Z"));
        assert_eq!(w.until, at("2026-12-15T12:00:00Z"));
        // Ended at 06:00: gone; still on at 06:00: kept.
        assert!(!w.keeps(at("2026-12-01T05:00:00Z"), at("2026-12-01T06:00:00Z")));
        assert!(w.keeps(at("2026-12-01T05:00:00Z"), at("2026-12-01T06:00:01Z")));
        assert!(w.keeps(at("2026-12-15T11:59:00Z"), at("2026-12-15T13:00:00Z")));
        assert!(!w.keeps(at("2026-12-15T12:00:00Z"), at("2026-12-15T13:00:00Z")));
        assert_eq!(
            replaced_from(&[at("2026-12-01T14:00:00Z"), at("2026-12-01T10:00:00Z")]),
            Some(at("2026-12-01T10:00:00Z"))
        );
        assert_eq!(replaced_from(&[]), None);
    }

    #[test]
    fn the_guard_refuses_a_guide_with_no_channel() {
        let now = Utc::now();
        assert_eq!(
            read_guide(b"<tv></tv>", now).unwrap_err(),
            EMPTY_GUIDE.to_string()
        );
        assert_eq!(
            read_guide(b"<html/>", now).unwrap_err(),
            "the file isn't an XMLTV guide"
        );
        let g = read_guide(b"<tv><channel id='a.example'/></tv>", now).unwrap();
        assert_eq!(g.channels.len(), 1);
    }

    #[test]
    fn fetch_errors_say_guide_and_no_address() {
        let texts: Vec<String> = [
            FetchError::Address,
            FetchError::UserAgent,
            FetchError::Request("it took too long"),
            FetchError::Status(503),
            FetchError::TooLarge,
            FetchError::Gzip,
            FetchError::Encoding,
        ]
        .iter()
        .map(fetch_error_text)
        .collect();
        assert_eq!(texts[3], "the guide's address answered HTTP 503");
        assert_eq!(texts[4], "the guide is larger than 256 MB");
        assert!(texts
            .iter()
            .all(|t| t.contains("guide") && !t.contains("playlist")));
    }

    #[test]
    fn suggestions_and_rows_never_show_an_address() {
        let address = "http://epg.example.test/xmltv.php?username=u&token=fake-feed-token";
        let s = Suggestion {
            source_id: id(1),
            source: "Harbour IPTV".into(),
            key: suggestion_key(address),
            host: Some("epg.example.test".into()),
            credentials: true,
            added: false,
            address: address.into(),
        };
        let json = serde_json::to_string(&s).unwrap();
        let debug = format!("{s:?}");
        for text in [&json, &debug] {
            assert!(
                !text.contains("fake-feed-token") && !text.contains("xmltv.php"),
                "{text}"
            );
        }
        assert_eq!(s.key.len(), 16);
        let row = GuideSourceRow {
            id: id(2),
            library_id: id(3),
            name: "Guide".into(),
            address: address.into(),
            user_agent: None,
            etag: None,
            last_modified: None,
        };
        assert!(!format!("{row:?}").contains("fake-feed-token"));
    }

    #[test]
    fn lists_join_for_unnest() {
        assert_eq!(
            joined(&["a".into(), "b\u{1f}c".into()]),
            "a\u{1f}b c".to_string()
        );
        assert_eq!(joined(&[]), "");
    }
}

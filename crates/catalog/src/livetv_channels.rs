//! Live TV channel management (LTV4): the rules an admin's edits follow,
//! shared by the admin routes (`parlour_server::livetv_admin`) and the
//! refresh (`livetv_refresh`). The rules are written in TODO.md,
//! Phase 13, LTV4 and its readings.
//!
//! - **Carrying a stream** makes it a channel of its own: the stream's
//!   name and group, one `livetv_channel_streams` row, and a number by
//!   the numbering asked for ([`Numbering`]). [`carry_streams_in`] is
//!   the one place channels are made, for a tick in `chosen` mode, a
//!   switch to `all` and a refresh in `all` mode ([`backfill_in`]).
//! - **`all` mode** carries every available stream: after a refresh,
//!   and when a source is switched to it, each available stream that is
//!   on no channel gets one. An edit that would leave one of its
//!   available streams on no channel is refused (the routes check with
//!   [`uncarried_all_streams`]); hiding is the way to keep it out of
//!   sight.
//! - **Numbers** are LTV1's text, `N` or `N.N`, stored with the major
//!   part's leading zeros dropped ([`normalise_number`]), so `07` and
//!   `7` can't both be taken. "Next free from N" counts up in whole
//!   numbers ([`next_free`]). A reorder deals the moved channels' own
//!   numbers out again in the new order ([`reorder_numbers`]), so no
//!   other channel moves.
//! - **Filters** pick streams by a regular expression on the group,
//!   the name or the URL ([`Filters`]), in order: the first filter
//!   that matches a stream decides it. They are a way of ticking, not
//!   a stored rule: new entries in `chosen` mode still arrive unpicked
//!   (D43 (c)).
//! - **Logos** are fetched into the artwork cache
//!   (`ARTWORK_DIR/livetv/<channel>/logo-<16 hex>.<ext>`), as POD6
//!   caches a show's artwork; pages load Parlour's copy, never the
//!   provider's address ([`cache_logos`]). A channel's logo is the
//!   `tvg-logo` of its first stream, in failover order, that has one.
//!
//! Secrets (TODO Phase 13, reading 5): stream URLs and logo addresses
//! can carry the account's credentials. Nothing here logs them or puts
//! them in an error; every failure is a fixed sentence.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::artwork::sha256_hex;
use crate::livetv_refresh::channel_number;
use crate::podcast_artwork::{sniff_image, MAX_ARTWORK_BYTES};

/// The most filters one selection takes.
pub const MAX_FILTERS: usize = 50;
/// The longest filter pattern, in bytes.
pub const MAX_PATTERN_LEN: usize = 500;
/// The largest whole channel number (LTV1: up to 6 digits).
pub const MAX_NUMBER: u32 = 999_999;
/// How long one logo fetch may take.
pub const LOGO_TIMEOUT: Duration = Duration::from_secs(30);

// ------------------------------------------------------------ numbers

/// A channel number in LTV1's form (`N` or `N.N`, up to 6 and 4
/// digits), with the major part's leading zeros dropped (`007` is `7`,
/// `05.1` is `5.1`). The minor part is kept as written, so `5.10` and
/// `5.1` stay apart. `None` for anything else.
pub fn normalise_number(raw: &str) -> Option<String> {
    let n = channel_number(raw.trim())?;
    let (major, minor) = match n.split_once('.') {
        Some((major, minor)) => (major, Some(minor)),
        None => (n, None),
    };
    let major = major.trim_start_matches('0');
    let major = if major.is_empty() { "0" } else { major };
    Some(match minor {
        Some(minor) => format!("{major}.{minor}"),
        None => major.to_string(),
    })
}

/// How numbers sort: as `string_to_array(number, '.')::int[]` does in
/// SQL (`5` < `5.1` < `5.2` < `5.10` < `6`), then by the text.
pub fn number_sort_key(n: &str) -> (u32, Option<u32>, String) {
    let (major, minor) = match n.split_once('.') {
        Some((major, minor)) => (major, minor.parse().ok()),
        None => (n, None),
    };
    (major.parse().unwrap_or(u32::MAX), minor, n.to_string())
}

/// The normalised set of numbers in use.
fn taken_set<'a>(taken: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
    taken.into_iter().filter_map(normalise_number).collect()
}

/// Up to `count` whole numbers from `from` upward that aren't in
/// `taken`, in order. Fewer when the numbers run out (past
/// [`MAX_NUMBER`]); the rest stay unnumbered.
pub fn next_free<'a>(
    taken: impl IntoIterator<Item = &'a str>,
    from: u32,
    count: usize,
) -> Vec<String> {
    let taken = taken_set(taken);
    let mut out = Vec::with_capacity(count);
    let mut n = from;
    while out.len() < count && n <= MAX_NUMBER {
        let s = n.to_string();
        if !taken.contains(&s) {
            out.push(s);
        }
        n += 1;
    }
    out
}

/// A reorder: `current` holds the moved channels' numbers in their new
/// order. Their own numbers, sorted, are dealt out again in that order,
/// so no other channel's number changes. Channels that had none take
/// the next free whole numbers after the highest one dealt (from 1 when
/// none was), skipping `taken_elsewhere`.
pub fn reorder_numbers<'a>(
    current: &[Option<String>],
    taken_elsewhere: impl IntoIterator<Item = &'a str>,
) -> Vec<Option<String>> {
    let mut numbers: Vec<String> = current
        .iter()
        .flatten()
        .filter_map(|n| normalise_number(n))
        .collect();
    numbers.sort_by_key(|n| number_sort_key(n));
    let start = numbers
        .iter()
        .map(|n| number_sort_key(n).0)
        .max()
        .map_or(1, |m| m.saturating_add(1));
    let mut taken = taken_set(taken_elsewhere);
    taken.extend(numbers.iter().cloned());
    let extra = next_free(
        taken.iter().map(String::as_str),
        start,
        current.len() - numbers.len(),
    );
    let mut out: Vec<Option<String>> = numbers.into_iter().map(Some).collect();
    out.extend(extra.into_iter().map(Some));
    out.resize(current.len(), None);
    out
}

/// "Use the provider's numbers" over a selection. `channels` holds each
/// channel's (current number, its first stream's `tvg-chno`). A channel
/// takes its provider number when that has LTV1's form and is free
/// (not in `taken_elsewhere`, and not given to an earlier channel of
/// the selection). One that can't keeps its own number when that is
/// still free, else is left unnumbered.
pub fn provider_numbers<'a>(
    channels: &[(Option<String>, Option<String>)],
    taken_elsewhere: impl IntoIterator<Item = &'a str>,
) -> Vec<Option<String>> {
    let mut taken = taken_set(taken_elsewhere);
    let mut out: Vec<Option<String>> = vec![None; channels.len()];
    let mut fallback = Vec::new();
    for (i, (_, chno)) in channels.iter().enumerate() {
        match chno.as_deref().and_then(normalise_number) {
            Some(n) if !taken.contains(&n) => {
                taken.insert(n.clone());
                out[i] = Some(n);
            }
            _ => fallback.push(i),
        }
    }
    for i in fallback {
        if let Some(n) = channels[i].0.as_deref().and_then(normalise_number) {
            if taken.insert(n.clone()) {
                out[i] = Some(n);
            }
        }
    }
    out
}

/// How new channels are numbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Numbering {
    /// The provider's `tvg-chno`, when it has LTV1's form and is free;
    /// otherwise unnumbered (LTV3's rule).
    Provider,
    /// The next free whole numbers from `from`, in order.
    NextFree { from: u32 },
    /// Unnumbered.
    None,
}

/// Numbers for new channels, one per `tvg-chno` (in order), by
/// `numbering`, given the numbers already in use.
pub fn assign_numbers<'a>(
    chnos: &[Option<String>],
    numbering: Numbering,
    taken: impl IntoIterator<Item = &'a str>,
) -> Vec<Option<String>> {
    match numbering {
        Numbering::None => vec![None; chnos.len()],
        Numbering::NextFree { from } => {
            let mut out: Vec<Option<String>> = next_free(taken, from, chnos.len())
                .into_iter()
                .map(Some)
                .collect();
            out.resize(chnos.len(), None);
            out
        }
        Numbering::Provider => {
            let mut taken = taken_set(taken);
            chnos
                .iter()
                .map(|c| {
                    let n = c.as_deref().and_then(normalise_number)?;
                    taken.insert(n.clone()).then_some(n)
                })
                .collect()
        }
    }
}

// ------------------------------------------------------------ filters

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterAction {
    Include,
    Exclude,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterField {
    Group,
    Name,
    Url,
}

/// One include or exclude filter: a regular expression on a stream's
/// group, name or URL.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub action: FilterAction,
    pub field: FilterField,
    pub pattern: String,
}

/// Why a list of filters was refused. It never quotes a pattern.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FilterError {
    #[error("at most {MAX_FILTERS} filters can be used at once")]
    TooMany,
    #[error("filter {0} has no pattern")]
    Empty(usize),
    #[error("filter {0}'s pattern is longer than {MAX_PATTERN_LEN} characters")]
    TooLong(usize),
    #[error("filter {0}'s pattern isn't a regular expression Parlour can read")]
    Pattern(usize),
}

/// Ordered include/exclude filters, compiled.
///
/// The first filter whose pattern matches a stream decides it: an
/// include picks it, an exclude leaves it out. A stream no filter
/// matches is left out when the list has an include filter (it names
/// what to take), and picked when the list has only excludes (they
/// name what to leave). Patterns ignore case, and match anywhere in
/// the text unless anchored. A stream with no group is matched as an
/// empty group.
#[derive(Debug, Clone)]
pub struct Filters {
    rules: Vec<(FilterAction, FilterField, Regex)>,
    has_include: bool,
}

impl Filters {
    pub fn new(filters: &[Filter]) -> Result<Filters, FilterError> {
        if filters.len() > MAX_FILTERS {
            return Err(FilterError::TooMany);
        }
        let mut rules = Vec::with_capacity(filters.len());
        for (i, f) in filters.iter().enumerate() {
            let n = i + 1;
            let pattern = f.pattern.trim();
            if pattern.is_empty() {
                return Err(FilterError::Empty(n));
            }
            if pattern.len() > MAX_PATTERN_LEN {
                return Err(FilterError::TooLong(n));
            }
            let re = RegexBuilder::new(pattern)
                .case_insensitive(true)
                .size_limit(1 << 20)
                .build()
                .map_err(|_| FilterError::Pattern(n))?;
            rules.push((f.action, f.field, re));
        }
        let has_include = rules.iter().any(|r| r.0 == FilterAction::Include);
        Ok(Filters { rules, has_include })
    }

    /// Does this list pick a stream with this group, name and URL?
    pub fn picks(&self, group: Option<&str>, name: &str, url: &str) -> bool {
        for (action, field, re) in &self.rules {
            let text = match field {
                FilterField::Group => group.unwrap_or(""),
                FilterField::Name => name,
                FilterField::Url => url,
            };
            if re.is_match(text) {
                return *action == FilterAction::Include;
            }
        }
        !self.has_include
    }
}

// ------------------------------------------------------------ addresses

/// What the admin page shows of a source's address (TODO Phase 13,
/// reading 5): its host, and whether credentials are present. Never
/// the full value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressSummary {
    /// `host` or `host:port`; `None` when the address doesn't read.
    pub host: Option<String>,
    /// The address has a user name or password, or a query string
    /// (where Xtream-style links carry the account). A token in the
    /// path can't be told from a path, so it isn't counted.
    pub credentials: bool,
}

pub fn address_summary(address: &str) -> AddressSummary {
    match reqwest::Url::parse(address.trim()) {
        Ok(url) => AddressSummary {
            host: url.host_str().map(|h| match url.port() {
                Some(p) => format!("{h}:{p}"),
                None => h.to_string(),
            }),
            credentials: !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some_and(|q| !q.is_empty()),
        },
        Err(_) => AddressSummary {
            host: None,
            credentials: false,
        },
    }
}

/// Is this an address a playlist can be fetched from: an absolute
/// `http` or `https` URL with a host (the fetch's own check)?
pub fn is_fetchable(address: &str) -> bool {
    reqwest::Url::parse(address.trim())
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

// ------------------------------------------------------------ carrying

/// Lock a library's row for an edit of its channels, so edits, refreshes
/// and uploads in one library take turns over its numbers (LTV3
/// reading 14).
pub async fn lock_library(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT 1 FROM libraries WHERE id = $1 FOR NO KEY UPDATE")
        .bind(library_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The library's channel numbers in use.
pub async fn taken_numbers(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT number FROM livetv_channels WHERE library_id = $1 AND number IS NOT NULL",
    )
    .bind(library_id)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().map(|(n,)| n).collect())
}

/// A stream's name, group and `tvg-chno`.
type StreamNaming = (String, Option<String>, Option<String>);

/// Make a channel for each stream, in the order given: the stream's
/// name and group, the stream as its one pick, and a number by
/// `numbering`. The caller holds the library's lock and has checked
/// the streams are the library's. Returns the new channels' ids.
pub async fn carry_streams_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
    stream_ids: &[Uuid],
    numbering: Numbering,
) -> Result<Vec<Uuid>, sqlx::Error> {
    if stream_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, name, group_title, tvg_chno FROM livetv_streams WHERE id = ANY($1)",
    )
    .bind(stream_ids)
    .fetch_all(&mut **tx)
    .await?;
    let by_id: HashMap<Uuid, StreamNaming> = rows
        .into_iter()
        .map(|(id, name, group, chno)| (id, (name, group, chno)))
        .collect();
    let streams: Vec<(Uuid, &StreamNaming)> = stream_ids
        .iter()
        .filter_map(|id| by_id.get(id).map(|row| (*id, row)))
        .collect();
    let taken = taken_numbers(tx, library_id).await?;
    let chnos: Vec<Option<String>> = streams.iter().map(|(_, r)| r.2.clone()).collect();
    let numbers = assign_numbers(&chnos, numbering, taken.iter().map(String::as_str));
    let channel_ids: Vec<Uuid> = streams.iter().map(|_| Uuid::new_v4()).collect();
    let picked: Vec<Uuid> = streams.iter().map(|(id, _)| *id).collect();
    let names: Vec<String> = streams.iter().map(|(_, r)| r.0.clone()).collect();
    let groups: Vec<Option<String>> = streams.iter().map(|(_, r)| r.1.clone()).collect();
    sqlx::query(
        "INSERT INTO livetv_channels (id, library_id, number, name, group_name)
         SELECT u.id, $1, u.number, u.name, u.group_name
         FROM UNNEST($2::uuid[], $3::text[], $4::text[], $5::text[])
              AS u(id, number, name, group_name)",
    )
    .bind(library_id)
    .bind(&channel_ids)
    .bind(&numbers)
    .bind(&names)
    .bind(&groups)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO livetv_channel_streams (channel_id, stream_id, position)
         SELECT u.channel_id, u.stream_id, 0
         FROM UNNEST($1::uuid[], $2::uuid[]) AS u(channel_id, stream_id)",
    )
    .bind(&channel_ids)
    .bind(&picked)
    .execute(&mut **tx)
    .await?;
    Ok(channel_ids)
}

/// `all` mode's rule: every available stream of the source that is on
/// no channel gets one, in playlist order, numbered by the provider's
/// `tvg-chno` where it is free. Used by a refresh in `all` mode and by
/// a switch to `all`. A tuner's `drm` stream (LTV8) is never carried:
/// it can't be played. The caller holds the library's lock. Returns how
/// many channels were made.
pub async fn backfill_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
    source_id: Uuid,
) -> Result<usize, sqlx::Error> {
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT s.id FROM livetv_streams s
         WHERE s.source_id = $1 AND s.available AND NOT s.drm
           AND NOT EXISTS (SELECT 1 FROM livetv_channel_streams cs WHERE cs.stream_id = s.id)
         ORDER BY s.position, s.id",
    )
    .bind(source_id)
    .fetch_all(&mut **tx)
    .await?;
    let ids: Vec<Uuid> = rows.into_iter().map(|(id,)| id).collect();
    Ok(carry_streams_in(tx, library_id, &ids, Numbering::Provider)
        .await?
        .len())
}

/// Of these streams, how many belong to an `all` source, are available
/// and playable (not `drm`, LTV8), and are on no channel: what an edit
/// must not leave behind.
pub async fn uncarried_all_streams(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    stream_ids: &[Uuid],
) -> Result<i64, sqlx::Error> {
    let (n,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM livetv_streams s
         JOIN livetv_sources so ON so.id = s.source_id
         WHERE s.id = ANY($1) AND so.selection_mode = 'all' AND s.available AND NOT s.drm
           AND NOT EXISTS (SELECT 1 FROM livetv_channel_streams cs WHERE cs.stream_id = s.id)",
    )
    .bind(stream_ids)
    .fetch_one(&mut **tx)
    .await?;
    Ok(n)
}

/// Delete those of these channels that have no stream left. Returns
/// the logo files to remove once the transaction commits.
pub async fn drop_empty_channels(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    channel_ids: &[Uuid],
) -> Result<(usize, Vec<String>), sqlx::Error> {
    let rows: Vec<(Option<String>,)> = sqlx::query_as(
        "DELETE FROM livetv_channels c
         WHERE c.id = ANY($1)
           AND NOT EXISTS (SELECT 1 FROM livetv_channel_streams cs WHERE cs.channel_id = c.id)
         RETURNING c.logo_path",
    )
    .bind(channel_ids)
    .fetch_all(&mut **tx)
    .await?;
    let n = rows.len();
    Ok((n, rows.into_iter().filter_map(|(p,)| p).collect()))
}

// ------------------------------------------------------------ logos

/// The key a copy of `logo_url` is stored under: the first 16 hex
/// digits of the address's SHA-256 (it says nothing of the address).
pub fn logo_key(logo_url: &str) -> String {
    sha256_hex(logo_url.trim().as_bytes())[..16].to_string()
}

/// The key of a stored copy, from its file name (`logo-<key>.<ext>`).
pub fn key_of_logo_path(path: &str) -> Option<&str> {
    let name = path.rsplit(['/', '\\']).next()?;
    let rest = name.strip_prefix("logo-")?;
    let (key, _ext) = rest.split_once('.')?;
    (key.len() == 16 && key.chars().all(|c| c.is_ascii_hexdigit())).then_some(key)
}

/// Where a page loads a channel's logo from: Parlour's own route,
/// versioned by the copy's key. `None` when nothing is cached.
pub fn logo_route(channel_id: Uuid, logo_path: Option<&str>) -> Option<String> {
    let key = key_of_logo_path(logo_path?)?;
    Some(format!("/api/v1/livetv/channels/{channel_id}/logo?v={key}"))
}

/// The folder a channel's logo is kept in.
pub fn channel_dir(artwork_dir: &Path, channel_id: Uuid) -> PathBuf {
    artwork_dir.join("livetv").join(channel_id.to_string())
}

/// Why a logo wasn't cached. Fixed sentences: none quotes an address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LogoError {
    #[error("the logo's address isn't an http or https address")]
    Address,
    #[error("could not fetch the logo: {0}")]
    Request(&'static str),
    #[error("the logo's address answered HTTP {0}")]
    Status(u16),
    #[error("the logo is larger than {} MB", MAX_ARTWORK_BYTES / (1024 * 1024))]
    TooLarge,
    #[error("the logo isn't a JPEG, PNG, WebP or GIF image")]
    NotAnImage,
    #[error("the artwork cache can't be written")]
    Cache,
}

fn logo_request_error(e: &reqwest::Error) -> LogoError {
    LogoError::Request(if e.is_timeout() {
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

/// Fetch a logo: a 200 whose body is a JPEG, PNG, WebP or GIF (by its
/// first bytes; an SVG is refused, as POD6 refuses one), at most
/// POD6's cap.
pub async fn fetch_logo(
    http: &reqwest::Client,
    url: &str,
) -> Result<(Vec<u8>, &'static str), LogoError> {
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| LogoError::Address)?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(LogoError::Address);
    }
    let mut res = http
        .get(parsed)
        .timeout(LOGO_TIMEOUT)
        .header(
            reqwest::header::ACCEPT,
            "image/png, image/jpeg, image/webp, image/gif;q=0.9, */*;q=0.1",
        )
        .send()
        .await
        .map_err(|e| logo_request_error(&e))?;
    let status = res.status().as_u16();
    if status != 200 {
        return Err(LogoError::Status(status));
    }
    if res
        .content_length()
        .is_some_and(|n| n as usize > MAX_ARTWORK_BYTES)
    {
        return Err(LogoError::TooLarge);
    }
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| logo_request_error(&e))? {
        if bytes.len() + chunk.len() > MAX_ARTWORK_BYTES {
            return Err(LogoError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    let ext = sniff_image(&bytes).ok_or(LogoError::NotAnImage)?;
    Ok((bytes, ext))
}

/// What a pass over a library's logos did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LogoReport {
    pub channels: usize,
    /// New copies fetched and recorded.
    pub cached: usize,
    /// The copy is for the logo's current address.
    pub unchanged: usize,
    /// The channel's streams name no logo any more; the copy was removed.
    pub cleared: usize,
    pub failed: usize,
    /// Each failure: the channel's name and the reason (a fixed
    /// sentence).
    #[serde(skip)]
    pub failures: Vec<(String, String)>,
}

type LogoRow = (Uuid, String, Option<String>, Option<String>);

/// Bring a library's channel logos in line with their streams. Each
/// address is fetched once per pass, however many channels share it. A
/// failed fetch keeps any older copy. Only a database error is an
/// `Err`.
pub async fn cache_logos(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    artwork_dir: &Path,
    library_id: Uuid,
) -> Result<LogoReport, sqlx::Error> {
    let rows: Vec<LogoRow> = sqlx::query_as(
        "SELECT c.id, c.name, c.logo_path,
                (SELECT btrim(s.tvg_logo) FROM livetv_channel_streams cs
                 JOIN livetv_streams s ON s.id = cs.stream_id
                 WHERE cs.channel_id = c.id AND btrim(COALESCE(s.tvg_logo, '')) <> ''
                 ORDER BY cs.position LIMIT 1) AS wanted
         FROM livetv_channels c WHERE c.library_id = $1
         ORDER BY c.name, c.id",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    let mut report = LogoReport {
        channels: rows.len(),
        ..LogoReport::default()
    };
    let mut fetched: HashMap<String, Result<(Vec<u8>, &'static str), LogoError>> = HashMap::new();
    for (channel_id, name, logo_path, wanted) in rows {
        let Some(url) = wanted else {
            let Some(old) = logo_path else {
                continue;
            };
            let done = sqlx::query(
                "UPDATE livetv_channels SET logo_path = NULL, updated_at = now()
                 WHERE id = $1 AND logo_path = $2",
            )
            .bind(channel_id)
            .bind(&old)
            .execute(pool)
            .await?;
            if done.rows_affected() == 1 {
                let _ = tokio::fs::remove_file(&old).await;
                report.cleared += 1;
            }
            continue;
        };
        let key = logo_key(&url);
        if let Some(path) = logo_path.as_deref() {
            if key_of_logo_path(path) == Some(key.as_str()) && Path::new(path).is_file() {
                report.unchanged += 1;
                continue;
            }
        }
        if !fetched.contains_key(&url) {
            let got = fetch_logo(http, &url).await;
            fetched.insert(url.clone(), got);
        }
        let (bytes, ext) = match &fetched[&url] {
            Ok((bytes, ext)) => (bytes, *ext),
            Err(e) => {
                report.failed += 1;
                report.failures.push((name, e.to_string()));
                continue;
            }
        };
        let dir = channel_dir(artwork_dir, channel_id);
        let dest = dir.join(format!("logo-{key}.{ext}"));
        let temp = dir.join(format!(".logo-{key}.{}.part", Uuid::new_v4().simple()));
        let written = async {
            tokio::fs::create_dir_all(&dir).await?;
            tokio::fs::write(&temp, bytes).await?;
            tokio::fs::rename(&temp, &dest).await
        }
        .await;
        if written.is_err() {
            let _ = tokio::fs::remove_file(&temp).await;
            report.failed += 1;
            report.failures.push((name, LogoError::Cache.to_string()));
            continue;
        }
        let dest_text = dest.to_string_lossy().to_string();
        // Recorded only while the channel still has the copy it had when
        // read (an edit may have moved it meanwhile).
        let done = sqlx::query(
            "UPDATE livetv_channels SET logo_path = $2, updated_at = now()
             WHERE id = $1 AND logo_path IS NOT DISTINCT FROM $3",
        )
        .bind(channel_id)
        .bind(&dest_text)
        .bind(logo_path.as_deref())
        .execute(pool)
        .await?;
        if done.rows_affected() == 0 {
            let _ = tokio::fs::remove_file(&dest).await;
            continue;
        }
        if let Some(old) = logo_path.filter(|old| *old != dest_text) {
            let _ = tokio::fs::remove_file(old).await;
        }
        report.cached += 1;
    }
    Ok(report)
}

/// Remove cached logo files (after the rows naming them are gone), and
/// their channel folders when empty.
pub async fn remove_logo_files(paths: &[String]) {
    for path in paths {
        let path = Path::new(path);
        let _ = tokio::fs::remove_file(path).await;
        if let Some(dir) = path.parent() {
            let _ = tokio::fs::remove_dir(dir).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(v: &[&str]) -> Vec<Option<String>> {
        v.iter().map(|s| Some(s.to_string())).collect()
    }

    #[test]
    fn numbers_take_ltv1s_form_without_leading_zeros() {
        assert_eq!(normalise_number("101").as_deref(), Some("101"));
        assert_eq!(normalise_number(" 007 ").as_deref(), Some("7"));
        assert_eq!(normalise_number("0").as_deref(), Some("0"));
        assert_eq!(normalise_number("000").as_deref(), Some("0"));
        assert_eq!(normalise_number("05.1").as_deref(), Some("5.1"));
        assert_eq!(normalise_number("5.10").as_deref(), Some("5.10"));
        assert_eq!(normalise_number("5.01").as_deref(), Some("5.01"));
        for bad in [
            "", "5.", ".1", "5.1.2", "abc", "-3", "1234567", "5.12345", "1e3",
        ] {
            assert_eq!(normalise_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn numbers_sort_as_the_database_sorts_them() {
        let mut v = vec!["10", "5.10", "5", "5.2", "6", "5.1"];
        v.sort_by_key(|n| number_sort_key(n));
        assert_eq!(v, ["5", "5.1", "5.2", "5.10", "6", "10"]);
    }

    #[test]
    fn next_free_skips_taken_whole_numbers_only() {
        let taken = ["100", "101", "0103", "102.1"];
        assert_eq!(next_free(taken, 100, 3), ["102", "104", "105"]);
        // A minor number doesn't take its major.
        assert_eq!(next_free(["5.1"], 5, 1), ["5"]);
        assert_eq!(next_free([], 1, 0), Vec::<String>::new());
        // Running out leaves the rest unnumbered.
        assert_eq!(next_free(["999999"], 999_998, 3), ["999998"]);
    }

    #[test]
    fn a_reorder_deals_the_moved_channels_own_numbers_again() {
        // C (105), A (101), B (none) in that new order, with 103 and
        // 106 held by channels that don't move.
        let current = vec![Some("105".to_string()), Some("101".to_string()), None];
        assert_eq!(
            reorder_numbers(&current, ["103", "106"]),
            some(&["101", "105", "107"])
        );
        // Minor numbers keep their sort.
        let current = some(&["5.10", "5.2", "5"]);
        assert_eq!(reorder_numbers(&current, []), some(&["5", "5.2", "5.10"]));
        // None numbered: from 1.
        assert_eq!(reorder_numbers(&[None, None], ["1"]), some(&["2", "3"]));
    }

    #[test]
    fn provider_numbers_take_free_tvg_chnos_and_keep_the_rest() {
        let channels = vec![
            // Swaps with the next one: both are in the selection.
            (Some("7".to_string()), Some("5".to_string())),
            (Some("5".to_string()), Some("7".to_string())),
            // No usable tvg-chno: keeps its own.
            (Some("20".to_string()), Some("abc".to_string())),
            // Its tvg-chno is held outside the selection; its own number
            // was given to the first channel, so it ends unnumbered.
            (Some("5".to_string()), Some("30".to_string())),
            (None, Some("031".to_string())),
        ];
        assert_eq!(
            provider_numbers(&channels, ["30"]),
            vec![
                Some("5".to_string()),
                Some("7".to_string()),
                Some("20".to_string()),
                None,
                Some("31".to_string()),
            ]
        );
    }

    #[test]
    fn new_channels_are_numbered_as_asked() {
        let chnos = vec![
            Some("101".to_string()),
            Some("101".to_string()),
            None,
            Some("x".to_string()),
            Some("5.1".to_string()),
        ];
        assert_eq!(
            assign_numbers(&chnos, Numbering::Provider, ["5.1"]),
            vec![Some("101".to_string()), None, None, None, None]
        );
        assert_eq!(
            assign_numbers(&chnos, Numbering::NextFree { from: 200 }, ["201"]),
            some(&["200", "202", "203", "204", "205"])
        );
        assert_eq!(assign_numbers(&chnos, Numbering::None, []), vec![None; 5]);
        let n: Numbering = serde_json::from_str(r#"{"mode":"next_free","from":500}"#).unwrap();
        assert_eq!(n, Numbering::NextFree { from: 500 });
    }

    fn filter(action: FilterAction, field: FilterField, pattern: &str) -> Filter {
        Filter {
            action,
            field,
            pattern: pattern.to_string(),
        }
    }

    const U: &str = "https://iptv.example.test/live/fake-feed-token/1.ts";

    #[test]
    fn filters_decide_by_the_first_match_in_order() {
        use FilterAction::*;
        use FilterField::*;
        // Include news, but not the SD feeds: the exclude comes first.
        let f = Filters::new(&[
            filter(Exclude, Name, r"\bSD$"),
            filter(Include, Group, "^news$"),
        ])
        .unwrap();
        assert!(f.picks(Some("News"), "Harbour News HD", U));
        assert!(!f.picks(Some("News"), "Harbour News SD", U));
        // Not matched, and the list has an include: left out.
        assert!(!f.picks(Some("Sports"), "Lighthouse Sports", U));
        assert!(!f.picks(None, "Ungrouped", U));
        // The other order: the include wins for SD news.
        let f = Filters::new(&[
            filter(Include, Group, "^news$"),
            filter(Exclude, Name, r"\bSD$"),
        ])
        .unwrap();
        assert!(f.picks(Some("News"), "Harbour News SD", U));
        // Only excludes: everything they don't name is picked.
        let f = Filters::new(&[filter(Exclude, Url, r"/vod/")]).unwrap();
        assert!(f.picks(Some("Kids"), "Meadow Kids", U));
        assert!(!f.picks(
            Some("Kids"),
            "Meadow Kids",
            "https://iptv.example.test/vod/1.ts"
        ));
        // An empty list picks everything; an empty group is "".
        assert!(Filters::new(&[]).unwrap().picks(None, "x", U));
        let f = Filters::new(&[filter(Include, Group, "^$")]).unwrap();
        assert!(f.picks(None, "x", U));
        assert!(!f.picks(Some("News"), "x", U));
    }

    #[test]
    fn bad_filters_are_refused_without_quoting_them() {
        use FilterAction::*;
        use FilterField::*;
        let secret = "fake-feed-token(";
        let err =
            Filters::new(&[filter(Include, Name, "ok"), filter(Include, Url, secret)]).unwrap_err();
        assert_eq!(err, FilterError::Pattern(2));
        assert!(!err.to_string().contains("fake-feed-token"));
        assert_eq!(
            Filters::new(&[filter(Include, Name, "  ")]).unwrap_err(),
            FilterError::Empty(1)
        );
        assert_eq!(
            Filters::new(&[filter(Include, Name, &"a".repeat(501))]).unwrap_err(),
            FilterError::TooLong(1)
        );
        let many = vec![filter(Include, Name, "a"); MAX_FILTERS + 1];
        assert_eq!(Filters::new(&many).unwrap_err(), FilterError::TooMany);
        let f: Filter =
            serde_json::from_str(r#"{"action":"exclude","field":"url","pattern":"x"}"#).unwrap();
        assert_eq!(f.action, Exclude);
        assert_eq!(f.field, Url);
    }

    #[test]
    fn an_address_shows_its_host_and_whether_it_has_credentials() {
        let a = address_summary("http://iptv.example.test:8080/get.php?username=u&type=m3u");
        assert_eq!(a.host.as_deref(), Some("iptv.example.test:8080"));
        assert!(a.credentials);
        let a = address_summary("https://user:fake-feed-token@iptv.example.test/list.m3u");
        assert_eq!(a.host.as_deref(), Some("iptv.example.test"));
        assert!(a.credentials);
        let a = address_summary("https://iptv.example.test/list.m3u");
        assert!(!a.credentials);
        let a = address_summary("not an address");
        assert_eq!(a.host, None);
        assert!(!a.credentials);
        assert!(is_fetchable(" https://iptv.example.test/x.m3u "));
        assert!(!is_fetchable("ftp://iptv.example.test/x.m3u"));
        assert!(!is_fetchable("/relative.m3u"));
        assert!(!is_fetchable("udp://239.0.0.1:1234"));
    }

    #[test]
    fn a_logo_is_named_by_a_hash_of_its_address() {
        let url = "https://logos.example.test/news.png?token=fake-feed-token";
        let key = logo_key(url);
        assert_eq!(key.len(), 16);
        assert_eq!(key, logo_key(&format!(" {url} ")));
        assert!(!key.contains("token"));
        let path = format!("/cache/artwork/livetv/c/logo-{key}.png");
        assert_eq!(key_of_logo_path(&path), Some(key.as_str()));
        assert_eq!(
            key_of_logo_path("/cache/podcasts/x/cover-0123456789abcdef.png"),
            None
        );
        let id = Uuid::nil();
        assert_eq!(
            logo_route(id, Some(&path)),
            Some(format!("/api/v1/livetv/channels/{id}/logo?v={key}"))
        );
        assert_eq!(logo_route(id, None), None);
        assert_eq!(
            channel_dir(Path::new("/art"), id),
            Path::new("/art/livetv").join(id.to_string())
        );
    }

    #[tokio::test]
    async fn a_logo_fetch_error_never_carries_the_address() {
        let http = reqwest::Client::new();
        let url = "http://127.0.0.1:9/logo.png?token=fake-feed-token";
        let err = fetch_logo(&http, url).await.unwrap_err();
        assert!(!err.to_string().contains("fake-feed-token"), "{err}");
        assert!(!err.to_string().contains("127.0.0.1"), "{err}");
        assert_eq!(
            fetch_logo(&http, "file:///etc/passwd").await.unwrap_err(),
            LogoError::Address
        );
    }
}

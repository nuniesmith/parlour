//! LTV10: internet radio — FM stations as audio-only live sources.
//! Spec: TODO.md, Phase 13, LTV10 and its readings. Three parts, each
//! pure but for its fetches:
//!
//! - **ICY metadata** ([`IcyDemux`]). An Icecast or Shoutcast server
//!   asked for `Icy-MetaData: 1` answers with an `icy-metaint: N`
//!   header, and puts a metadata block after every N bytes of audio: one
//!   length byte L, then L × 16 bytes of text such as
//!   `StreamTitle='Artist - Song';`. The live runner takes the blocks
//!   out (ffmpeg must see only the audio) and keeps the latest
//!   `StreamTitle` ([`stream_title`]): UTF-8, else Latin-1; trimmed; at
//!   most [`MAX_TITLE_CHARS`] characters. A block of length 0 says
//!   "nothing new"; a block with an empty title clears it.
//! - **A station's address** ([`probe_station`]). A station added by
//!   address is read once, at once, so a typo is said on the form: a
//!   2xx answer that is a stream (any body that isn't text) or an HLS
//!   playlist is taken; no answer, an error status, an HTML page and a
//!   station playlist file (`.pls`, or an M3U that isn't HLS) are
//!   refused, each with a fixed sentence ([`ProbeError`]) that never
//!   quotes the address.
//! - **radio-browser.info** ([`RadioBrowser`]), its public API, read
//!   firsthand for behaviour only. Search is `/json/stations/search`
//!   (the name contains the query; `countrycode`; `tag`;
//!   `hidebroken=true`; by `clickcount`, most first; [`SEARCH_LIMIT`]
//!   results). A station is read again by `/json/stations/byuuid/{uuid}`
//!   when it is added, so its address never passes through a page. Its
//!   stream is `url_resolved` (radio-browser has already followed its
//!   playlists and redirects), else `url`. `/json/url/{uuid}` counts a
//!   click, which the docs ask for each time a user starts a stream.
//!   Every request sends Parlour's User-Agent, which names the app, as
//!   the docs ask. **Servers:** the docs ask clients to find servers by
//!   DNS (`all.api.radio-browser.info` with reverse lookups, or the SRV
//!   record), to try the next on a failure, and never to hard-code one.
//!   Parlour has no reverse or SRV resolver, so it reads
//!   `/json/servers` (the docs' way for clients that can't do the
//!   lookups) through `all.api.radio-browser.info`, keeps the list for
//!   [`SERVER_LIST_TTL`], and tries up to [`SERVERS_TRIED`] of them in
//!   random order. A pinned base (`PARLOUR_RADIO_BROWSER_BASE`; tests
//!   point it at a stub) skips all that.
//!
//! Secrets (TODO.md Phase 13, reading 5): a station's address is treated
//! like any stream's, though the directory's are public: the `Debug`
//! forms here print `<redacted>` for it and for a favicon's, and every
//! error is a fixed sentence.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::podcast_feed::decode_feed_text;

// ----------------------------------------------------------------- ICY

/// The longest `StreamTitle` kept.
pub const MAX_TITLE_CHARS: usize = 256;
/// The largest `icy-metaint` honoured. Servers use 8 KiB to 64 KiB;
/// anything over this (or 0) is read as no metadata, and the body is
/// left as it came.
pub const MAX_METAINT: usize = 1024 * 1024;

/// Where the demuxer is in the stream.
#[derive(Debug, Clone)]
enum IcyState {
    /// This many audio bytes before the next length byte.
    Audio(usize),
    /// The next byte is a block's length (× 16).
    Length,
    /// Reading a block: what is still wanted, and what came so far.
    Meta(usize, Vec<u8>),
}

/// Takes ICY metadata blocks out of a stream's body, as it comes, in
/// pieces of any size.
#[derive(Debug, Clone)]
pub struct IcyDemux {
    metaint: usize,
    state: IcyState,
}

impl IcyDemux {
    /// A demuxer for an answer whose `icy-metaint` header says
    /// `header`. `None` when there is no metadata to take out: no
    /// header, one that isn't a number, 0, or over [`MAX_METAINT`].
    pub fn from_header(header: Option<&str>) -> Option<Self> {
        let metaint: usize = header?.trim().parse().ok()?;
        (metaint > 0 && metaint <= MAX_METAINT).then_some(Self {
            metaint,
            state: IcyState::Audio(metaint),
        })
    }

    /// Take in `input`: its audio is appended to `audio`, and each
    /// whole metadata block's title is read. The last block in `input`
    /// that named a `StreamTitle` gives the answer: `Some("")` when it
    /// cleared the title, `None` when no block in `input` named one.
    pub fn feed(&mut self, mut input: &[u8], audio: &mut Vec<u8>) -> Option<String> {
        let mut title = None;
        while !input.is_empty() {
            match &mut self.state {
                IcyState::Audio(left) => {
                    let take = (*left).min(input.len());
                    audio.extend_from_slice(&input[..take]);
                    input = &input[take..];
                    *left -= take;
                    if *left == 0 {
                        self.state = IcyState::Length;
                    }
                }
                IcyState::Length => {
                    let len = input[0] as usize * 16;
                    input = &input[1..];
                    self.state = if len == 0 {
                        IcyState::Audio(self.metaint)
                    } else {
                        IcyState::Meta(len, Vec::with_capacity(len))
                    };
                }
                IcyState::Meta(want, block) => {
                    let take = (*want).min(input.len());
                    block.extend_from_slice(&input[..take]);
                    input = &input[take..];
                    *want -= take;
                    if *want == 0 {
                        if let Some(t) = stream_title(block) {
                            title = Some(t);
                        }
                        self.state = IcyState::Audio(self.metaint);
                    }
                }
            }
        }
        title
    }
}

/// The `StreamTitle` a metadata block names, cleaned: `None` when the
/// block names none, `Some("")` when it names an empty one. The value
/// runs from `StreamTitle='` to the next `';` (a title may hold an
/// apostrophe), else to the block's last `'`.
pub fn stream_title(block: &[u8]) -> Option<String> {
    let end = block
        .iter()
        .rposition(|&b| b != 0)
        .map_or(0, |last| last + 1);
    let text: Cow<'_, str> = decode_feed_text(&block[..end]);
    const KEY: &str = "StreamTitle='";
    let at = text.find(KEY)? + KEY.len();
    let rest = &text[at..];
    let value = match rest.find("';") {
        Some(stop) => &rest[..stop],
        None => rest.rfind('\'').map_or(rest, |stop| &rest[..stop]),
    };
    Some(clean_title(value))
}

/// A title as shown: control characters dropped, white space folded,
/// trimmed, at most [`MAX_TITLE_CHARS`] characters.
pub fn clean_title(raw: &str) -> String {
    let folded = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    let words: Vec<&str> = folded.split_whitespace().collect();
    words.join(" ").chars().take(MAX_TITLE_CHARS).collect()
}

// ------------------------------------------------- a station's address

/// How long a station's address has to answer when it is added.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// How much of the body is read to tell what it is.
const PROBE_BYTES: usize = 4096;

/// What a station's address answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationStream {
    /// An audio stream (Icecast, Shoutcast, or any body that isn't text).
    Stream,
    /// An HLS playlist (`.m3u8`), which ffmpeg follows.
    Hls,
}

/// Why a station's address was refused. Fixed sentences: never the
/// address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProbeError {
    #[error("The station's address must be a full http or https address.")]
    NotHttp,
    #[error("The station didn't answer: could not connect.")]
    Unreachable,
    #[error("The station didn't answer in time.")]
    Timeout,
    #[error("The station answered HTTP {0}, not a stream.")]
    Status(u16),
    #[error("The station sent nothing.")]
    Empty,
    #[error("That address is a web page, not a stream. Give the stream's own address.")]
    Html,
    #[error(
        "That address is a playlist file (.pls or .m3u), not a stream. Give the stream's own \
         address, or add an M3U of stations as a playlist source."
    )]
    PlaylistFile,
}

/// Tell what a station's answer is from its `Content-Type` and its
/// first bytes.
pub fn classify_station(
    content_type: Option<&str>,
    head: &[u8],
) -> Result<StationStream, ProbeError> {
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let start = head
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(head.len());
    let body = &head[start..];
    if body.is_empty() {
        return Err(ProbeError::Empty);
    }
    let lower: Vec<u8> = body.iter().take(512).map(u8::to_ascii_lowercase).collect();
    let content_type = content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if lower.starts_with(b"#extm3u") || lower.starts_with(b"#extinf") {
        let text = String::from_utf8_lossy(&lower);
        return if text.contains("#ext-x-") {
            Ok(StationStream::Hls)
        } else {
            Err(ProbeError::PlaylistFile)
        };
    }
    if lower.starts_with(b"[playlist]")
        || lower.starts_with(b"<asx")
        || content_type == "audio/x-scpls"
        || content_type == "video/x-ms-asf"
    {
        return Err(ProbeError::PlaylistFile);
    }
    if content_type == "text/html"
        || lower.starts_with(b"<!doctype")
        || lower.starts_with(b"<html")
        || lower.starts_with(b"<?xml")
    {
        return Err(ProbeError::Html);
    }
    // An M3U by its type whose first line wasn't a tag: a bare list of
    // stream addresses.
    if matches!(
        content_type.as_str(),
        "audio/x-mpegurl" | "audio/mpegurl" | "application/x-mpegurl"
    ) && (lower.starts_with(b"http://") || lower.starts_with(b"https://"))
    {
        return Err(ProbeError::PlaylistFile);
    }
    Ok(StationStream::Stream)
}

/// Read a station's address once: open it with `user_agent`, read its
/// status and its first bytes, and close it.
pub async fn probe_station(
    http: &reqwest::Client,
    url: &str,
    user_agent: &str,
) -> Result<StationStream, ProbeError> {
    if !crate::livetv_channels::is_fetchable(url) {
        return Err(ProbeError::NotHttp);
    }
    let read = async {
        let mut resp = http
            .get(url.trim())
            .header(reqwest::header::USER_AGENT, user_agent)
            .send()
            .await
            // reqwest's error text holds the address: read for its kind.
            .map_err(|e| {
                if e.is_timeout() {
                    ProbeError::Timeout
                } else {
                    ProbeError::Unreachable
                }
            })?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(ProbeError::Status(status));
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let mut head: Vec<u8> = Vec::new();
        // A live stream never ends: read what comes in a moment, up to
        // PROBE_BYTES, then judge.
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            while head.len() < PROBE_BYTES {
                match resp.chunk().await {
                    Ok(Some(chunk)) => head.extend_from_slice(&chunk),
                    _ => break,
                }
            }
        })
        .await;
        classify_station(content_type.as_deref(), &head)
    };
    tokio::time::timeout(PROBE_TIMEOUT, read)
        .await
        .unwrap_or(Err(ProbeError::Timeout))
}

// -------------------------------------------------------- radio-browser

/// The name that resolves to every radio-browser server.
pub const RADIO_BROWSER_LOOKUP: &str = "https://all.api.radio-browser.info";
/// How many results one search asks for.
pub const SEARCH_LIMIT: usize = 25;
/// How long one request may take, all told.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// An answer larger than this is refused.
pub const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;
/// The longest query accepted.
pub const MAX_QUERY_CHARS: usize = 200;
/// The longest tag accepted.
pub const MAX_TAG_CHARS: usize = 100;
/// How long the server list is kept.
pub const SERVER_LIST_TTL: Duration = Duration::from_secs(3600);
/// How many servers one request tries before it gives up.
pub const SERVERS_TRIED: usize = 3;

/// One station radio-browser lists. Its addresses never show in
/// `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct DirectoryStation {
    /// radio-browser's stable id for the station.
    pub stationuuid: String,
    pub name: String,
    /// The stream: `url_resolved`, else `url`; `None` when neither is
    /// an http(s) address.
    pub url: Option<String>,
    /// The station's icon, when it is an http(s) address.
    pub favicon: Option<String>,
    pub tags: Vec<String>,
    pub countrycode: Option<String>,
    pub language: Option<String>,
    /// As radio-browser's last check recorded it (`MP3`, `AAC`, `AAC+`,
    /// `OGG`, `FLAC`…).
    pub codec: Option<String>,
    /// kbps, as its last check recorded it; `None` for 0.
    pub bitrate: Option<i64>,
    pub hls: bool,
    pub last_check_ok: bool,
    pub votes: i64,
    pub clickcount: i64,
}

impl std::fmt::Debug for DirectoryStation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectoryStation")
            .field("stationuuid", &self.stationuuid)
            .field("name", &self.name)
            .field("url", &self.url.as_ref().map(|_| "<redacted>"))
            .field("favicon", &self.favicon.as_ref().map(|_| "<redacted>"))
            .field("codec", &self.codec)
            .finish_non_exhaustive()
    }
}

impl DirectoryStation {
    /// Whether the web player can play the station, as far as the
    /// directory knows: AAC, MP3, HLS, or what is converted for it
    /// (D151). The runner reads the real codecs when it plays.
    pub fn playable(&self) -> bool {
        self.hls
            || self.codec.as_deref().is_some_and(|c| {
                matches!(
                    c.trim().to_ascii_uppercase().as_str(),
                    "MP3" | "AAC" | "AAC+" | "AACP" | "HE-AAC" | "OPUS" | "OGG" | "FLAC"
                )
            })
    }

    /// The identity key a station added from the directory takes
    /// (D43 (b), LTV10).
    pub fn identity_key(&self) -> String {
        format!("radio-browser:{}", self.stationuuid)
    }
}

/// Why a radio-browser request failed: fixed words, never the query.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DirectoryError {
    #[error("radio-browser.info couldn't be reached: {0}")]
    Request(&'static str),
    #[error("radio-browser.info answered HTTP {0}")]
    Status(u16),
    #[error("radio-browser.info sent an answer larger than {} MB", MAX_ANSWER_BYTES / (1024 * 1024))]
    TooLarge,
    #[error("radio-browser.info sent an answer Parlour can't read")]
    Unreadable,
}

/// A search query, checked: white space folded, not empty, at most
/// [`MAX_QUERY_CHARS`], and not a web address (a station's own address
/// is added by address). A refusal never repeats the query.
pub fn check_query(raw: &str) -> Result<String, String> {
    let query = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.is_empty() {
        return Err("Enter a station's name to search for.".into());
    }
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(format!("A search is at most {MAX_QUERY_CHARS} characters."));
    }
    let lower = query.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.contains("://") {
        return Err(
            "That looks like a stream's address, so it wasn't sent to radio-browser.info. Add \
             it under \u{201c}Add a station by its address\u{201d} instead."
                .into(),
        );
    }
    Ok(query)
}

/// A country to search in: two letters, upper-cased; blank is any.
pub fn check_country(raw: Option<&str>) -> Result<Option<String>, String> {
    let c = raw.map(str::trim).unwrap_or("");
    if c.is_empty() {
        return Ok(None);
    }
    if c.len() == 2 && c.chars().all(|ch| ch.is_ascii_alphabetic()) {
        Ok(Some(c.to_ascii_uppercase()))
    } else {
        Err("A country is two letters, such as US, CA or GB.".into())
    }
}

/// A tag to search for: folded; blank is any.
pub fn check_tag(raw: Option<&str>) -> Result<Option<String>, String> {
    let t = raw
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if t.is_empty() {
        return Ok(None);
    }
    if t.chars().count() > MAX_TAG_CHARS {
        return Err(format!("A tag is at most {MAX_TAG_CHARS} characters."));
    }
    Ok(Some(t.to_lowercase()))
}

/// Whether `raw` is a station's uuid as radio-browser writes them.
pub fn check_uuid(raw: &str) -> Option<String> {
    uuid::Uuid::parse_str(raw.trim())
        .ok()
        .map(|u| u.hyphenated().to_string())
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
}

fn number(v: &Value, key: &str) -> i64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

fn http_address(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| crate::livetv_channels::is_fetchable(s))
        .map(str::to_string)
}

/// Read a station list (`/json/stations/search`,
/// `/json/stations/byuuid/…`). An entry with no uuid or no name is
/// skipped.
pub fn parse_stations(bytes: &[u8]) -> Result<Vec<DirectoryStation>, DirectoryError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| DirectoryError::Unreadable)?;
    let list = value.as_array().ok_or(DirectoryError::Unreadable)?;
    Ok(list
        .iter()
        .filter_map(|v| {
            let stationuuid = text(v, "stationuuid").and_then(|u| check_uuid(&u))?;
            let name: String = text(v, "name")?.chars().take(200).collect();
            let tags = text(v, "tags")
                .map(|t| {
                    let mut out: Vec<String> = Vec::new();
                    for tag in t.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                        let tag = tag.to_lowercase();
                        if !out.contains(&tag) && out.len() < 10 {
                            out.push(tag);
                        }
                    }
                    out
                })
                .unwrap_or_default();
            Some(DirectoryStation {
                stationuuid,
                name,
                url: http_address(v, "url_resolved").or_else(|| http_address(v, "url")),
                favicon: http_address(v, "favicon"),
                tags,
                countrycode: text(v, "countrycode")
                    .filter(|c| c.len() == 2)
                    .map(|c| c.to_ascii_uppercase()),
                language: text(v, "language"),
                codec: text(v, "codec"),
                bitrate: Some(number(v, "bitrate")).filter(|b| *b > 0),
                hls: number(v, "hls") == 1,
                last_check_ok: number(v, "lastcheckok") == 1,
                votes: number(v, "votes"),
                clickcount: number(v, "clickcount"),
            })
        })
        .collect())
}

/// Read `/json/servers` into bases (`https://<name>`), each once: only
/// names made of letters, digits, dots and hyphens are kept.
pub fn parse_servers(bytes: &[u8]) -> Vec<String> {
    let Ok(Value::Array(list)) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for v in &list {
        let Some(name) = text(v, "name") else {
            continue;
        };
        let name = name.to_ascii_lowercase();
        let ok = name.contains('.')
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        let base = format!("https://{name}");
        if ok && !out.contains(&base) {
            out.push(base);
        }
    }
    out
}

/// A random order for `items` (uuid v4's randomness; no `rand` needed).
fn shuffled(mut items: Vec<String>) -> Vec<String> {
    for i in (1..items.len()).rev() {
        let r = u128::from_le_bytes(*uuid::Uuid::new_v4().as_bytes());
        let j = (r % (i as u128 + 1)) as usize;
        items.swap(i, j);
    }
    items
}

/// The server list, and when it was read.
type ServerList = Arc<Mutex<Option<(Instant, Vec<String>)>>>;

/// radio-browser.info's client: which servers to ask, and the requests.
/// Cheap to clone: the server list is shared.
#[derive(Clone)]
pub struct RadioBrowser {
    pinned: Option<String>,
    servers: ServerList,
}

impl RadioBrowser {
    /// `pinned` is one base every request goes to (tests, or an admin
    /// who wants one mirror); `None` finds the servers.
    pub fn new(pinned: Option<String>) -> Self {
        Self {
            pinned: pinned
                .map(|b| b.trim().trim_end_matches('/').to_string())
                .filter(|b| !b.is_empty()),
            servers: Arc::new(Mutex::new(None)),
        }
    }

    /// The bases one request tries, in order.
    async fn bases(&self, http: &reqwest::Client) -> Vec<String> {
        if let Some(base) = &self.pinned {
            return vec![base.clone()];
        }
        let cached = self
            .servers
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(at, list)| at.elapsed() < SERVER_LIST_TTL && !list.is_empty())
            .map(|(_, list)| list.clone());
        let list = match cached {
            Some(list) => list,
            None => {
                let url = format!("{RADIO_BROWSER_LOOKUP}/json/servers");
                let list = match get_json(http, &url).await {
                    Ok(bytes) => parse_servers(&bytes),
                    Err(_) => Vec::new(),
                };
                if !list.is_empty() {
                    *self.servers.lock().unwrap() = Some((Instant::now(), list.clone()));
                }
                list
            }
        };
        if list.is_empty() {
            return vec![RADIO_BROWSER_LOOKUP.to_string()];
        }
        shuffled(list).into_iter().take(SERVERS_TRIED).collect()
    }

    /// GET `path` (with `query`) from each base in turn until one
    /// answers 200; the last failure otherwise.
    async fn get(
        &self,
        http: &reqwest::Client,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Vec<u8>, DirectoryError> {
        let mut last = DirectoryError::Request("no server to ask");
        for base in self.bases(http).await {
            let mut url = match reqwest::Url::parse(&format!("{base}{path}")) {
                Ok(url) => url,
                Err(_) => continue,
            };
            if !query.is_empty() {
                url.query_pairs_mut()
                    .extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
            }
            match get_json(http, url.as_str()).await {
                Ok(bytes) => return Ok(bytes),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Search by name (contains), country code and tag: working stations
    /// only, the most clicked first.
    pub async fn search(
        &self,
        http: &reqwest::Client,
        query: &str,
        country: Option<&str>,
        tag: Option<&str>,
    ) -> Result<Vec<DirectoryStation>, DirectoryError> {
        let mut params: Vec<(&str, String)> = vec![
            ("name", query.to_string()),
            ("hidebroken", "true".into()),
            ("order", "clickcount".into()),
            ("reverse", "true".into()),
            ("limit", SEARCH_LIMIT.to_string()),
        ];
        if let Some(c) = country {
            params.push(("countrycode", c.to_string()));
        }
        if let Some(t) = tag {
            params.push(("tag", t.to_string()));
        }
        let bytes = self.get(http, "/json/stations/search", &params).await?;
        let mut stations = parse_stations(&bytes)?;
        stations.truncate(SEARCH_LIMIT);
        Ok(stations)
    }

    /// One station by its uuid (already checked); `None` when
    /// radio-browser doesn't list it.
    pub async fn station(
        &self,
        http: &reqwest::Client,
        uuid: &str,
    ) -> Result<Option<DirectoryStation>, DirectoryError> {
        let bytes = self
            .get(http, &format!("/json/stations/byuuid/{uuid}"), &[])
            .await?;
        Ok(parse_stations(&bytes)?
            .into_iter()
            .find(|s| s.stationuuid == uuid))
    }

    /// Count a click for the station, as the docs ask each time a user
    /// starts a stream. The answer is read for nothing; a failure is
    /// only logged, by the station's uuid.
    pub async fn click(&self, http: &reqwest::Client, uuid: &str) {
        if let Err(e) = self.get(http, &format!("/json/url/{uuid}"), &[]).await {
            tracing::info!(stationuuid = uuid, error = %e, "radio-browser click not counted");
        }
    }
}

/// One GET with Parlour's User-Agent, a timeout and a size cap; the
/// body of a 200.
async fn get_json(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, DirectoryError> {
    use reqwest::header::{ACCEPT, CONTENT_LENGTH, USER_AGENT};
    let request_error = |e: reqwest::Error| {
        DirectoryError::Request(if e.is_timeout() {
            "it took too long"
        } else if e.is_connect() {
            "could not connect"
        } else {
            "the request failed"
        })
    };
    let fetch = async {
        let mut res = http
            .get(url)
            .header(USER_AGENT, parlour_metadata::books::user_agent())
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(request_error)?;
        let status = res.status().as_u16();
        if status != 200 {
            return Err(DirectoryError::Status(status));
        }
        let declared = res
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<usize>().ok());
        if declared.is_some_and(|n| n > MAX_ANSWER_BYTES) {
            return Err(DirectoryError::TooLarge);
        }
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(request_error)? {
            if bytes.len() + chunk.len() > MAX_ANSWER_BYTES {
                return Err(DirectoryError::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    };
    tokio::time::timeout(REQUEST_TIMEOUT, fetch)
        .await
        .unwrap_or(Err(DirectoryError::Request("it took too long")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = include_str!("../tests/fixtures/radio/stations.json");

    /// A stream of `audio` with a metadata block after every `metaint`
    /// bytes, as an Icecast server sends it; `titles` are the blocks'
    /// contents in turn (`None` is an empty block).
    fn icy_body(audio: &[u8], metaint: usize, titles: &[Option<&[u8]>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut titles = titles.iter();
        for chunk in audio.chunks(metaint) {
            out.extend_from_slice(chunk);
            if chunk.len() == metaint {
                match titles.next().copied().flatten() {
                    None => out.push(0),
                    Some(text) => {
                        let blocks = text.len().div_ceil(16);
                        out.push(blocks as u8);
                        let mut padded = text.to_vec();
                        padded.resize(blocks * 16, 0);
                        out.extend_from_slice(&padded);
                    }
                }
            }
        }
        out
    }

    #[test]
    fn icy_blocks_are_taken_out_in_pieces_of_any_size() {
        let audio: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let body = icy_body(
            &audio,
            1000,
            &[
                Some(b"StreamTitle='Harbour Band - First Light';StreamUrl='';"),
                None,
                Some(b"StreamTitle='It''s Late';"),
                Some(b"StreamUrl='x';"),
                Some(b"StreamTitle='';"),
            ],
        );
        for piece in [1usize, 7, 999, 1000, 1001, 4096, body.len()] {
            let mut demux = IcyDemux::from_header(Some(" 1000 ")).unwrap();
            let mut out = Vec::new();
            let mut titles = Vec::new();
            for chunk in body.chunks(piece) {
                if let Some(t) = demux.feed(chunk, &mut out) {
                    titles.push(t);
                }
            }
            assert_eq!(out, audio, "audio intact with pieces of {piece}");
            if piece == 1 {
                assert_eq!(
                    titles,
                    vec![
                        "Harbour Band - First Light".to_string(),
                        "It''s Late".to_string(),
                        String::new(),
                    ]
                );
            }
            // The last title seen is the cleared one, whatever the pieces.
            assert_eq!(titles.last().map(String::as_str), Some(""));
        }
    }

    #[test]
    fn metaint_headers_that_arent_usable_mean_no_metadata() {
        assert!(IcyDemux::from_header(None).is_none());
        assert!(IcyDemux::from_header(Some("0")).is_none());
        assert!(IcyDemux::from_header(Some("abc")).is_none());
        assert!(IcyDemux::from_header(Some("-16")).is_none());
        assert!(IcyDemux::from_header(Some(&(MAX_METAINT + 1).to_string())).is_none());
        assert!(IcyDemux::from_header(Some("16000")).is_some());
    }

    #[test]
    fn stream_titles_are_read_and_cleaned() {
        assert_eq!(
            stream_title(b"StreamTitle='Caf\xe9 del Mar - Night';\0\0\0").as_deref(),
            Some("Caf\u{e9} del Mar - Night"),
            "Latin-1"
        );
        assert_eq!(
            stream_title("StreamTitle='Caf\u{e9} \u{2014} Live';".as_bytes()).as_deref(),
            Some("Caf\u{e9} \u{2014} Live"),
            "UTF-8"
        );
        assert_eq!(
            stream_title(b"StreamTitle='Rock 'n' Roll';StreamUrl='http://x.example.test/';")
                .as_deref(),
            Some("Rock 'n' Roll"),
            "an apostrophe in the title"
        );
        assert_eq!(
            stream_title(b"StreamTitle='No end'").as_deref(),
            Some("No end"),
            "no closing semicolon"
        );
        assert_eq!(
            stream_title(b"StreamTitle='  two\tlines\r\nhere  ';").as_deref(),
            Some("two lines here")
        );
        assert_eq!(stream_title(b"StreamTitle='';").as_deref(), Some(""));
        assert_eq!(stream_title(b"StreamUrl='x';"), None);
        assert_eq!(stream_title(b""), None);
        let long = format!("StreamTitle='{}';", "a".repeat(1000));
        assert_eq!(
            stream_title(long.as_bytes()).unwrap().chars().count(),
            MAX_TITLE_CHARS
        );
    }

    #[test]
    fn a_stations_answer_is_told_by_its_type_and_first_bytes() {
        use StationStream::*;
        let mp3 = b"\xff\xfb\x90\x64\x00\x00";
        assert_eq!(classify_station(Some("audio/mpeg"), mp3), Ok(Stream));
        assert_eq!(
            classify_station(Some("audio/aacp"), b"\xff\xf1\x50\x80"),
            Ok(Stream)
        );
        assert_eq!(classify_station(None, b"OggS\0\x02"), Ok(Stream));
        assert_eq!(
            classify_station(
                Some("application/vnd.apple.mpegurl"),
                b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=64000\nchunks.m3u8\n"
            ),
            Ok(Hls)
        );
        assert_eq!(
            classify_station(
                Some("audio/x-mpegurl"),
                b"\xEF\xBB\xBF#EXTM3U\n#EXTINF:-1,Jazz\nhttp://a.example.test/\n"
            ),
            Err(ProbeError::PlaylistFile)
        );
        assert_eq!(
            classify_station(Some("audio/x-mpegurl"), b"http://a.example.test/stream\n"),
            Err(ProbeError::PlaylistFile)
        );
        assert_eq!(
            classify_station(
                Some("audio/x-scpls"),
                b"[playlist]\nFile1=http://a.example.test/\n"
            ),
            Err(ProbeError::PlaylistFile)
        );
        assert_eq!(
            classify_station(None, b"[Playlist]\nNumberOfEntries=1\n"),
            Err(ProbeError::PlaylistFile)
        );
        assert_eq!(
            classify_station(Some("text/html; charset=utf-8"), b"<!DOCTYPE html><html>"),
            Err(ProbeError::Html)
        );
        assert_eq!(
            classify_station(None, b"  <html><body>"),
            Err(ProbeError::Html)
        );
        assert_eq!(classify_station(None, b"  \n "), Err(ProbeError::Empty));
        for e in [
            ProbeError::NotHttp,
            ProbeError::Unreachable,
            ProbeError::Timeout,
            ProbeError::Status(404),
            ProbeError::Empty,
            ProbeError::Html,
            ProbeError::PlaylistFile,
        ] {
            assert!(!e.to_string().contains("example.test"));
        }
    }

    #[test]
    fn directory_stations_are_read_with_their_addresses_kept_out_of_debug() {
        let stations = parse_stations(ANSWER.as_bytes()).unwrap();
        // The entry with no uuid and the one with no name are skipped.
        assert_eq!(stations.len(), 4);
        let first = &stations[0];
        assert_eq!(first.stationuuid, "6f1c2d3e-0000-4000-8000-000000000001");
        assert_eq!(first.name, "Harbour FM");
        // url_resolved wins over url.
        assert_eq!(
            first.url.as_deref(),
            Some("http://stream.harbour.example.test:8000/live.mp3")
        );
        assert_eq!(
            first.favicon.as_deref(),
            Some("https://harbour.example.test/icon.png")
        );
        assert_eq!(first.tags, vec!["news", "talk"]);
        assert_eq!(first.countrycode.as_deref(), Some("CA"));
        assert_eq!(first.bitrate, Some(128));
        assert!(first.playable() && first.last_check_ok && !first.hls);
        assert_eq!(
            first.identity_key(),
            "radio-browser:6f1c2d3e-0000-4000-8000-000000000001"
        );
        // No url_resolved: url; a non-http favicon is dropped; HLS plays.
        let second = &stations[1];
        assert_eq!(
            second.url.as_deref(),
            Some("https://hls.example.test/jazz/master.m3u8")
        );
        assert_eq!(second.favicon, None);
        assert!(second.hls && second.playable());
        assert_eq!(second.bitrate, None);
        // Ogg is converted (D151); an ftp stream has no url.
        assert!(stations[2].playable());
        assert_eq!(stations[3].url, None);
        let shown = format!("{stations:?}");
        assert!(!shown.contains("example.test"), "{shown}");
        assert!(parse_stations(b"{\"error\":1}").is_err());
        assert!(parse_stations(b"<html>").is_err());
    }

    #[test]
    fn server_lists_and_inputs_are_checked() {
        let servers = br#"[{"ip":"1.2.3.4","name":"de1.api.radio-browser.info"},
            {"ip":"::1","name":"DE1.api.radio-browser.info"},
            {"ip":"5.6.7.8","name":"nl1.api.radio-browser.info"},
            {"ip":"9.9.9.9","name":"bad/name"}, {"ip":"9.9.9.8"}]"#;
        assert_eq!(
            parse_servers(servers),
            vec![
                "https://de1.api.radio-browser.info".to_string(),
                "https://nl1.api.radio-browser.info".to_string()
            ]
        );
        assert!(parse_servers(b"nope").is_empty());
        let mixed = shuffled(vec!["a".into(), "b".into(), "c".into()]);
        assert_eq!(mixed.len(), 3);
        assert_eq!(check_query("  jazz   fm ").unwrap(), "jazz fm");
        assert!(check_query("").is_err());
        let err = check_query("http://stream.example.test/live?token=fake-feed-token").unwrap_err();
        assert!(!err.contains("fake-feed-token"), "{err}");
        assert!(check_query(&"a".repeat(MAX_QUERY_CHARS + 1)).is_err());
        assert_eq!(check_country(Some(" ca ")).unwrap().as_deref(), Some("CA"));
        assert_eq!(check_country(Some("")).unwrap(), None);
        assert!(check_country(Some("CAN")).is_err());
        assert_eq!(check_tag(Some(" Jazz ")).unwrap().as_deref(), Some("jazz"));
        assert_eq!(check_tag(None).unwrap(), None);
        assert_eq!(
            check_uuid(" 6F1C2D3E-0000-4000-8000-000000000001 ").as_deref(),
            Some("6f1c2d3e-0000-4000-8000-000000000001")
        );
        assert_eq!(check_uuid("../json/servers"), None);
        assert_eq!(
            RadioBrowser::new(Some(" http://127.0.0.1:9/ ".into()))
                .pinned
                .as_deref(),
            Some("http://127.0.0.1:9")
        );
        assert_eq!(RadioBrowser::new(Some("  ".into())).pinned, None);
    }
}

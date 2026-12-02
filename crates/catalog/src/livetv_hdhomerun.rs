//! HDHomeRun tuners as a Live TV source (LTV8, D42). A tuner is added
//! by its address, never discovered: there is no UDP broadcast and
//! nothing is auto-enabled (TODO Phase 13, reading 7). Parlour reads
//! two documents from it over HTTP:
//!
//! - **`discover.json`** at the tuner's base address: `DeviceID`,
//!   `TunerCount` and `LineupURL`. `TunerCount` becomes the source's
//!   `max_streams` (LTV6 reading 6), on add and on every refresh.
//!   `DeviceAuth` (it rotates, reading 8) is never read or kept.
//! - **`lineup.json`** at `LineupURL` (else `<base>/lineup.json`): a
//!   JSON array, one object per channel, with `GuideNumber`,
//!   `GuideName`, `URL` and `Tags`, a comma-separated list in which
//!   `drm` means the channel needs end-to-end copy protection and
//!   `favorite` that the tuner's owner marked it. Older firmware's
//!   `DRM: 1` / `Favorite: 1` read the same. Streams come from each
//!   entry's `URL` (`http://<tuner>:5004/auto/v<GuideNumber>`,
//!   MPEG-TS); LTV6's runner opens them like any other stream.
//!
//! The lineup is read into LTV2's shape ([`M3uPlaylist`]) so LTV3's
//! refresh applies it unchanged: the same guard, matching, `all` /
//! `chosen` modes and "removed means unavailable" (D43). How an entry
//! maps:
//! - the identity key (D43 (b)) is `guide-number:<GuideNumber>` (a
//!   tuner's channels have no `tvg-id`, and the number is what the
//!   tuner itself keys on), else the name within no group; the URL is
//!   LTV3's second match, as for a playlist;
//! - `tvg_chno` is the `GuideNumber` as listed, so a channel is
//!   numbered `5.1` when that is free (LTV3 reading 5);
//! - `tvg_name` and the name are `GuideName` (else the number); no
//!   group, no logo, no `tvg-id`: the guide matches by name (LTV5);
//! - `drm` and `favorite` come from the tags.
//!
//! The same tolerances as LTV2: a URL must be `http` or `https` with a
//! host, an entry needs a name or a number, and what is dropped is
//! counted, never quoted. An array with no kept entry is LTV3's empty
//! fetch (a failure that changes nothing); anything that isn't a JSON
//! array is [`TunerError::NotLineup`].
//!
//! The address (TODO Phase 13, reading 5): an IP address or host name
//! (`192.168.1.50`, `hdhomerun.local:8080`), or a full `http`/`https`
//! base such as an HDHomeRun-emulation link (Dispatcharr's HDHR link,
//! `http://dispatcharr:9191/hdhr/`). [`tuner_base`] keeps it as a base
//! URL ending in `/`. It may carry credentials, so no error here quotes
//! it, or anything the tuner sent.

use serde_json::Value;

use crate::livetv_m3u::{M3uEntry, M3uPlaylist, M3uSkipped};
use crate::livetv_refresh::{fetch_capped, FetchError, FetchLimits};
use crate::podcasts::Fetched;

/// The most tuners believed: anything above is a garbled answer.
pub const MAX_TUNERS: i32 = 64;
/// The longest `DeviceID` kept.
const MAX_DEVICE_ID: usize = 64;
/// `discover.json` is a few hundred bytes.
const DISCOVER_LIMITS: FetchLimits = FetchLimits {
    accept: "application/json, */*;q=0.5",
    max_bytes: 64 * 1024,
    timeout: std::time::Duration::from_secs(10),
};
/// A lineup is a few hundred bytes a channel.
pub const LINEUP_LIMITS: FetchLimits = FetchLimits {
    accept: "application/json, */*;q=0.5",
    max_bytes: 8 * 1024 * 1024,
    timeout: std::time::Duration::from_secs(30),
};
/// The failure an empty lineup records (LTV3 reading 8's rule).
pub const EMPTY_LINEUP: &str =
    "the tuner's lineup lists no channels (run a channel scan on the tuner); nothing was changed";

/// Why a tuner couldn't be read. Fixed sentences: never the address,
/// never the tuner's own text.
#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum TunerError {
    #[error("the tuner's address must be an IP address, a host name, or an http address")]
    Address,
    #[error("the source's User-Agent can't be sent as a header")]
    UserAgent,
    #[error("the tuner didn't answer: {0}")]
    Unreachable(&'static str),
    #[error("the tuner's {0} answered HTTP {1}")]
    Status(&'static str, u16),
    #[error("the address doesn't answer as an HDHomeRun: its discover.json can't be read")]
    NotTuner,
    #[error("the tuner's lineup can't be read")]
    NotLineup,
    #[error("the tuner's {0} is too large")]
    TooLarge(&'static str),
}

impl TunerError {
    /// A fetch error, for `what` (`discover.json` or `lineup`).
    fn from_fetch(e: FetchError, what: &'static str) -> TunerError {
        match e {
            FetchError::Address => TunerError::Address,
            FetchError::UserAgent => TunerError::UserAgent,
            FetchError::Request(kind) => TunerError::Unreachable(kind),
            FetchError::Status(n) => TunerError::Status(what, n),
            FetchError::TooLarge => TunerError::TooLarge(what),
            FetchError::Gzip | FetchError::Encoding if what == "lineup" => TunerError::NotLineup,
            FetchError::Gzip | FetchError::Encoding => TunerError::NotTuner,
        }
    }
}

/// An admin's tuner address as a base URL ending in `/`: a bare IP
/// address or host name (with an optional port) gets `http://`; a full
/// address must be `http` or `https` with a host and no query; a
/// trailing `discover.json` is taken off. `None` when it is none of
/// those.
pub fn tuner_base(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(char::is_whitespace) {
        return None;
    }
    let full = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("http://{raw}")
    };
    let mut url = reqwest::Url::parse(&full).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    if url.query().is_some() {
        return None;
    }
    url.set_fragment(None);
    let mut path = url.path().to_string();
    if path.to_ascii_lowercase().ends_with("discover.json") {
        path.truncate(path.len() - "discover.json".len());
    }
    if !path.ends_with('/') {
        path.push('/');
    }
    url.set_path(&path);
    Some(url.to_string())
}

/// `<base>discover.json`.
pub fn discover_url(base: &str) -> Option<String> {
    let base = reqwest::Url::parse(base).ok()?;
    base.join("discover.json").ok().map(String::from)
}

/// What a tuner's `discover.json` says.
#[derive(Clone, PartialEq, Eq)]
pub struct Discover {
    pub device_id: Option<String>,
    pub tuner_count: i32,
    /// `LineupURL`, when it is an http(s) address (secret-bearing, as
    /// the tuner's own address is).
    pub lineup_url: Option<String>,
}

impl std::fmt::Debug for Discover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Discover")
            .field("device_id", &self.device_id)
            .field("tuner_count", &self.tuner_count)
            .field(
                "lineup_url",
                &self.lineup_url.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// A JSON value as text: a string, or a number as written (`GuideNumber`
/// and `TunerCount` come either way).
fn text_of(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A JSON 1 / true / "1".
fn flag_of(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().is_some_and(|n| n != 0),
        Some(Value::String(s)) => s.trim() == "1" || s.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// Read `discover.json`. It must be a JSON object with a `TunerCount`
/// from 1 to [`MAX_TUNERS`]; that is what makes the address a tuner.
pub fn parse_discover(bytes: &[u8]) -> Result<Discover, TunerError> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| TunerError::NotTuner)?;
    let obj = v.as_object().ok_or(TunerError::NotTuner)?;
    let tuner_count = text_of(obj.get("TunerCount"))
        .and_then(|t| t.parse::<i32>().ok())
        .filter(|n| (1..=MAX_TUNERS).contains(n))
        .ok_or(TunerError::NotTuner)?;
    let device_id = text_of(obj.get("DeviceID"))
        .filter(|d| d.len() <= MAX_DEVICE_ID && d.chars().all(|c| c.is_ascii_graphic()));
    let lineup_url =
        text_of(obj.get("LineupURL")).filter(|u| crate::livetv_channels::is_fetchable(u));
    Ok(Discover {
        device_id,
        tuner_count,
        lineup_url,
    })
}

/// Where the lineup is: `LineupURL`, else `<base>lineup.json`.
pub fn lineup_url(base: &str, discover: &Discover) -> Option<String> {
    if let Some(u) = &discover.lineup_url {
        return Some(u.clone());
    }
    let base = reqwest::Url::parse(base).ok()?;
    base.join("lineup.json").ok().map(String::from)
}

/// The identity key of a lineup entry (D43 (b), LTV8): its number,
/// else its name.
pub fn tuner_identity_key(guide_number: Option<&str>, name: &str) -> String {
    match guide_number {
        Some(n) => format!("guide-number:{n}"),
        None => crate::livetv_m3u::identity_key(None, None, name),
    }
}

/// Does a `Tags` value (a comma-separated string, or a list) hold `tag`?
fn has_tag(tags: Option<&Value>, tag: &str) -> bool {
    let matches = |s: &str| s.split(',').any(|t| t.trim().eq_ignore_ascii_case(tag));
    match tags {
        Some(Value::String(s)) => matches(s),
        Some(Value::Array(items)) => items.iter().any(|i| i.as_str().is_some_and(matches)),
        _ => false,
    }
}

/// Read `lineup.json` into LTV2's shape. Not a JSON array is
/// [`TunerError::NotLineup`]; an array whose entries were all dropped
/// is an empty playlist (LTV3's guard makes it a failure).
pub fn parse_lineup(bytes: &[u8]) -> Result<M3uPlaylist, TunerError> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| TunerError::NotLineup)?;
    let items = v.as_array().ok_or(TunerError::NotLineup)?;
    let mut entries = Vec::new();
    let mut skipped = M3uSkipped::default();
    for item in items {
        let Some(obj) = item.as_object() else {
            skipped.unnamed += 1;
            continue;
        };
        let number = text_of(obj.get("GuideNumber"));
        let guide_name = text_of(obj.get("GuideName"));
        let Some(name) = guide_name.clone().or_else(|| number.clone()) else {
            skipped.unnamed += 1;
            continue;
        };
        let Some(url) = text_of(obj.get("URL")) else {
            skipped.no_url += 1;
            continue;
        };
        if !crate::livetv_channels::is_fetchable(&url) {
            skipped.not_http += 1;
            continue;
        }
        let tags = obj.get("Tags");
        let position = i32::try_from(entries.len()).unwrap_or(i32::MAX);
        entries.push(M3uEntry {
            identity_key: tuner_identity_key(number.as_deref(), &name),
            tvg_id: None,
            tvg_name: guide_name,
            tvg_chno: number,
            tvg_logo: None,
            group_title: None,
            name,
            url,
            user_agent: None,
            referrer: None,
            duration: None,
            position,
            drm: has_tag(tags, "drm") || flag_of(obj.get("DRM")),
            favorite: has_tag(tags, "favorite") || flag_of(obj.get("Favorite")),
        });
    }
    Ok(M3uPlaylist {
        guide_urls: Vec::new(),
        entries,
        skipped,
    })
}

/// Read a tuner's `discover.json` (no validators: it is tiny and says
/// how many tuners there are now).
pub async fn probe(
    http: &reqwest::Client,
    base: &str,
    user_agent: Option<&str>,
) -> Result<Discover, TunerError> {
    let url = discover_url(base).ok_or(TunerError::Address)?;
    match fetch_capped(http, &url, user_agent, None, None, DISCOVER_LIMITS).await {
        Err(e) => Err(TunerError::from_fetch(e, "discover.json")),
        // No validators were sent, so a 304 is a confused answer.
        Ok(Fetched::NotModified) => Err(TunerError::NotTuner),
        Ok(Fetched::Body { bytes, .. }) => parse_discover(&bytes),
    }
}

/// GET the lineup, conditionally, as LTV3 fetches a playlist.
pub async fn fetch_lineup(
    http: &reqwest::Client,
    url: &str,
    user_agent: Option<&str>,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> Result<Fetched, TunerError> {
    fetch_capped(http, url, user_agent, etag, last_modified, LINEUP_LIMITS)
        .await
        .map_err(|e| TunerError::from_fetch(e, "lineup"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISCOVER: &[u8] = include_bytes!("../tests/fixtures/livetv/hdhomerun-discover.json");
    const LINEUP: &[u8] = include_bytes!("../tests/fixtures/livetv/hdhomerun-lineup.json");

    #[test]
    fn an_address_becomes_a_base_url() {
        for (raw, base) in [
            ("192.168.1.50", "http://192.168.1.50/"),
            (" hdhomerun.local:8080 ", "http://hdhomerun.local:8080/"),
            ("HDHR-1040ABCD.local:80", "http://hdhr-1040abcd.local/"),
            (
                "http://dispatcharr:9191/hdhr",
                "http://dispatcharr:9191/hdhr/",
            ),
            (
                "https://tv.example.test/hdhr/",
                "https://tv.example.test/hdhr/",
            ),
            (
                "http://tv.example.test/hdhr/discover.json",
                "http://tv.example.test/hdhr/",
            ),
            ("http://192.168.1.50/#x", "http://192.168.1.50/"),
            ("[fe80::1]:5004", "http://[fe80::1]:5004/"),
        ] {
            assert_eq!(tuner_base(raw).as_deref(), Some(base), "{raw}");
        }
        for raw in [
            "",
            "   ",
            "udp://239.0.0.1:1234",
            "rtsp://192.168.1.50/",
            "http://",
            "http://tv.example.test/hdhr?token=x",
            "two words",
        ] {
            assert_eq!(tuner_base(raw), None, "{raw:?}");
        }
        assert_eq!(
            discover_url("http://dispatcharr:9191/hdhr/").as_deref(),
            Some("http://dispatcharr:9191/hdhr/discover.json")
        );
    }

    #[test]
    fn discover_gives_the_tuner_count_and_the_lineup() {
        let d = parse_discover(DISCOVER).unwrap();
        assert_eq!(d.device_id.as_deref(), Some("1040ABCD"));
        assert_eq!(d.tuner_count, 3);
        assert_eq!(
            d.lineup_url.as_deref(),
            Some("http://192.168.1.50/lineup.json")
        );
        // DeviceAuth is never kept, and Debug hides the lineup address.
        assert!(!format!("{d:?}").contains("192.168"));
        // A number as text reads; a missing LineupURL falls back.
        let d = parse_discover(br#"{"TunerCount":"2","DeviceID":"X1"}"#).unwrap();
        assert_eq!((d.tuner_count, d.lineup_url.clone()), (2, None));
        assert_eq!(
            lineup_url("http://tv.example.test/hdhr/", &d).as_deref(),
            Some("http://tv.example.test/hdhr/lineup.json")
        );
        // What isn't a tuner.
        for body in [
            &b"<html>router login</html>"[..],
            b"[]",
            b"{}",
            br#"{"TunerCount":0}"#,
            br#"{"TunerCount":500}"#,
            br#"{"TunerCount":"two"}"#,
        ] {
            assert_eq!(parse_discover(body), Err(TunerError::NotTuner));
        }
    }

    #[test]
    fn the_lineup_reads_as_streams_with_drm_and_favourites() {
        let p = parse_lineup(LINEUP).unwrap();
        let names: Vec<_> = p.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            ["KHBR-HD", "KHBR-SD", "Lighthouse", "Premium Movies", "9.1"]
        );
        let first = &p.entries[0];
        assert_eq!(first.identity_key, "guide-number:5.1");
        assert_eq!(first.tvg_chno.as_deref(), Some("5.1"));
        assert_eq!(first.tvg_name.as_deref(), Some("KHBR-HD"));
        assert_eq!(first.url, "http://192.168.1.50:5004/auto/v5.1");
        assert_eq!(
            (first.tvg_id.clone(), first.group_title.clone()),
            (None, None)
        );
        assert!(first.favorite && !first.drm);
        // Tags in any case and spacing; the old DRM / Favorite fields.
        let premium = &p.entries[3];
        assert!(premium.drm && !premium.favorite);
        assert!(p.entries[2].drm, "DRM: 1 reads as drm");
        assert!(p.entries[1].favorite, "Favorite: 1 reads as a favourite");
        // A number with no name is named by its number.
        assert_eq!(p.entries[4].identity_key, "guide-number:9.1");
        assert_eq!(p.entries[4].tvg_name, None);
        // Dense positions; dropped entries counted, never quoted.
        let positions: Vec<_> = p.entries.iter().map(|e| e.position).collect();
        assert_eq!(positions, [0, 1, 2, 3, 4]);
        assert_eq!(
            p.skipped,
            M3uSkipped {
                not_http: 1,
                unnamed: 2,
                no_url: 1
            }
        );
        // An entry with no number keys on its name.
        assert_eq!(
            tuner_identity_key(None, "Lighthouse"),
            crate::livetv_m3u::identity_key(None, None, "Lighthouse")
        );
    }

    #[test]
    fn what_isnt_a_lineup_and_an_empty_one() {
        for body in [&b"{}"[..], b"<html/>", b"", br#"{"GuideNumber":"5.1"}"#] {
            assert_eq!(parse_lineup(body).err(), Some(TunerError::NotLineup));
        }
        // An empty array (no channel scan yet) is an empty playlist:
        // LTV3's guard counts it as a failure that changes nothing.
        assert!(parse_lineup(b"[]").unwrap().entries.is_empty());
        let only_bad = br#"[{"GuideNumber":"1","URL":"udp://239.0.0.1:1"}]"#;
        assert!(parse_lineup(only_bad).unwrap().entries.is_empty());
    }

    #[test]
    fn errors_never_quote_the_address() {
        for e in [
            TunerError::Address,
            TunerError::UserAgent,
            TunerError::Unreachable("could not connect"),
            TunerError::Status("discover.json", 404),
            TunerError::NotTuner,
            TunerError::NotLineup,
            TunerError::TooLarge("lineup"),
        ] {
            let text = e.to_string();
            assert!(!text.contains("://") && !text.contains("example"), "{text}");
        }
        assert_eq!(
            TunerError::from_fetch(FetchError::Status(503), "lineup").to_string(),
            "the tuner's lineup answered HTTP 503"
        );
    }

    #[tokio::test]
    async fn a_dead_tuner_is_unreachable_and_names_no_address() {
        let http = reqwest::Client::new();
        // Port 9 on loopback: nothing listens there.
        let e = probe(&http, "http://127.0.0.1:9/", None).await.unwrap_err();
        assert!(matches!(e, TunerError::Unreachable(_)), "{e:?}");
        assert!(!e.to_string().contains("127.0.0.1"));
    }
}

//! M3U playlists for Live TV (LTV2): an IPTV playlist read into the
//! shapes LTV1's `livetv_streams` table holds, plus the guide address
//! its header names.
//!
//! Pure: text in, values out. No network and no database. Fixture-
//! tested against `tests/fixtures/livetv/`. LTV3 fetches a source and
//! writes what this returns; nothing here touches a row.
//!
//! What it reads:
//! - **The header.** `#EXTM3U`, with `url-tvg` and `x-tvg-url`: the
//!   playlist's XMLTV guide, offered to the admin in LTV5 (never added
//!   on its own, D42 (f)). Either may list several addresses, split on
//!   commas. Only `http` / `https` ones are kept, each once, `url-tvg`'s
//!   first.
//! - **`#EXTINF`.** The duration (`-1` for live), the attributes
//!   `tvg-id`, `tvg-name`, `tvg-logo`, `tvg-chno` and `group-title`,
//!   and the display name after the first comma outside quotes.
//! - **`#EXTGRP`.** The group of the next entry only, as VLC reads it.
//!   A `group-title` on the entry's own `#EXTINF` wins over it.
//! - **`#EXTVLCOPT`.** `http-user-agent` and `http-referrer` (also
//!   spelled `http-referer`), for the next entry only.
//! - **The URL line.** The first line after those that is not a tag
//!   and not blank. It ends the entry.
//!
//! How it reads:
//! - **Tolerances.** A byte-order mark, CRLF or lone CR line ends,
//!   blank lines, leading and trailing spaces, attribute names in any
//!   case, unquoted, single-quoted and empty attribute values, and an
//!   unterminated quote (the value runs to the line's end). An empty
//!   value is no value. Text that isn't UTF-8 is read as Latin-1, as
//!   podcast feeds are.
//! - **What is kept.** An entry is kept only when its URL is `http` or
//!   `https` with a host (TODO Phase 13, reading 11: `udp://`,
//!   `rtmp://` and the rest are out of scope) and it has a name: the
//!   display name, else `tvg-name`, else `tvg-id`. The URL is never
//!   used as a name, since it often carries the account's credentials.
//!   What is dropped is counted, never quoted ([`M3uSkipped`]).
//! - **Not an M3U.** The first line that isn't blank must be `#EXTM3U`
//!   or `#EXTINF`. Anything else (an HTML error page, a JSON answer, a
//!   bare list of URLs) is [`M3uError::NotM3u`], never an empty list:
//!   LTV3's guard (a failed, empty or unparseable fetch changes no
//!   channel) needs the difference. An HLS playlist (`#EXT-X-…` media
//!   or master tags) is a stream, not a channel list, and is
//!   [`M3uError::HlsPlaylist`]. A real M3U with no entries is an empty
//!   list; LTV3 treats it as an empty fetch.
//!
//! The shape for LTV3: each [`M3uEntry`] carries D43 (b)'s identity
//! key (`tvg-id:<id>`, else `name:<group>` LF `<name>`), the attributes
//! as listed (trimmed), the URL, the per-stream User-Agent and
//! Referer, and `position`, the entry's place among the kept entries
//! from 0. The duration is read but has no column: live entries say
//! `-1` and nothing depends on it.
//!
//! Secrets (TODO Phase 13, reading 5): a stream URL and a guide
//! address may carry credentials. The `Debug` forms here print neither,
//! and no error quotes the playlist's text.

use std::fmt;

use crate::podcast_feed::decode_feed_text;

/// One playlist entry that is kept, shaped for a `livetv_streams` row.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct M3uEntry {
    /// D43 (b): `tvg-id:<tvg_id>`, or `name:<group_title or "">` LF
    /// `<name>` when the entry has no `tvg-id`.
    pub identity_key: String,
    pub tvg_id: Option<String>,
    pub tvg_name: Option<String>,
    /// As listed. LTV4 checks it against a channel number's `N` / `N.N`
    /// form when it numbers a channel.
    pub tvg_chno: Option<String>,
    pub tvg_logo: Option<String>,
    /// `group-title`, else the `#EXTGRP` before the entry.
    pub group_title: Option<String>,
    /// The display name, else `tvg-name`, else `tvg-id`.
    pub name: String,
    /// The stream, `http` or `https` (secret-bearing).
    pub url: String,
    /// `#EXTVLCOPT:http-user-agent`.
    pub user_agent: Option<String>,
    /// `#EXTVLCOPT:http-referrer`.
    pub referrer: Option<String>,
    /// The `#EXTINF` duration in whole seconds: `-1` for live. `None`
    /// when absent or unreadable, or when the entry had no `#EXTINF`.
    pub duration: Option<i64>,
    /// The entry's place among the kept entries, from 0.
    pub position: i32,
    /// LTV8: a tuner's lineup tags the channel `drm` (copy-protected,
    /// so unplayable). Always false from an M3U.
    pub drm: bool,
    /// LTV8: a tuner's lineup tags the channel `favorite`. Always false
    /// from an M3U.
    pub favorite: bool,
}

/// What was dropped, by reason. Counts only: the dropped lines may
/// carry credentials.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct M3uSkipped {
    /// A URL that isn't `http` / `https` with a host (reading 11).
    pub not_http: usize,
    /// An entry with no display name, `tvg-name` or `tvg-id`.
    pub unnamed: usize,
    /// An `#EXTINF` followed by another `#EXTINF`, or by the file's end,
    /// with no URL line between.
    pub no_url: usize,
}

/// A whole playlist.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct M3uPlaylist {
    /// The header's `url-tvg` / `x-tvg-url` addresses (secret-bearing),
    /// offered for LTV5. Empty when the header names none.
    pub guide_urls: Vec<String>,
    /// The kept entries in playlist order.
    pub entries: Vec<M3uEntry>,
    pub skipped: M3uSkipped,
}

#[derive(Debug, Clone, Copy, thiserror::Error, PartialEq, Eq)]
pub enum M3uError {
    /// The first non-blank line is neither `#EXTM3U` nor `#EXTINF`.
    #[error("not an M3U playlist (it doesn't start with #EXTM3U or #EXTINF)")]
    NotM3u,
    /// An HLS media or master playlist: one stream, not a channel list.
    #[error("an HLS stream playlist, not a channel list")]
    HlsPlaylist,
}

/// Parse a playlist's bytes: UTF-8 (a byte-order mark is dropped), and
/// anything that isn't valid UTF-8 read as Latin-1.
pub fn parse_m3u_bytes(bytes: &[u8]) -> Result<M3uPlaylist, M3uError> {
    parse_m3u(&decode_feed_text(bytes))
}

/// The entry being read: tags seen since the last URL line.
#[derive(Default)]
struct Draft {
    extinf: Option<Extinf>,
    extgrp: Option<String>,
    user_agent: Option<String>,
    referrer: Option<String>,
}

/// One `#EXTINF` line, read.
#[derive(Default, Debug, PartialEq, Eq)]
struct Extinf {
    duration: Option<i64>,
    tvg_id: Option<String>,
    tvg_name: Option<String>,
    tvg_logo: Option<String>,
    tvg_chno: Option<String>,
    group_title: Option<String>,
    name: Option<String>,
}

/// Parse a playlist's text.
pub fn parse_m3u(text: &str) -> Result<M3uPlaylist, M3uError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text
        .split(['\n', '\r'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();

    match lines.peek() {
        Some(first) if is_tag(first, "#EXTM3U") || is_tag(first, "#EXTINF:") => {}
        _ => return Err(M3uError::NotM3u),
    }

    let mut out = M3uPlaylist::default();
    let mut draft = Draft::default();
    for line in lines {
        if line.starts_with('#') {
            if is_hls_tag(line) {
                return Err(M3uError::HlsPlaylist);
            }
            if is_tag(line, "#EXTM3U") {
                // The header (or a second one, from playlists joined
                // end to end): only its guide addresses matter.
                read_header(&line["#EXTM3U".len()..], &mut out.guide_urls);
            } else if let Some(rest) = strip_tag(line, "#EXTINF:") {
                if draft.extinf.is_some() {
                    out.skipped.no_url += 1;
                }
                draft.extinf = Some(read_extinf(rest));
            } else if let Some(rest) = strip_tag(line, "#EXTGRP:") {
                draft.extgrp = value(rest);
            } else if let Some(rest) = strip_tag(line, "#EXTVLCOPT:") {
                read_vlcopt(rest, &mut draft);
            }
            // Other tags and `#` comments are ignored.
            continue;
        }
        let d = std::mem::take(&mut draft);
        if !is_web_url(line) {
            out.skipped.not_http += 1;
            continue;
        }
        let x = d.extinf.unwrap_or_default();
        let Some(name) = x
            .name
            .clone()
            .or_else(|| x.tvg_name.clone())
            .or_else(|| x.tvg_id.clone())
        else {
            out.skipped.unnamed += 1;
            continue;
        };
        let group_title = x.group_title.or(d.extgrp);
        let identity_key = identity_key(x.tvg_id.as_deref(), group_title.as_deref(), &name);
        let position = i32::try_from(out.entries.len()).unwrap_or(i32::MAX);
        out.entries.push(M3uEntry {
            identity_key,
            tvg_id: x.tvg_id,
            tvg_name: x.tvg_name,
            tvg_chno: x.tvg_chno,
            tvg_logo: x.tvg_logo,
            group_title,
            name,
            url: line.to_string(),
            user_agent: d.user_agent,
            referrer: d.referrer,
            duration: x.duration,
            position,
            drm: false,
            favorite: false,
        });
    }
    if draft.extinf.is_some() {
        out.skipped.no_url += 1;
    }
    Ok(out)
}

/// D43 (b)'s identity key, as LTV1's migration writes it.
pub fn identity_key(tvg_id: Option<&str>, group_title: Option<&str>, name: &str) -> String {
    match tvg_id {
        Some(id) => format!("tvg-id:{id}"),
        None => format!("name:{}\n{name}", group_title.unwrap_or("")),
    }
}

/// `line` starts with `tag`, in any case.
fn is_tag(line: &str, tag: &str) -> bool {
    line.len() >= tag.len()
        && line.is_char_boundary(tag.len())
        && line[..tag.len()].eq_ignore_ascii_case(tag)
}

/// What follows `tag` on the line, when the line starts with it.
fn strip_tag<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    is_tag(line, tag).then(|| &line[tag.len()..])
}

/// A tag only an HLS media or master playlist carries.
fn is_hls_tag(line: &str) -> bool {
    [
        "#EXT-X-TARGETDURATION",
        "#EXT-X-MEDIA-SEQUENCE",
        "#EXT-X-STREAM-INF",
        "#EXT-X-ENDLIST",
    ]
    .iter()
    .any(|t| is_tag(line, t))
}

/// An absolute `http` / `https` address with a host.
fn is_web_url(s: &str) -> bool {
    reqwest::Url::parse(s)
        .map(|u| {
            matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty())
        })
        .unwrap_or(false)
}

/// A trimmed value, `None` when empty. Matching quotes around it are
/// dropped.
fn value(s: &str) -> Option<String> {
    let s = s.trim();
    let s = ['"', '\'']
        .iter()
        .find_map(|q| s.strip_prefix(*q).and_then(|r| r.strip_suffix(*q)))
        .map(str::trim)
        .unwrap_or(s);
    (!s.is_empty()).then(|| s.to_string())
}

/// The header's guide addresses, appended to `urls` (http/https only,
/// each once).
fn read_header(rest: &str, urls: &mut Vec<String>) {
    let (attrs, _) = read_attributes(rest);
    for key in ["url-tvg", "x-tvg-url"] {
        let Some((_, v)) = attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) else {
            continue;
        };
        for u in v.split(',').map(str::trim) {
            if is_web_url(u) && !urls.iter().any(|x| x == u) {
                urls.push(u.to_string());
            }
        }
    }
}

/// `#EXTVLCOPT:<option>=<value>`: the two options LTV1 has columns for.
fn read_vlcopt(rest: &str, draft: &mut Draft) {
    let Some((key, v)) = rest.split_once('=') else {
        return;
    };
    match key.trim().to_ascii_lowercase().as_str() {
        "http-user-agent" => draft.user_agent = value(v),
        "http-referrer" | "http-referer" => draft.referrer = value(v),
        _ => {}
    }
}

/// What follows `#EXTINF:`: the duration, the attributes, then a comma
/// and the display name.
fn read_extinf(rest: &str) -> Extinf {
    let rest = rest.trim_start();
    // The duration runs to the first space or comma. A token that isn't
    // a number is no duration, and is read as the attributes' start
    // instead (`#EXTINF:tvg-id="x",Name`).
    let end = rest
        .find(|c: char| c.is_whitespace() || c == ',')
        .unwrap_or(rest.len());
    let (duration, attrs_from) = match parse_duration(&rest[..end]) {
        Some(d) => (Some(d), end),
        None => (None, 0),
    };
    let (attrs, name) = read_attributes(&rest[attrs_from..]);
    let get = |key: &str| {
        attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .and_then(|(_, v)| value(v))
    };
    Extinf {
        duration,
        tvg_id: get("tvg-id"),
        tvg_name: get("tvg-name"),
        tvg_logo: get("tvg-logo"),
        tvg_chno: get("tvg-chno"),
        group_title: get("group-title"),
        name: name.and_then(value),
    }
}

/// `-1`, `0`, `3600`, `-1.000`: whole seconds, truncated.
fn parse_duration(s: &str) -> Option<i64> {
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    let f = s.parse::<f64>().ok().filter(|f| f.is_finite())?;
    // Saturating float-to-int cast, by design.
    Some(f.trunc() as i64)
}

/// `key="value" key='value' key=value key= …` up to the first comma
/// outside quotes. Returns the pairs in order (the first of a repeated
/// key is the one [`read_extinf`] uses) and what follows the comma, if
/// there is one. A word with no `=` is skipped.
fn read_attributes(s: &str) -> (Vec<(String, String)>, Option<&str>) {
    let mut attrs = Vec::new();
    let mut i = 0;
    let b = s.as_bytes();
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return (attrs, None);
        }
        if b[i] == b',' {
            return (attrs, Some(&s[i + 1..]));
        }
        let key_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b',' && b[i] != b'=' {
            i += 1;
        }
        let key = &s[key_start..i];
        if i >= b.len() || b[i] != b'=' {
            continue; // a bare word, or the comma: the loop handles it
        }
        i += 1; // past '='
        let v = if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
            let q = b[i];
            let start = i + 1;
            match b[start..].iter().position(|&c| c == q) {
                Some(len) => {
                    i = start + len + 1;
                    &s[start..start + len]
                }
                None => {
                    // An unterminated quote runs to the line's end.
                    i = b.len();
                    &s[start..]
                }
            }
        } else {
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b',' {
                i += 1;
            }
            &s[start..i]
        };
        attrs.push((key.to_string(), v.to_string()));
    }
}

/// Stream and guide addresses can carry credentials, so `Debug` never
/// prints them.
const REDACTED: &str = "<redacted>";

impl fmt::Debug for M3uEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("M3uEntry")
            .field("identity_key", &self.identity_key)
            .field("tvg_id", &self.tvg_id)
            .field("tvg_name", &self.tvg_name)
            .field("tvg_chno", &self.tvg_chno)
            .field("tvg_logo", &self.tvg_logo)
            .field("group_title", &self.group_title)
            .field("name", &self.name)
            .field("url", &REDACTED)
            .field("user_agent", &self.user_agent)
            .field("referrer", &self.referrer)
            .field("duration", &self.duration)
            .field("position", &self.position)
            .field("drm", &self.drm)
            .field("favorite", &self.favorite)
            .finish()
    }
}

impl fmt::Debug for M3uPlaylist {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("M3uPlaylist")
            .field(
                "guide_urls",
                &format_args!("[{} {REDACTED}]", self.guide_urls.len()),
            )
            .field("entries", &self.entries)
            .field("skipped", &self.skipped)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYLIST: &[u8] = include_bytes!("../tests/fixtures/livetv/playlist.m3u");
    const ODD: &[u8] = include_bytes!("../tests/fixtures/livetv/odd.m3u");
    const NO_HEADER: &[u8] = include_bytes!("../tests/fixtures/livetv/no-header.m3u");
    const NOT_M3U: &[u8] = include_bytes!("../tests/fixtures/livetv/not-m3u.html");
    const HLS_MEDIA: &[u8] = include_bytes!("../tests/fixtures/livetv/hls-media.m3u8");

    fn entry(p: &M3uPlaylist, name: &str) -> M3uEntry {
        p.entries
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("no entry named {name:?}: {p:?}"))
            .clone()
    }

    #[test]
    fn a_typical_playlist() {
        let p = parse_m3u_bytes(PLAYLIST).unwrap();
        assert_eq!(
            p.guide_urls,
            vec!["https://guide.example.test/epg.xml.gz".to_string()]
        );
        assert_eq!(p.skipped, M3uSkipped::default());
        let names: Vec<_> = p.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Harbour News HD",
                "Harbour News SD",
                "Lighthouse Sports",
                "Meadow Kids"
            ]
        );
        assert_eq!(
            p.entries[0],
            M3uEntry {
                identity_key: "tvg-id:harbournews.example".into(),
                tvg_id: Some("harbournews.example".into()),
                tvg_name: Some("Harbour News".into()),
                tvg_chno: Some("101".into()),
                tvg_logo: Some("https://logos.example.test/harbour.png".into()),
                group_title: Some("News".into()),
                name: "Harbour News HD".into(),
                url: "https://streams.example.test/live/harbour-hd.m3u8".into(),
                user_agent: None,
                referrer: None,
                duration: Some(-1),
                position: 0,
                drm: false,
                favorite: false,
            }
        );
        // An HD and an SD entry share a tvg-id, so share a key (not
        // unique, LTV1 reading 6); the URL tells them apart in LTV3.
        let sd = &p.entries[1];
        assert_eq!(sd.identity_key, p.entries[0].identity_key);
        assert_eq!(sd.position, 1);
        assert_eq!(sd.url, "http://streams.example.test/live/harbour-sd.ts");
        // No tvg-id: the name within its group.
        let kids = entry(&p, "Meadow Kids");
        assert_eq!(kids.tvg_id, None);
        assert_eq!(kids.identity_key, "name:Kids\nMeadow Kids");
        assert_eq!(kids.tvg_chno.as_deref(), Some("5.1"));
        assert_eq!(kids.position, 3);
        // #EXTVLCOPT is carried on its own entry only.
        let sports = entry(&p, "Lighthouse Sports");
        assert_eq!(
            sports.user_agent.as_deref(),
            Some("ParlourTest/1.0 (X11; Linux)")
        );
        assert_eq!(
            sports.referrer.as_deref(),
            Some("https://portal.example.test/watch?id=7")
        );
        assert_eq!((kids.user_agent, kids.referrer), (None, None));
    }

    #[test]
    fn an_odd_playlist() {
        let p = parse_m3u_bytes(ODD).unwrap();
        // x-tvg-url adds its addresses after url-tvg's; the udp one and
        // the repeat are dropped.
        assert_eq!(
            p.guide_urls,
            vec![
                "https://guide.example.test/a.xml".to_string(),
                "https://guide.example.test/b.xml".to_string(),
            ]
        );
        let names: Vec<_> = p.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Unquoted One",
                "Quiet, Please",
                "Grouped By EXTGRP",
                "Ungrouped After EXTGRP",
                "tvg-name Only",
                "only.id.example",
                "Single Quotes",
                "Lowercase Tags",
                "Half Quoted",
            ]
        );
        let positions: Vec<_> = p.entries.iter().map(|e| e.position).collect();
        assert_eq!(positions, (0..9).collect::<Vec<_>>(), "dense, from 0");
        assert_eq!(
            p.skipped,
            M3uSkipped {
                not_http: 4,
                unnamed: 1,
                no_url: 2
            }
        );

        let one = entry(&p, "Unquoted One");
        assert_eq!(one.tvg_id.as_deref(), Some("one.example"));
        assert_eq!(one.tvg_chno.as_deref(), Some("7"));
        assert_eq!(one.group_title.as_deref(), Some("Local"));
        assert_eq!(one.tvg_logo, None, "an empty unquoted value is no value");
        assert_eq!(one.duration, Some(-1));

        // A comma inside a quoted value isn't the name's comma, and the
        // name keeps its own commas. Empty quoted values are no values.
        let quiet = entry(&p, "Quiet, Please");
        assert_eq!(quiet.group_title.as_deref(), Some("Talk, Late"));
        assert_eq!((quiet.tvg_id, quiet.tvg_logo), (None, None));
        assert_eq!(quiet.identity_key, "name:Talk, Late\nQuiet, Please");
        assert_eq!(quiet.duration, Some(0));

        // #EXTGRP fills the group for its own entry only; a group-title
        // wins over it.
        let grp = entry(&p, "Grouped By EXTGRP");
        assert_eq!(grp.group_title.as_deref(), Some("Films"));
        assert_eq!(grp.identity_key, "name:Films\nGrouped By EXTGRP");
        assert_eq!(grp.duration, None, "an unreadable duration");
        let after = entry(&p, "Ungrouped After EXTGRP");
        assert_eq!(after.group_title, None);
        assert_eq!(after.identity_key, "name:\nUngrouped After EXTGRP");
        assert_eq!(
            entry(&p, "Single Quotes").group_title.as_deref(),
            Some("Wins Over EXTGRP")
        );

        // The name's fallbacks: tvg-name, then tvg-id.
        let tn = entry(&p, "tvg-name Only");
        assert_eq!(tn.tvg_name.as_deref(), Some("tvg-name Only"));
        assert_eq!(tn.duration, Some(3600), "a decimal duration, truncated");
        let id = entry(&p, "only.id.example");
        assert_eq!(id.identity_key, "tvg-id:only.id.example");
        assert_eq!(id.duration, None, "no duration before the attributes");

        let lower = entry(&p, "Lowercase Tags");
        assert_eq!(lower.tvg_id.as_deref(), Some("lower.example"));
        assert_eq!(lower.user_agent.as_deref(), Some("Lower Agent"));
        assert_eq!(lower.referrer.as_deref(), Some("https://ref.example.test/"));
        assert_eq!(lower.url, "HTTPS://streams.example.test/lower");

        // An unterminated quote runs to the end of the line: no name
        // after it, so tvg-name stands in.
        let half = entry(&p, "Half Quoted");
        assert_eq!(half.tvg_id.as_deref(), Some("half.example"));
        assert_eq!(
            half.tvg_logo.as_deref(),
            Some("https://logos.example.test/h.png,Oops")
        );
    }

    #[test]
    fn crlf_bom_and_blank_lines() {
        let text = "\u{feff}\r\n\r\n#EXTM3U url-tvg=\"https://g.example.test/x.xml\"\r\n\r\n\
                    #EXTINF:-1 tvg-id=\"a\",Alpha\r\n\r\n  http://s.example.test/a  \r\n\
                    \r#EXTINF:-1,Beta\rhttps://s.example.test/b\r";
        let p = parse_m3u(text).unwrap();
        assert_eq!(
            p.guide_urls,
            vec!["https://g.example.test/x.xml".to_string()]
        );
        let got: Vec<_> = p
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.url.as_str(), e.position))
            .collect();
        assert_eq!(
            got,
            [
                ("Alpha", "http://s.example.test/a", 0),
                ("Beta", "https://s.example.test/b", 1)
            ]
        );
        // The same, as bytes with a UTF-8 BOM.
        let mut bytes = b"\xEF\xBB\xBF".to_vec();
        bytes.extend_from_slice(text.trim_start_matches('\u{feff}').as_bytes());
        assert_eq!(parse_m3u_bytes(&bytes).unwrap(), p);
    }

    #[test]
    fn latin1_text() {
        let p = parse_m3u_bytes(b"#EXTM3U\n#EXTINF:-1,T\xE9l\xE9 Un\nhttp://s.example.test/1\n")
            .unwrap();
        assert_eq!(p.entries[0].name, "Télé Un");
    }

    #[test]
    fn only_http_and_https_urls_are_kept() {
        let text = "#EXTM3U\n\
            #EXTINF:-1,Udp\nudp://@239.0.0.1:1234\n\
            #EXTINF:-1,Rtmp\nrtmp://streams.example.test/live/x\n\
            #EXTINF:-1,Rtsp\nrtsp://streams.example.test/x\n\
            #EXTINF:-1,Relative\nlive/relative.ts\n\
            #EXTINF:-1,File\nfile:///etc/passwd\n\
            #EXTINF:-1,No Host\nhttp://\n\
            #EXTINF:-1,Web\nhttps://streams.example.test/web\n";
        let p = parse_m3u(text).unwrap();
        assert_eq!(p.entries.len(), 1);
        assert_eq!(p.entries[0].name, "Web");
        assert_eq!(p.entries[0].position, 0, "dropped entries take no position");
        assert_eq!(p.skipped.not_http, 6);
        // A dropped entry's #EXTVLCOPT doesn't leak to the next one.
        let p = parse_m3u(
            "#EXTM3U\n#EXTVLCOPT:http-user-agent=X\n#EXTINF:-1,U\nudp://@1.2.3.4:1\n\
             #EXTINF:-1,W\nhttp://s.example.test/w\n",
        )
        .unwrap();
        assert_eq!(p.entries[0].user_agent, None);
    }

    #[test]
    fn a_headerless_extinf_list_is_read() {
        let p = parse_m3u_bytes(NO_HEADER).unwrap();
        assert!(p.guide_urls.is_empty());
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.entries[1].name, "Second");
    }

    #[test]
    fn an_empty_playlist_is_an_empty_list() {
        for text in [
            "#EXTM3U",
            "#EXTM3U\r\n\r\n",
            "\u{feff}#EXTM3U x-tvg-url=\"\"\n# just a comment\n",
        ] {
            let p = parse_m3u(text).unwrap();
            assert!(p.entries.is_empty() && p.guide_urls.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn what_is_not_an_m3u() {
        assert_eq!(parse_m3u_bytes(NOT_M3U), Err(M3uError::NotM3u));
        for text in [
            "",
            "\u{feff}\r\n  \n",
            "{\"error\":\"unauthorised\"}",
            "http://streams.example.test/a.ts\nhttp://streams.example.test/b.ts\n",
            "# a comment first\n#EXTM3U\n",
            "EXTM3U\n",
            "\0\0\0\0",
        ] {
            assert_eq!(parse_m3u(text), Err(M3uError::NotM3u), "{text:?}");
        }
        assert_eq!(parse_m3u_bytes(HLS_MEDIA), Err(M3uError::HlsPlaylist));
        let master =
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1280000\nhttps://s.example.test/v.m3u8\n";
        assert_eq!(parse_m3u(master), Err(M3uError::HlsPlaylist));
    }

    #[test]
    fn errors_and_debug_never_show_addresses() {
        let p = parse_m3u_bytes(PLAYLIST).unwrap();
        let shown = format!("{p:?}");
        assert!(!shown.contains("streams.example.test"), "{shown}");
        assert!(!shown.contains("guide.example.test"), "{shown}");
        assert!(shown.contains("Harbour News HD"));
        for e in [M3uError::NotM3u, M3uError::HlsPlaylist] {
            assert!(!e.to_string().contains("http"));
        }
    }

    #[test]
    fn the_identity_key() {
        assert_eq!(identity_key(Some("x.y"), Some("G"), "N"), "tvg-id:x.y");
        assert_eq!(identity_key(None, Some("G"), "N"), "name:G\nN");
        assert_eq!(identity_key(None, None, "N"), "name:\nN");
    }

    #[test]
    fn extinf_details() {
        let x = read_extinf("-1 tvg-id=\"a\" tvg-id=\"b\" junk TVG-NAME=Up,  Spaced Name  ");
        assert_eq!(
            x.tvg_id.as_deref(),
            Some("a"),
            "the first of a repeated key"
        );
        assert_eq!(x.tvg_name.as_deref(), Some("Up"), "names in any case");
        assert_eq!(x.name.as_deref(), Some("Spaced Name"));
        assert_eq!(x.duration, Some(-1));
        let x = read_extinf("-1,");
        assert_eq!((x.duration, x.name), (Some(-1), None));
        let x = read_extinf("");
        assert_eq!(x, Extinf::default());
        assert_eq!(parse_duration("-1.000"), Some(-1));
        assert_eq!(parse_duration("1e400"), None);
        assert_eq!(parse_duration("abc"), None);
    }
}

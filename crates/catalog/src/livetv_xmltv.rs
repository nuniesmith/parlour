//! XMLTV guides for Live TV (LTV5): a guide file read into the shapes
//! LTV1's `livetv_guide_channels` and `livetv_programmes` tables hold.
//!
//! Pure: bytes in, values out. No network and no database. Fixture-
//! tested against `tests/fixtures/livetv/` and a large generated
//! guide. `livetv_guide` fetches a guide source and writes what this
//! returns; nothing here touches a row.
//!
//! How it reads:
//! - **Streaming.** quick-xml's event reader runs over the bytes (gzip
//!   unpacked on the fly, up to [`MAX_GUIDE_TEXT_BYTES`]); no document
//!   tree is built. A programme is kept only when it falls in the
//!   [`Window`] (about 6 hours back to 14 days ahead), so a guide much
//!   larger than the window costs time, not memory.
//! - **`<tv>`.** The root must be `<tv>` (in any case). Anything else
//!   (an HTML error page, an RSS feed, plain text) is
//!   [`XmltvError::NotXmltv`]. A document cut off before `</tv>` is
//!   [`XmltvError::Truncated`], and broken XML is [`XmltvError::Xml`]:
//!   the guard (a failed or unreadable fetch changes nothing) needs
//!   each to be an error, never a short guide.
//! - **`<channel id>`.** Its `<display-name>`s (every one, in order,
//!   each once) and the first `<icon src>`. A channel listed twice
//!   gathers the names of both.
//! - **`<programme start stop channel>`.** The first `<title>`,
//!   `<sub-title>` and `<desc>` (whatever their `lang`), every
//!   `<category>` (each once, ignoring case), one `<episode-num>`
//!   ([`episode_label`]) and the first `<icon src>`.
//! - **Times.** `YYYYMMDDhhmmss` with an offset (`+0100`, `-05:00`,
//!   `Z`, `UTC`, `GMT`); seconds, minutes and hours may be left off.
//!   No offset is UTC, as the XMLTV DTD says. A programme with no
//!   `stop` ends when the channel's next one starts; the last one with
//!   no `stop` has no end and is dropped. A `stop` at or before the
//!   `start` is dropped too.
//! - **Values.** Text is trimmed and its whitespace runs collapsed;
//!   an empty value is no value. Text that isn't UTF-8 is read as
//!   Latin-1, as podcast feeds and playlists are. Long values are
//!   shortened ([`MAX_TITLE_CHARS`], [`MAX_DESC_CHARS`]). Only `http`
//!   and `https` icons are kept.
//! - **What is dropped** is counted, never quoted ([`XmltvSkipped`]):
//!   a programme with no readable start, no title, no channel or no
//!   end; one outside the window; a second one on a channel at the same
//!   start (the first is kept, as the table's key allows one).
//! - **A programme on an unlisted channel** gives that channel a row
//!   with no display name, so a stream's `tvg-id` can still match it.
//!
//! Secrets (TODO Phase 13, reading 5): a guide's address never reaches
//! this module, and no error quotes the guide's text.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::rc::Rc;

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, TimeZone, Utc};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::podcast_feed::decode_feed_text;

/// The largest guide read once unpacked. Large national guides run to
/// a few hundred MB of XML; the window keeps what is stored small.
pub const MAX_GUIDE_TEXT_BYTES: usize = 512 * 1024 * 1024;
/// How far back the kept window reaches (LTV5: "about 6 hours").
pub const WINDOW_BACK_HOURS: i64 = 6;
/// How far ahead the kept window reaches: the source's own days, up to
/// this many.
pub const WINDOW_AHEAD_DAYS: i64 = 14;
pub const MAX_TITLE_CHARS: usize = 500;
pub const MAX_DESC_CHARS: usize = 4000;
/// The most categories kept on one programme.
pub const MAX_CATEGORIES: usize = 10;
/// The most display names kept on one channel.
pub const MAX_DISPLAY_NAMES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum XmltvError {
    #[error("the file isn't an XMLTV guide")]
    NotXmltv,
    #[error("the guide is not well-formed XML")]
    Xml,
    #[error("the guide ends before its last element is closed (cut off?)")]
    Truncated,
    #[error("the guide is larger than {} MB once unpacked", MAX_GUIDE_TEXT_BYTES / (1024 * 1024))]
    TooLarge,
    #[error("the guide's gzip data can't be read")]
    Gzip,
}

/// The programmes kept: those that end after `from` and start before
/// `until`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub from: DateTime<Utc>,
    pub until: DateTime<Utc>,
}

impl Window {
    /// [`WINDOW_BACK_HOURS`] back and [`WINDOW_AHEAD_DAYS`] ahead of
    /// `now`.
    pub fn around(now: DateTime<Utc>) -> Window {
        Window {
            from: now - Duration::hours(WINDOW_BACK_HOURS),
            until: now + Duration::days(WINDOW_AHEAD_DAYS),
        }
    }

    pub fn keeps(&self, start: DateTime<Utc>, stop: DateTime<Utc>) -> bool {
        stop > self.from && start < self.until
    }
}

/// A `<channel>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XmltvChannel {
    pub id: String,
    pub display_names: Vec<String>,
    pub icon: Option<String>,
}

/// A `<programme>` in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmltvProgramme {
    /// The channel's XMLTV id.
    pub channel: String,
    pub start: DateTime<Utc>,
    pub stop: DateTime<Utc>,
    pub title: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub categories: Vec<String>,
    pub episode_num: Option<String>,
    pub icon: Option<String>,
}

/// What was dropped, by reason.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct XmltvSkipped {
    /// No `start`, or one that doesn't read; or a `stop` that doesn't.
    pub bad_time: usize,
    pub untitled: usize,
    /// No `channel` attribute.
    pub no_channel: usize,
    /// No `stop` and no later programme on the channel, or a `stop`
    /// at or before the `start`.
    pub no_end: usize,
    /// Outside the kept window.
    pub outside_window: usize,
    /// A second programme on a channel at the same start.
    pub duplicate: usize,
    /// A `<channel>` with no `id`.
    pub channel_without_id: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XmltvGuide {
    /// In the file's order; then channels only named by a programme.
    pub channels: Vec<XmltvChannel>,
    /// By channel, then start.
    pub programmes: Vec<XmltvProgramme>,
    /// Every `<programme>` element read, kept or not.
    pub programmes_listed: usize,
    pub skipped: XmltvSkipped,
}

/// Parse a guide's bytes (gzip unpacked when they start with gzip's
/// magic number), keeping the programmes in `window`.
pub fn parse_xmltv_bytes(bytes: &[u8], window: Window) -> Result<XmltvGuide, XmltvError> {
    parse_xmltv_bytes_capped(bytes, window, MAX_GUIDE_TEXT_BYTES)
}

fn parse_xmltv_bytes_capped(
    bytes: &[u8],
    window: Window,
    cap: usize,
) -> Result<XmltvGuide, XmltvError> {
    let over = Rc::new(Cell::new(false));
    let gzip_broken = Rc::new(Cell::new(false));
    let result = if bytes.starts_with(&[0x1f, 0x8b]) {
        let inner = GzipErrors {
            inner: flate2::read::MultiGzDecoder::new(bytes),
            broken: gzip_broken.clone(),
        };
        parse_xmltv(
            BufReader::with_capacity(
                64 * 1024,
                Capped {
                    inner,
                    left: cap,
                    over: over.clone(),
                },
            ),
            window,
        )
    } else {
        parse_xmltv(
            Capped {
                inner: bytes,
                left: cap,
                over: over.clone(),
            },
            window,
        )
    };
    if over.get() {
        return Err(XmltvError::TooLarge);
    }
    if gzip_broken.get() {
        return Err(XmltvError::Gzip);
    }
    result
}

/// A reader that fails once more than `left` bytes have been read.
struct Capped<R> {
    inner: R,
    left: usize,
    over: Rc<Cell<bool>>,
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > self.left {
            self.over.set(true);
            return Err(std::io::Error::other("too large"));
        }
        self.left -= n;
        Ok(n)
    }
}

impl<R: BufRead> BufRead for Capped<R> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        let buf = self.inner.fill_buf()?;
        if buf.len() > self.left {
            self.over.set(true);
            return Err(std::io::Error::other("too large"));
        }
        Ok(buf)
    }

    fn consume(&mut self, amt: usize) {
        self.left -= amt;
        self.inner.consume(amt);
    }
}

/// A gzip reader whose failure is noted, so it reads as a gzip error
/// rather than broken XML.
struct GzipErrors<R> {
    inner: R,
    broken: Rc<Cell<bool>>,
}

impl<R: Read> Read for GzipErrors<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner.read(buf).inspect_err(|_| self.broken.set(true))
    }
}

/// Which element's text is being gathered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    DisplayName,
    Title,
    SubTitle,
    Desc,
    Category,
    EpisodeNum,
}

#[derive(Default)]
struct ChannelDraft {
    id: Option<String>,
    names: Vec<String>,
    icon: Option<String>,
}

#[derive(Default)]
struct ProgrammeDraft {
    channel: Option<String>,
    start: Option<String>,
    stop: Option<String>,
    title: Option<String>,
    subtitle: Option<String>,
    desc: Option<String>,
    categories: Vec<String>,
    /// (system, value), in the file's order.
    episode_nums: Vec<(Option<String>, String)>,
    icon: Option<String>,
}

/// A programme whose end may still be unknown.
struct Pending {
    p: XmltvProgramme,
    stop_known: bool,
}

/// Parse a guide from a reader of its (unpacked) bytes.
pub fn parse_xmltv<R: BufRead>(input: R, window: Window) -> Result<XmltvGuide, XmltvError> {
    let mut reader = Reader::from_reader(input);
    let mut buf: Vec<u8> = Vec::with_capacity(4096);

    let mut depth: usize = 0;
    let mut seen_root = false;
    let mut channel: Option<ChannelDraft> = None;
    let mut programme: Option<ProgrammeDraft> = None;
    // The leaf element being read, its `system` attribute, and its text.
    let mut field: Option<(Field, Option<String>)> = None;
    let mut text = String::new();

    let mut channels: Vec<XmltvChannel> = Vec::new();
    let mut channel_index: HashMap<String, usize> = HashMap::new();
    let mut pending: HashMap<String, Vec<Pending>> = HashMap::new();
    let mut guide = XmltvGuide::default();

    loop {
        let event = reader.read_event_into(&mut buf).map_err(|e| match e {
            // Every syntax error is input that ended inside a tag, a
            // comment or the like: a cut-off file.
            quick_xml::Error::Syntax(_) => XmltvError::Truncated,
            _ => XmltvError::Xml,
        })?;
        match event {
            Event::Eof => break,
            Event::Start(start) if !seen_root => {
                seen_root = true;
                if !local(&start).eq_ignore_ascii_case("tv") {
                    return Err(XmltvError::NotXmltv);
                }
                depth = 1;
            }
            Event::Empty(start) if !seen_root => {
                // `<tv/>`: an empty guide.
                seen_root = true;
                if !local(&start).eq_ignore_ascii_case("tv") {
                    return Err(XmltvError::NotXmltv);
                }
                break;
            }
            Event::Start(start) => {
                depth += 1;
                on_open(&start, depth, &mut channel, &mut programme, &mut field);
                text.clear();
            }
            Event::Empty(start) => {
                on_open(&start, depth + 1, &mut channel, &mut programme, &mut field);
                text.clear();
                on_close(
                    depth + 1,
                    &mut channel,
                    &mut programme,
                    &mut field,
                    &text,
                    &mut Sink {
                        channels: &mut channels,
                        channel_index: &mut channel_index,
                        pending: &mut pending,
                        guide: &mut guide,
                        window,
                    },
                );
            }
            Event::Text(t) => {
                if field.is_some() {
                    text.push_str(&decode_feed_text(&t));
                }
            }
            Event::CData(t) => {
                if field.is_some() {
                    text.push_str(&decode_feed_text(&t));
                }
            }
            Event::GeneralRef(r) => {
                if field.is_some() {
                    match r.resolve_char_ref() {
                        Ok(Some(ch)) => text.push(ch),
                        _ => {
                            let name = decode_feed_text(&r).into_owned();
                            text.push_str(&resolve_entity(&name));
                        }
                    }
                }
            }
            Event::End(_) => {
                if depth == 0 {
                    // A closing tag past the root's: ignored, as a
                    // trailing element would be.
                    continue;
                }
                on_close(
                    depth,
                    &mut channel,
                    &mut programme,
                    &mut field,
                    &text,
                    &mut Sink {
                        channels: &mut channels,
                        channel_index: &mut channel_index,
                        pending: &mut pending,
                        guide: &mut guide,
                        window,
                    },
                );
                text.clear();
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            // Declarations, comments, processing instructions and a
            // doctype: skipped.
            _ => {}
        }
        buf.clear();
    }
    if !seen_root {
        return Err(XmltvError::NotXmltv);
    }
    if depth > 0 {
        return Err(XmltvError::Truncated);
    }

    // Ends from the next start, then the window, then one per start.
    let mut ids: Vec<String> = pending.keys().cloned().collect();
    ids.sort_by_key(|id| {
        (
            channel_index.get(id).copied().unwrap_or(usize::MAX),
            id.clone(),
        )
    });
    for id in ids {
        let mut list = pending.remove(&id).unwrap_or_default();
        list.sort_by_key(|p| p.p.start);
        let mut kept: Vec<XmltvProgramme> = Vec::with_capacity(list.len());
        let mut starts: HashSet<DateTime<Utc>> = HashSet::new();
        for i in 0..list.len() {
            if !list[i].stop_known {
                let start = list[i].p.start;
                match list[i + 1..].iter().find(|n| n.p.start > start) {
                    Some(next) => list[i].p.stop = next.p.start,
                    None => {
                        guide.skipped.no_end += 1;
                        continue;
                    }
                }
            }
            let p = &list[i].p;
            if !window.keeps(p.start, p.stop) {
                guide.skipped.outside_window += 1;
                continue;
            }
            if !starts.insert(p.start) {
                guide.skipped.duplicate += 1;
                continue;
            }
            kept.push(list[i].p.clone());
        }
        if !kept.is_empty() && !channel_index.contains_key(&id) {
            channel_index.insert(id.clone(), channels.len());
            channels.push(XmltvChannel {
                id: id.clone(),
                ..XmltvChannel::default()
            });
        }
        guide.programmes.extend(kept);
    }
    guide.channels = channels;
    Ok(guide)
}

/// Where closed elements go.
struct Sink<'a> {
    channels: &'a mut Vec<XmltvChannel>,
    channel_index: &'a mut HashMap<String, usize>,
    pending: &'a mut HashMap<String, Vec<Pending>>,
    guide: &'a mut XmltvGuide,
    window: Window,
}

fn local(start: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(start.local_name().as_ref()).into_owned()
}

/// An attribute's value, entities resolved where they can be.
fn attr(start: &BytesStart<'_>, key: &str) -> Option<String> {
    crate::podcast_feed::attr(start, key)
}

/// `depth` is the element's own: 2 is a child of `<tv>`, 3 a child of
/// a `<channel>` or `<programme>`.
fn on_open(
    start: &BytesStart<'_>,
    depth: usize,
    channel: &mut Option<ChannelDraft>,
    programme: &mut Option<ProgrammeDraft>,
    field: &mut Option<(Field, Option<String>)>,
) {
    let name = local(start).to_ascii_lowercase();
    match depth {
        2 => match name.as_str() {
            "channel" => {
                *channel = Some(ChannelDraft {
                    id: attr(start, "id").and_then(clean),
                    ..ChannelDraft::default()
                })
            }
            "programme" => {
                *programme = Some(ProgrammeDraft {
                    channel: attr(start, "channel").and_then(clean),
                    start: attr(start, "start"),
                    stop: attr(start, "stop"),
                    ..ProgrammeDraft::default()
                })
            }
            _ => {}
        },
        3 => {
            if let Some(c) = channel.as_mut() {
                match name.as_str() {
                    "display-name" => *field = Some((Field::DisplayName, None)),
                    "icon" if c.icon.is_none() => c.icon = attr(start, "src").and_then(web_url),
                    _ => {}
                }
            } else if let Some(p) = programme.as_mut() {
                match name.as_str() {
                    "title" => *field = Some((Field::Title, None)),
                    "sub-title" => *field = Some((Field::SubTitle, None)),
                    "desc" => *field = Some((Field::Desc, None)),
                    "category" => *field = Some((Field::Category, None)),
                    "episode-num" => {
                        *field = Some((Field::EpisodeNum, attr(start, "system")));
                    }
                    "icon" if p.icon.is_none() => p.icon = attr(start, "src").and_then(web_url),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn on_close(
    depth: usize,
    channel: &mut Option<ChannelDraft>,
    programme: &mut Option<ProgrammeDraft>,
    field: &mut Option<(Field, Option<String>)>,
    text: &str,
    sink: &mut Sink<'_>,
) {
    match depth {
        3 => {
            let Some((f, system)) = field.take() else {
                return;
            };
            let Some(value) = clean(text.to_string()) else {
                return;
            };
            if let Some(c) = channel.as_mut() {
                if f == Field::DisplayName
                    && c.names.len() < MAX_DISPLAY_NAMES
                    && !c.names.contains(&value)
                {
                    c.names.push(shorten(value, MAX_TITLE_CHARS));
                }
            } else if let Some(p) = programme.as_mut() {
                match f {
                    Field::Title if p.title.is_none() => {
                        p.title = Some(shorten(value, MAX_TITLE_CHARS))
                    }
                    Field::SubTitle if p.subtitle.is_none() => {
                        p.subtitle = Some(shorten(value, MAX_TITLE_CHARS))
                    }
                    Field::Desc if p.desc.is_none() => {
                        p.desc = Some(shorten(value, MAX_DESC_CHARS))
                    }
                    Field::Category => {
                        if p.categories.len() < MAX_CATEGORIES
                            && !p.categories.iter().any(|c| c.eq_ignore_ascii_case(&value))
                        {
                            p.categories.push(shorten(value, 100));
                        }
                    }
                    Field::EpisodeNum => p.episode_nums.push((system, value)),
                    _ => {}
                }
            }
        }
        2 => {
            *field = None;
            if let Some(c) = channel.take() {
                finish_channel(c, sink);
            } else if let Some(p) = programme.take() {
                finish_programme(p, sink);
            }
        }
        _ => {}
    }
}

fn finish_channel(c: ChannelDraft, sink: &mut Sink<'_>) {
    let Some(id) = c.id else {
        sink.guide.skipped.channel_without_id += 1;
        return;
    };
    match sink.channel_index.get(&id) {
        Some(&i) => {
            let known = &mut sink.channels[i];
            for n in c.names {
                if known.display_names.len() < MAX_DISPLAY_NAMES
                    && !known.display_names.contains(&n)
                {
                    known.display_names.push(n);
                }
            }
            if known.icon.is_none() {
                known.icon = c.icon;
            }
        }
        None => {
            sink.channel_index.insert(id.clone(), sink.channels.len());
            sink.channels.push(XmltvChannel {
                id,
                display_names: c.names,
                icon: c.icon,
            });
        }
    }
}

fn finish_programme(p: ProgrammeDraft, sink: &mut Sink<'_>) {
    let skipped = &mut sink.guide.skipped;
    sink.guide.programmes_listed += 1;
    let Some(channel) = p.channel else {
        skipped.no_channel += 1;
        return;
    };
    let Some(start) = p.start.as_deref().and_then(parse_time) else {
        skipped.bad_time += 1;
        return;
    };
    let stop = match p.stop.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => match parse_time(s) {
            Some(t) => Some(t),
            None => {
                skipped.bad_time += 1;
                return;
            }
        },
    };
    let Some(title) = p.title else {
        skipped.untitled += 1;
        return;
    };
    if let Some(stop) = stop {
        if stop <= start {
            skipped.no_end += 1;
            return;
        }
        // Known ends are checked now, so most of a large guide is never
        // held in memory.
        if !sink.window.keeps(start, stop) {
            skipped.outside_window += 1;
            return;
        }
    } else if start >= sink.window.until {
        skipped.outside_window += 1;
        return;
    }
    let episode_num = episode_label(&p.episode_nums);
    sink.pending
        .entry(channel.clone())
        .or_default()
        .push(Pending {
            p: XmltvProgramme {
                channel,
                start,
                stop: stop.unwrap_or(start),
                title,
                subtitle: p.subtitle,
                description: p.desc,
                categories: p.categories,
                episode_num,
                icon: p.icon,
            },
            stop_known: stop.is_some(),
        });
}

/// Trimmed, whitespace runs collapsed; `None` when empty.
fn clean(s: String) -> Option<String> {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (!joined.is_empty()).then_some(joined)
}

fn shorten(s: String, max: usize) -> String {
    if s.chars().count() <= max {
        return s;
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// An `http` / `https` URL with a host, else nothing.
fn web_url(s: String) -> Option<String> {
    let s = s.trim();
    let url = reqwest::Url::parse(s).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some()).then(|| s.to_string())
}

/// An entity XML doesn't define. Guides sometimes carry HTML's.
fn resolve_entity(name: &str) -> String {
    if let Some(s) = quick_xml::escape::resolve_predefined_entity(name) {
        return s.to_string();
    }
    let ch = match name {
        "nbsp" => '\u{a0}',
        "ndash" => '–',
        "mdash" => '—',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "hellip" => '…',
        _ => return format!("&{name};"),
    };
    ch.to_string()
}

/// An XMLTV time: `YYYYMMDD[hh[mm[ss]]]`, then an optional offset
/// (`+hhmm`, `-hh:mm`, `+hh`, `Z`, `UTC`, `GMT`), with or without a
/// space between. No offset is UTC.
pub fn parse_time(raw: &str) -> Option<DateTime<Utc>> {
    let s = raw.trim();
    let digits = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if !matches!(digits, 8 | 10 | 12 | 14) {
        return None;
    }
    let (stamp, rest) = s.split_at(digits);
    let num = |a: usize, b: usize| -> Option<u32> {
        if stamp.len() >= b {
            stamp[a..b].parse().ok()
        } else {
            Some(0)
        }
    };
    let year: i32 = stamp[0..4].parse().ok()?;
    let date = NaiveDate::from_ymd_opt(year, num(4, 6)?, num(6, 8)?)?;
    let local = date.and_hms_opt(num(8, 10)?, num(10, 12)?, num(12, 14)?)?;
    let offset = parse_offset(rest.trim())?;
    offset
        .from_local_datetime(&local)
        .single()
        .map(|t| t.with_timezone(&Utc))
}

fn parse_offset(s: &str) -> Option<FixedOffset> {
    if s.is_empty()
        || ["z", "utc", "gmt"]
            .iter()
            .any(|z| s.eq_ignore_ascii_case(z))
    {
        return FixedOffset::east_opt(0);
    }
    let (sign, rest) = match s.as_bytes()[0] {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return None,
    };
    let rest = rest.replace(':', "");
    if !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (i32, i32) = match rest.len() {
        2 => (rest.parse().ok()?, 0),
        4 => (rest[0..2].parse().ok()?, rest[2..4].parse().ok()?),
        _ => return None,
    };
    if h > 14 || m > 59 {
        return None;
    }
    FixedOffset::east_opt(sign * (h * 3600 + m * 60))
}

/// The episode label kept from a programme's `<episode-num>`s: the
/// `onscreen` one as written; else `xmltv_ns` (zero-based
/// `season.episode.part`) as `S1 E5`; else nothing (other systems,
/// such as `dd_progid`, are ids, not labels).
pub fn episode_label(nums: &[(Option<String>, String)]) -> Option<String> {
    let system = |want: &str| {
        nums.iter()
            .find(|(s, _)| {
                s.as_deref()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case(want))
            })
            .map(|(_, v)| v.as_str())
    };
    if let Some(v) = system("onscreen") {
        return Some(shorten(v.to_string(), 100));
    }
    let ns = system("xmltv_ns")?;
    let mut parts = ns.split('.');
    let part = |p: Option<&str>| -> Option<u32> {
        let p = p?.trim();
        let first = p.split('/').next()?.trim();
        first.parse::<u32>().ok().map(|n| n + 1)
    };
    let season = part(parts.next());
    let episode = part(parts.next());
    match (season, episode) {
        (Some(s), Some(e)) => Some(format!("S{s} E{e}")),
        (None, Some(e)) => Some(format!("E{e}")),
        (Some(s), None) => Some(format!("S{s}")),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    /// The fixtures' "now": 2026-12-01 12:00 UTC.
    fn window() -> Window {
        Window::around(at("2026-12-01T12:00:00Z"))
    }

    fn fixture(name: &str) -> Vec<u8> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/livetv")
            .join(name);
        std::fs::read(path).unwrap()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn times_read_with_and_without_offsets() {
        assert_eq!(
            parse_time("20261201120000 +0000"),
            Some(at("2026-12-01T12:00:00Z"))
        );
        assert_eq!(
            parse_time("20261201130000 +0100"),
            Some(at("2026-12-01T12:00:00Z"))
        );
        assert_eq!(
            parse_time("20261201070000 -05:00"),
            Some(at("2026-12-01T12:00:00Z"))
        );
        assert_eq!(
            parse_time("20261201070000-0500"),
            Some(at("2026-12-01T12:00:00Z"))
        );
        assert_eq!(parse_time("202612011200"), Some(at("2026-12-01T12:00:00Z")));
        assert_eq!(parse_time("20261201"), Some(at("2026-12-01T00:00:00Z")));
        assert_eq!(
            parse_time("20261201120000 UTC"),
            Some(at("2026-12-01T12:00:00Z"))
        );
        assert_eq!(
            parse_time("20261201120000 Z"),
            Some(at("2026-12-01T12:00:00Z"))
        );
        assert_eq!(
            parse_time("20261201143000 +02"),
            Some(at("2026-12-01T12:30:00Z"))
        );
        for bad in [
            "",
            "2026-12-01",
            "2026120112000",
            "20261301120000",
            "20261201120000 EST",
        ] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }

    #[test]
    fn episode_labels_prefer_onscreen_then_xmltv_ns() {
        let n = |s: &str, v: &str| (Some(s.to_string()), v.to_string());
        assert_eq!(
            episode_label(&[n("xmltv_ns", "0.4."), n("onscreen", "S01E05")]).as_deref(),
            Some("S01E05")
        );
        assert_eq!(
            episode_label(&[n("xmltv_ns", "2.9/12.0/1")]).as_deref(),
            Some("S3 E10")
        );
        assert_eq!(
            episode_label(&[n("xmltv_ns", " . 4 . ")]).as_deref(),
            Some("E5")
        );
        assert_eq!(
            episode_label(&[n("xmltv_ns", "1..")]).as_deref(),
            Some("S2")
        );
        assert_eq!(episode_label(&[n("dd_progid", "EP012345.0001")]), None);
        assert_eq!(episode_label(&[]), None);
    }

    #[test]
    fn the_fixture_guide_reads_channels_and_programmes() {
        let guide = parse_xmltv_bytes(&fixture("guide.xml"), window()).unwrap();
        let ids: Vec<&str> = guide.channels.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "harbournews.example",
                "lighthouse.sports",
                "meadow.kids",
                "reel.movies",
                "unlisted.example"
            ]
        );
        let news = &guide.channels[0];
        assert_eq!(
            news.display_names,
            ["Harbour News HD", "Harbour News", "101"]
        );
        assert_eq!(
            news.icon.as_deref(),
            Some("https://img.example.test/harbour.png")
        );
        // A channel listed twice gathers both listings' names; a
        // non-web icon is dropped.
        let sports = &guide.channels[1];
        assert_eq!(sports.display_names, ["Lighthouse Sports", "LH Sports"]);
        assert_eq!(sports.icon, None);
        // Named only by a programme: no display name.
        assert!(guide.channels[4].display_names.is_empty());

        let on = |channel: &str| -> Vec<&XmltvProgramme> {
            guide
                .programmes
                .iter()
                .filter(|p| p.channel == channel)
                .collect()
        };
        let news = on("harbournews.example");
        let titles: Vec<&str> = news.iter().map(|p| p.title.as_str()).collect();
        // The 02:00 one ended before the window (06:00); the one far
        // ahead is past it; the duplicate start keeps the first.
        assert_eq!(
            titles,
            ["Morning Bulletin", "Midday & More", "Evening Report"]
        );
        let midday = news[1];
        assert_eq!(midday.start, at("2026-12-01T12:00:00Z"));
        assert_eq!(midday.stop, at("2026-12-01T13:00:00Z"));
        assert_eq!(midday.subtitle.as_deref(), Some("Harbour Edition"));
        assert_eq!(
            midday.description.as_deref(),
            Some("Today’s news — with weather <and> sport.")
        );
        assert_eq!(midday.categories, ["News", "Current Affairs"]);
        assert_eq!(midday.episode_num.as_deref(), Some("S2 E14"));
        assert_eq!(
            midday.icon.as_deref(),
            Some("https://img.example.test/midday.png")
        );
        // No stop: it ends when the next one starts.
        assert_eq!(news[2].start, at("2026-12-01T17:00:00Z"));
        assert_eq!(news[2].stop, at("2026-12-01T18:30:00Z"));
        // The +0100 offset, and Latin-1 text.
        let sports = on("lighthouse.sports");
        assert_eq!(sports[0].start, at("2026-12-01T11:00:00Z"));
        assert_eq!(sports[0].title, "Fútbol en directo");
        assert_eq!(sports[0].episode_num.as_deref(), Some("Ep. 7"));
        let kids = on("meadow.kids");
        assert_eq!(kids.len(), 1);
        assert_eq!(kids[0].title, "Meadow Friends");

        let s = guide.skipped;
        assert_eq!(s.untitled, 1);
        assert_eq!(s.no_channel, 1);
        assert_eq!(s.bad_time, 1);
        assert_eq!(s.duplicate, 1);
        // The last no-stop programme, and one whose stop is its start.
        assert_eq!(s.no_end, 2);
        assert_eq!(s.outside_window, 2);
        assert_eq!(s.channel_without_id, 1);
        assert_eq!(guide.programmes_listed, 15);
        assert_eq!(guide.programmes.len(), 7);
    }

    #[test]
    fn gzip_reads_like_plain() {
        let plain = fixture("guide.xml");
        assert_eq!(
            parse_xmltv_bytes(&gzip(&plain), window()).unwrap(),
            parse_xmltv_bytes(&plain, window()).unwrap()
        );
        let mut broken = gzip(&plain);
        broken.truncate(broken.len() / 2);
        assert!(matches!(
            parse_xmltv_bytes(&broken, window()),
            Err(XmltvError::Gzip | XmltvError::Truncated | XmltvError::Xml)
        ));
    }

    #[test]
    fn what_isnt_a_guide_is_an_error() {
        assert_eq!(
            parse_xmltv_bytes(&fixture("not-m3u.html"), window()),
            Err(XmltvError::NotXmltv)
        );
        assert_eq!(
            parse_xmltv_bytes(b"<rss><channel/></rss>", window()),
            Err(XmltvError::NotXmltv)
        );
        assert_eq!(parse_xmltv_bytes(b"", window()), Err(XmltvError::NotXmltv));
        assert_eq!(
            parse_xmltv_bytes(b"service unavailable", window()),
            Err(XmltvError::NotXmltv)
        );
        let plain = fixture("guide.xml");
        let cut = &plain[..plain.len() - 300];
        assert_eq!(parse_xmltv_bytes(cut, window()), Err(XmltvError::Truncated));
        assert_eq!(
            parse_xmltv_bytes(b"<tv><channel id='a'></programme></tv>", window()),
            Err(XmltvError::Xml)
        );
        // An empty guide reads; the refresh's guard refuses it.
        let empty = parse_xmltv_bytes(b"<?xml version='1.0'?><tv/>", window()).unwrap();
        assert!(empty.channels.is_empty() && empty.programmes.is_empty());
        let empty = parse_xmltv_bytes(b"<tv generator-info-name='x'></tv>", window()).unwrap();
        assert!(empty.channels.is_empty());
    }

    #[test]
    fn the_cap_holds_plain_and_unpacked() {
        let plain = fixture("guide.xml");
        assert_eq!(
            parse_xmltv_bytes_capped(&plain, window(), 1000),
            Err(XmltvError::TooLarge)
        );
        assert_eq!(
            parse_xmltv_bytes_capped(&gzip(&plain), window(), 1000),
            Err(XmltvError::TooLarge)
        );
        assert!(parse_xmltv_bytes_capped(&plain, window(), plain.len()).is_ok());
    }

    #[test]
    fn errors_quote_nothing_from_the_file() {
        let secret = b"<tv><channel id='fake-feed-token'></nope></tv>";
        let err = parse_xmltv_bytes(secret, window()).unwrap_err().to_string();
        assert!(
            !err.contains("fake-feed-token") && !err.contains("nope"),
            "{err}"
        );
        let err = parse_xmltv_bytes(b"<html>fake-feed-token</html>", window())
            .unwrap_err()
            .to_string();
        assert!(
            !err.contains("fake-feed-token") && !err.contains("html"),
            "{err}"
        );
    }

    /// A large guide, generated: 250 channels, 8 days of half-hour
    /// programmes from two days back (about 24 MB of XML), gzipped as a
    /// provider sends it. Only the window's programmes are kept.
    #[test]
    fn a_large_guide_streams_through_the_window() {
        let now = at("2026-12-01T12:00:00Z");
        let first = at("2026-11-29T12:00:00Z");
        let (channels, slots) = (250usize, 8 * 48usize);
        let mut xml = String::with_capacity(28 * 1024 * 1024);
        xml.push_str(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tv generator-info-name=\"fixture\">\n",
        );
        for c in 0..channels {
            xml.push_str(&format!(
                "<channel id=\"ch{c}.example\"><display-name>Channel {c} HD</display-name>\
                 <icon src=\"https://img.example.test/{c}.png\"/></channel>\n"
            ));
        }
        for c in 0..channels {
            for s in 0..slots {
                let start = first + Duration::minutes(30 * s as i64);
                let stop = start + Duration::minutes(30);
                xml.push_str(&format!(
                    "<programme start=\"{}\" stop=\"{}\" channel=\"ch{c}.example\">\
                     <title lang=\"en\">Programme {s}</title>\
                     <desc lang=\"en\">A description of programme {s} on channel {c}, long \
                     enough to look like a real guide&apos;s text.</desc>\
                     <category lang=\"en\">Factual</category>\
                     <episode-num system=\"xmltv_ns\">0.{s}.</episode-num></programme>\n",
                    start.format("%Y%m%d%H%M%S +0000"),
                    stop.format("%Y%m%d%H%M%S +0000"),
                ));
            }
        }
        xml.push_str("</tv>\n");
        assert!(xml.len() > 20 * 1024 * 1024, "{}", xml.len());
        let packed = gzip(xml.as_bytes());
        let guide = parse_xmltv_bytes(&packed, Window::around(now)).unwrap();
        assert_eq!(guide.channels.len(), channels);
        assert_eq!(guide.programmes_listed, channels * slots);
        // The window opens at 06:00 on the 1st, 42 hours (84 slots)
        // in: the 05:30 slot ends as it opens, so it goes. The guide
        // runs to 12:00 on the 7th, inside the 14 days.
        let kept_per_channel = slots - 84;
        assert_eq!(guide.programmes.len(), channels * kept_per_channel);
        assert_eq!(guide.skipped.outside_window, channels * 84);
        let p = &guide.programmes[0];
        assert_eq!(p.channel, "ch0.example");
        assert_eq!(p.start, at("2026-12-01T06:00:00Z"));
        assert_eq!(p.episode_num.as_deref(), Some("S1 E85"));
        assert!(p.description.as_deref().unwrap().contains("guide's text"));
    }
}

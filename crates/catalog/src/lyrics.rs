//! A song's lyrics (D153; `docs/MUSIC.md`): an `.lrc` file beside it, or
//! else its own tags.
//!
//! They are read when someone asks for them. Nothing is stored, so an
//! edited file shows at once and a scan does no more work.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::audiobooks::{probe_audio, AudioProbe};
use crate::podcast_feed::decode_feed_text;

/// Real ones are a few kilobytes.
const MAX_BYTES: u64 = 512 * 1024;

/// One line of a song, shaped as a transcript's passage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    /// When it is sung. Null for all lines of untimed lyrics.
    pub start_ms: Option<i64>,
    /// Empty between verses, and where a timed song has no words.
    pub text: String,
}

/// The lyrics of the song in `path`, or no lines.
pub async fn lyrics_of(path: &Path, limit: Duration) -> Vec<Line> {
    if let Some(text) = beside(path).await {
        let lines = parse(&text);
        if !lines.is_empty() {
            return lines;
        }
    }
    // A file that can't be read has no lyrics; the scan reports it.
    let probe = probe_audio(path, limit).await.unwrap_or_default();
    in_tags(&probe).map(parse).unwrap_or_default()
}

/// The text of the `.lrc` file with the song's name.
async fn beside(song: &Path) -> Option<String> {
    let names: [PathBuf; 2] = [song.with_extension("lrc"), song.with_extension("LRC")];
    for path in names {
        match tokio::fs::metadata(&path).await {
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES => {}
            _ => continue,
        }
        if let Ok(bytes) = tokio::fs::read(&path).await {
            return Some(decode(&bytes));
        }
    }
    None
}

/// UTF-16 when it is marked so, as some Windows programs write it.
fn decode(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|b| unit([b[0], b[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => decode_feed_text(bytes).into_owned(),
    }
}

/// The lyrics tag, the timed one first. FFmpeg adds the language to the
/// name of an MP3's: `lyrics-eng`.
fn in_tags(probe: &AudioProbe) -> Option<&str> {
    ["syncedlyrics", "lyrics", "unsyncedlyrics"]
        .into_iter()
        .find_map(|key| probe.tag(key))
        .or_else(|| {
            let mut keys = probe.tags.keys();
            keys.find_map(|k| k.starts_with("lyrics-").then(|| probe.tag(k))?)
        })
}

/// Read LRC, or plain text when no line has a time.
fn parse(text: &str) -> Vec<Line> {
    let mut timed: Vec<Line> = Vec::new();
    let mut plain: Vec<Line> = Vec::new();
    let mut offset = 0i64;
    for line in text.lines().map(str::trim) {
        let mut rest = line;
        let mut times = Vec::new();
        while let Some((at, after)) = bracketed(rest, '[', ']') {
            times.push(at);
            rest = after.trim_start();
        }
        if times.is_empty() {
            if let Some(ms) = line
                .strip_prefix("[offset:")
                .and_then(|v| v.strip_suffix(']'))
                .and_then(|v| v.trim().parse().ok())
            {
                offset = ms;
            }
            plain.push(Line {
                start_ms: None,
                text: line.to_string(),
            });
            continue;
        }
        let words = without_word_times(rest);
        timed.extend(times.into_iter().map(|at| Line {
            start_ms: Some(at),
            text: words.clone(),
        }));
    }
    if timed.is_empty() {
        plain.dedup_by(|b, a| a.text.is_empty() && b.text.is_empty());
        let first = plain.iter().position(|l| !l.text.is_empty());
        let last = plain.iter().rposition(|l| !l.text.is_empty());
        return match (first, last) {
            (Some(first), Some(last)) => plain[first..=last].to_vec(),
            _ => Vec::new(),
        };
    }
    // A positive offset shows every line sooner.
    for line in &mut timed {
        line.start_ms = line.start_ms.map(|at| (at - offset).max(0));
    }
    timed.sort_by_key(|l| l.start_ms);
    if timed.iter().all(|l| l.text.is_empty()) {
        return Vec::new();
    }
    timed
}

/// A leading time between `open` and `close`, in ms, and what follows it.
fn bracketed(text: &str, open: char, close: char) -> Option<(i64, &str)> {
    let (inside, rest) = text.strip_prefix(open)?.split_once(close)?;
    Some((time(inside)?, rest))
}

/// `mm:ss`, with `.xx`, `.xxx` or, in some files, `:xx`.
fn time(text: &str) -> Option<i64> {
    let digits = |s: &str| {
        let ok = !s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit());
        ok.then(|| s.parse::<i64>().ok())?
    };
    let (minutes, rest) = text.trim().split_once(':')?;
    let (seconds, fraction) = match rest.split_once(['.', ':']) {
        Some((s, f)) => (s, Some(f)),
        None => (rest, None),
    };
    let fraction = match fraction {
        None => 0,
        Some(f) if f.len() <= 3 => digits(f)? * [100, 10, 1][f.len() - 1],
        Some(_) => return None,
    };
    let seconds = digits(seconds).filter(|s| *s < 60)?;
    Some((digits(minutes)? * 60 + seconds) * 1000 + fraction)
}

/// Some files time each word too: `<00:12.10>Low <00:12.60>water`.
fn without_word_times(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match bracketed(rest, '<', '>') {
            Some((_, after)) => rest = after,
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(Option<i64>, String)> {
        let lines = parse(text).into_iter();
        lines.map(|l| (l.start_ms, l.text)).collect()
    }

    #[test]
    fn times_are_read_in_every_spelling_and_put_in_order() {
        let text = "[ar:Mara Finch]\n[00:10]ten\n[01:02.5]later\n[00:12.34][00:40.340]twice\n\
                    [00:13:07]colon\nnot timed\n[00:20.00]\n[1:75.00]no such time";
        let expected = [
            (10_000, "ten"),
            (12_340, "twice"),
            (13_070, "colon"),
            (20_000, ""),
            (40_340, "twice"),
            (62_500, "later"),
        ];
        assert_eq!(read(text), expected.map(|(ms, t)| (Some(ms), t.into())));
    }

    #[test]
    fn a_positive_offset_shows_lines_sooner() {
        let lines = read("[offset:+500]\n[00:00.20]a\n[00:10.00]b");
        assert_eq!(lines, [(Some(0), "a".into()), (Some(9_500), "b".into())]);
        assert_eq!(read("[00:10.00]b\n[offset:-500]")[0].0, Some(10_500));
    }

    #[test]
    fn word_times_go_and_other_angle_brackets_stay() {
        let lines = read("[00:12.00]<00:12.10> I <00:12.60>\u{2764} <3 you");
        assert_eq!(lines, [(Some(12_000), "I \u{2764} <3 you".into())]);
    }

    #[test]
    fn plain_lyrics_keep_their_verses() {
        let lines = read("\n[Chorus]\r\nLow water\r\n\r\n\r\nHigh water\n\n");
        let texts: Vec<_> = lines.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(texts, ["[Chorus]", "Low water", "", "High water"]);
        assert!(lines.iter().all(|(at, _)| at.is_none()));
        assert_eq!(read(" \n\n"), []);
        assert_eq!(read("[00:01.00]\n[00:02.00]"), []);
    }

    #[test]
    fn text_is_read_in_the_encodings_files_have() {
        assert_eq!(decode(b"\xEF\xBB\xBFcaf\xC3\xA9"), "café");
        assert_eq!(decode(b"caf\xE9"), "café");
        assert_eq!(decode(b"\xFF\xFEc\0\xE9\0"), "cé");
        assert_eq!(decode(b"\xFE\xFF\0c\0\xE9"), "cé");
    }

    #[test]
    fn the_timed_tag_wins_and_a_language_is_allowed() {
        let mut probe = AudioProbe::default();
        probe.tags.insert("lyrics-eng".into(), "three".into());
        assert_eq!(in_tags(&probe), Some("three"));
        probe.tags.insert("unsyncedlyrics".into(), "two".into());
        probe.tags.insert("syncedlyrics".into(), "one".into());
        assert_eq!(in_tags(&probe), Some("one"));
    }
}

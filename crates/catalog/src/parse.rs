//! File-name parsing for *arr/TRaSH-style libraries (C3, C5).
//!
//! Handles the shapes Radarr/Sonarr produce:
//! - `Movies/Some Movie (2019)/Some Movie (2019) [Bluray-1080p].mkv`
//! - `Shows/Some Show (2020)/Season 01/Some Show - S01E02 - The Episode.mkv`
//! - `Some Show/Season 2024/Some Show - S2024E05.mkv`, `Some Show S01 E05.mkv`,
//!   and `Some Show/Some Show Season 1/Episode 5.mkv` (M7);
//! - `Some Show - Season 1/Some Show - 101 - The Episode.mkv` (D116);
//! - `Some Show - S01E01-E02.mkv`, one item for both episodes (D134);
//! - `Some Show 1x02.mkv`, and samples and extras folders (skipped by
//!   rule, never catalogued).
//!
//! Not grouped yet: a multi-part movie's `... - cd1.mkv` and
//! `... - cd2.mkv` are two items (REVIEW-2026-12-11 M7, Doc-4).
//!
//! This is deliberately a tokeniser, not a regex: release-tag
//! stripping is a denylist of known tokens, so an unknown word is
//! always treated as part of the title rather than swallowed.

use chrono::{Datelike, NaiveDate};

/// The parser's version, kept on each video file whose name it read
/// (`media_files.parse_version`). A scan reads the name of an unchanged
/// file again, once, while its version is below this one (D117). Bump it
/// when a name now gives another item, or more about the same one.
///
/// - 1: M7's `S2024E05`, `S01 E05`, `Show Season 1/Episode 5` and
///   `Show - 101 - Title`.
/// - 2: titles that start with a number (`24 (2001)`), several episodes in
///   one file, `Specials` folders and four-digit episodes (D134).
/// - 3: dates and running numbers in Shows libraries (D157).
/// - 4: a film's edition (D158).
pub const PARSE_VERSION: i32 = 4;

/// What a file name says about the item it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedName {
    pub title: String,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// The last episode, when the file holds several (D134).
    pub episode_end: Option<i32>,
    /// The day it aired, when the name gives that instead of a number.
    pub air_date: Option<NaiveDate>,
    pub episode_title: Option<String>,
    /// For episodes: the series title (from the file name when
    /// present, else the folder). For movies: same as `title`.
    pub series_title: Option<String>,
    /// "Final Cut", when the name says which edition this is (D158).
    pub edition: Option<String>,
}

const RELEASE_TAGS: &[&str] = &[
    "1080p", "720p", "2160p", "480p", "576p", "4k", "uhd", "bluray", "blu-ray", "web-dl", "webdl",
    "webrip", "web", "hdrip", "dvdrip", "dvdscr", "brrip", "bdrip", "hdtv", "x264", "x265", "h264",
    "h265", "hevc", "avc", "aac", "ac3", "eac3", "dts", "truehd", "atmos", "remux", "proper",
    "repack", "extended", "unrated", "10bit", "hdr", "hdr10", "dovi", "dv", "hmax", "amzn", "nf",
    "dvd", "bd", "flac", "mp3", "dd5.1", "dd+", "ddp5.1", "5.1", "7.1", "2.0", "imax", "internal",
    "limited", "complete", "pack",
];

fn is_year_token(tok: &str) -> Option<i32> {
    let t = tok.trim_matches(|c| c == '(' || c == ')' || c == '[' || c == ']');
    if t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()) {
        let y: i32 = t.parse().ok()?;
        if (1920..=2039).contains(&y) {
            return Some(y);
        }
    }
    None
}

/// Extract a `(YYYY)` year first (the TRaSH convention), else the
/// first standalone year-looking token.
fn extract_year(tokens: &[String]) -> Option<i32> {
    for t in tokens {
        if t.starts_with('(') {
            if let Some(y) = is_year_token(t) {
                return Some(y);
            }
        }
    }
    tokens.iter().find_map(|t| is_year_token(t))
}

/// Clean a raw title fragment: separators become spaces, bracketed
/// groups and release tags are dropped, a year is pulled out.
fn clean_title(raw: &str) -> (String, Option<i32>) {
    // Drop bracketed/braced groups entirely ([Bluray-1080p], {tmdb-123}).
    let mut no_brackets = String::new();
    let mut depth = 0i32;
    for c in raw.chars() {
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => depth = (depth - 1).max(0),
            _ if depth == 0 => no_brackets.push(c),
            _ => {}
        }
    }
    let spaced = no_brackets.replace(['.', '_'], " ");
    let tokens: Vec<String> = spaced.split_whitespace().map(str::to_string).collect();
    let year = extract_year(&tokens);
    // Remove the first year token, then the release tags.
    let mut out: Vec<String> = Vec::new();
    let mut year_dropped = false;
    for tok in tokens {
        let bare = tok.trim_matches(|c| c == '(' || c == ')').to_string();
        if !year_dropped && year.is_some() && is_year_token(&tok) == year {
            year_dropped = true;
            continue;
        }
        if RELEASE_TAGS.contains(&bare.to_lowercase().as_str()) {
            continue;
        }
        out.push(bare);
    }
    while matches!(out.last().map(String::as_str), Some("-") | Some("–")) {
        out.pop();
    }
    while matches!(out.first().map(String::as_str), Some("-") | Some("–")) {
        out.remove(0);
    }
    (out.join(" ").trim().to_string(), year)
}

/// [`clean_title`] for a name that must give a title: one that is only a
/// year (`1923`) is the title, not a year.
fn name_title(raw: &str) -> (String, Option<i32>) {
    match clean_title(raw) {
        (title, Some(year)) if title.is_empty() && !raw.contains('(') => (year.to_string(), None),
        read => read,
    }
}

/// The edition in `{edition-Final Cut}`, wherever it stands.
fn tagged_edition(stem: &str) -> Option<String> {
    let at = stem.to_ascii_lowercase().find("{edition-")? + "{edition-".len();
    let name = &stem[at..at + stem[at..].find('}')?];
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let known = phrase_edition(&name, 0).and_then(|(known, rest)| rest.is_empty().then_some(known));
    known.or(Some(name)).filter(|n| !n.is_empty())
}

/// The editions a name may give without a tag, by their words in lower case
/// and without apostrophes.
const EDITIONS: &[(&[&str], &str)] = &[
    (&["directors", "cut"], "Director's Cut"),
    (&["director", "s", "cut"], "Director's Cut"),
    (&["final", "cut"], "Final Cut"),
    (&["theatrical"], "Theatrical"),
    (&["extended"], "Extended"),
    (&["unrated"], "Unrated"),
    (&["imax"], "IMAX"),
];

/// The known editions in `stem` from its word number `from` on, and `stem`
/// without them.
fn phrase_edition(stem: &str, from: usize) -> Option<(String, String)> {
    let words = words(stem);
    let plain: Vec<String> = words
        .iter()
        .map(|&(a, b)| stem[a..b].to_lowercase().replace(['\'', '’'], ""))
        .collect();
    let (mut names, mut rest, mut kept, mut i) = (Vec::new(), String::new(), 0, from);
    while i < plain.len() {
        let start = if plain[i] == "the" { i + 1 } else { i };
        let found = EDITIONS.iter().find(|(phrase, _)| {
            plain[start..].len() >= phrase.len()
                && phrase.iter().zip(&plain[start..]).all(|(a, b)| a == b)
        });
        let Some((phrase, name)) = found else {
            i += 1;
            continue;
        };
        let mut end = start + phrase.len();
        if plain
            .get(end)
            .is_some_and(|w| matches!(w.as_str(), "cut" | "edition" | "version"))
        {
            end += 1;
        }
        names.push(*name);
        rest.push_str(&stem[kept..words[i].0]);
        kept = words[end - 1].1;
        i = end;
    }
    rest.push_str(&stem[kept..]);
    (!names.is_empty()).then(|| (names.join(" "), rest.trim().to_string()))
}

/// Where each word of a file name starts and ends.
fn words(stem: &str) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut open = false;
    for (at, c) in stem.char_indices() {
        let part = c.is_alphanumeric() || matches!(c, '\'' | '’');
        match (part, open) {
            (true, true) => out.last_mut().expect("an open word").1 = at + c.len_utf8(),
            (true, false) => out.push((at, at + c.len_utf8())),
            _ => {}
        }
        open = part;
    }
    out
}

/// A film's edition, and its name without it (D158). A phrase counts only
/// after the year, so the film *Final Cut (2022)* keeps its title.
fn film_edition(stem: &str) -> (Option<String>, String) {
    let phrase = film_year(stem, &words(stem)).and_then(|at| phrase_edition(stem, at + 1));
    let tagged = tagged_edition(stem);
    match phrase {
        Some((name, rest)) => (tagged.or(Some(name)), rest),
        None => (tagged, stem.to_string()),
    }
}

/// The part a file's name gives (D159): its path without the part, and the
/// number. `None` before the year or the episode's number, where "Part 2"
/// belongs to a title. Only the scan knows whether the other parts exist.
pub fn split_part(rel_path: &str) -> Option<(String, i32)> {
    let name_at = rel_path.rfind('/').map_or(0, |i| i + 1);
    let stem_end = rel_path[name_at..]
        .rfind('.')
        .map_or(rel_path.len(), |i| name_at + i);
    let stem = &rel_path[name_at..stem_end];
    let words = words(stem);
    let from = match find_episode_pattern(stem).or_else(|| find_x_pattern(stem)) {
        Some((.., end)) => words.iter().position(|w| w.0 >= end)?,
        None => film_year(stem, &words)? + 1,
    };
    for i in from..words.len() {
        let word = stem[words[i].0..words[i].1].to_ascii_lowercase();
        let Some(rest) = ["cd", "dvd", "disc", "disk", "part", "pt"]
            .iter()
            .find_map(|kind| word.strip_prefix(kind))
        else {
            continue;
        };
        let (number, end) = match rest {
            "" => match words.get(i + 1) {
                Some(&(a, b)) => (stem[a..b].to_string(), b),
                None => continue,
            },
            number => (number.to_string(), words[i].1),
        };
        if number.len() > 2 || !number.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Some(number) = number.parse().ok().filter(|n| *n > 0) else {
            continue;
        };
        let whole = format!(
            "{}{}{}",
            &rel_path[..name_at + words[i].0],
            &stem[end..],
            &rel_path[stem_end..]
        );
        return Some((whole, number));
    }
    None
}

/// Which word of a film's name is its year: the one in brackets first.
fn film_year(stem: &str, words: &[(usize, usize)]) -> Option<usize> {
    let is_year = |&(a, b): &(usize, usize)| is_year_token(&stem[a..b]).is_some();
    words
        .iter()
        .position(|w| stem[..w.0].ends_with('(') && is_year(w))
        .or_else(|| words.iter().position(is_year))
}

/// The number at `from` in `b`, of at most `max` digits, and where it ends.
fn digits(b: &[u8], from: usize, max: usize) -> Option<(i32, usize)> {
    let len = b[from.min(b.len())..]
        .iter()
        .take(max)
        .take_while(|c| c.is_ascii_digit())
        .count();
    let n = std::str::from_utf8(&b[from..from + len])
        .ok()?
        .parse()
        .ok()?;
    Some((n, from + len))
}

/// `i`, or the place after one separator there.
fn skip_separator(b: &[u8], i: usize) -> usize {
    i + usize::from(matches!(b.get(i), Some(b' ' | b'.' | b'_')))
}

/// Find an `SxxExx` pattern in a file stem. The season
/// may be a year (`S2024E05`), and one separator may stand on either
/// side of the `E` (`S01 E05`, `S01E 05`).
/// Returns (season, episode, byte range of the match).
fn find_episode_pattern(stem: &str) -> Option<(i32, i32, usize, usize)> {
    let b = stem.as_bytes();
    (0..b.len()).find_map(|i| {
        // The character before the S must not be a letter or digit.
        if !b[i].eq_ignore_ascii_case(&b's') || (i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            return None;
        }
        let (season, j) = digits(b, i + 1, 4)?;
        let e = skip_separator(b, j);
        if !b.get(e)?.eq_ignore_ascii_case(&b'e') {
            return None;
        }
        let (episode, end) = digits(b, skip_separator(b, e + 1), 4)?;
        Some((season, episode, i, end))
    })
}

/// The last episode a file holds, read from `end`, where its `SxxExx`
/// stops: `S01E01E02`, `S01E01-E02` or `S01E01-02`, each number higher than
/// the one before. A number run into letters (`S01E05-1080p`) isn't one.
/// Returns (last episode, where it ends).
fn find_last_episode(stem: &str, first: i32, end: usize) -> Option<(i32, usize)> {
    let b = stem.as_bytes();
    let (mut last, mut at) = (first, end);
    loop {
        let dash = usize::from(b.get(at) == Some(&b'-'));
        let e = usize::from(
            b.get(at + dash)
                .is_some_and(|c| c.eq_ignore_ascii_case(&b'e')),
        );
        let next = digits(b, at + dash + e, 4).filter(|&(n, to)| {
            dash + e > 0
                && n > last
                && !b.get(to).is_some_and(|c| c.is_ascii_digit())
                && (e > 0 || !b.get(to).is_some_and(|c| c.is_ascii_alphabetic()))
        });
        match next {
            Some((n, to)) => (last, at) = (n, to),
            None => return (last > first).then_some((last, at)),
        }
    }
}

/// Find a stem that starts with `Episode N`. It names no season, so it
/// counts only inside a season folder.
fn find_bare_episode(stem: &str, season: Option<i32>) -> Option<(i32, i32, usize, usize)> {
    const WORD: &str = "episode";
    let season = season?;
    if !stem.get(..WORD.len())?.eq_ignore_ascii_case(WORD) {
        return None;
    }
    let b = stem.as_bytes();
    let (episode, end) = digits(b, skip_separator(b, WORD.len()), 4)?;
    Some((season, episode, 0, end))
}

/// Find ` - 101 - `, season 1 episode 1, in a file directly inside a
/// `Season 1` folder. The number's first digit must be that season:
/// otherwise it may be a running number or part of a title (D116).
fn find_numbered_episode(stem: &str, folder: &str) -> Option<(i32, i32, usize, usize)> {
    const DASH: &str = " - ";
    let (word, season) = folder.trim_end().rsplit_once(' ')?;
    let word = word.trim_end().rsplit(' ').next()?;
    if !word.eq_ignore_ascii_case("season") {
        return None;
    }
    let season: i32 = season.parse().ok()?;
    stem.match_indices(DASH).find_map(|(i, _)| {
        let start = i + DASH.len();
        let (number, end) = digits(stem.as_bytes(), start, 3)?;
        let (hundreds, episode) = (number / 100, number % 100);
        (end - start == 3 && stem[end..].starts_with(DASH) && hundreds == season && episode > 0)
            .then_some((season, episode, start, end))
    })
}

/// Find an `NxNN` pattern (`1x02`). Returns (season, episode, range).
fn find_x_pattern(stem: &str) -> Option<(i32, i32, usize, usize)> {
    let b = stem.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i].is_ascii_digit() && (b[i + 1] == b'x' || b[i + 1] == b'X') {
            let mut k = i + 2;
            let mut episode = String::new();
            while k < b.len() && b[k].is_ascii_digit() && episode.len() < 3 {
                episode.push(b[k] as char);
                k += 1;
            }
            if episode.len() >= 2 {
                let season: i32 = (b[i] as char).to_string().parse().ok()?;
                return Some((season, episode.parse().ok()?, i, k));
            }
        }
        i += 1;
    }
    None
}

/// Find a date, year first (`2024-03-05`, `2024.03.05`), in a Shows
/// library's file. Returns the date and its byte range.
fn find_date(stem: &str) -> Option<(NaiveDate, usize, usize)> {
    let b = stem.as_bytes();
    (0..b.len()).find_map(|i| {
        if i > 0 && b[i - 1].is_ascii_digit() {
            return None;
        }
        let (year, a) = digits(b, i, 4).filter(|&(_, to)| to == i + 4)?;
        let separator = *b
            .get(a)
            .filter(|c| matches!(c, b'-' | b'.' | b'_' | b' '))?;
        let (month, c) = digits(b, a + 1, 2).filter(|&(_, to)| to == a + 3)?;
        if b.get(c) != Some(&separator) {
            return None;
        }
        let (day, end) = digits(b, c + 1, 2).filter(|&(_, to)| to == c + 3)?;
        if !(1920..=2039).contains(&year) || b.get(end).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        let date = NaiveDate::from_ymd_opt(year, month as u32, day as u32)?;
        Some((date, i, end))
    })
}

/// Find a running number, ` - 101` or ` - 101v2`, of two to four digits,
/// that ends the name or stands before ` - `, `[` or `(`. A year is never
/// one. Returns (episode, byte range).
fn find_running_number(stem: &str) -> Option<(i32, usize, usize)> {
    const DASH: &str = " - ";
    let b = stem.as_bytes();
    stem.match_indices(DASH).find_map(|(i, _)| {
        let start = i + DASH.len();
        let (number, to) = digits(b, start, 4)?;
        let end = match b.get(to) {
            Some(b'v' | b'V') => digits(b, to + 1, 1)?.1,
            _ => to,
        };
        let rest = &stem[end..];
        let closed = rest.trim().is_empty()
            || rest.starts_with(DASH)
            || rest.trim_start().starts_with(['[', '(']);
        (to - start >= 2 && number > 0 && closed && !(1920..=2039).contains(&number))
            .then_some((number, start, end))
    })
}

/// Parse a "Season 01" / "Season 1" / "S01" folder name.
fn season_from_folder(name: &str) -> Option<i32> {
    let lower = name.to_lowercase();
    let number = lower
        .strip_prefix("season")
        .or_else(|| lower.strip_prefix('s'))?
        .trim_start();
    Some(digits(number.as_bytes(), 0, 4)?.0)
}

/// The season `dirs[i]` stands for, if it is a season folder. `dirs` are
/// the folders above a file, outermost first. `Specials` and a bare number
/// count only inside another folder, and a bare number only with no
/// `Season N` below it: otherwise it is a show's name (`24/Season 1`).
pub(crate) fn season_folder(dirs: &[&str], i: usize) -> Option<i32> {
    let name = dirs[i].trim();
    if let Some(season) = season_from_folder(name) {
        return Some(season);
    }
    if i == 0 {
        return None;
    }
    if name.eq_ignore_ascii_case("specials") {
        return Some(0);
    }
    let bare = name.len() <= 4 && name.bytes().all(|c| c.is_ascii_digit());
    let named_below = dirs[i + 1..]
        .iter()
        .any(|d| season_from_folder(d).is_some());
    (bare && !named_below).then(|| name.parse().ok())?
}

/// Split a `Some Show Season 1` or `Some Show - Season 1` folder into the
/// show's name and the season.
pub(crate) fn split_season_suffix(name: &str) -> Option<(&str, i32)> {
    let (rest, number) = name.trim_end().rsplit_once(' ')?;
    if number.is_empty() || number.len() > 4 || !number.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (show, word) = rest.trim_end().rsplit_once(' ')?;
    let show = show.trim_end_matches([' ', '-']);
    (word.eq_ignore_ascii_case("season") && !show.is_empty())
        .then_some((show, number.parse().ok()?))
}

/// Is this path a sample (by *arr rules: a `Sample` folder, or a
/// `sample` token in the file name)?
pub fn is_sample(rel_path: &str) -> bool {
    rel_path.split('/').any(|part| {
        let lower = part.to_lowercase();
        lower == "sample" || lower == "samples"
    }) || rel_path
        .rsplit('/')
        .next()
        .map(|f| {
            f.to_lowercase()
                .split(['.', ' ', '-', '_'])
                .any(|t| t == "sample")
        })
        .unwrap_or(false)
}

const EXTRA_DIRS: &[&str] = &[
    "extras",
    "extra",
    "featurettes",
    "deleted scenes",
    "behind the scenes",
    "trailers",
    "interviews",
    "scenes",
    "shorts",
    "other",
];

/// Is this path an extra (extras/featurettes/trailers folders, or a
/// `-trailer` file)? Extras are skipped by rule (C3).
pub fn is_extra(rel_path: &str) -> bool {
    let parts: Vec<&str> = rel_path.split('/').collect();
    for dir in &parts[..parts.len().saturating_sub(1)] {
        if EXTRA_DIRS.contains(&dir.to_lowercase().as_str()) {
            return true;
        }
    }
    let file = parts.last().copied().unwrap_or("").to_lowercase();
    file.contains("-trailer.") || file.contains(".trailer.") || file.ends_with("-trailer")
}

/// Parse one video file's library-relative path into a name.
/// `parent_titles` are the cleaned folder names above the file,
/// outermost first — the series/movie folder is the fallback title
/// source (TRaSH folders always carry the real title + year).
pub fn parse_file_name(rel_path: &str) -> ParsedName {
    parse(rel_path, false)
}

/// [`parse_file_name`] in a Shows library, where a date or a running number
/// names an episode too (D157). A dated one is in its year's season, as
/// episode month and day: 5 March 2024 is season 2024, episode 305.
pub fn parse_show_file_name(rel_path: &str) -> ParsedName {
    parse(rel_path, true)
}

fn parse(rel_path: &str, show: bool) -> ParsedName {
    let parts: Vec<&str> = rel_path.split('/').filter(|p| !p.is_empty()).collect();
    let file = parts.last().copied().unwrap_or("");
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    let dirs: Vec<&str> = parts[..parts.len().saturating_sub(1)].to_vec();

    // Skip the season folder ("Season N", "Some Show Season N") when
    // looking for a title folder. With no folder above it, the name in
    // front of its "Season N" is the title.
    let season_of =
        |i: usize| season_folder(&dirs, i).or_else(|| split_season_suffix(dirs[i]).map(|s| s.1));
    let title_dir = (0..dirs.len())
        .rev()
        .find(|&i| season_of(i).is_none())
        .map(|i| dirs[i])
        .or_else(|| {
            dirs.iter()
                .rev()
                .find_map(|d| split_season_suffix(d).map(|(show, _)| show))
        });
    let season_dir = (0..dirs.len()).rev().find_map(season_of);

    let numbered = find_episode_pattern(stem)
        .or_else(|| find_x_pattern(stem))
        .or_else(|| find_bare_episode(stem, season_dir))
        .or_else(|| find_numbered_episode(stem, dirs.last()?));
    let dated = find_date(stem).filter(|_| show && numbered.is_none());
    if let Some((season, episode, start, end)) = numbered
        .or_else(|| {
            let (date, start, end) = dated?;
            let day = (date.month() * 100 + date.day()) as i32;
            Some((date.year(), day, start, end))
        })
        .or_else(|| {
            let (number, start, end) = find_running_number(stem).filter(|_| show)?;
            Some((season_dir.unwrap_or(1), number, start, end))
        })
    {
        let before = &stem[..start];
        let last = match dated {
            Some(_) => None,
            None => find_last_episode(stem, episode, end),
        };
        let after = &stem[last.map_or(end, |(_, to)| to)..];
        let (mut series_title, mut year) = name_title(before);
        if series_title.is_empty() {
            if let Some(dir) = title_dir {
                let (t, y) = name_title(dir);
                series_title = t;
                year = year.or(y);
            }
        } else if year.is_none() {
            if let Some(dir) = title_dir {
                let (_, y) = name_title(dir);
                year = year.or(y);
            }
        }
        let (ep_title, _) = clean_title(after.trim_start_matches([' ', '-', '.', '_']));
        return ParsedName {
            title: match last {
                _ if !ep_title.is_empty() => ep_title.clone(),
                Some((last, _)) => format!("Episodes {episode}–{last}"),
                None if dated.is_some() => dated
                    .map(|(date, ..)| date.format("%-d %b %Y").to_string())
                    .unwrap_or_default(),
                None => format!("Episode {episode}"),
            },
            year,
            season: Some(season),
            episode: Some(episode),
            episode_end: last.map(|(n, _)| n),
            air_date: dated.map(|(date, ..)| date),
            episode_title: if ep_title.is_empty() {
                None
            } else {
                Some(ep_title)
            },
            series_title: Some(series_title),
            edition: tagged_edition(stem),
        };
    }

    // Movie (or an episode file with no pattern — treat as a
    // standalone item under its folder title).
    let (edition, name) = film_edition(stem);
    let (mut title, mut year) = name_title(&name);
    if let Some(dir) = title_dir {
        let (dir_title, dir_year) = name_title(dir);
        // TRaSH folders carry the canonical title; prefer the folder
        // when the file stem is a scene-style name or the folder has
        // a year the stem lacks.
        if !dir_title.is_empty() && (year.is_none() && dir_year.is_some()) {
            title = dir_title;
            year = dir_year;
        } else if title.is_empty() {
            title = dir_title;
            year = year.or(dir_year);
        }
    }
    ParsedName {
        title,
        year,
        season: None,
        episode: None,
        episode_end: None,
        air_date: None,
        episode_title: None,
        series_title: None,
        edition,
    }
}

/// Lowercase alphanumeric key used for stable item identity.
pub fn normalize_key(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

/// Sort title: leading articles move out of the way, lowercased.
pub fn sort_title(title: &str) -> String {
    let lower = title.to_lowercase();
    for article in ["the ", "a ", "an "] {
        if let Some(rest) = lower.strip_prefix(article) {
            return rest.to_string();
        }
    }
    lower
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movie_from_trash_naming() {
        let p = parse_file_name("Some Movie (2019)/Some Movie (2019) [Bluray-1080p].mkv");
        assert_eq!(p.title, "Some Movie");
        assert_eq!(p.year, Some(2019));
        assert_eq!(p.season, None);
    }

    #[test]
    fn movie_from_scene_stem() {
        let p = parse_file_name("Another.Film.2021.1080p.WEB-DL.x264.mkv");
        assert_eq!(p.title, "Another Film");
        assert_eq!(p.year, Some(2021));
    }

    #[test]
    fn episode_from_sxxexx() {
        let p = parse_file_name("Some Show (2020)/Season 01/Some Show - S01E02 - The Episode.mkv");
        assert_eq!(p.series_title.as_deref(), Some("Some Show"));
        assert_eq!(p.year, Some(2020));
        assert_eq!(p.season, Some(1));
        assert_eq!(p.episode, Some(2));
        assert_eq!(p.episode_title.as_deref(), Some("The Episode"));
    }

    #[test]
    fn episode_from_x_pattern_and_folder_title() {
        let p = parse_file_name("Old Show/Season 2/1x03.mkv");
        assert_eq!(p.series_title.as_deref(), Some("Old Show"));
        assert_eq!(p.season, Some(1));
        assert_eq!(p.episode, Some(3));
    }

    /// Review M7: the shapes that made films of 630 episodes in the
    /// owner's library.
    #[test]
    fn episodes_from_the_shapes_real_libraries_use() {
        let read = |path: &str| {
            let p = parse_file_name(path);
            (
                p.series_title.unwrap_or_default(),
                p.season,
                p.episode,
                p.title,
            )
        };
        let is = |show: &str, season: i32, episode: i32, title: &str| {
            (
                show.to_string(),
                Some(season),
                Some(episode),
                title.to_string(),
            )
        };
        assert_eq!(
            read("Car Show/Season 2004/Car Show - S2004E07 - Big Race.mkv"),
            is("Car Show", 2004, 7, "Big Race")
        );
        assert_eq!(
            read("Station9 S02/Station-9 S02 E13 1080p.mkv"),
            is("Station-9", 2, 13, "Episode 13")
        );
        assert_eq!(
            read("Station9 S02/Station-9 S02E 14 1080p.mkv"),
            is("Station-9", 2, 14, "Episode 14")
        );
        assert_eq!(
            read("Old Show/Old Show Season 3/Episode 12.mkv"),
            is("Old Show", 3, 12, "Episode 12")
        );
        // The season folder alone still names the show.
        assert_eq!(
            read("Old Show - Season 3/Episode 4.mkv"),
            is("Old Show", 3, 4, "Episode 4")
        );
        assert_eq!(
            read("Old Show Season 3/S03E05.mkv"),
            is("Old Show", 3, 5, "Episode 5")
        );
        // The first digit is the season; specials are 001, 002.
        assert_eq!(
            read("Pet Show/Pet Show - Season 5/Pet Show - 550 - Last One.mkv"),
            is("Pet Show", 5, 50, "Last One")
        );
        assert_eq!(
            read("Pet Show/Season 00/Pet Show - 002 - Reunion.mkv"),
            is("Pet Show", 0, 2, "Reunion")
        );
        // An SxxExx in the name wins over a number in the title.
        assert_eq!(
            read("Pet Show/Season 1/Pet Show - S01E04 - Room - 101 - Again.mkv").2,
            Some(4)
        );
        // Films stay films: no season folder, or no episode number.
        for film in [
            "Episode 50 (2011)/Episode 50 (2011).mkv",
            "Open Season 2 (2008)/Open Season 2 (2008).mkv",
            "Open Season 2/Open Season 2.mkv",
            "Apollo S5 Extended (2001).mkv",
            "Pet Show/Pet Show - 101 - Pilot.mkv",
            "Pet Show/Season 1/Pet Show - 201 - Wrong Season.mkv",
            "Pet Show/Season 1/Pet Show - 100 - Running Number.mkv",
            "Pet Show/Season 1/Pet Show - 1012 - Too Long.mkv",
            "5 Star Films/Hotel - 501 - Nights.mkv",
        ] {
            assert_eq!(parse_file_name(film).episode, None, "{film}");
        }
    }

    #[test]
    fn samples_and_extras_detected() {
        assert!(is_sample("Movie (2020)/Sample/movie-sample.mkv"));
        assert!(is_sample("Movie (2020)/movie.sample.mkv"));
        assert!(!is_sample("Movie (2020)/Movie (2020).mkv"));
        assert!(is_extra("Movie (2020)/Extras/deleted.mkv"));
        assert!(is_extra("Show/Season 01/Featurettes/making.mkv"));
        assert!(is_extra("Movie (2020)/Movie (2020)-trailer.mkv"));
        assert!(!is_extra("Movie (2020)/Movie (2020).mkv"));
    }

    #[test]
    fn keys_and_sort_titles() {
        assert_eq!(normalize_key("The Movie! (2019)"), "the-movie-2019");
        assert_eq!(sort_title("The Movie"), "movie");
        assert_eq!(sort_title("Movie"), "movie");
    }

    /// D134: a folder that starts with a number is a title, unless it is a
    /// bare number inside a show's folder.
    #[test]
    fn numbers_are_titles_or_seasons_by_where_they_stand() {
        let show = |path: &str| {
            let p = parse_file_name(path);
            (p.series_title.unwrap(), p.year, p.season.unwrap())
        };
        for (path, title, year, season) in [
            ("24 (2001)/Season 01/S01E02.mkv", "24", Some(2001), 1),
            ("24/Season 1/S01E02.mkv", "24", None, 1),
            ("TV/24/Season 1/S01E02.mkv", "24", None, 1),
            ("1923/Season 1/S01E02.mkv", "1923", None, 1),
            ("1923 (2022)/Season 1/S01E02.mkv", "1923", Some(2022), 1),
            ("9-1-1 (2018)/S02/S02E01.mkv", "9-1-1", Some(2018), 2),
            ("Show/1/S01E02.mkv", "Show", None, 1),
            ("Show/2/Episode 3.mkv", "Show", None, 2),
            ("Show/Specials/S00E01.mkv", "Show", None, 0),
            ("Show/Specials/Episode 1.mkv", "Show", None, 0),
            ("Specials/S00E01.mkv", "Specials", None, 0),
        ] {
            assert_eq!(show(path), (title.to_string(), year, season), "{path}");
        }
        for (path, title, year) in [
            ("1917 (2019)/1917.1080p.mkv", "1917", Some(2019)),
            ("1917 (2019)/1917 (2019).mkv", "1917", Some(2019)),
            (
                "2012 (2009)/2012 (2009) [Bluray-1080p].mkv",
                "2012",
                Some(2009),
            ),
            ("2019/Some Film.mkv", "Some Film", None),
        ] {
            let p = parse_file_name(path);
            assert_eq!((p.title.as_str(), p.year), (title, year), "{path}");
            assert_eq!(p.episode, None, "{path}");
        }
    }

    /// D134: one file, several episodes.
    #[test]
    fn several_episodes_in_one_file() {
        for (name, first, last, title) in [
            ("Show - S01E01E02 - Double.mkv", 1, Some(2), "Double"),
            ("Show - S01E03-E04.mkv", 3, Some(4), "Episodes 3–4"),
            ("Show - S01E05-06 - Pair.mkv", 5, Some(6), "Pair"),
            ("Show.S01E01E02E03.1080p.mkv", 1, Some(3), "Episodes 1–3"),
            ("Show - S01E09-10.mkv", 9, Some(10), "Episodes 9–10"),
            // One episode: a resolution, a lower or equal number, a title.
            ("Show - S01E05-1080p.mkv", 5, None, "Episode 5"),
            ("Show - S01E05-05.mkv", 5, None, "05"),
            ("Show - S01E05-E04.mkv", 5, None, "E04"),
            ("Show - S01E05 - 06 Things.mkv", 5, None, "06 Things"),
            ("Show - S01E05-Eleven.mkv", 5, None, "Eleven"),
            ("Show - S21E1001 - Far.mkv", 1001, None, "Far"),
        ] {
            let p = parse_file_name(name);
            assert_eq!(
                (p.episode, p.episode_end, p.title.as_str()),
                (Some(first), last, title),
                "{name}"
            );
        }
    }

    /// D157: only in a Shows library.
    #[test]
    fn dates_and_running_numbers() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d);
        for (path, show, season, episode, title, aired) in [
            (
                "Daily (1996)/Season 2024/Daily - 2024-03-05 - Ann.mkv",
                "Daily",
                2024,
                305,
                "Ann",
                day(2024, 3, 5),
            ),
            (
                "Daily/Daily.2024.12.31.1080p.WEB.mkv",
                "Daily",
                2024,
                1231,
                "31 Dec 2024",
                day(2024, 12, 31),
            ),
            (
                "Daily/2024-03-05-1080p.mkv",
                "Daily",
                2024,
                305,
                "5 Mar 2024",
                day(2024, 3, 5),
            ),
            // SxxExx wins, and a day that doesn't exist isn't a date.
            (
                "Daily/Daily - S02E03 - 2024-03-05.mkv",
                "Daily",
                2,
                3,
                "2024-03-05",
                None,
            ),
            (
                "Anime (2010)/Season 02/Anime - 101 - Far.mkv",
                "Anime",
                2,
                101,
                "Far",
                None,
            ),
            (
                "Anime/[Group] Anime - 101v2 [1080p].mkv",
                "Anime",
                1,
                101,
                "Episode 101",
                None,
            ),
            (
                "Anime/Anime - 1012 - Long.mkv",
                "Anime",
                1,
                1012,
                "Long",
                None,
            ),
            (
                "Anime - Season 1/Anime - 101 - Pilot.mkv",
                "Anime",
                1,
                1,
                "Pilot",
                None,
            ),
        ] {
            let p = parse_show_file_name(path);
            assert_eq!(
                (
                    p.series_title.as_deref(),
                    p.season,
                    p.episode,
                    p.title.as_str(),
                    p.air_date
                ),
                (Some(show), Some(season), Some(episode), title, aired),
                "{path}"
            );
        }
        for path in [
            "Daily/Daily - 2024-02-30.mkv",
            "Daily/Daily - 2019 - Best Of.mkv",
            "Daily/Daily - 12024-03-05.mkv",
            "Daily/Room - 10 Things.mkv",
            "Daily/Daily - 7 - Short.mkv",
        ] {
            assert_eq!(parse_show_file_name(path).episode, None, "{path}");
        }
        for path in ["Daily/Daily - 2024-03-05.mkv", "Hotel - 501 - Nights.mkv"] {
            assert_eq!(parse_file_name(path).episode, None, "a film: {path}");
        }
    }

    #[test]
    fn editions_are_read_after_the_year_and_leave_the_title() {
        for (path, title, year, edition) in [
            (
                "Blade Runner (1982)/Blade Runner (1982) {edition-Final Cut} [Bluray-1080p].mkv",
                "Blade Runner",
                1982,
                Some("Final Cut"),
            ),
            (
                "Blade Runner (1982)/Blade Runner (1982) - Director's Cut.mkv",
                "Blade Runner",
                1982,
                Some("Director's Cut"),
            ),
            (
                "Blade Runner (1982)/Blade Runner (1982) {edition-directors cut}.mkv",
                "Blade Runner",
                1982,
                Some("Director's Cut"),
            ),
            (
                "Blade.Runner.1982.The.Final.Cut.1080p.BluRay.x264.mkv",
                "Blade Runner",
                1982,
                Some("Final Cut"),
            ),
            (
                "Alien.1979.Director.s.Cut.1080p.mkv",
                "Alien",
                1979,
                Some("Director's Cut"),
            ),
            (
                "Heat (1995) [Extended Edition].mkv",
                "Heat",
                1995,
                Some("Extended"),
            ),
            (
                "Heat (1995) Extended Director’s Cut.mkv",
                "Heat",
                1995,
                Some("Extended Director's Cut"),
            ),
            (
                "Heat (1995) {edition-Anniversary  Remaster}.mkv",
                "Heat",
                1995,
                Some("Anniversary Remaster"),
            ),
            ("Heat (1995) {edition-}.mkv", "Heat", 1995, None),
            ("Heat (1995) {tmdb-949} [1080p].mkv", "Heat", 1995, None),
            // Before the year it is the title.
            (
                "Final Cut (2022)/Final Cut (2022).mkv",
                "Final Cut",
                2022,
                None,
            ),
            ("2012 (2009) IMAX.mkv", "2012", 2009, Some("IMAX")),
            (
                "Cutter (2010) Unratedly.mkv",
                "Cutter Unratedly",
                2010,
                None,
            ),
        ] {
            let p = parse_file_name(path);
            assert_eq!((p.title.as_str(), p.year), (title, Some(year)), "{path}");
            assert_eq!(p.edition.as_deref(), edition, "{path}");
        }
        // An episode's title may be a phrase: only the tag counts.
        let p = parse_show_file_name("Show (2010)/Show (2010) - S01E05 - Final Cut.mkv");
        assert_eq!((p.title.as_str(), p.edition), ("Final Cut", None));
        let p = parse_show_file_name("Show (2010)/Show - S01E05 {edition-Extended}.mkv");
        assert_eq!(
            (p.episode, p.edition.as_deref()),
            (Some(5), Some("Extended"))
        );
    }

    #[test]
    fn parts_follow_the_year_or_the_episode() {
        for (path, whole, part) in [
            ("F/Heat (1995) - cd1.avi", "F/Heat (1995) - .avi", 1),
            (
                "F/Heat (1995) CD 2 [720p].avi",
                "F/Heat (1995)  [720p].avi",
                2,
            ),
            ("Heat.1995.disc02.mkv", "Heat.1995..mkv", 2),
            ("Show/S01E07 - pt2.mkv", "Show/S01E07 - .mkv", 2),
        ] {
            assert_eq!(split_part(path), Some((whole.to_string(), part)), "{path}");
        }
        for path in [
            "Dune Part 2 (2021).mkv",
            "Dune Part Two (2021).mkv",
            "Heat cd1/Heat (1995).mkv",
            "Heat (1995) part100.mkv",
            "Heat (1995) cd0.mkv",
            "Heat (1995) party 2.mkv",
            "Show/Part 1 - S01E07.mkv",
        ] {
            assert_eq!(split_part(path), None, "{path}");
        }
        let (whole, _) = split_part("F/Heat (1995) - cd1 {edition-Final Cut}.avi").unwrap();
        let p = parse_file_name(&whole);
        assert_eq!(
            (p.title.as_str(), p.edition.as_deref()),
            ("Heat", Some("Final Cut"))
        );
    }
}

//! File-name parsing for *arr/TRaSH-style libraries (C3, C5).
//!
//! Handles the shapes Radarr/Sonarr produce:
//! - `Movies/Some Movie (2019)/Some Movie (2019) [Bluray-1080p].mkv`
//! - `Shows/Some Show (2020)/Season 01/Some Show - S01E02 - The Episode.mkv`
//! - `Some Show/Season 2024/Some Show - S2024E05.mkv`, `Some Show S01 E05.mkv`,
//!   and `Some Show/Some Show Season 1/Episode 5.mkv` (M7);
//! - `Some Show - Season 1/Some Show - 101 - The Episode.mkv` (D116);
//! - `Some Show - S01E01-E02.mkv`, one item for both episodes (D134);
//! - `Some Show 1x02.mkv`;
//! - samples, which are never catalogued, and trailers and other extras
//!   ([`read_extra`], D188).
//!
//! Not grouped yet: a multi-part movie's `... - cd1.mkv` and
//! `... - cd2.mkv` are two items (REVIEW-2026-12-11 M7, Doc-4).
//!
//! This is deliberately a tokeniser, not a regex: release words are a
//! denylist, so an unknown word is part of the title rather than
//! swallowed, unless its place says otherwise ([`title_words`], D171).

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
/// - 5: a film's title without its quality, `12x05`, and titles that hold a
///   release word (D171).
pub const PARSE_VERSION: i32 = 5;

/// What a file name says about the item it belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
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

/// Words that say how something was released, and are never in a title.
const RELEASE_WORDS: &[&str] = &[
    "4k", "uhd", "bluray", "blu-ray", "web-dl", "webdl", "webrip", "hdrip", "dvdrip", "dvdscr",
    "brrip", "bdrip", "hdtv", "sdtv", "dvd", "bd", "remux", "repack", "x264", "x265", "h264",
    "h265", "hevc", "avc", "xvid", "divx", "10bit", "hdr", "hdr10", "dovi", "aac", "ac3", "eac3",
    "dts", "truehd", "flac", "mp3", "dd+", "ddp5", "hmax", "amzn",
];

/// Release words that are in titles too: *Charlotte's Web*, *A Complete
/// Unknown*.
const TITLE_WORDS_TOO: &[&str] = &[
    "web",
    "proper",
    "extended",
    "unrated",
    "remastered",
    "internal",
    "limited",
    "complete",
    "pack",
    "imax",
    "atmos",
    "nf",
    "dv",
    "german",
    "dl",
    "multi",
    "dubbed",
    "subbed",
];

/// How many of a word's parts are release words: 1 for `1080p`, 2 for
/// `Bluray-1080p`, 1 for `x264-GROUP`.
fn release_words(word: &str) -> usize {
    let known = |w: &str| {
        let number = |n: &str| (3..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
        RELEASE_WORDS.contains(&w)
            || w.strip_suffix(['p', 'i']).is_some_and(number)
            || w.split_once('x')
                .is_some_and(|(a, b)| number(a) && number(b))
    };
    let word = word.to_lowercase();
    if known(&word) {
        return 1;
    }
    word.split('-').filter(|part| known(part)).count()
}

/// `name` with everything in square or curly brackets blanked out. A place
/// in it is the same place in `name`.
fn without_groups(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut depth = 0u32;
    for c in name.chars() {
        let inside = depth > 0;
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => depth = depth.saturating_sub(1),
            _ if !inside => {
                out.push(c);
                continue;
            }
            _ => {}
        }
        out.extend(std::iter::repeat_n(' ', c.len_utf8()));
    }
    out
}

/// The words of `name` that are its title: separators become spaces, and
/// groups in brackets and release words are left out.
///
/// Two release words or more make it a release's name, which gives no title
/// after the first of them: `Heat.1080p.BluRay.DTS.5.1.x264-GROUP`. After
/// one, the words stay: `Party 4K part 2` isn't `Party 4K part 1`.
///
/// A release word that may be in a title is left out in capitals, as
/// releases write it, and where nothing else would be the title. After the
/// year (`late`) it always is.
fn title_words(name: &str, late: bool) -> String {
    let spaced = without_groups(name).replace(['.', '_'], " ");
    let mut words: Vec<&str> = spaced
        .split_whitespace()
        .map(|w| w.trim_matches(['(', ')']))
        .filter(|w| !w.is_empty())
        .collect();
    let released: usize = words.iter().map(|w| release_words(w)).sum();
    if released > 1 {
        words.truncate(words.iter().position(|w| release_words(w) > 0).unwrap_or(0));
    }
    words.retain(|w| release_words(w) == 0);

    let either = |w: &str| TITLE_WORDS_TOO.contains(&w.to_lowercase().as_str());
    let capitals = |w: &str| !w.contains(char::is_lowercase);
    let alone = released > 0 && words.iter().all(|w| either(w));
    let all_capitals = words.iter().all(|w| capitals(w));
    words.retain(|w| !(either(w) && (late || alone || (capitals(w) && !all_capitals))));
    words.join(" ").trim_matches([' ', '-', '–']).to_string()
}

/// `name` without the group that released it: `Heat (1995) [x264]-GROUP`.
fn without_release_group(name: &str) -> &str {
    name.rsplit_once("]-").map_or(name, |(rest, _)| rest)
}

/// The year in a name, and where it stands: the one in round brackets, or
/// else the last one before a release word or an edition: `2012.2009.1080p`
/// is *2012* of 2009.
fn find_year(name: &str) -> Option<(i32, usize, usize)> {
    let name = &without_groups(name);
    let words = words(name);
    let year = |&(a, b): &(usize, usize), oldest: i32| {
        let year: i32 = name[a..b].parse().ok().filter(|_| b - a == 4)?;
        // Not in a date (`2024-03-05`) or a range (`2001-2011`).
        let alone = !name[..a].ends_with('-') && !name[b..].starts_with('-');
        (alone && (oldest..=2039).contains(&year)).then_some((year, a, b))
    };
    words
        .iter()
        .filter(|w| name[..w.0].ends_with('('))
        .find_map(|w| year(w, 1888))
        .or_else(|| {
            let first = words.iter().position(|w| year(w, 1920).is_some())?;
            let plain = plain_words(name, &words);
            let end = (first + 1..words.len())
                .find(|&i| release_words(&plain[i]) > 0 || edition_at(&plain, i).is_some())
                .unwrap_or(words.len());
            words[first..end].iter().rev().find_map(|w| year(w, 1920))
        })
}

/// What a film's, a show's or a folder's name gives.
struct Named {
    title: String,
    /// The part of the title that stands before the year.
    before: String,
    year: Option<i32>,
    /// The year is in round brackets, as film and show folders have it.
    bracketed: bool,
}

/// Read a title and a year. A name that is only a year (`1923`) is a title.
fn read_name(name: &str) -> Named {
    let Some((year, start, end)) = find_year(name) else {
        let title = title_words(name, false);
        return Named {
            before: title.clone(),
            title,
            year: None,
            bracketed: false,
        };
    };
    let bracketed = name[..start].ends_with('(');
    let mut before = title_words(&name[..start], false);
    if before.is_empty() && bracketed {
        // `[REC] (2007)`
        before = title_words(&name[..start].replace(['[', ']'], " "), false);
    }
    let after = title_words(without_release_group(&name[end..]), true);
    let title = format!("{before} {after}").trim().to_string();
    if title.is_empty() && !bracketed {
        return Named {
            title: year.to_string(),
            before: year.to_string(),
            year: None,
            bracketed,
        };
    }
    Named {
        title,
        before,
        year: Some(year),
        bracketed,
    }
}

/// The edition in `{edition-Final Cut}`, wherever it stands.
fn tagged_edition(stem: &str) -> Option<String> {
    let at = stem.to_ascii_lowercase().find("{edition-")? + "{edition-".len();
    let name = &stem[at..at + stem[at..].find('}')?];
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let known = phrase_edition(&name).and_then(|(known, rest)| rest.is_empty().then_some(known));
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

/// The words of a name in lower case and without apostrophes, as
/// [`EDITIONS`] has them.
fn plain_words(name: &str, words: &[(usize, usize)]) -> Vec<String> {
    words
        .iter()
        .map(|&(a, b)| name[a..b].to_lowercase().replace(['\'', '’'], ""))
        .collect()
}

/// The edition named from word `i` on, and the word after it.
fn edition_at(plain: &[String], i: usize) -> Option<(&'static str, usize)> {
    let start = i + usize::from(plain[i] == "the");
    let (phrase, name) = EDITIONS.iter().find(|(phrase, _)| {
        plain[start..].len() >= phrase.len()
            && phrase.iter().zip(&plain[start..]).all(|(a, b)| a == b)
    })?;
    let end = start + phrase.len();
    let more = plain
        .get(end)
        .is_some_and(|w| matches!(w.as_str(), "cut" | "edition" | "version"));
    Some((name, end + usize::from(more)))
}

/// The known editions in `name`, and `name` without them.
fn phrase_edition(name: &str) -> Option<(String, String)> {
    let words = words(name);
    let plain = plain_words(name, &words);
    let (mut names, mut rest, mut kept, mut i) = (Vec::new(), String::new(), 0, 0);
    while i < plain.len() {
        let Some((edition, end)) = edition_at(&plain, i) else {
            i += 1;
            continue;
        };
        names.push(edition);
        rest.push_str(&name[kept..words[i].0]);
        kept = words[end - 1].1;
        i = end;
    }
    rest.push_str(&name[kept..]);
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
    let tagged = tagged_edition(stem);
    let year_end = find_year(stem).map_or(stem.len(), |(.., end)| end);
    match phrase_edition(&stem[year_end..]) {
        Some((name, rest)) => (tagged.or(Some(name)), stem[..year_end].to_string() + &rest),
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
    let after = match find_episode_pattern(stem).or_else(|| find_x_pattern(stem)) {
        Some((.., end)) => end,
        None => find_year(stem)?.2,
    };
    let from = words.iter().position(|w| w.0 >= after)?;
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

/// Find an `NxNN` pattern: `1x02`, `12x05`, `2024x05`. A picture's size
/// (`1280x720`) isn't one. Returns (season, episode, range).
fn find_x_pattern(stem: &str) -> Option<(i32, i32, usize, usize)> {
    let b = stem.as_bytes();
    (0..b.len()).find_map(|i| {
        if i > 0 && b[i - 1].is_ascii_digit() {
            return None;
        }
        let (season, x) = digits(b, i, 4)?;
        if !b.get(x)?.eq_ignore_ascii_case(&b'x') {
            return None;
        }
        let (episode, end) = digits(b, x + 1, 4)?;
        let numbers = match x - i {
            1 | 2 => 2..=3,
            4 => 2..=2,
            _ => return None,
        };
        numbers
            .contains(&(end - x - 1))
            .then_some((season, episode, i, end))
    })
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

/// "Season" in other languages, and British "Series".
const SEASON_WORDS: &[&str] = &[
    "series",
    "staffel",
    "saison",
    "temporada",
    "stagione",
    "seizoen",
    "sezon",
    "säsong",
    "сезон",
];

/// Parse a "Season 01" / "Season 1" / "S01" folder name, or "Series 1".
fn season_from_folder(name: &str) -> Option<i32> {
    let lower = name.to_lowercase();
    if let Some((word, number)) = lower.split_once(' ') {
        if SEASON_WORDS.contains(&word) {
            return number.parse().ok().filter(|n| (0..10_000).contains(n));
        }
    }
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

/// Is this path a sample: in a `Sample` folder, or named as one, as
/// `sample.mkv`, `film-sample.mkv` and `sample-film.mkv` are? *The Free
/// Sample* isn't.
pub fn is_sample(rel_path: &str) -> bool {
    let lower = rel_path.to_lowercase();
    let (dirs, file) = lower.rsplit_once('/').unwrap_or(("", &lower));
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    dirs.split('/').any(|d| matches!(d, "sample" | "samples"))
        || stem
            .strip_suffix("sample")
            .is_some_and(|rest| !rest.trim_end().ends_with(char::is_alphanumeric))
        || stem
            .strip_prefix("sample")
            .is_some_and(|rest| !rest.trim_start().starts_with(char::is_alphanumeric))
}

/// The folders extras are in, and what each holds.
const EXTRA_DIRS: &[(&str, &str)] = &[
    ("extras", "Extra"),
    ("extra", "Extra"),
    ("featurettes", "Featurette"),
    ("deleted scenes", "Deleted scene"),
    ("behind the scenes", "Behind the scenes"),
    ("trailers", "Trailer"),
    ("interviews", "Interview"),
    ("scenes", "Scene"),
    ("shorts", "Short"),
    ("other", "Extra"),
];

/// What a path says of an extra (D188).
#[derive(Debug, PartialEq, Eq)]
pub struct Extra {
    /// "Trailer", "Deleted scene".
    pub what: &'static str,
    /// How many of the path's folders are its film's or show's.
    pub(crate) title_dirs: usize,
}

/// A trailer or another extra: a video in a folder such as `Extras`, or a
/// `-trailer` file. A folder `Shorts` or `Other` at the top of a library is a
/// shelf of films.
pub fn read_extra(rel_path: &str) -> Option<Extra> {
    let (folders, file) = rel_path.rsplit_once('/').unwrap_or(("", rel_path));
    let dirs: Vec<String> = folders
        .split('/')
        .filter(|d| !d.is_empty())
        .map(str::to_lowercase)
        .collect();
    let holds = |depth: usize| {
        let dir = dirs[depth].as_str();
        let shelf = depth == 0 && matches!(dir, "shorts" | "other");
        let found = EXTRA_DIRS.iter().find(|(name, _)| !shelf && *name == dir);
        found.map(|(_, what)| *what)
    };
    let title_dirs = (0..dirs.len()).find(|&i| holds(i).is_some());
    let trailer = without_trailer(file).map(|_| "Trailer");
    Some(Extra {
        what: trailer.or_else(|| (0..dirs.len()).rev().find_map(holds))?,
        title_dirs: title_dirs.unwrap_or(dirs.len()),
    })
}

/// The video a trailer's file is named after: `Heat.mkv` for
/// `Heat-trailer.mkv`, and `.mkv` for `trailer.mkv`.
pub(crate) fn without_trailer(name: &str) -> Option<String> {
    const WORD: &str = "trailer";
    let lower = name.to_ascii_lowercase();
    let (stem, _) = lower.rsplit_once('.')?;
    if stem == WORD {
        return Some(name[WORD.len()..].to_string());
    }
    let at = lower
        .find("-trailer.")
        .or_else(|| lower.find(".trailer."))?;
    Some(format!("{}{}", &name[..at], &name[at + 1 + WORD.len()..]))
}

/// What an extra is called: the words of its file's name, without those of its
/// film or show, or else what it is.
pub(crate) fn extra_title(rel_path: &str, of: &ParsedName, what: &str) -> String {
    let file = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let named = without_trailer(file);
    let name = named.as_deref().unwrap_or(file);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let found = words(stem);
    let plain = plain_words(stem, &found);
    let title = of.series_title.as_deref().unwrap_or(&of.title);
    let own = plain_words(title, &words(title));
    let mut start = 0;
    if plain.starts_with(&own) {
        let year = |w: &String| of.year.is_some_and(|y| *w == y.to_string());
        start = own.len() + usize::from(plain.get(own.len()).is_some_and(year));
    }
    let left = found.get(start).map_or("", |&(at, _)| &stem[at..]);
    Some(title_words(left, false))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| what.to_string())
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
        })
        // `S1/S01E01.mkv`: better the season's folder than no name.
        .or(dirs.first().copied());
    let season_dir = (0..dirs.len()).rev().find_map(season_of);

    // The film *10x10 (2018)* isn't an episode.
    let film_year_after = |end: usize| {
        !show && find_year(stem).is_some_and(|(_, at, _)| at > end && stem[..at].ends_with('('))
    };
    let numbered = find_episode_pattern(stem)
        .or_else(|| find_x_pattern(stem).filter(|&(.., end)| !film_year_after(end)))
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
            // `[Group]_Show_-_101_[720p]`
            let spaced = stem.replace('_', " ");
            let (number, start, end) = find_running_number(&spaced).filter(|_| show)?;
            Some((season_dir.unwrap_or(1), number, start, end))
        })
    {
        let before = &stem[..start];
        let last = match dated {
            Some(_) => None,
            None => find_last_episode(stem, episode, end),
        };
        let after = &stem[last.map_or(end, |(_, to)| to)..];
        let named = read_name(before);
        let folder = title_dir.map(read_name);
        let year = named.year.or(folder.as_ref().and_then(|f| f.year));
        let series_title = Some(named.title)
            .filter(|t| !t.is_empty())
            .or(folder.map(|f| f.title))
            .unwrap_or_default();
        let ep_title = title_words(without_release_group(after), false);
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
    let named = read_name(&name);
    let same = |folder: &Named| normalize_key(&folder.before) == normalize_key(&named.before);
    let (title, year) = match title_dir.map(read_name) {
        // The folder names the film when the file gives no title, or no year.
        // A show's folder names the show, so there another title stands.
        Some(folder)
            if named.title.is_empty()
                || (named.year.is_none() && folder.year.is_some() && (!show || same(&folder))) =>
        {
            let title = if folder.bracketed {
                folder.before
            } else {
                folder.title
            };
            (title, named.year.or(folder.year))
        }
        // In the film's own folder, `Heat (1995)`, nothing after the year is
        // title (D171). Elsewhere it may tell two films apart.
        Some(folder) if folder.bracketed && folder.year == named.year && same(&folder) => {
            (named.before, named.year)
        }
        _ => (named.title, named.year),
    };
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

    /// D171: whatever the file is called, it is the same film, so a better
    /// copy keeps everyone's marks.
    #[test]
    fn a_films_quality_is_never_its_title() {
        let read = |path: &str| {
            let p = parse_file_name(path);
            (p.title, p.year)
        };
        let heat = ("Heat".to_string(), Some(1995));
        for name in [
            "Heat (1995).mkv",
            "Heat (1995) Bluray-1080p.mkv",
            "Heat (1995) WEBDL-1080p Proper.mkv",
            "Heat (1995) Remux-2160p.mkv",
            "Heat (1995) SDTV.avi",
            "Heat (1995) - [Bluray-1080p][DTS-HD MA 5.1][x264]-GROUP.mkv",
            "Heat (1995) {tmdb-949} [Bluray-1080p]-GROUP.mkv",
            "Heat.1995.1080p.BluRay.DTS-HD.MA.5.1.x264-GROUP.mkv",
            "Heat.1995.UHD.BluRay.2160p.HEVC.TrueHD.7.1.Atmos-GROUP.mkv",
            "Heat.1995.German.DL.1080p.BluRay.x264.mkv",
            "Heat.1995.REMASTERED.1080p.BluRay.x264-GROUP.mkv",
            "Heat 1995 720p BRRip YIFY.mp4",
            "Heat.1995.1280x720.mkv",
            "Heat (1995) 1920x800.mkv",
        ] {
            assert_eq!(read(name), heat, "loose: {name}");
            assert_eq!(read(&format!("Heat (1995)/{name}")), heat, "{name}");
        }
        // Its own folder settles words no list knows. Elsewhere they may
        // tell two files apart.
        for (name, loose) in [
            ("Heat (1995) Redux.mkv", "Heat Redux"),
            ("Heat.1995.YIFY.mkv", "Heat YIFY"),
        ] {
            assert_eq!(read(name).0, loose, "{name}");
            assert_eq!(read(&format!("Home/{name}")).0, loose, "{name}");
            assert_eq!(read(&format!("Heat (1995) {{tmdb-949}}/{name}")), heat);
        }
        for (a, b) in [
            (
                "Christmas 2019/Christmas 2019 morning.mp4",
                "Christmas 2019/Christmas 2019 evening.mp4",
            ),
            (
                "Home/Party 2019 4K part one.mp4",
                "Home/Party 2019 4K part two.mp4",
            ),
            ("Home/Party 4K 1.mp4", "Home/Party 4K 2.mp4"),
            ("Home/Trip 2019-07-01.mp4", "Home/Trip 2019-07-02.mp4"),
        ] {
            assert_ne!(read(a), read(b));
        }
    }

    #[test]
    fn a_title_keeps_words_that_releases_use_too() {
        for (path, title, year) in [
            (
                "Charlotte's Web (2006)/Charlotte's Web (2006).mkv",
                "Charlotte's Web",
                Some(2006),
            ),
            (
                "Charlottes.Web.2006.1080p.WEB-DL.x264.mkv",
                "Charlottes Web",
                Some(2006),
            ),
            ("Charlotte's Web.mkv", "Charlotte's Web", None),
            (
                "A Complete Unknown (2024) WEBDL-2160p.mkv",
                "A Complete Unknown",
                Some(2024),
            ),
            ("Unrated (2009).mkv", "Unrated", Some(2009)),
            ("THE PACK (2015).mkv", "THE PACK", Some(2015)),
            ("[REC] (2007)/[REC] (2007).mkv", "REC", Some(2007)),
            // In capitals beside a title, or with no title beside them.
            ("Heat.UNRATED.DVDRip.XviD-GRP.avi", "Heat", None),
            ("Heat.EXTENDED.1995.1080p.mkv", "Heat", Some(1995)),
            ("Heat (1995)/unrated.dvdrip.avi", "Heat", Some(1995)),
            // The last year before the quality.
            ("2012.2009.1080p.BluRay.x264.mkv", "2012", Some(2009)),
            (
                "Wonder.Woman.1984.2020.1080p.WEB-DL.mkv",
                "Wonder Woman 1984",
                Some(2020),
            ),
            (
                "2001.A.Space.Odyssey.1968.1080p.mkv",
                "2001 A Space Odyssey",
                Some(1968),
            ),
            ("1995 - Heat.mkv", "Heat", Some(1995)),
            ("Heat {tmdb-1995}.mkv", "Heat", None),
            // Older than 1920 only in brackets.
            (
                "A Trip to the Moon (1902).mkv",
                "A Trip to the Moon",
                Some(1902),
            ),
            ("The Legend of 1900.mkv", "The Legend of 1900", None),
            // A number that looks like an episode, before a film's year.
            ("10x10 (2018)/10x10 (2018).mkv", "10x10", Some(2018)),
        ] {
            let p = parse_file_name(path);
            assert_eq!((p.title.as_str(), p.year), (title, year), "{path}");
            assert_eq!(p.episode, None, "{path}");
        }
        for (path, show, season, episode, title) in [
            (
                "The Simpsons - 12x05 - Homer.mkv",
                "The Simpsons",
                12,
                5,
                "Homer",
            ),
            (
                "The.X-Files.10x01.720p.HDTV.x264-GRP.mkv",
                "The X-Files",
                10,
                1,
                "Episode 1",
            ),
            ("Formula.1.2024x05.Miami.mkv", "Formula 1", 2024, 5, "Miami"),
            ("Show.S01E02.640x480.avi", "Show", 1, 2, "Episode 2"),
            (
                "Web Therapy/Season 1/Web Therapy - S01E01.mkv",
                "Web Therapy",
                1,
                1,
                "Episode 1",
            ),
            ("The.Pack.S01E01.mkv", "The Pack", 1, 1, "Episode 1"),
            (
                "Show - S01E05 - The Web WEBDL-1080p.mkv",
                "Show",
                1,
                5,
                "The Web",
            ),
            (
                "Show - S01E05 - Ends [WEBDL-1080p][h264]-GROUP.mkv",
                "Show",
                1,
                5,
                "Ends",
            ),
            (
                "show.s01e05.proper.hdtv.xvid-lol.avi",
                "show",
                1,
                5,
                "Episode 5",
            ),
            (
                "Show - S01E04 - Summer of 1969.mkv",
                "Show",
                1,
                4,
                "Summer of 1969",
            ),
            // Folders that aren't the show's.
            ("Show/Series 1/S01E05.mkv", "Show", 1, 5, "Episode 5"),
            ("Show/Staffel 2/Episode 3.mkv", "Show", 2, 3, "Episode 3"),
            ("S4C News/S01E01.mkv", "S4C News", 1, 1, "Episode 1"),
        ] {
            let p = parse_show_file_name(path);
            assert_eq!(
                (
                    p.series_title.as_deref(),
                    p.season,
                    p.episode,
                    p.title.as_str()
                ),
                (Some(show), Some(season), Some(episode), title),
                "{path}"
            );
        }
        // A show's folder isn't the title of a file without a number.
        let p = parse_show_file_name("Who (2005)/Specials/The Christmas Invasion.mkv");
        assert_eq!((p.title.as_str(), p.year), ("The Christmas Invasion", None));
    }

    #[test]
    fn samples_and_extras_detected() {
        for sample in [
            "Movie (2020)/Sample/movie-sample.mkv",
            "Movie (2020)/movie.sample.mkv",
            "Movie (2020)/Movie (2020) sample.mkv",
            "Movie (2020)/sample-movie.mkv",
            "Movie (2020)/Sample.mkv",
        ] {
            assert!(is_sample(sample), "{sample}");
        }
        for title in [
            "The Free Sample (2012)/The Free Sample (2012).mkv",
            "Sample People (2000).mkv",
            "Show/Season 5/Show - S05E19 - The Sample.mkv",
        ] {
            assert!(!is_sample(title), "{title}");
        }
    }

    /// D188: what an extra is, the folder of its film or show, and its name.
    #[test]
    fn extras_say_what_they_are_and_whose() {
        for (path, what, folder, title) in [
            (
                "Heat (1995)/Extras/Heat (1995) - Making of.mkv",
                "Extra",
                "Heat (1995)",
                "Making of",
            ),
            (
                "Heat (1995)/extras/Deleted Scenes/The.Bank.1080p.BluRay.x264-GRP.mkv",
                "Deleted scene",
                "Heat (1995)",
                "The Bank",
            ),
            (
                "Heat (1995)/Trailers/Heat 1995 Trailer 2.mp4",
                "Trailer",
                "Heat (1995)",
                "Trailer 2",
            ),
            (
                "Heat (1995)/Heat (1995)-trailer.mkv",
                "Trailer",
                "Heat (1995)",
                "Trailer",
            ),
            (
                "Heat.1995.Trailer.1080p.WEB-DL.mkv",
                "Trailer",
                "",
                "Trailer",
            ),
            (
                "Heat (1995)/Other/trailer.mkv",
                "Trailer",
                "Heat (1995)",
                "Trailer",
            ),
            // *Heat* isn't the start of "Heating".
            (
                "Heat (1995)/Shorts/Heating up.mkv",
                "Short",
                "Heat (1995)",
                "Heating up",
            ),
            (
                "Shorts/Heat (1995)/Interviews/heat.mkv",
                "Interview",
                "Shorts/Heat (1995)",
                "Interview",
            ),
        ] {
            let read = read_extra(path).unwrap_or_else(|| panic!("{path}"));
            assert_eq!(read.what, what, "{path}");
            let dirs: Vec<&str> = path.split('/').collect();
            assert_eq!(dirs[..read.title_dirs].join("/"), folder, "{path}");
            let film = ParsedName {
                title: "Heat".into(),
                year: Some(1995),
                ..Default::default()
            };
            assert_eq!(extra_title(path, &film, what), title, "{path}");
        }
        for film in [
            "Heat (1995)/Heat (1995).mkv",
            "Shorts/Paperman (2012).mkv",
            "Other/Paperman (2012)/Paperman.mkv",
            "Trailer Park Boys/Season 1/Trailer.Park.Boys.S01E01.mkv",
        ] {
            assert_eq!(read_extra(film), None, "{film}");
        }
        let show = parse_file_name("Night Desk/Season 1/Night Desk - S01E01 - Pilot.mkv");
        let bloopers = "Night Desk/Season 1/Featurettes/Night.Desk.Bloopers.mkv";
        assert_eq!(extra_title(bloopers, &show, "Featurette"), "Bloopers");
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

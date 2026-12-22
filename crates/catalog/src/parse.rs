//! File-name parsing for *arr/TRaSH-style libraries (C3, C5).
//!
//! Handles the shapes Radarr/Sonarr produce:
//! - `Movies/Some Movie (2019)/Some Movie (2019) [Bluray-1080p].mkv`
//! - `Shows/Some Show (2020)/Season 01/Some Show - S01E02 - The Episode.mkv`
//! - `Some Show/Season 2024/Some Show - S2024E05.mkv`, `Some Show S01 E05.mkv`,
//!   and `Some Show/Some Show Season 1/Episode 5.mkv` (M7);
//! - `Some Show - Season 1/Some Show - 101 - The Episode.mkv` (D116);
//! - `Some Show 1x02.mkv`, and samples and extras folders (skipped by
//!   rule, never catalogued).
//!
//! Not grouped yet: a multi-part movie's `... - cd1.mkv` and
//! `... - cd2.mkv` are two items (REVIEW-2026-12-11 M7, Doc-4).
//!
//! This is deliberately a tokeniser, not a regex: release-tag
//! stripping is a denylist of known tokens, so an unknown word is
//! always treated as part of the title rather than swallowed.

/// The parser's version, kept on each video file whose name it read
/// (`media_files.parse_version`). A scan reads the name of an unchanged
/// file again, once, while its version is below this one (D117). Bump it
/// when a name that made a film now makes an episode.
///
/// - 1: M7's `S2024E05`, `S01 E05`, `Show Season 1/Episode 5` and
///   `Show - 101 - Title`.
pub const PARSE_VERSION: i32 = 1;

/// What a file name says about the item it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedName {
    pub title: String,
    pub year: Option<i32>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub episode_title: Option<String>,
    /// For episodes: the series title (from the file name when
    /// present, else the folder). For movies: same as `title`.
    pub series_title: Option<String>,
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

/// Find an `SxxExx` (or `SxxExxExx`) pattern in a file stem. The season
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
        let (episode, end) = digits(b, skip_separator(b, e + 1), 3)?;
        Some((season, episode, i, end))
    })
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
    let (episode, end) = digits(b, skip_separator(b, WORD.len()), 3)?;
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

/// Parse a "Season 01" / "Season 1" / "S01" folder name.
pub fn season_from_folder(name: &str) -> Option<i32> {
    let lower = name.to_lowercase();
    let num: String = lower
        .trim_start_matches("season")
        .trim_start_matches('s')
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if num.is_empty() {
        None
    } else {
        num.parse().ok()
    }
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
    let parts: Vec<&str> = rel_path.split('/').filter(|p| !p.is_empty()).collect();
    let file = parts.last().copied().unwrap_or("");
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    let dirs: Vec<&str> = parts[..parts.len().saturating_sub(1)].to_vec();

    // Skip the season folder ("Season N", "Some Show Season N") when
    // looking for a title folder. With no folder above it, the name in
    // front of its "Season N" is the title.
    let season_of =
        |d: &str| season_from_folder(d).or_else(|| split_season_suffix(d).map(|(_, n)| n));
    let title_dir = dirs
        .iter()
        .rev()
        .find(|d| season_of(d).is_none())
        .copied()
        .or_else(|| {
            dirs.iter()
                .rev()
                .find_map(|d| split_season_suffix(d).map(|(show, _)| show))
        });
    let season_dir = dirs.iter().rev().find_map(|d| season_of(d));

    if let Some((season, episode, start, end)) = find_episode_pattern(stem)
        .or_else(|| find_x_pattern(stem))
        .or_else(|| find_bare_episode(stem, season_dir))
        .or_else(|| find_numbered_episode(stem, dirs.last()?))
    {
        let before = &stem[..start];
        let after = &stem[end..];
        let (mut series_title, mut year) = clean_title(before);
        if series_title.is_empty() {
            if let Some(dir) = title_dir {
                let (t, y) = clean_title(dir);
                series_title = t;
                year = year.or(y);
            }
        } else if year.is_none() {
            if let Some(dir) = title_dir {
                let (_, y) = clean_title(dir);
                year = year.or(y);
            }
        }
        let (ep_title, _) = clean_title(after.trim_start_matches([' ', '-', '.', '_']));
        return ParsedName {
            title: if ep_title.is_empty() {
                format!("Episode {episode}")
            } else {
                ep_title.clone()
            },
            year,
            season: Some(season),
            episode: Some(episode),
            episode_title: if ep_title.is_empty() {
                None
            } else {
                Some(ep_title)
            },
            series_title: Some(series_title),
        };
    }

    // Movie (or an episode file with no pattern — treat as a
    // standalone item under its folder title).
    let (mut title, mut year) = clean_title(stem);
    if let Some(dir) = title_dir {
        let (dir_title, dir_year) = clean_title(dir);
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
        episode_title: None,
        series_title: None,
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

    #[test]
    fn season_folder_parsing() {
        assert_eq!(season_from_folder("Season 01"), Some(1));
        assert_eq!(season_from_folder("Season 12"), Some(12));
        assert_eq!(season_from_folder("Specials"), None);
    }
}

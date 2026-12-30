//! The scanner (C6 + C8).
//!
//! One library scan:
//! 1. Walk every root path (walker errors are recorded per root). A file
//!    that was renamed or moved keeps its row ([`follow_moves`]), and a
//!    title whose files are all called something else now keeps its item
//!    ([`rename_titles`]), so marks, places and matches stay (D171).
//! 2. For each video file, compare the (size, mtime) fingerprint
//!    with the stored row — unchanged files are skipped without
//!    probing. Changed/new files are probed and their streams and
//!    subtitle tracks replaced. An unchanged file's sidecar subtitles
//!    are still brought up to date: one added beside it is listed, one
//!    taken away is dropped (not under a root that didn't walk cleanly).
//!    An unchanged file an older probe read (`probe_version` below
//!    [`PROBE_VERSION`]) is probed again, once (T29): its streams are
//!    replaced, and the rest stands, since its bytes are the same
//!    ([`reprobe_unchanged`]). So is one whose last probe failed, once a
//!    day: a network share may have been away. ffprobe has a time limit
//!    (R8).
//!    An unchanged file an older parser read (`parse_version` below
//!    [`PARSE_VERSION`]) has its name read again, once. When its name
//!    now gives another item than its title's, the file moves there with
//!    its history ([`move_file`], D117, D134).
//! 3. Items are upserted by `stable_key` (parsed series/season/
//!    episode structure, or the movie grouping), so re-scanning
//!    the same tree changes nothing: the scan is idempotent. A trailer
//!    or another extra is an item under its film or show, found by its
//!    folder or name ([`owned_extras`], D188).
//! 4. Files that vanished are marked unavailable — but only under
//!    roots that walked cleanly in this run, so an unmounted disk
//!    can never mass-mark a library missing. Rows are never
//!    deleted: watch state (1.6) hangs off items, not files.
//! 5. A probed (new or changed) file is marked as not yet looked at
//!    by segment detection, and loses its fingerprint cache key; the
//!    server queues `DetectSegments` after the scan when any episode
//!    needs it (SEG2 `segments`, SEG3 `fingerprint`).
//! 6. Sidecars (XFER4, D14): every item's `*.parlour.json` files are
//!    read, and new or changed ones applied over what the file name
//!    gave — before any provider lookup, which only the metadata job
//!    does (`sidecar::sync`).
//! 7. NFOs (XFER6): every item's Kodi/Emby-style `.nfo` files are
//!    read, and new or changed ones give the item their title and
//!    provider ids where its sidecar doesn't carry them
//!    (`sidecar::nfo_sync`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::moves::{
    episode_keys, follow_moves, item_key, join_gone, move_file, rename_titles, Found,
};
use crate::parse::{
    extra_title, parse_file_name, parse_show_file_name, read_extra, sort_title, split_part,
    without_trailer, ParsedName, PARSE_VERSION,
};
use crate::probe::{probe_file, StreamProbe, SubtitleProbe, PROBE_LIMIT, PROBE_VERSION};
use crate::walk::{walk_library, DiscoveredVideo, SidecarSubtitle};

#[derive(Debug, Default, Serialize)]
pub struct ScanReport {
    pub seen_files: i32,
    pub unchanged_files: i32,
    /// New or changed files, probed.
    pub probed_files: i32,
    /// Unchanged files probed again because an older probe read them
    /// (T29). They count as unchanged too.
    pub reprobed_files: i32,
    pub created_items: i32,
    /// Files that are in another place now (D171), or that moved to the
    /// item their name gives, from a film or a wrongly named show (D117).
    pub moved_files: i32,
    pub missing_files: i32,
    pub skipped_samples: i32,
    /// Extras of no film or show here.
    pub skipped_extras: i32,
    /// Items whose sidecars were new or changed and were applied.
    pub sidecars_applied: i32,
    /// Items whose sidecars carried segments for another encode (a
    /// video of a different size), so the segments were left out.
    pub sidecar_segments_skipped: i32,
    /// Items whose `.nfo` files were new or changed and were applied
    /// (XFER6).
    pub nfos_applied: i32,
    pub errors: Vec<String>,
}

/// mtime at Postgres precision (microseconds) so fingerprint
/// comparisons are exact.
pub(crate) fn mtime_utc(t: std::time::SystemTime) -> DateTime<Utc> {
    let dt: DateTime<Utc> = t.into();
    DateTime::from_timestamp_micros(dt.timestamp_micros()).unwrap_or(dt)
}

/// A video file the catalog already holds.
#[derive(sqlx::FromRow)]
struct KnownFile {
    id: Uuid,
    size_bytes: i64,
    mtime: DateTime<Utc>,
    probe_version: i32,
    probe_failed: bool,
    /// It failed a day ago or more, so it is tried again (R25-21).
    probe_again: bool,
    parse_version: i32,
    part_index: Option<i32>,
    item_id: Uuid,
    parent_id: Option<Uuid>,
    stable_key: String,
}

/// The files that are parts of a film or episode (D159), by path: the path
/// without the part, and the part's number. A part counts only when its
/// folder has parts 1 and 2 of the same name, so a title that ends in
/// "Part 2" stays whole; or when it was one before (`known`), because a
/// film that lost a part keeps its name.
fn find_parts<'a>(
    videos: &'a [DiscoveredVideo],
    known: &HashSet<String>,
) -> HashMap<&'a str, (String, i32)> {
    let named: Vec<(&str, (String, i32))> = videos
        .iter()
        .filter_map(|v| Some((v.abs_path.as_str(), split_part(&v.rel_path)?)))
        .collect();
    let mut numbers: HashMap<String, HashSet<i32>> = HashMap::new();
    for (_, (whole, part)) in &named {
        numbers.entry(version_key(whole)).or_default().insert(*part);
    }
    named
        .into_iter()
        .filter(|(path, (whole, _))| {
            let found = &numbers[&version_key(whole)];
            found.contains(&1) && found.contains(&2) || known.contains(*path)
        })
        .collect()
}

/// What the parts of one version share: their path without the part and the
/// ending, in lower case.
fn version_key(whole: &str) -> String {
    let stem = whole.rfind('.').map_or(whole, |i| &whole[..i]);
    stem.to_lowercase()
}

/// Files that just became parts: a place saved in one was counted from the
/// start of that file, and is now counted from the start of the film. One
/// watched to its end isn't the whole film, unless it is the last part.
async fn place_in_whole(pool: &parlour_db::PgPool, files: &[Uuid]) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE user_data u SET
             position_ms = u.position_ms + COALESCE(p.start_ms, 0),
             duration_ms = COALESCE(p.total_ms, u.duration_ms),
             played = u.played AND (u.play_count = 0 OR p.last)
         FROM unnest($1::uuid[]) AS n(id)
         CROSS JOIN LATERAL (
             SELECT o.id, o.start_ms, o.total_ms,
                    o.part_index = max(o.part_index) OVER () AS last
             FROM parlour_parts(n.id) o) p
         WHERE p.id = n.id AND u.file_id = n.id",
    )
    .bind(files)
    .execute(pool)
    .await?;
    Ok(())
}

/// What a file's name says, and the key of the item it gives. A part of a
/// film goes by the film's name, `whole`.
fn read_name(shows: bool, rel_path: &str, whole: Option<&str>) -> (ParsedName, String) {
    let name = whole.unwrap_or(rel_path);
    let parsed = if shows {
        parse_show_file_name(name)
    } else {
        parse_file_name(name)
    };
    let key = item_key(&parsed, rel_path);
    (parsed, key)
}

/// [`read_name`] for a file the catalog has: `part` when it is one of a
/// film's.
pub(crate) fn read_known_name(shows: bool, rel_path: &str, part: bool) -> (ParsedName, String) {
    let whole = split_part(rel_path).filter(|_| part).map(|(w, _)| w);
    read_name(shows, rel_path, whole.as_deref())
}

/// Each extra that belongs to a title here (D188), by path: one of the
/// title's videos, and the extra's own name and key.
///
/// It is the title a trailer is named after, or else the only one in the
/// folder: of several, the only show.
fn owned_extras<'a>(
    extras: &'a [DiscoveredVideo],
    videos: &'a [DiscoveredVideo],
    names: &HashMap<&str, (ParsedName, String)>,
    shows: bool,
) -> HashMap<&'a str, (&'a str, (ParsedName, String))> {
    let title_key = |(parsed, key): &(ParsedName, String)| match episode_keys(parsed) {
        Some([series, ..]) => series,
        None => key.clone(),
    };
    let mut titles: HashMap<String, &str> = HashMap::new();
    let mut folders: HashMap<&Path, BTreeSet<String>> = HashMap::new();
    for video in videos {
        let key = title_key(&names[video.abs_path.as_str()]);
        let depth = video.rel_path.matches('/').count();
        for folder in Path::new(&video.abs_path).ancestors().skip(1).take(depth) {
            folders.entry(folder).or_default().insert(key.clone());
        }
        titles.entry(key).or_insert(&video.abs_path);
    }
    let owner = |extra: &'a DiscoveredVideo| {
        let read = read_extra(&extra.rel_path)?;
        let (dirs, file) = extra
            .rel_path
            .rsplit_once('/')
            .unwrap_or(("", &extra.rel_path));
        let named = without_trailer(file)
            .map(|name| title_key(&read_name(shows, &format!("{dirs}/{name}"), None)))
            .filter(|key| titles.contains_key(key));
        let above = extra.rel_path.matches('/').count() - read.title_dirs;
        let key = named.or_else(|| {
            let own = Path::new(&extra.abs_path).ancestors().skip(1 + above);
            let here = own
                .take(read.title_dirs)
                .find_map(|folder| folders.get(folder))?;
            let mut series = here.iter().filter(|key| key.starts_with("series:"));
            match (here.len(), series.next(), series.next()) {
                (1, ..) => here.first().cloned(),
                (_, Some(show), None) => Some(show.clone()),
                _ => None,
            }
        })?;
        let beside = titles[&key];
        let title = extra_title(&extra.rel_path, &names[beside].0, read.what);
        let name = ParsedName {
            title,
            ..Default::default()
        };
        let stem = Path::new(&extra.rel_path).with_extension("");
        let key = format!("extra:{}", stem.display());
        Some((extra.abs_path.as_str(), (beside, (name, key))))
    };
    extras.iter().filter_map(owner).collect()
}

struct ItemSpec<'a> {
    parent_id: Option<Uuid>,
    /// The show is matched, so a provider named its seasons and episodes.
    matched: bool,
    kind: &'a str,
    stable_key: &'a str,
    title: &'a str,
    year: Option<i32>,
    season: Option<i32>,
    episode: Option<i32>,
    episode_end: Option<i32>,
    aired_on: Option<chrono::NaiveDate>,
}

/// The item with this key: its id, whether it is new, and whether it is
/// matched. A matched title keeps its name and year when a file of it is
/// replaced: "The Vanishing" must not become "Episode 1" (R25-20).
async fn upsert_item(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    spec: ItemSpec<'_>,
) -> Result<(Uuid, bool, bool), sqlx::Error> {
    let parent_id = spec.parent_id;
    let kind = spec.kind;
    let stable_key = spec.stable_key;
    let title = spec.title;
    let year = spec.year;
    let season = spec.season;
    let episode = spec.episode;
    // "Episode 5" says nothing, so the file's own title may replace it.
    let row: (Uuid, bool, bool) = sqlx::query_as(
        "INSERT INTO media_items AS i
             (library_id, parent_id, kind, stable_key, title, sort_title, year,
              season_number, episode_number, episode_number_end, aired_on)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         ON CONFLICT (library_id, stable_key) DO UPDATE
             SET title = CASE WHEN ($12 OR i.metadata_status = 'matched')
                                   AND i.title !~ '^Episodes? [0-9]+'
                              THEN i.title ELSE EXCLUDED.title END,
                 sort_title = CASE WHEN ($12 OR i.metadata_status = 'matched')
                                        AND i.title !~ '^Episodes? [0-9]+'
                                   THEN i.sort_title ELSE EXCLUDED.sort_title END,
                 year = CASE WHEN $12 OR i.metadata_status = 'matched'
                             THEN COALESCE(i.year, EXCLUDED.year) ELSE EXCLUDED.year END,
                 parent_id = EXCLUDED.parent_id,
                 season_number = EXCLUDED.season_number,
                 episode_number = EXCLUDED.episode_number,
                 episode_number_end = EXCLUDED.episode_number_end,
                 aired_on = EXCLUDED.aired_on, updated_at = now()
         RETURNING i.id, (i.xmax = 0) AS inserted, i.metadata_status = 'matched'",
    )
    .bind(library_id)
    .bind(parent_id)
    .bind(kind)
    .bind(stable_key)
    .bind(title)
    .bind(sort_title(title))
    .bind(year)
    .bind(season)
    .bind(episode)
    .bind(spec.episode_end)
    .bind(spec.aired_on)
    .bind(spec.matched)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Resolve (creating as needed) the leaf item a file belongs to:
/// series -> season -> episode for episode files, one movie item
/// otherwise, or an extra of `title`. Returns (leaf item id, number of
/// items created).
///
/// Every item it upserts goes into `touched`: the upsert puts the
/// file name's title and year back on an unmatched one, so the sidecar
/// pass re-applies those items' sidecars.
async fn resolve_item(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    (parsed, key): &(ParsedName, String),
    title: Option<Uuid>,
    touched: &mut HashSet<Uuid>,
) -> Result<(Uuid, i32), sqlx::Error> {
    let mut created = 0;
    if let (Some(season), Some([series_key, season_key, episode_key])) =
        (parsed.season, episode_keys(parsed))
    {
        let series_title = parsed
            .series_title
            .clone()
            .unwrap_or_else(|| parsed.title.clone());
        let (series_id, ins, matched) = upsert_item(
            pool,
            library_id,
            ItemSpec {
                parent_id: None,
                matched: false,
                kind: "series",
                stable_key: &series_key,
                title: &series_title,
                year: parsed.year,
                season: None,
                episode: None,
                episode_end: None,
                aired_on: None,
            },
        )
        .await?;
        created += ins as i32;
        touched.insert(series_id);
        let season_title = format!("Season {season}");
        let (season_id, ins, _) = upsert_item(
            pool,
            library_id,
            ItemSpec {
                parent_id: Some(series_id),
                matched,
                kind: "season",
                stable_key: &season_key,
                title: &season_title,
                year: parsed.year,
                season: Some(season),
                episode: None,
                episode_end: None,
                aired_on: None,
            },
        )
        .await?;
        created += ins as i32;
        touched.insert(season_id);
        let (episode_id, ins, _) = upsert_item(
            pool,
            library_id,
            ItemSpec {
                parent_id: Some(season_id),
                matched,
                kind: "episode",
                stable_key: &episode_key,
                title: &parsed.title,
                year: parsed.year,
                season: Some(season),
                episode: parsed.episode,
                episode_end: parsed.episode_end,
                aired_on: parsed.air_date,
            },
        )
        .await?;
        created += ins as i32;
        touched.insert(episode_id);
        return Ok((episode_id, created));
    }

    let (id, ins, _) = upsert_item(
        pool,
        library_id,
        ItemSpec {
            parent_id: title,
            matched: false,
            kind: if title.is_some() { "extra" } else { "movie" },
            stable_key: key,
            title: &parsed.title,
            year: parsed.year,
            season: None,
            episode: None,
            episode_end: None,
            aired_on: None,
        },
    )
    .await?;
    created += ins as i32;
    touched.insert(id);
    Ok((id, created))
}

/// The message for a root that walked cleanly but held no file the
/// scan catalogues, while the catalog has files there (finding B).
pub fn empty_root_message(root: &str) -> String {
    format!(
        "{root}: the folder is empty, so nothing in it was marked missing. \
         If its disk isn't mounted, mount it and scan again."
    )
}

/// The walked roots whose folder holds nothing at all — no file, no
/// folder: what a mount point looks like when its disk isn't mounted.
/// (A library whose last film was deleted still has the film's folder,
/// or something else, and is marked as usual.)
pub(crate) fn empty_roots(walked_roots: &[String]) -> Vec<&str> {
    walked_roots
        .iter()
        .filter(|r| std::fs::read_dir(r.as_str()).is_ok_and(|mut e| e.next().is_none()))
        .map(String::as_str)
        .collect()
}

/// A library's folders, and the ones this scan read whole.
pub(crate) struct Roots {
    all: Vec<String>,
    trusted: Vec<String>,
}

impl Roots {
    /// `walked` are the folders that were read without an error.
    ///
    /// Review/fix loop (sullivan finding B): one that is **empty** — an empty
    /// mount point, a disk not mounted when the container started — while the
    /// catalog has available files under it is not trusted either. The scan
    /// lists [`empty_root_message`] as an error, so the admin sees why. (A
    /// root emptied down to nothing keeps its rows available until it holds
    /// something again or leaves the library: the price of never
    /// mass-marking a library from an unmounted disk.)
    pub(crate) async fn check(
        pool: &parlour_db::PgPool,
        library_id: Uuid,
        all: Vec<String>,
        walked: Vec<String>,
        job_id: Option<Uuid>,
        report: &mut ScanReport,
    ) -> Result<Roots, sqlx::Error> {
        let empty = empty_roots(&walked);
        for root in &empty {
            let (held,): (bool,) = sqlx::query_as(
                "SELECT EXISTS (SELECT 1 FROM media_files
                 WHERE library_id = $1 AND available AND starts_with(path, $2))",
            )
            .bind(library_id)
            .bind(format!("{}/", root.trim_end_matches('/')))
            .fetch_one(pool)
            .await?;
            if held {
                let why = empty_root_message(root);
                if let Some(job) = job_id {
                    let _ = parlour_jobs::add_error(pool, job, Some(root), &why).await;
                }
                report.errors.push(why);
            }
        }
        let trusted = walked
            .iter()
            .filter(|r| !empty.contains(&r.as_str()))
            .cloned()
            .collect();
        Ok(Roots { all, trusted })
    }

    /// Whether a file the scan didn't find is gone, and not only out of
    /// sight because a disk isn't mounted. One under a folder that has left
    /// the library is gone from it (R25-22).
    pub(crate) fn gone(&self, path: &str) -> bool {
        let under = |root: &String| Path::new(path).starts_with(root);
        self.trusted.iter().any(under) || !self.all.iter().any(under)
    }
}

/// C8: mark files that vanished unavailable ([`Roots::gone`]). Rows are
/// never deleted.
pub(crate) async fn mark_missing(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    seen_paths: &HashSet<String>,
    roots: &Roots,
    report: &mut ScanReport,
) -> Result<(), sqlx::Error> {
    let stored: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, path FROM media_files WHERE library_id = $1 AND available")
            .bind(library_id)
            .fetch_all(pool)
            .await?;
    for (file_id, path) in stored {
        if !seen_paths.contains(&path) && roots.gone(&path) {
            sqlx::query("UPDATE media_files SET available = false WHERE id = $1")
                .bind(file_id)
                .execute(pool)
                .await?;
            report.missing_files += 1;
        }
    }
    Ok(())
}

/// Bring a file's sidecar subtitle tracks in line with the sidecars
/// found beside it: add the ones not in `have` (the paths it has now)
/// and, when `remove_stale`, delete the ones no longer there. A track
/// that is still there keeps its row (and id).
async fn sync_sidecar_subtitles(
    conn: &mut sqlx::PgConnection,
    file_id: Uuid,
    found: &[SidecarSubtitle],
    have: &HashSet<String>,
    remove_stale: bool,
) -> Result<(), sqlx::Error> {
    if remove_stale {
        let keep: Vec<&str> = found.iter().map(|sc| sc.abs_path.as_str()).collect();
        if have.iter().any(|p| !keep.contains(&p.as_str())) {
            sqlx::query(
                "DELETE FROM subtitle_tracks
                 WHERE file_id = $1 AND source = 'sidecar' AND NOT (path = ANY($2))",
            )
            .bind(file_id)
            .bind(&keep)
            .execute(&mut *conn)
            .await?;
        }
    }
    // Review L5 (D113): a track listed before its format was read from
    // its contents (a `.sub` stored as `sub`) takes the format read now.
    let (kept_paths, kept_formats): (Vec<&str>, Vec<&str>) = found
        .iter()
        .filter(|sc| have.contains(&sc.abs_path))
        .map(|sc| (sc.abs_path.as_str(), sc.format.as_str()))
        .unzip();
    if !kept_paths.is_empty() {
        sqlx::query(
            "UPDATE subtitle_tracks t SET format = u.format
             FROM UNNEST($2::text[], $3::text[]) AS u(path, format)
             WHERE t.file_id = $1 AND t.source = 'sidecar' AND t.path = u.path
               AND t.format IS DISTINCT FROM u.format",
        )
        .bind(file_id)
        .bind(&kept_paths)
        .bind(&kept_formats)
        .execute(&mut *conn)
        .await?;
    }
    for sc in found.iter().filter(|sc| !have.contains(&sc.abs_path)) {
        sqlx::query(
            "INSERT INTO subtitle_tracks
                 (file_id, source, path, format, language, is_forced, is_sdh)
             VALUES ($1, 'sidecar', $2, $3, $4, $5, $6)",
        )
        .bind(file_id)
        .bind(&sc.abs_path)
        .bind(&sc.format)
        .bind(&sc.language)
        .bind(sc.is_forced)
        .bind(sc.is_sdh)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Scan one library. `job_id`, when set, receives progress + errors
/// as the scan runs (C6: progress visible in admin). Audiobooks
/// libraries go to their own scanner (Phase 10, AB2).
pub async fn scan_library(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    job_id: Option<Uuid>,
) -> Result<ScanReport, sqlx::Error> {
    scan_library_with(pool, library_id, job_id, &ScanOptions::default()).await
}

/// What a scan may use beyond the database.
#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// The artwork cache. Audiobook scans extract embedded cover art
    /// into it (AB6); without one they don't.
    pub artwork_dir: Option<std::path::PathBuf>,
    /// How long one ffprobe, or one cover extraction, may run (R8):
    /// [`PROBE_LIMIT`] when unset. Tests set a short one.
    pub probe_limit: Option<Duration>,
}

/// Library kinds the schema accepts but Parlour doesn't catalogue yet
/// (review/fix loop, sullivan finding A): a scan of one walks nothing.
pub const UNCATALOGUED_KINDS: &[&str] = &["ebooks"];

/// Whether a library of this kind has no catalogue yet.
pub fn is_uncatalogued_kind(kind: &str) -> bool {
    UNCATALOGUED_KINDS.contains(&kind)
}

/// What a scan of such a library says, plainly, to the admin.
pub fn uncatalogued_message(kind: &str) -> String {
    format!(
        "Parlour doesn't catalogue {kind} yet, so this library's files are not read. \
         Its folders and grants are kept for when it does."
    )
}

/// The libraries being scanned.
static SCANNING: LazyLock<Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Mutex::default);

/// [`scan_library`] with options.
///
/// A library is scanned once at a time. A second scan waits for the first
/// and then walks the folders itself: two at once would each mark what the
/// other had just found as missing (R25-23).
pub async fn scan_library_with(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    job_id: Option<Uuid>,
    options: &ScanOptions,
) -> Result<ScanReport, sqlx::Error> {
    let turn = SCANNING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(library_id)
        .or_default()
        .clone();
    let _turn = turn.lock().await;
    let kind: Option<(String,)> = sqlx::query_as("SELECT kind FROM libraries WHERE id = $1")
        .bind(library_id)
        .fetch_optional(pool)
        .await?;
    // A podcasts library's rows come from its feeds (POD2), and its
    // folder is the podcast store downloads are written into (POD3):
    // a scan must never catalogue those files as videos. A Live TV
    // library (LTV1) has no folders at all; its channels come from
    // its sources, so there is nothing to walk and nothing to report
    // missing. A radio library (LTV10) is the same.
    if matches!(kind, Some((ref k,)) if k == "podcasts" || k == "livetv" || k == "radio") {
        return Ok(ScanReport::default());
    }
    // Ebooks have no catalogue yet (ROADMAP, "Growth after that"): no
    // item kind holds them. Walking them as videos found nothing
    // (sullivan, 2026-11-27, finding A) — or, worse, would have
    // catalogued a trailer as a movie. Nothing is walked, and the report
    // says why.
    if let Some((k,)) = kind.as_ref().filter(|(k,)| is_uncatalogued_kind(k)) {
        let why = uncatalogued_message(k);
        if let Some(job) = job_id {
            let _ = parlour_jobs::add_error(pool, job, None, &why).await;
        }
        return Ok(ScanReport {
            errors: vec![why],
            ..ScanReport::default()
        });
    }
    let probe_limit = options.probe_limit.unwrap_or(PROBE_LIMIT);
    if matches!(kind, Some((ref k,)) if k == "music") {
        return crate::music::scan_music(
            pool,
            library_id,
            job_id,
            options.artwork_dir.as_deref(),
            probe_limit,
        )
        .await;
    }
    if matches!(kind, Some((ref k,)) if k == "audiobooks") {
        return crate::audiobooks::scan_audiobooks(
            pool,
            library_id,
            job_id,
            options.artwork_dir.as_deref(),
            probe_limit,
        )
        .await;
    }
    let shows = matches!(kind, Some((ref k,)) if k == "shows");
    let mut report = ScanReport::default();

    let paths: Vec<(String,)> =
        sqlx::query_as("SELECT path FROM library_paths WHERE library_id = $1 ORDER BY path")
            .bind(library_id)
            .fetch_all(pool)
            .await?;
    if paths.is_empty() {
        report
            .errors
            .push("library has no paths configured".to_string());
        return Ok(report);
    }

    // Walk all roots first: totals are known before probing starts,
    // and missing-marking can be scoped to roots that walked clean.
    let mut videos = Vec::new();
    let mut extras = Vec::new();
    let mut sidecars: HashMap<PathBuf, Vec<SidecarSubtitle>> = HashMap::new();
    let mut walked_roots: Vec<String> = Vec::new();
    // Videos under a root that didn't walk cleanly: a sidecar the walk
    // missed there isn't taken as removed.
    let mut unclean: HashSet<String> = HashSet::new();
    for (root,) in &paths {
        let result = walk_library(Path::new(root));
        if result.errors.is_empty() {
            walked_roots.push(root.clone());
        } else {
            let read = result.videos.iter().chain(&result.extras);
            unclean.extend(read.map(|v| v.abs_path.clone()));
        }
        for e in &result.errors {
            report.errors.push(format!("{root}: {e}"));
            if let Some(job) = job_id {
                let _ = parlour_jobs::add_error(pool, job, Some(root), e).await;
            }
        }
        report.skipped_samples += result.skipped_samples as i32;
        for sc in result.sidecars {
            sidecars
                .entry(Path::new(root).join(&sc.video_stem_rel))
                .or_default()
                .push(sc);
        }
        videos.extend(result.videos);
        extras.extend(result.extras);
    }

    let all_walked = walked_roots.len() == paths.len();
    let roots = Roots::check(
        pool,
        library_id,
        paths.into_iter().map(|(root,)| root).collect(),
        walked_roots,
        job_id,
        &mut report,
    )
    .await?;

    let were_parts: Vec<String> = sqlx::query_scalar(
        "SELECT path FROM media_files WHERE library_id = $1 AND part_index IS NOT NULL",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    let parts = find_parts(&videos, &were_parts.into_iter().collect());
    let mut new_parts: Vec<Uuid> = Vec::new();
    let names: HashMap<&str, (ParsedName, String)> = videos
        .iter()
        .map(|v| {
            let whole = parts.get(v.abs_path.as_str()).map(|(w, _)| w.as_str());
            (v.abs_path.as_str(), read_name(shows, &v.rel_path, whole))
        })
        .collect();

    let owned = owned_extras(&extras, &videos, &names, shows);
    report.skipped_extras = (extras.len() - owned.len()) as i32;
    // The extras last, when their titles are there.
    let mut files: Vec<&DiscoveredVideo> = videos.iter().chain(&extras).collect();
    files.retain(|f| names.contains_key(&*f.abs_path) || owned.contains_key(&*f.abs_path));

    // Before any file is looked at by itself: which were only renamed, and
    // which titles have another name now (D171).
    let mut touched: HashSet<Uuid> = HashSet::new();
    let found = files.iter().copied().map(Found::from);
    let mut moved = follow_moves(pool, library_id, found, &roots).await?;
    rename_titles(pool, library_id, &names, &moved, &mut touched).await?;

    let total = files.len() as i32;
    if let Some(job) = job_id {
        let _ = parlour_jobs::set_progress(pool, job, 0, total).await;
    }

    // The sidecar subtitles each file has now, so an unchanged file's
    // can be brought up to date without a query per file.
    let mut stored_sidecars: HashMap<Uuid, HashSet<String>> = HashMap::new();
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT t.file_id, t.path FROM subtitle_tracks t
         JOIN media_files f ON f.id = t.file_id
         WHERE f.library_id = $1 AND t.source = 'sidecar' AND t.path IS NOT NULL",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    for (file_id, path) in rows {
        stored_sidecars.entry(file_id).or_default().insert(path);
    }

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut done = 0i32;
    for video in files {
        done += 1;
        seen_paths.insert(video.abs_path.clone());
        // Sidecar subtitles belonging to this file (same stem).
        let stem_abs = Path::new(&video.abs_path).with_extension("");
        let file_sidecars: &[SidecarSubtitle] =
            sidecars.get(&stem_abs).map(Vec::as_slice).unwrap_or(&[]);
        report.seen_files += 1;
        let mtime = mtime_utc(video.mtime);
        let size = video.size_bytes as i64;

        // Fingerprint check (C3): unchanged -> no probe, just seen. One
        // an older probe read is probed again, once (T29).
        let existing: Option<KnownFile> = sqlx::query_as(
            "SELECT f.id, f.size_bytes, f.mtime, f.probe_version,
                    f.probe_error IS NOT NULL AS probe_failed,
                    f.probe_error IS NOT NULL
                        AND f.updated_at < now() - interval '20 hours' AS probe_again,
                    f.parse_version,
                    f.part_index, f.item_id, i.parent_id, i.stable_key
             FROM media_files f JOIN media_items i ON i.id = f.item_id
             WHERE f.library_id = $1 AND f.path = $2",
        )
        .bind(library_id)
        .bind(&video.abs_path)
        .fetch_optional(pool)
        .await?;
        let unchanged = |f: &KnownFile| f.size_bytes == size && f.mtime == mtime;
        let part = parts.get(video.abs_path.as_str());
        let part_index = part.map(|(_, n)| *n);
        let part_key = part.map(|(whole, _)| version_key(whole));
        let (name, title) = match owned.get(video.abs_path.as_str()) {
            None => (&names[video.abs_path.as_str()], None),
            Some((beside, name)) => {
                let title: Uuid = sqlx::query_scalar(
                    "SELECT COALESCE(s.parent_id, i.id)
                     FROM media_files f JOIN media_items i ON i.id = f.item_id
                     LEFT JOIN media_items s ON s.id = i.parent_id
                     WHERE f.library_id = $1 AND f.path = $2",
                )
                .bind(library_id)
                .bind(beside)
                .fetch_one(pool)
                .await?;
                (name, Some(title))
            }
        };
        // A file becomes a part when its sibling turns up. It stays one
        // when the sibling is gone: the film is then missing something,
        // not renamed. An extra's folder can have another film now.
        let reread = |f: &KnownFile| {
            f.parse_version < PARSE_VERSION
                || (part.is_some() && f.part_index != part_index)
                || (title.is_some() && f.parent_id != title)
        };
        let (parsed, key) = name;
        // The item this file is under, when its name now gives another.
        let misfiled = existing
            .as_ref()
            .filter(|f| (!unchanged(f) || reread(f)) && f.stable_key != *key)
            .map(|f| (f.id, f.item_id));
        if let Some(known) = existing {
            let file_id = known.id;
            if part.is_some() && known.part_index.is_none() {
                new_parts.push(file_id);
                // Only the first could be played before.
                if part_index == Some(1) {
                    sqlx::query(
                        "UPDATE user_data SET file_id = $1 WHERE item_id = $2 AND file_id IS NULL",
                    )
                    .bind(file_id)
                    .bind(known.item_id)
                    .execute(pool)
                    .await?;
                }
            }
            if unchanged(&known) {
                report.unchanged_files += 1;
                sqlx::query(
                    "UPDATE media_files SET available = true, last_seen_at = now() WHERE id = $1",
                )
                .bind(file_id)
                .execute(pool)
                .await?;
                if reread(&known) {
                    let to = match misfiled.is_some() || title.is_some() {
                        true => {
                            Some(resolve_item(pool, library_id, name, title, &mut touched).await?)
                        }
                        false => None,
                    };
                    let mut tx = pool.begin().await?;
                    if let Some((to, created)) = to.filter(|_| misfiled.is_some()) {
                        move_file(&mut tx, file_id, known.item_id, to).await?;
                        report.created_items += created;
                        moved.insert(video.abs_path.clone());
                    } else if parsed.episode.is_some() {
                        // The same episode: it may hold more (D134) or be
                        // split (D159), and its title may have been misread,
                        // unless a provider gave it.
                        sqlx::query(
                            "UPDATE media_items e SET episode_number_end = $2,
                                 title = CASE WHEN sr.metadata_status = 'matched'
                                              THEN e.title ELSE $3 END,
                                 sort_title = CASE WHEN sr.metadata_status = 'matched'
                                                   THEN e.sort_title ELSE $4 END,
                                 updated_at = now()
                             FROM media_items se JOIN media_items sr ON sr.id = se.parent_id
                             WHERE e.id = $1 AND se.id = e.parent_id",
                        )
                        .bind(known.item_id)
                        .bind(parsed.episode_end)
                        .bind(&parsed.title)
                        .bind(sort_title(&parsed.title))
                        .execute(&mut *tx)
                        .await?;
                        touched.insert(known.item_id);
                    }
                    sqlx::query(
                        "UPDATE media_files SET parse_version = $2, edition = $3,
                                part_index = $4, version_key = $5 WHERE id = $1",
                    )
                    .bind(file_id)
                    .bind(PARSE_VERSION)
                    .bind(&parsed.edition)
                    .bind(part_index)
                    .bind(&part_key)
                    .execute(&mut *tx)
                    .await?;
                    tx.commit().await?;
                }
                if known.probe_version < PROBE_VERSION || known.probe_again {
                    let reprobe = Reprobe {
                        file_id,
                        failed_before: known.probe_failed,
                        limit: probe_limit,
                        job_id,
                    };
                    reprobe_unchanged(pool, video, &reprobe, &mut report).await?;
                }
                // A subtitle dropped beside (or taken from beside) a
                // file that hasn't changed still counts.
                let have = stored_sidecars.remove(&file_id).unwrap_or_default();
                sync_sidecar_subtitles(
                    &mut *pool.acquire().await?,
                    file_id,
                    file_sidecars,
                    &have,
                    !unclean.contains(&video.abs_path),
                )
                .await?;
                if let Some(job) = job_id {
                    let _ = parlour_jobs::set_progress(pool, job, done, total).await;
                }
                continue;
            }
        }

        let (item_id, created) = resolve_item(pool, library_id, name, title, &mut touched).await?;
        report.created_items += created;

        // Probe (C4). A probe failure still catalogues the file —
        // the item exists, probe_error says why streams are empty.
        let (probe, probe_error) = match probe_file(Path::new(&video.abs_path), probe_limit).await {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e)),
        };
        if let Some(e) = &probe_error {
            report.errors.push(format!("{}: {e}", video.rel_path));
            if let Some(job) = job_id {
                let _ = parlour_jobs::add_error(pool, job, Some(&video.rel_path), e).await;
            }
        }
        report.probed_files += 1;

        let (container, duration_ms) = match &probe {
            Some(p) => (p.container.clone(), p.duration_ms),
            None => (None, None),
        };
        // A new or changed file has not had segment detection
        // (SEG2): `segments_detected_at` starts NULL on insert and is
        // cleared on re-probe, so the job queued after this scan
        // looks at it again. Its `file_hash` (SEG3's fingerprint
        // cache key) described the old bytes, so it goes too.
        // Review M6: the row, its streams and its subtitle tracks are one
        // transaction. A stop or an error between them used to leave the
        // file with its new size and mtime but no streams, so the next
        // scan took it for unchanged. Now it keeps its old state and is
        // probed again.
        let mut tx = pool.begin().await?;
        if let Some((file_id, from)) = misfiled {
            move_file(&mut tx, file_id, from, item_id).await?;
            moved.insert(video.abs_path.clone());
        }
        let (file_id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO media_files
                 (item_id, library_id, path, relative_path, size_bytes, mtime,
                  container, duration_ms, probe_error, probe_version, parse_version,
                  edition, part_index, version_key, available, last_seen_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, true, now())
             ON CONFLICT (library_id, path) DO UPDATE
                 SET item_id = EXCLUDED.item_id, relative_path = EXCLUDED.relative_path,
                     size_bytes = EXCLUDED.size_bytes, mtime = EXCLUDED.mtime,
                     container = EXCLUDED.container, duration_ms = EXCLUDED.duration_ms,
                     probe_error = EXCLUDED.probe_error,
                     probe_version = EXCLUDED.probe_version,
                     parse_version = EXCLUDED.parse_version, edition = EXCLUDED.edition,
                     part_index = EXCLUDED.part_index, version_key = EXCLUDED.version_key,
                     available = true,
                     segments_detected_at = NULL, file_hash = NULL,
                     last_seen_at = now(), updated_at = now()
             RETURNING id",
        )
        .bind(item_id)
        .bind(library_id)
        .bind(&video.abs_path)
        .bind(&video.rel_path)
        .bind(size)
        .bind(mtime)
        .bind(&container)
        .bind(duration_ms)
        .bind(&probe_error)
        .bind(PROBE_VERSION)
        .bind(PARSE_VERSION)
        .bind(&parsed.edition)
        .bind(part_index)
        .bind(&part_key)
        .fetch_one(&mut *tx)
        .await?;

        // Streams/subtitles are replaced wholesale for a re-probed file.
        sqlx::query("DELETE FROM media_streams WHERE file_id = $1")
            .bind(file_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM subtitle_tracks WHERE file_id = $1")
            .bind(file_id)
            .execute(&mut *tx)
            .await?;
        if let Some(p) = &probe {
            insert_streams(&mut tx, file_id, &p.streams).await?;
            insert_embedded_subtitles(&mut tx, file_id, &p.subtitles).await?;
        }
        // Its tracks were all deleted above: add every sidecar.
        sync_sidecar_subtitles(&mut tx, file_id, file_sidecars, &HashSet::new(), false).await?;
        tx.commit().await?;

        if let Some(job) = job_id {
            let _ = parlour_jobs::set_progress(pool, job, done, total).await;
        }
    }

    report.moved_files = moved.len() as i32;
    if !new_parts.is_empty() {
        place_in_whole(pool, &new_parts).await?;
    }

    // C8: mark vanished files unavailable. Never delete the row.
    mark_missing(pool, library_id, &seen_paths, &roots, &mut report).await?;
    join_gone(pool, library_id, |rel_path, part| {
        read_known_name(shows, rel_path, part).1
    })
    .await?;
    // Item availability follows its files (leaves), then rolls up.
    sqlx::query(
        "UPDATE media_items i SET available = EXISTS (
             SELECT 1 FROM media_files f WHERE f.item_id = i.id AND f.available
         ) WHERE i.library_id = $1 AND i.kind IN ('movie', 'episode', 'extra')",
    )
    .bind(library_id)
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE media_items i SET available = EXISTS (
             SELECT 1 FROM media_items c WHERE c.parent_id = i.id AND c.available
         ) WHERE i.library_id = $1 AND i.kind = 'season'",
    )
    .bind(library_id)
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE media_items i SET available = EXISTS (
             SELECT 1 FROM media_items c WHERE c.parent_id = i.id AND c.available
         ) WHERE i.library_id = $1 AND i.kind = 'series'",
    )
    .bind(library_id)
    .execute(pool)
    .await?;

    // XFER4: sidecars, once every file is catalogued and the vanished
    // ones are marked (only available files' sidecars are read).
    crate::sidecar::sync::read_library_sidecars(
        pool,
        library_id,
        &mut touched,
        all_walked,
        job_id,
        &mut report,
    )
    .await?;
    // XFER6: NFOs, after the sidecars, so a field the sidecar carries
    // is never taken from an NFO.
    crate::sidecar::nfo_sync::read_library_nfos(
        pool,
        library_id,
        &mut touched,
        all_walked,
        job_id,
        &mut report,
    )
    .await?;

    Ok(report)
}

/// Write a probed video file's streams (C4), with T29's facts for a
/// video stream. The audiobook scanner writes its own, audio only.
async fn insert_streams(
    conn: &mut sqlx::PgConnection,
    file_id: Uuid,
    streams: &[StreamProbe],
) -> Result<(), sqlx::Error> {
    for s in streams {
        sqlx::query(
            "INSERT INTO media_streams
                 (file_id, stream_index, kind, codec, width, height, hdr_format,
                  language, title, channels, bit_rate, is_default,
                  bit_depth, dv_profile, dv_compat, frame_rate, rotation)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                     $13, $14, $15, $16, $17)",
        )
        .bind(file_id)
        .bind(s.index)
        .bind(&s.kind)
        .bind(&s.codec)
        .bind(s.width)
        .bind(s.height)
        .bind(&s.hdr_format)
        .bind(&s.language)
        .bind(&s.title)
        .bind(s.channels)
        .bind(s.bit_rate)
        .bind(s.is_default)
        .bind(s.bit_depth)
        .bind(s.dv_profile)
        .bind(s.dv_compat)
        .bind(s.frame_rate)
        .bind(s.rotation)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn insert_embedded_subtitles(
    conn: &mut sqlx::PgConnection,
    file_id: Uuid,
    subtitles: &[SubtitleProbe],
) -> Result<(), sqlx::Error> {
    for sub in subtitles {
        sqlx::query(
            "INSERT INTO subtitle_tracks
                 (file_id, stream_index, source, format, language, title,
                  is_forced, is_default, is_sdh)
             VALUES ($1, $2, 'embedded', $3, $4, $5, $6, $7, $8)",
        )
        .bind(file_id)
        .bind(sub.index)
        .bind(&sub.format)
        .bind(&sub.language)
        .bind(&sub.title)
        .bind(sub.is_forced)
        .bind(sub.is_default)
        .bind(sub.is_sdh)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// What [`reprobe_unchanged`] needs about the file and the scan.
struct Reprobe {
    file_id: Uuid,
    /// Its last probe failed, so it has no streams or embedded
    /// subtitles to keep.
    failed_before: bool,
    limit: Duration,
    job_id: Option<Uuid>,
}

/// T29: probe an unchanged file again, because an older probe read it.
///
/// Its bytes are the same, so only what the probe gives is replaced: the
/// container, the duration and the streams. Its subtitle tracks stand and
/// keep their ids, which a cached subtitle is filed under (T21), and so
/// do its segment detection and fingerprint (SEG2, SEG3). A file whose
/// last probe failed has no embedded subtitle tracks, so it gets them.
///
/// When the probe fails, a file that read well before is left as it was,
/// to be probed again at the next scan: a mount that stopped answering
/// mustn't cost a file its streams. A file whose last probe failed too
/// takes the new error, and is tried once a day (R25-21): one that hangs
/// ffprobe costs a minute each time.
async fn reprobe_unchanged(
    pool: &parlour_db::PgPool,
    video: &DiscoveredVideo,
    file: &Reprobe,
    report: &mut ScanReport,
) -> Result<(), sqlx::Error> {
    report.reprobed_files += 1;
    let probe = match probe_file(Path::new(&video.abs_path), file.limit).await {
        Ok(probe) => probe,
        Err(e) => {
            report.errors.push(format!("{}: {e}", video.rel_path));
            if let Some(job) = file.job_id {
                let _ = parlour_jobs::add_error(pool, job, Some(&video.rel_path), &e).await;
            }
            if file.failed_before {
                sqlx::query(
                    "UPDATE media_files SET probe_error = $2, probe_version = $3,
                         updated_at = now()
                     WHERE id = $1",
                )
                .bind(file.file_id)
                .bind(&e)
                .bind(PROBE_VERSION)
                .execute(pool)
                .await?;
            }
            return Ok(());
        }
    };
    // In one transaction, so a viewer never finds the file without its
    // streams.
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE media_files SET container = $2, duration_ms = $3, probe_error = NULL,
             probe_version = $4, updated_at = now()
         WHERE id = $1",
    )
    .bind(file.file_id)
    .bind(&probe.container)
    .bind(probe.duration_ms)
    .bind(PROBE_VERSION)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM media_streams WHERE file_id = $1")
        .bind(file.file_id)
        .execute(&mut *tx)
        .await?;
    insert_streams(&mut tx, file.file_id, &probe.streams).await?;
    if file.failed_before {
        sqlx::query("DELETE FROM subtitle_tracks WHERE file_id = $1 AND source = 'embedded'")
            .bind(file.file_id)
            .execute(&mut *tx)
            .await?;
        insert_embedded_subtitles(&mut tx, file.file_id, &probe.subtitles).await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod finding_tests {
    use super::*;

    #[test]
    fn only_a_root_with_nothing_in_it_is_empty() {
        let base = std::env::temp_dir().join(format!("parlour-empty-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let bare = base.join("bare");
        let with_folder = base.join("with-folder");
        std::fs::create_dir_all(&bare).unwrap();
        // A film's folder left behind after its file was deleted.
        std::fs::create_dir_all(with_folder.join("Film (2020)")).unwrap();
        let roots: Vec<String> = [&bare, &with_folder, &base.join("gone")]
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let empty = empty_roots(&roots);
        let _ = std::fs::remove_dir_all(&base);
        // A folder that can't be read isn't "empty" here: its walk failed
        // already, so it was never trusted.
        assert_eq!(empty, vec![roots[0].as_str()]);
    }

    #[test]
    fn only_ebooks_are_not_catalogued() {
        assert!(is_uncatalogued_kind("ebooks"));
        for k in [
            "movies",
            "shows",
            "audiobooks",
            "music",
            "podcasts",
            "livetv",
            "radio",
        ] {
            assert!(!is_uncatalogued_kind(k), "{k}");
        }
        assert!(uncatalogued_message("ebooks").contains("ebooks"));
    }
}

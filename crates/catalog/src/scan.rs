//! The scanner (C6 + C8).
//!
//! One library scan:
//! 1. Walk every root path (walker errors are recorded per root).
//! 2. For each video file, compare the (size, mtime) fingerprint
//!    with the stored row — unchanged files are skipped without
//!    probing. Changed/new files are probed and their streams and
//!    subtitle tracks replaced. An unchanged file's sidecar subtitles
//!    are still brought up to date: one added beside it is listed, one
//!    taken away is dropped (not under a root that didn't walk cleanly).
//!    An unchanged file an older probe read (`probe_version` below
//!    [`PROBE_VERSION`]) is probed again, once (T29): its streams are
//!    replaced, and the rest stands, since its bytes are the same
//!    ([`reprobe_unchanged`]). ffprobe has a time limit (R8).
//!    An unchanged file an older parser read (`parse_version` below
//!    [`PARSE_VERSION`]) has its name read again, once. When its name
//!    now gives another item, that item is renamed ([`rekey_item`]) or
//!    the file moves there with its history ([`move_file`], D117, D134).
//! 3. Items are upserted by `stable_key` (parsed series/season/
//!    episode structure, or the movie grouping), so re-scanning
//!    the same tree changes nothing: the scan is idempotent.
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

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::parse::{
    normalize_key, parse_file_name, parse_show_file_name, sort_title, split_part, ParsedName,
    PARSE_VERSION,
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
    /// Files that moved to the item their name gives now, from a film or
    /// a wrongly named show (D117, D134).
    pub moved_files: i32,
    pub missing_files: i32,
    pub skipped_samples: i32,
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
fn mtime_utc(t: std::time::SystemTime) -> DateTime<Utc> {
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
    parse_version: i32,
    part_index: Option<i32>,
    item_id: Uuid,
    stable_key: String,
}

/// The files that are parts of a film or episode (D159), by path: the path
/// without the part, and the part's number. A part counts only when its
/// folder has parts 1 and 2 of the same name, so a title that ends in
/// "Part 2" stays whole.
fn find_parts(videos: &[DiscoveredVideo]) -> HashMap<&str, (String, i32)> {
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
        .filter(|(_, (whole, _))| {
            let found = &numbers[&version_key(whole)];
            found.contains(&1) && found.contains(&2)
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

struct ItemSpec<'a> {
    parent_id: Option<Uuid>,
    kind: &'a str,
    stable_key: &'a str,
    title: &'a str,
    year: Option<i32>,
    season: Option<i32>,
    episode: Option<i32>,
    episode_end: Option<i32>,
    aired_on: Option<chrono::NaiveDate>,
}

/// The `stable_key`s an episode's name gives: its series, season and own.
/// `None` for a film.
fn episode_keys(parsed: &ParsedName) -> Option<[String; 3]> {
    let (season, episode) = (parsed.season?, parsed.episode?);
    let show = parsed.series_title.as_deref().unwrap_or(&parsed.title);
    let series = format!(
        "series:{}:{}",
        normalize_key(show),
        parsed.year.unwrap_or(0)
    );
    let season = format!("{series}:s{season:02}");
    let episode = format!("{season}:e{episode:03}");
    Some([series, season, episode])
}

/// A film's `stable_key`: folder + parsed title + year (multi-part files
/// in one folder are one item; root files group by title).
fn film_key(parsed: &ParsedName, rel_path: &str) -> String {
    let dir = rel_path.rsplit_once('/').map_or("", |(d, _)| d);
    format!(
        "movie:{}:{}:{}",
        normalize_key(dir),
        normalize_key(&parsed.title),
        parsed.year.unwrap_or(0)
    )
}

async fn upsert_item(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    spec: ItemSpec<'_>,
) -> Result<(Uuid, bool), sqlx::Error> {
    let parent_id = spec.parent_id;
    let kind = spec.kind;
    let stable_key = spec.stable_key;
    let title = spec.title;
    let year = spec.year;
    let season = spec.season;
    let episode = spec.episode;
    let row: (Uuid, bool) = sqlx::query_as(
        "INSERT INTO media_items
             (library_id, parent_id, kind, stable_key, title, sort_title, year,
              season_number, episode_number, episode_number_end, aired_on)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         ON CONFLICT (library_id, stable_key) DO UPDATE
             SET title = EXCLUDED.title, sort_title = EXCLUDED.sort_title,
                 year = EXCLUDED.year, parent_id = EXCLUDED.parent_id,
                 season_number = EXCLUDED.season_number,
                 episode_number = EXCLUDED.episode_number,
                 episode_number_end = EXCLUDED.episode_number_end,
                 aired_on = EXCLUDED.aired_on, updated_at = now()
         RETURNING id, (xmax = 0) AS inserted",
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
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Resolve (creating as needed) the leaf item a file belongs to:
/// series -> season -> episode for episode files, one movie item
/// otherwise. Returns (leaf item id, number of items created).
///
/// Every item it upserts goes into `touched`: the upsert puts the
/// file name's title and year back, so the sidecar pass re-applies
/// those items' sidecars.
async fn resolve_item(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    rel_path: &str,
    parsed: &ParsedName,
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
        let (series_id, ins) = upsert_item(
            pool,
            library_id,
            ItemSpec {
                parent_id: None,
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
        let (season_id, ins) = upsert_item(
            pool,
            library_id,
            ItemSpec {
                parent_id: Some(series_id),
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
        let (episode_id, ins) = upsert_item(
            pool,
            library_id,
            ItemSpec {
                parent_id: Some(season_id),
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

    let key = film_key(parsed, rel_path);
    let (id, ins) = upsert_item(
        pool,
        library_id,
        ItemSpec {
            parent_id: None,
            kind: "movie",
            stable_key: &key,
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

/// Give an item the key its file's name gives now, in place, so everything
/// about it stays (D134): a film whose title was read wrongly, or a whole
/// show whose folder's year was missed (`24 (2001)/24 - S01E02.mkv`).
/// Returns whether it did: not when an item has the new key already, or
/// when only some of a show's files may belong to the new one.
///
/// A provider's match keeps its title. An unmatched item takes the new
/// title and is looked up again.
async fn rekey_item(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    file: &KnownFile,
    parsed: &ParsedName,
    key: &str,
) -> Result<bool, sqlx::Error> {
    let done = if let Some([series_key, ..]) = episode_keys(parsed) {
        let Some((show, year)) = series_key.rsplit_once(':') else {
            return Ok(false);
        };
        let old_key = format!("{show}:0");
        if year == "0" || !file.stable_key.starts_with(&format!("{old_key}:s")) {
            return Ok(false);
        }
        sqlx::query(
            "UPDATE media_items SET
                 stable_key = $3 || substr(stable_key, length($2) + 1),
                 year = COALESCE(year, $4),
                 last_metadata_at = CASE WHEN metadata_status = 'matched'
                                         THEN last_metadata_at END,
                 updated_at = now()
             WHERE library_id = $1
               AND (stable_key = $2 OR starts_with(stable_key, $2 || ':s'))
               AND NOT EXISTS (SELECT 1 FROM media_items n
                               WHERE n.library_id = $1 AND n.stable_key = $3)",
        )
        .bind(library_id)
        .bind(&old_key)
        .bind(&series_key)
        .bind(parsed.year)
        .execute(pool)
        .await?
    } else if file.stable_key.starts_with("movie:") {
        sqlx::query(
            "UPDATE media_items SET
                 stable_key = $3,
                 title = CASE WHEN metadata_status = 'matched' THEN title ELSE $4 END,
                 sort_title = CASE WHEN metadata_status = 'matched' THEN sort_title ELSE $5 END,
                 year = CASE WHEN metadata_status = 'matched' THEN COALESCE(year, $6) ELSE $6 END,
                 last_metadata_at = CASE WHEN metadata_status = 'matched'
                                         THEN last_metadata_at END,
                 updated_at = now()
             WHERE id = $2
               AND NOT EXISTS (SELECT 1 FROM media_items n
                               WHERE n.library_id = $1 AND n.stable_key = $3)",
        )
        .bind(library_id)
        .bind(file.item_id)
        .bind(key)
        .bind(&parsed.title)
        .bind(sort_title(&parsed.title))
        .bind(parsed.year)
        .execute(pool)
        .await?
    } else {
        return Ok(false);
    };
    Ok(done.rows_affected() > 0)
}

/// Move a file from the item it is under to the one its name gives now
/// (D117, D134). The old item's history goes with the file that played:
/// the first available one by path. The old item is deleted once it has no
/// files, and so are its season and show once they are empty.
///
/// Where the new item has history too, the later position wins, a watched
/// mark or favourite on either stays, and plays are added. Ratings and
/// recommendations stay behind: only films and shows have them.
async fn move_file(
    conn: &mut sqlx::PgConnection,
    file_id: Uuid,
    from: Uuid,
    to: Uuid,
) -> Result<(), sqlx::Error> {
    let (played,): (bool,) = sqlx::query_as(
        "SELECT NOT EXISTS (
             SELECT 1 FROM media_files f JOIN media_files o ON o.item_id = $2
             WHERE f.id = $1 AND o.id <> f.id AND o.available
               AND (o.relative_path, o.path) < (f.relative_path, f.path))",
    )
    .bind(file_id)
    .bind(from)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query("UPDATE media_files SET item_id = $2, updated_at = now() WHERE id = $1")
        .bind(file_id)
        .bind(to)
        .execute(&mut *conn)
        .await?;
    // It was in the library already, so it isn't newly added.
    sqlx::query(
        "UPDATE media_items i SET created_at = film.created_at
         FROM media_items film, media_items e
         LEFT JOIN media_items season ON season.id = e.parent_id
         WHERE film.id = $1 AND e.id = $2
           AND i.id IN (e.id, season.id, season.parent_id)
           AND i.created_at > film.created_at",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?;
    if played {
        sqlx::query(
            "INSERT INTO user_data
                 (profile_id, item_id, position_ms, duration_ms, played, is_favorite,
                  play_count, last_played_at, created_at, updated_at, position_at, file_id)
             SELECT profile_id, $2, position_ms, duration_ms, played, is_favorite,
                    play_count, last_played_at, created_at, updated_at, position_at,
                    COALESCE(file_id, $3)
             FROM user_data WHERE item_id = $1
             ON CONFLICT (profile_id, item_id) DO UPDATE SET
                 position_ms = CASE
                     WHEN EXCLUDED.last_played_at
                          > COALESCE(user_data.last_played_at, '-infinity')
                     THEN EXCLUDED.position_ms ELSE user_data.position_ms END,
                 position_at = CASE
                     WHEN EXCLUDED.last_played_at
                          > COALESCE(user_data.last_played_at, '-infinity')
                     THEN EXCLUDED.position_at ELSE user_data.position_at END,
                 file_id = CASE
                     WHEN EXCLUDED.last_played_at
                          > COALESCE(user_data.last_played_at, '-infinity')
                     THEN EXCLUDED.file_id ELSE user_data.file_id END,
                 duration_ms = CASE
                     WHEN EXCLUDED.last_played_at
                          > COALESCE(user_data.last_played_at, '-infinity')
                     THEN EXCLUDED.duration_ms ELSE user_data.duration_ms END,
                 played = user_data.played OR EXCLUDED.played,
                 is_favorite = user_data.is_favorite OR EXCLUDED.is_favorite,
                 play_count = user_data.play_count + EXCLUDED.play_count,
                 last_played_at = GREATEST(user_data.last_played_at, EXCLUDED.last_played_at),
                 created_at = LEAST(user_data.created_at, EXCLUDED.created_at),
                 updated_at = GREATEST(user_data.updated_at, EXCLUDED.updated_at)",
        )
        .bind(from)
        .bind(to)
        .bind(file_id)
        .execute(&mut *conn)
        .await?;
        sqlx::query("DELETE FROM user_data WHERE item_id = $1")
            .bind(from)
            .execute(&mut *conn)
            .await?;
        sqlx::query("UPDATE activity SET item_id = $2 WHERE item_id = $1")
            .bind(from)
            .bind(to)
            .execute(&mut *conn)
            .await?;
        sqlx::query("UPDATE playback_qoe SET item_id = $2 WHERE item_id = $1")
            .bind(from)
            .bind(to)
            .execute(&mut *conn)
            .await?;
        sqlx::query(
            "UPDATE media_segments s SET item_id = $2
             WHERE s.item_id = $1 AND s.source = 'manual' AND NOT EXISTS (
                 SELECT 1 FROM media_segments h
                 WHERE h.item_id = $2 AND h.kind = s.kind AND h.source = 'manual')",
        )
        .bind(from)
        .bind(to)
        .execute(&mut *conn)
        .await?;
    }
    let mut empty = Some(from);
    while let Some(id) = empty {
        let deleted: Option<(Option<Uuid>,)> = sqlx::query_as(
            "DELETE FROM media_items i WHERE i.id = $1
               AND NOT EXISTS (SELECT 1 FROM media_files f WHERE f.item_id = i.id)
               AND NOT EXISTS (SELECT 1 FROM media_items c WHERE c.parent_id = i.id)
             RETURNING i.parent_id",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
        empty = deleted.and_then(|(parent,)| parent);
    }
    Ok(())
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

/// C8: mark files that vanished unavailable — only those under a
/// root that walked cleanly in this run, so an unmounted disk can
/// never mass-mark a library missing. Rows are never deleted.
///
/// Review/fix loop (sullivan finding B): a root that walked cleanly but
/// whose folder is **empty** — an empty mount point, a disk not mounted
/// when the container started — while the catalog has available files
/// under it is not trusted either. Its files are left alone and the scan
/// lists [`empty_root_message`] as an error, so the admin sees why. (A
/// root emptied down to nothing keeps its rows available until it holds
/// something again or leaves the library: the price of never
/// mass-marking a library from an unmounted disk.)
pub(crate) async fn mark_missing(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    seen_paths: &HashSet<String>,
    walked_roots: &[String],
    job_id: Option<Uuid>,
    report: &mut ScanReport,
) -> Result<(), sqlx::Error> {
    let stored: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, path FROM media_files WHERE library_id = $1 AND available = true",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    let empty = empty_roots(walked_roots);
    let under = |path: &str, root: &str| Path::new(path).starts_with(root);
    let mut trusted: Vec<&str> = Vec::new();
    for root in walked_roots {
        if !empty.contains(&root.as_str()) {
            trusted.push(root);
        } else if stored.iter().any(|(_, p)| under(p, root)) {
            let why = empty_root_message(root);
            if let Some(job) = job_id {
                let _ = parlour_jobs::add_error(pool, job, Some(root), &why).await;
            }
            report.errors.push(why);
        }
    }
    for (file_id, path) in stored {
        if seen_paths.contains(&path) {
            continue;
        }
        if trusted.iter().any(|r| under(&path, r)) {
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

/// [`scan_library`] with options.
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

pub async fn scan_library_with(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    job_id: Option<Uuid>,
    options: &ScanOptions,
) -> Result<ScanReport, sqlx::Error> {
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
            unclean.extend(result.videos.iter().map(|v| v.abs_path.clone()));
        }
        for e in &result.errors {
            report.errors.push(format!("{root}: {e}"));
            if let Some(job) = job_id {
                let _ = parlour_jobs::add_error(pool, job, Some(root), e).await;
            }
        }
        report.skipped_samples += result.skipped_samples as i32;
        report.skipped_extras += result.skipped_extras as i32;
        for sc in result.sidecars {
            sidecars
                .entry(Path::new(root).join(&sc.video_stem_rel))
                .or_default()
                .push(sc);
        }
        videos.extend(result.videos);
    }

    let parts = find_parts(&videos);
    let mut new_parts: Vec<Uuid> = Vec::new();
    let total = videos.len() as i32;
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
    let mut touched: HashSet<Uuid> = HashSet::new();
    let mut done = 0i32;
    for video in &videos {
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
        let mut existing: Option<KnownFile> = sqlx::query_as(
            "SELECT f.id, f.size_bytes, f.mtime, f.probe_version,
                    f.probe_error IS NOT NULL AS probe_failed, f.parse_version,
                    f.part_index, f.item_id, i.stable_key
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
        let name = part.map_or(video.rel_path.as_str(), |(whole, _)| whole);
        // A file becomes a part when its sibling turns up. It stays one
        // when the sibling is gone: the film is then missing something,
        // not renamed.
        let reread = |f: &KnownFile| {
            f.parse_version < PARSE_VERSION || (part.is_some() && f.part_index != part_index)
        };
        let parsed = if shows {
            parse_show_file_name(name)
        } else {
            parse_file_name(name)
        };
        // The item this file is under, when its name now gives another.
        let mut misfiled = None;
        if let Some(known) = existing.as_mut().filter(|f| !unchanged(f) || reread(f)) {
            let key = match episode_keys(&parsed) {
                Some([.., episode]) => episode,
                None => film_key(&parsed, &video.rel_path),
            };
            if known.stable_key != key {
                if rekey_item(pool, library_id, known, &parsed, &key).await? {
                    touched.insert(known.item_id);
                    let (now,): (String,) =
                        sqlx::query_as("SELECT stable_key FROM media_items WHERE id = $1")
                            .bind(known.item_id)
                            .fetch_one(pool)
                            .await?;
                    known.stable_key = now;
                }
                misfiled = (known.stable_key != key).then_some((known.id, known.item_id));
            }
        }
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
                    let to = match misfiled {
                        Some(_) => Some(
                            resolve_item(pool, library_id, &video.rel_path, &parsed, &mut touched)
                                .await?,
                        ),
                        None => None,
                    };
                    let mut tx = pool.begin().await?;
                    if let Some((to, created)) = to {
                        move_file(&mut tx, file_id, known.item_id, to).await?;
                        report.created_items += created;
                        report.moved_files += 1;
                    } else if parsed.episode.is_some()
                        && (parsed.episode_end.is_some() || part.is_some())
                    {
                        // The same episode, now known to hold more (D134),
                        // or to be split (D159).
                        // Its title was read wrongly, unless a provider gave it.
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
                if known.probe_version < PROBE_VERSION {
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

        let (item_id, created) =
            resolve_item(pool, library_id, &video.rel_path, &parsed, &mut touched).await?;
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
        // The probe's version is kept even when it failed: the file isn't
        // probed again until it changes, as before T29.
        // Review M6: the row, its streams and its subtitle tracks are one
        // transaction. A stop or an error between them used to leave the
        // file with its new size and mtime but no streams, so the next
        // scan took it for unchanged. Now it keeps its old state and is
        // probed again.
        let mut tx = pool.begin().await?;
        if let Some((file_id, from)) = misfiled {
            move_file(&mut tx, file_id, from, item_id).await?;
            report.moved_files += 1;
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

    if !new_parts.is_empty() {
        place_in_whole(pool, &new_parts).await?;
    }

    // C8: mark vanished files unavailable — only under roots that
    // walked cleanly this run. Never delete the row.
    if !walked_roots.is_empty() {
        mark_missing(
            pool,
            library_id,
            &seen_paths,
            &walked_roots,
            job_id,
            &mut report,
        )
        .await?;
        // Item availability follows its files (leaves), then rolls up.
        sqlx::query(
            "UPDATE media_items i SET available = EXISTS (
                 SELECT 1 FROM media_files f WHERE f.item_id = i.id AND f.available
             ) WHERE i.library_id = $1 AND i.kind IN ('movie', 'episode')",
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
    }

    // XFER4: sidecars, once every file is catalogued and the vanished
    // ones are marked (only available files' sidecars are read).
    crate::sidecar::sync::read_library_sidecars(
        pool,
        library_id,
        &touched,
        walked_roots.len() == paths.len(),
        job_id,
        &mut report,
    )
    .await?;
    // XFER6: NFOs, after the sidecars, so a field the sidecar carries
    // is never taken from an NFO.
    crate::sidecar::nfo_sync::read_library_nfos(
        pool,
        library_id,
        &touched,
        walked_roots.len() == paths.len(),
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
/// takes the new error and the new version, so it isn't probed at every
/// scan, as an unchanged file that failed never was.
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

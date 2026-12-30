//! What stays with a title when its files are renamed, moved or read again
//! (D117, D134, D171): everyone's marks and places, playlists, and the
//! provider's match.
//!
//! - [`follow_moves`]: a file that is gone and a new one of the same size and
//!   date are one file, so its row takes the new path.
//! - [`rename_titles`]: a film or show whose files all give another name now
//!   takes that name, and stays the same item.
//! - [`move_file`]: otherwise a file goes to the item its name gives, and
//!   takes the history along ([`move_history`]).
//! - [`join_gone`]: a title that is gone joins the one that has its file, or
//!   that its name gives now.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use parlour_metadata::extract_provider_ids;
use uuid::Uuid;

use crate::audiobooks::DiscoveredAudio;
use crate::metadata_sync::{follow_ids, forget_record};
use crate::parse::{normalize_key, sort_title, ParsedName, PARSE_VERSION};
use crate::scan::{mtime_utc, Roots};
use crate::walk::DiscoveredVideo;

/// A file the walk found.
pub(crate) struct Found<'a> {
    path: &'a str,
    relative_path: &'a str,
    size: i64,
    mtime: DateTime<Utc>,
}

impl<'a> From<&'a DiscoveredVideo> for Found<'a> {
    fn from(file: &'a DiscoveredVideo) -> Self {
        Found {
            path: &file.abs_path,
            relative_path: &file.rel_path,
            size: file.size_bytes as i64,
            mtime: mtime_utc(file.mtime),
        }
    }
}

impl<'a> From<&'a DiscoveredAudio> for Found<'a> {
    fn from(file: &'a DiscoveredAudio) -> Self {
        Found {
            path: &file.abs_path,
            relative_path: &file.rel_path,
            size: file.size_bytes as i64,
            mtime: mtime_utc(file.mtime),
        }
    }
}

/// Files that were renamed or moved: one that is gone and one the catalog
/// doesn't know, of the same size and date, are the same file. Its row takes
/// the new path. Returns the new paths, whose names are to be read again.
///
/// Two gone files, or two new ones, of one size and date say nothing. A title
/// that has a file where it was keeps its marks there.
pub(crate) async fn follow_moves<'a>(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    found: impl Iterator<Item = Found<'a>>,
    roots: &Roots,
) -> Result<HashSet<String>, sqlx::Error> {
    let found: Vec<Found<'_>> = found.collect();
    type Known = (Uuid, String, i64, DateTime<Utc>, Uuid, bool);
    let known: Vec<Known> = sqlx::query_as(
        "SELECT id, path, size_bytes, mtime, item_id, available
         FROM media_files WHERE library_id = $1",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    let here: HashSet<&str> = found.iter().map(|f| f.path).collect();
    let staying: HashSet<Uuid> = known
        .iter()
        .filter(|(_, path, ..)| here.contains(path.as_str()))
        .map(|&(.., item, _)| item)
        .collect();
    let mut gone: HashMap<(i64, DateTime<Utc>), Vec<Uuid>> = HashMap::new();
    for (id, path, size, mtime, item, available) in &known {
        let left = !here.contains(path.as_str()) && (!available || roots.gone(path));
        if left && !staying.contains(item) {
            gone.entry((*size, *mtime)).or_default().push(*id);
        }
    }
    let known: HashSet<&str> = known.iter().map(|(_, path, ..)| path.as_str()).collect();
    let mut new: HashMap<(i64, DateTime<Utc>), Vec<&Found<'_>>> = HashMap::new();
    for file in found.iter().filter(|f| !known.contains(f.path)) {
        new.entry((file.size, file.mtime)).or_default().push(file);
    }

    let mut moved = HashSet::new();
    for (what, ids) in &gone {
        let (&[id], Some(&[file])) = (ids.as_slice(), new.get(what).map(Vec::as_slice)) else {
            continue;
        };
        sqlx::query(
            "UPDATE media_files SET path = $2, relative_path = $3, available = true,
                    parse_version = 0, updated_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(file.path)
        .bind(file.relative_path)
        .execute(pool)
        .await?;
        moved.insert(file.path.to_string());
    }
    Ok(moved)
}

/// The `stable_key`s an episode's name gives: its series, season and own.
/// `None` for a film.
pub(crate) fn episode_keys(parsed: &ParsedName) -> Option<[String; 3]> {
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
pub(crate) fn film_key(parsed: &ParsedName, rel_path: &str) -> String {
    let dir = rel_path.rsplit_once('/').map_or("", |(d, _)| d);
    format!(
        "movie:{}:{}:{}",
        normalize_key(dir),
        normalize_key(&parsed.title),
        parsed.year.unwrap_or(0)
    )
}

/// The key of the item a file's name gives.
pub(crate) fn item_key(parsed: &ParsedName, rel_path: &str) -> String {
    match episode_keys(parsed) {
        Some([.., episode]) => episode,
        None => film_key(parsed, rel_path),
    }
}

/// One file of a film or show, with what [`rename_titles`] needs to know
/// about that title.
#[derive(sqlx::FromRow)]
struct TitleFile {
    path: String,
    relative_path: String,
    id: Uuid,
    kind: String,
    stable_key: String,
    title: String,
    year: Option<i32>,
    matched: bool,
}

/// Give films and shows the name their files have now, in place, so that
/// everything about them stays (D134, D171): a renamed folder, a show that
/// got its year, a film whose second part came, or a name an older parser
/// misread.
///
/// Only when all files of the title that are here agree, and no other title
/// has that name. Otherwise they move one by one ([`move_file`]).
///
/// A renamed title that no longer says what it is matched as loses its match,
/// because that is how a wrong one is put right (R25-40). An unmatched title
/// is looked up again. `names` holds what each file's name
/// says and its item's key, by path; `moved` is [`follow_moves`]'s answer.
pub(crate) async fn rename_titles(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    names: &HashMap<&str, (ParsedName, String)>,
    moved: &HashSet<String>,
    touched: &mut HashSet<Uuid>,
) -> Result<(), sqlx::Error> {
    let files: Vec<TitleFile> = sqlx::query_as(
        "SELECT f.path, f.relative_path, t.id, t.kind, t.stable_key, t.title, t.year,
                t.metadata_status = 'matched' AS matched
         FROM media_files f JOIN media_items i ON i.id = f.item_id
         LEFT JOIN media_items s ON s.id = i.parent_id
         JOIN media_items t ON t.id = COALESCE(s.parent_id, i.id)
         WHERE f.library_id = $1 AND i.kind IN ('movie', 'episode')
         ORDER BY f.relative_path, f.path",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    let mut titles: HashMap<Uuid, Vec<&TitleFile>> = HashMap::new();
    for file in files.iter().filter(|f| names.contains_key(f.path.as_str())) {
        titles.entry(file.id).or_default().push(file);
    }
    let mut titles: Vec<Vec<&TitleFile>> = titles.into_values().collect();
    let mut conn = pool.acquire().await?;
    // Where two titles get one name, the first keeps its item and the other's
    // files join it: rather the one a provider knows.
    titles.sort_by_key(|files| (!files[0].matched, &files[0].relative_path));
    for files in titles {
        // The title's key by a file's name: none when it turned from an
        // episode into a film, or the other way round.
        let key = |f: &TitleFile| {
            let (parsed, key) = &names[f.path.as_str()];
            match (f.kind.as_str(), episode_keys(parsed)) {
                ("series", Some([series, ..])) => Some(series),
                ("movie", None) => Some(key.clone()),
                _ => None,
            }
        };
        let first = files[0];
        let Some(new_key) = key(first) else {
            continue;
        };
        if files.iter().any(|f| key(f).as_ref() != Some(&new_key)) {
            continue;
        }
        let (parsed, _) = &names[first.path.as_str()];
        let title = parsed.series_title.as_ref().unwrap_or(&parsed.title);
        // What the file names said until now.
        let mut old = first.stable_key.rsplit(':');
        let old_year = old.next().and_then(|y| y.parse().ok()).filter(|y| *y != 0);
        let old_title = old.next().unwrap_or_default();
        let own_title = normalize_key(&first.title);
        let mut matched = first.matched;
        if files.iter().any(|f| moved.contains(&f.path)) {
            let same_name = [old_title, &own_title].contains(&normalize_key(title).as_str())
                && (parsed.year.is_none()
                    || first.year.is_none()
                    || [old_year, first.year].contains(&parsed.year));
            if matched && !same_name {
                touched.extend(forget_record(&mut conn, first.id).await?);
                matched = false;
            } else {
                // An id in an episode's own name may be the episode's.
                let named = match first.kind.as_str() {
                    "series" => first.relative_path.rsplit_once('/').map_or("", |(d, _)| d),
                    _ => &first.relative_path,
                };
                let ids = extract_provider_ids(named);
                matched &= !follow_ids(&mut conn, first.id, ids.tmdb, ids.tvdb, touched).await?;
            }
        }
        if new_key == first.stable_key {
            continue;
        }
        // A matched title keeps a name or year that didn't come from the old
        // file name: from an NFO, a sidecar or the provider.
        let title = match matched && old_title != own_title {
            true => &first.title,
            false => title,
        };
        let year = match matched {
            true if first.year != old_year => first.year.or(parsed.year),
            true => parsed.year.or(first.year),
            false => parsed.year,
        };
        let renamed: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE media_items i SET
                 stable_key = $4 || substr(i.stable_key, length($3) + 1),
                 title = CASE WHEN i.id = $2 THEN $5 ELSE i.title END,
                 sort_title = CASE WHEN i.id = $2 THEN $6 ELSE i.sort_title END,
                 year = $7,
                 last_metadata_at = CASE WHEN $8 THEN i.last_metadata_at END,
                 updated_at = now()
             WHERE i.library_id = $1
               AND (i.id = $2 OR starts_with(i.stable_key, $3 || ':s'))
               AND NOT EXISTS (SELECT 1 FROM media_items n
                               WHERE n.library_id = $1 AND n.stable_key = $4)
             RETURNING i.id",
        )
        .bind(library_id)
        .bind(first.id)
        .bind(&first.stable_key)
        .bind(&new_key)
        .bind(title)
        .bind(sort_title(title))
        .bind(year)
        .bind(matched)
        .fetch_all(&mut *conn)
        .await?;
        touched.extend(renamed);
    }
    Ok(())
}

/// A file of a title that has none here any more.
#[derive(sqlx::FromRow)]
struct GoneFile {
    id: Uuid,
    relative_path: String,
    part: bool,
    /// An older parser read its name.
    stale: bool,
    item_id: Uuid,
    /// The item that has a file of the same size and date.
    copy: Option<Uuid>,
}

/// Titles that are gone join the one they are now (D171), with everything
/// people did with them:
/// - one whose file is here under another title: it was copied, and the first
///   copy deleted after a scan had seen both;
/// - one whose name an older parser misread. A film's quality was part of its
///   title, so a better copy became a film of its own.
///
/// `key_of` gives the key a file's path gives, which may be a part's.
pub(crate) async fn join_gone(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    key_of: impl Fn(&str, bool) -> String,
) -> Result<(), sqlx::Error> {
    let gone: Vec<GoneFile> = sqlx::query_as(
        "SELECT f.id, f.relative_path, f.part_index IS NOT NULL AS part,
                f.parse_version < $2 AS stale, f.item_id, here.item_id AS copy
         FROM media_files f JOIN media_items i ON i.id = f.item_id
         LEFT JOIN (SELECT size_bytes, mtime, (array_agg(item_id))[1] AS item_id
                    FROM media_files WHERE library_id = $1 AND available
                    GROUP BY size_bytes, mtime HAVING count(*) = 1) here
             ON here.size_bytes = f.size_bytes AND here.mtime = f.mtime
         WHERE f.library_id = $1 AND i.kind IN ('movie', 'episode')
           AND NOT EXISTS (SELECT 1 FROM media_files h WHERE h.item_id = i.id AND h.available)
           AND (here.item_id IS NOT NULL OR f.parse_version < $2)
         ORDER BY f.relative_path, f.path",
    )
    .bind(library_id)
    .bind(PARSE_VERSION)
    .fetch_all(pool)
    .await?;
    for file in gone {
        let mut to = file.copy;
        if to.is_none() && file.stale {
            to = sqlx::query_scalar(
                "SELECT id FROM media_items
                 WHERE library_id = $1 AND stable_key = $2 AND id <> $3",
            )
            .bind(library_id)
            .bind(key_of(&file.relative_path, file.part))
            .bind(file.item_id)
            .fetch_optional(pool)
            .await?;
        }
        if let Some(to) = to {
            let mut tx = pool.begin().await?;
            move_file(&mut tx, file.id, file.item_id, to).await?;
            tx.commit().await?;
        }
    }
    Ok(())
}

/// Move a file from the item it is under to the one its name gives now
/// (D117, D134). The old item's history goes with the file that played:
/// the first available one by path. The old item is deleted once it has no
/// files. So are its season and show, whose own marks, such as a favourite
/// show, go to the new season and show. Its extras come along.
pub(crate) async fn move_file(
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
    // What was detected in it is filed under the old item, so it is looked for
    // again.
    sqlx::query(
        "UPDATE media_files SET item_id = $2, segments_detected_at = NULL, updated_at = now()
         WHERE id = $1",
    )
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
        sqlx::query("UPDATE user_data SET file_id = $1 WHERE item_id = $2 AND file_id IS NULL")
            .bind(file_id)
            .bind(from)
            .execute(&mut *conn)
            .await?;
        move_history(conn, from, to).await?;
    }
    let (mut old, mut new) = (Some(from), Some(to));
    while let Some(id) = old {
        let empty: Option<(Option<Uuid>,)> = sqlx::query_as(
            "SELECT i.parent_id FROM media_items i WHERE i.id = $1
               AND NOT EXISTS (SELECT 1 FROM media_files f WHERE f.item_id = i.id)
               AND NOT EXISTS (SELECT 1 FROM media_items c
                               WHERE c.parent_id = i.id AND c.kind <> 'extra')",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
        let Some((parent,)) = empty else { break };
        if let Some(new) = new.filter(|_| id != from) {
            move_history(conn, id, new).await?;
        }
        if let Some(new) = new {
            sqlx::query("UPDATE media_items SET parent_id = $2 WHERE parent_id = $1")
                .bind(id)
                .bind(new)
                .execute(&mut *conn)
                .await?;
        }
        sqlx::query("DELETE FROM media_items WHERE id = $1")
            .bind(id)
            .execute(&mut *conn)
            .await?;
        old = parent;
        new = sqlx::query_scalar("SELECT parent_id FROM media_items WHERE id = $1")
            .bind(new)
            .fetch_optional(&mut *conn)
            .await?
            .flatten();
    }
    Ok(())
}

/// Move everything people did with one item to another.
///
/// Where the new item has history too, the later position wins, a watched
/// mark or favourite on either stays, and plays are added. A thumb moves only
/// between two of a kind: one on a film says little about a show.
pub(crate) async fn move_history(
    conn: &mut sqlx::PgConnection,
    from: Uuid,
    to: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_data
             (profile_id, item_id, position_ms, duration_ms, played, is_favorite,
              play_count, last_played_at, created_at, updated_at, position_at, file_id)
         SELECT profile_id, $2, position_ms, duration_ms, played, is_favorite,
                play_count, last_played_at, created_at, updated_at, position_at, file_id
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
    sqlx::query("UPDATE listening_sessions SET item_id = $2 WHERE item_id = $1")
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
    // Each of these holds an item once. The date says to the apps that the
    // list has changed (CL2).
    sqlx::query(
        "WITH moved AS (
             UPDATE playlist_items p SET item_id = $2
             WHERE p.item_id = $1 AND NOT EXISTS (
                 SELECT 1 FROM playlist_items o
                 WHERE o.playlist_id = p.playlist_id AND o.item_id = $2)
             RETURNING playlist_id)
         UPDATE playlists SET updated_at = now() WHERE id IN (SELECT playlist_id FROM moved)",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "WITH moved AS (
             UPDATE collection_items c SET item_id = $2
             WHERE c.item_id = $1 AND NOT EXISTS (
                 SELECT 1 FROM collection_items o
                 WHERE o.collection_id = c.collection_id AND o.item_id = $2)
             RETURNING collection_id)
         UPDATE collections SET updated_at = now()
         WHERE id IN (SELECT collection_id FROM moved)",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE profile_feedback t SET item_id = $2
         WHERE t.item_id = $1
           AND (SELECT kind FROM media_items WHERE id = $1)
               = (SELECT kind FROM media_items WHERE id = $2)
           AND NOT EXISTS (SELECT 1 FROM profile_feedback o
                           WHERE o.profile_id = t.profile_id AND o.item_id = $2)",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

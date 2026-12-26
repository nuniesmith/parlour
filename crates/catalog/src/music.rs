//! Music libraries (D147; `docs/MUSIC.md`).
//!
//! An album is a top-level `media_items` row of kind `album`, a song a
//! `track` under it. Both are identified by their tags, not their place
//! on disk, so a renamed file or a moved folder keeps its likes and its
//! play counts:
//! - an album by its artist, title and year;
//! - a track by its album, disc, number and title.
//!
//! A file retagged where it is keeps its item too, found by its path. Where
//! the item has another copy, what people did with it moves along with the
//! last one ([`move_history`]).
//!
//! The folder fills in what tags leave out. The files of one folder (its
//! disc folders folded in, as for audiobooks) that name the same album
//! are that album together, so songs with different artists stay on one
//! album even without an album artist tag. Only two album artists make two
//! albums of one title.
//!
//! A folder whose files are all unchanged (path, size, mtime) isn't
//! probed again. When any changed, the whole folder is, because its
//! album is worked out from all of its files together. A song that read
//! well before and doesn't now, such as while a network share is away,
//! stays what it was; one that never did is tried once a day (R25-21).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::audiobooks::{
    book_key_for, file_stem, natural_cmp, probe_audio, split_genres, sync_cover, tag_number,
    walk_audio, AudioProbe, DiscoveredAudio, EmbeddedCover,
};
use crate::moves::{follow_moves, move_history, Found};
use crate::parse::sort_title;
use crate::scan::{mark_missing, mtime_utc, Roots, ScanReport};

/// The album artist of an album by several artists.
pub const VARIOUS_ARTISTS: &str = "Various Artists";
pub const UNKNOWN_ARTIST: &str = "Unknown Artist";
pub const UNKNOWN_ALBUM: &str = "Unknown Album";

/// How many files are probed at once. Most of a probe is waiting for the
/// disk, which is often a network share.
const PROBES: usize = 4;

// ---------------------------------------------------------------- tags

/// One file as its tags, and failing them its name, describe it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_artists: Vec<String>,
    pub compilation: bool,
    pub disc: Option<u32>,
    pub number: Option<u32>,
    pub year: Option<i32>,
    pub genres: Vec<String>,
}

/// The artists a tag names. FFmpeg joins a tag's several values with
/// `;`, and "A feat. B" is two artists. Nothing else separates them:
/// "AC/DC" and "Earth, Wind & Fire" are one artist each.
pub fn split_artists(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in value.split(';') {
        let lower = part.to_lowercase();
        let cut = [" feat. ", " feat ", " ft. ", " ft ", " featuring "]
            .iter()
            // Lowercasing can change a text's length outside ASCII; then
            // the place found isn't one in `part`.
            .filter(|_| lower.len() == part.len())
            .filter_map(|sep| lower.find(sep).map(|at| (at, sep.len())))
            .min();
        match cut {
            Some((at, len)) if part.is_char_boundary(at) && part.is_char_boundary(at + len) => {
                out.push(part[..at].to_string());
                out.push(part[at + len..].to_string());
            }
            _ => out.push(part.to_string()),
        }
    }
    let mut seen = HashSet::new();
    out.iter()
        .map(|a| a.trim().trim_matches(['(', ')', '[', ']']).trim())
        .filter(|a| !a.is_empty() && seen.insert(a.to_lowercase()))
        .map(str::to_string)
        .collect()
}

/// A file name's leading track number and the rest: "01 - Song",
/// "1. Song", "03 Song". "7 Years" and "1999" are titles.
fn numbered_name(stem: &str) -> (Option<u32>, &str) {
    let digits = stem.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &stem[digits..];
    let title = rest.trim_start_matches([' ', '.', '-', '_']);
    let marked = rest.trim_start().starts_with(['.', '-', '_']) || stem.starts_with('0');
    if (1..=3).contains(&digits) && marked && !title.is_empty() && title.len() < rest.len() {
        (stem[..digits].parse().ok(), title)
    } else {
        (None, stem)
    }
}

/// The year a date tag starts with.
fn year_of(value: Option<&str>) -> Option<i32> {
    let year: i32 = value?.get(..4)?.parse().ok()?;
    (1000..=2999).contains(&year).then_some(year)
}

pub fn read_song(rel_path: &str, disc_folder: Option<u32>, probe: &AudioProbe) -> Song {
    let first = |keys: &[&str]| keys.iter().find_map(|k| probe.tag(k));
    let stem = file_stem(rel_path);
    let (name_number, name_title) = numbered_name(&stem);
    let title = first(&["title"]).unwrap_or(name_title).to_string();
    Song {
        title,
        artists: first(&["artist"]).map(split_artists).unwrap_or_default(),
        album: first(&["album"]).map(str::to_string),
        album_artists: first(&["album_artist", "albumartist", "album artist"])
            .map(split_artists)
            .unwrap_or_default(),
        compilation: first(&["compilation", "itunescompilation"]) == Some("1"),
        disc: tag_number(first(&["disc", "discnumber"])).or(disc_folder),
        number: tag_number(first(&["track", "tracknumber"])).or(name_number),
        year: year_of(first(&["date"])).or_else(|| year_of(first(&["year"]))),
        genres: first(&["genre"]).map(split_genres).unwrap_or_default(),
    }
}

// -------------------------------------------------------------- albums

/// An album as the songs of one folder that name it add up to.
#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub title: String,
    pub artists: Vec<String>,
    pub year: Option<i32>,
    pub genres: Vec<String>,
}

/// The value most of them have; the first of several as common.
fn most<T: PartialEq + Clone>(values: impl Iterator<Item = T>) -> Option<T> {
    let mut counts: Vec<(T, usize)> = Vec::new();
    for v in values {
        match counts.iter_mut().find(|(have, _)| *have == v) {
            Some((_, n)) => *n += 1,
            None => counts.push((v, 1)),
        }
    }
    let top = counts.iter().map(|(_, n)| *n).max()?;
    counts.into_iter().find(|(_, n)| *n == top).map(|(v, _)| v)
}

/// Without an album artist, the album is by the artist every song starts
/// with, and otherwise by Various Artists.
pub fn album_of(songs: &[&Song], folder: &str) -> Album {
    let title = songs.iter().find_map(|s| s.album.clone());
    let named = most(
        songs
            .iter()
            .filter(|s| !s.album_artists.is_empty())
            .map(|s| s.album_artists.clone()),
    );
    let artists = named.unwrap_or_else(|| {
        let leads: HashSet<String> = songs
            .iter()
            .filter_map(|s| s.artists.first())
            .map(|a| a.to_lowercase())
            .collect();
        let by = if songs.iter().any(|s| s.compilation) || leads.len() > 1 {
            VARIOUS_ARTISTS.to_string()
        } else {
            songs
                .iter()
                .find_map(|s| s.artists.first().cloned())
                .unwrap_or_else(|| UNKNOWN_ARTIST.to_string())
        };
        vec![by]
    });
    let mut genres: Vec<String> = Vec::new();
    for g in songs.iter().flat_map(|s| &s.genres) {
        if !genres.iter().any(|have| have.eq_ignore_ascii_case(g)) {
            genres.push(g.clone());
        }
    }
    let folder = folder.rsplit('/').next().unwrap_or("").trim();
    Album {
        title: title.unwrap_or_else(|| {
            if folder.is_empty() {
                UNKNOWN_ALBUM.to_string()
            } else {
                folder.to_string()
            }
        }),
        artists,
        year: most(songs.iter().filter_map(|s| s.year)),
        genres,
    }
}

/// One folder's songs, album by album: those that name the same one. Two
/// artists' "Greatest Hits" are two albums, told apart by the first album
/// artist. A song without that tag belongs to the only one of its title.
fn by_album<T>(songs: Vec<T>, song: impl Fn(&T) -> &Song) -> Vec<Vec<T>> {
    let title = |s: &Song| s.album.as_deref().map(plain);
    let by = |s: &Song| s.album_artists.first().map(|a| plain(a));
    let mut artists: HashMap<Option<String>, HashSet<String>> = HashMap::new();
    for s in songs.iter().map(&song) {
        artists.entry(title(s)).or_default().extend(by(s));
    }
    let mut groups: BTreeMap<(Option<String>, Option<String>), Vec<T>> = BTreeMap::new();
    for one in songs {
        let s = song(&one);
        let title = title(s);
        let by = by(s).filter(|_| artists[&title].len() > 1);
        groups.entry((title, by)).or_default().push(one);
    }
    groups.into_values().collect()
}

fn plain(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn album_key(album: &Album) -> String {
    format!(
        "album:{}|{}|{}",
        plain(&album.artists.join("; ")),
        plain(&album.title),
        album.year.map(|y| y.to_string()).unwrap_or_default()
    )
}

/// An album that doesn't say which disc has one, so no disc is disc 1.
pub fn track_key(album_key: &str, song: &Song) -> String {
    format!(
        "track:{}|{}|{}|{}",
        album_key.trim_start_matches("album:"),
        song.disc.unwrap_or(1),
        song.number.map(|n| n.to_string()).unwrap_or_default(),
        plain(&song.title)
    )
}

// ---------------------------------------------------------------- scan

#[derive(sqlx::FromRow)]
struct StoredFile {
    path: String,
    item_id: Uuid,
    album_id: Option<Uuid>,
    size_bytes: i64,
    mtime: DateTime<Utc>,
    available: bool,
    probe_failed: bool,
    /// It failed a day ago or more, so it is tried again (R25-21).
    probe_again: bool,
}

/// One folder's audio files, each with its disc folder's number.
type FolderFiles = Vec<(DiscoveredAudio, Option<u32>)>;
type Probed<'a> = (&'a DiscoveredAudio, Song, AudioProbe, Option<String>);

/// The pictures one album's folders offer. `embedded` is `None` until a
/// folder of it was probed, as [`sync_cover`] wants it.
#[derive(Default)]
struct Covers {
    folder: Option<String>,
    embedded: Option<Option<EmbeddedCover>>,
}

/// Scan one music library, under the video scanner's contract: running
/// it again changes nothing, one bad file is an error on the job, and a
/// file that vanished is marked unavailable, never deleted.
pub async fn scan_music(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    job_id: Option<Uuid>,
    artwork_dir: Option<&Path>,
    probe_limit: Duration,
) -> Result<ScanReport, sqlx::Error> {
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

    let mut walked_roots = Vec::new();
    // By root and folder: two roots may both hold an "Album" folder.
    let mut folders: BTreeMap<(String, String), FolderFiles> = BTreeMap::new();
    let mut covers: HashMap<(String, String), String> = HashMap::new();
    for (root,) in &paths {
        let walk = walk_audio(Path::new(root));
        if walk.errors.is_empty() {
            walked_roots.push(root.clone());
        }
        for e in &walk.errors {
            note(pool, job_id, &mut report, root, e).await;
        }
        for file in walk.files {
            let (key, disc) = book_key_for(&file.rel_path);
            let own = file.rel_path.rsplit_once('/').map_or("", |(d, _)| d);
            // Loose files in the root are one folder, not one each.
            let key = if own.is_empty() { String::new() } else { key };
            let place = (root.clone(), key.clone());
            if let Some(cover) = walk.covers.get(&key).or_else(|| walk.covers.get(own)) {
                if !key.is_empty() {
                    covers.entry(place.clone()).or_insert_with(|| cover.clone());
                }
            }
            folders.entry(place).or_default().push((file, disc));
        }
    }

    let total: i32 = folders.values().map(|f| f.len() as i32).sum();
    if let Some(job) = job_id {
        let _ = parlour_jobs::set_progress(pool, job, 0, total).await;
    }
    let roots = Roots::check(
        pool,
        library_id,
        paths.into_iter().map(|(root,)| root).collect(),
        walked_roots,
        job_id,
        &mut report,
    )
    .await?;
    let found = folders.values().flatten().map(|(f, _)| Found::from(f));
    let moved = follow_moves(pool, library_id, found, &roots).await?;
    report.moved_files = moved.len() as i32;
    let stored: Vec<StoredFile> = sqlx::query_as(
        "SELECT f.path, f.item_id, i.parent_id AS album_id, f.size_bytes, f.mtime,
                f.available, f.probe_error IS NOT NULL AS probe_failed,
                f.probe_error IS NOT NULL
                    AND f.updated_at < now() - interval '20 hours' AS probe_again
         FROM media_files f JOIN media_items i ON i.id = f.item_id
         WHERE f.library_id = $1",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    let stored: HashMap<String, StoredFile> =
        stored.into_iter().map(|f| (f.path.clone(), f)).collect();

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut albums: HashMap<Uuid, Covers> = HashMap::new();
    let mut left: HashMap<Uuid, Uuid> = HashMap::new();
    let mut done = 0i32;
    for (place, files) in &folders {
        seen_paths.extend(files.iter().map(|(f, _)| f.abs_path.clone()));
        report.seen_files += files.len() as i32;
        done += files.len() as i32;
        // A song without tags is named by its file and folder, so one that
        // moved is read again.
        let same = |f: &DiscoveredAudio| {
            stored.get(&f.abs_path).filter(|s| {
                s.available
                    && !s.probe_again
                    && s.size_bytes == f.size_bytes as i64
                    && s.mtime == mtime_utc(f.mtime)
                    && !moved.contains(&f.abs_path)
            })
        };
        let unchanged = files.iter().all(|(f, _)| same(f).is_some());
        let cover = covers.get(place);
        let ids: Vec<(Uuid, Option<Option<EmbeddedCover>>)> = if unchanged {
            report.unchanged_files += files.len() as i32;
            let ids: HashSet<Uuid> = files
                .iter()
                .filter_map(|(f, _)| same(f)?.album_id)
                .collect();
            ids.into_iter().map(|id| (id, None)).collect()
        } else {
            rebuild_folder(
                pool,
                library_id,
                job_id,
                &place.1,
                files,
                &stored,
                probe_limit,
                &mut left,
                &mut report,
            )
            .await?
            .into_iter()
            .map(|(id, embedded)| (id, Some(embedded)))
            .collect()
        };
        for (id, embedded) in ids {
            let have = albums.entry(id).or_default();
            if have.folder.is_none() {
                have.folder = cover.cloned();
            }
            match (&have.embedded, embedded) {
                (Some(Some(_)), _) | (_, None) => {}
                (_, found) => have.embedded = found,
            }
        }
        if let Some(job) = job_id {
            let _ = parlour_jobs::set_progress(pool, job, done, total).await;
        }
    }

    for (album_id, have) in &albums {
        let errors = sync_cover(
            pool,
            *album_id,
            have.folder.as_deref(),
            have.embedded.as_ref().map(Option::as_ref),
            artwork_dir,
            probe_limit,
        )
        .await?;
        for e in errors {
            note(pool, job_id, &mut report, "album cover", &e).await;
        }
    }

    // Items whose every file is another item's now: songs first, then the
    // albums that lost their last one. Only these: an item that never had a
    // file here may be an import waiting for its disk.
    let mut tx = pool.begin().await?;
    for kind in ["track", "album"] {
        let empty: Vec<Uuid> = sqlx::query_scalar(
            "SELECT i.id FROM media_items i WHERE i.id = ANY($1) AND i.kind = $2
               AND NOT EXISTS (SELECT 1 FROM media_files f WHERE f.item_id = i.id)
               AND NOT EXISTS (SELECT 1 FROM media_items t WHERE t.parent_id = i.id)",
        )
        .bind(left.keys().copied().collect::<Vec<_>>())
        .bind(kind)
        .fetch_all(&mut *tx)
        .await?;
        for id in empty {
            move_history(&mut tx, id, left[&id]).await?;
            sqlx::query("DELETE FROM media_items WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;

    mark_missing(pool, library_id, &seen_paths, &roots, &mut report).await?;
    sqlx::query(
        "UPDATE media_items i SET available = EXISTS (
             SELECT 1 FROM media_files f WHERE f.item_id = i.id AND f.available
         ) WHERE i.library_id = $1 AND i.kind = 'track'",
    )
    .bind(library_id)
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE media_items i SET available = EXISTS (
             SELECT 1 FROM media_items t WHERE t.parent_id = i.id AND t.available
         ) WHERE i.library_id = $1 AND i.kind = 'album'",
    )
    .bind(library_id)
    .execute(pool)
    .await?;
    Ok(report)
}

async fn note(
    pool: &parlour_db::PgPool,
    job_id: Option<Uuid>,
    report: &mut ScanReport,
    what: &str,
    error: &str,
) {
    report.errors.push(format!("{what}: {error}"));
    if let Some(job) = job_id {
        let _ = parlour_jobs::add_error(pool, job, Some(what), error).await;
    }
}

/// Probe a folder's files and write its albums and tracks. Returns each
/// album and the first picture embedded in its songs.
#[allow(clippy::too_many_arguments)]
async fn rebuild_folder(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    job_id: Option<Uuid>,
    folder: &str,
    files: &[(DiscoveredAudio, Option<u32>)],
    stored: &HashMap<String, StoredFile>,
    probe_limit: Duration,
    left: &mut HashMap<Uuid, Uuid>,
    report: &mut ScanReport,
) -> Result<Vec<(Uuid, Option<EmbeddedCover>)>, sqlx::Error> {
    let mut probed: Vec<Probed<'_>> = Vec::with_capacity(files.len());
    for batch in files.chunks(PROBES) {
        let running: Vec<_> = batch
            .iter()
            .map(|(file, _)| {
                let path = std::path::PathBuf::from(&file.abs_path);
                tokio::spawn(async move { probe_audio(&path, probe_limit).await })
            })
            .collect();
        for ((file, disc), probe) in batch.iter().zip(running) {
            // A file that never could be read is catalogued by its name.
            let (probe, error) = match probe.await.unwrap_or_else(|e| Err(e.to_string())) {
                Ok(p) => (p, None),
                Err(e) => (AudioProbe::default(), Some(e)),
            };
            let song = read_song(&file.rel_path, *disc, &probe);
            probed.push((file, song, probe, error));
        }
    }
    report.probed_files += probed.len() as i32;
    for (file, _, _, error) in &probed {
        if let Some(e) = error {
            note(pool, job_id, report, &file.rel_path, e).await;
        }
    }
    // Songs that read well before stay what they were, on their album.
    let (away, mut probed): (Vec<_>, Vec<_>) =
        probed.into_iter().partition(|(file, _, _, error)| {
            error.is_some() && stored.get(&file.abs_path).is_some_and(|s| !s.probe_failed)
        });
    probed.sort_by(|a, b| {
        (a.1.disc.unwrap_or(1), a.1.number)
            .cmp(&(b.1.disc.unwrap_or(1), b.1.number))
            .then_with(|| natural_cmp(&a.0.rel_path, &b.0.rel_path))
    });

    let mut out = Vec::new();
    for songs in by_album(probed, |one| &one.1) {
        let album = album_of(&songs.iter().map(|s| &s.1).collect::<Vec<_>>(), folder);
        let key = album_key(&album);
        // A retagged album keeps its row when all its files are in this
        // group; one that only lost some songs to it stays as it is.
        let was = songs
            .iter()
            .find_map(|s| stored.get(&s.0.abs_path).and_then(|s| s.album_id));
        let here: Vec<&str> = songs
            .iter()
            .chain(&away)
            .map(|s| s.0.abs_path.as_str())
            .collect();
        sqlx::query(
            "UPDATE media_items i SET stable_key = $3
             WHERE i.id = $2 AND i.library_id = $1 AND i.kind = 'album' AND i.stable_key <> $3
               AND NOT EXISTS (SELECT 1 FROM media_items o
                               WHERE o.library_id = $1 AND o.stable_key = $3)
               AND NOT EXISTS (SELECT 1 FROM media_items t
                               JOIN media_files f ON f.item_id = t.id
                               WHERE t.parent_id = i.id AND f.available
                                 AND NOT (f.path = ANY($4)))",
        )
        .bind(library_id)
        .bind(was)
        .bind(&key)
        .bind(&here)
        .execute(pool)
        .await?;
        let (album_id, inserted): (Uuid, bool) = sqlx::query_as(
            "INSERT INTO media_items
                 (library_id, parent_id, kind, stable_key, title, sort_title, year, genres)
             VALUES ($1, NULL, 'album', $2, $3, $4, $5, $6)
             ON CONFLICT (library_id, stable_key) DO UPDATE
                 SET title = EXCLUDED.title, sort_title = EXCLUDED.sort_title,
                     year = EXCLUDED.year, genres = EXCLUDED.genres, updated_at = now()
             RETURNING id, (xmax = 0) AS inserted",
        )
        .bind(library_id)
        .bind(&key)
        .bind(&album.title)
        .bind(sort_title(&album.title))
        .bind(album.year)
        .bind(&album.genres)
        .fetch_one(pool)
        .await?;
        report.created_items += inserted as i32;
        set_artists(pool, album_id, "album_artist", &album.artists).await?;

        for (file, song, probe, error) in &songs {
            let had = stored.get(&file.abs_path);
            let (track_id, inserted) =
                place_track(pool, library_id, album_id, &key, song, had).await?;
            report.created_items += inserted as i32;
            if let Some(s) = had {
                if s.item_id != track_id {
                    left.entry(s.item_id).or_insert(track_id);
                }
                if let Some(old) = s.album_id.filter(|id| *id != album_id) {
                    left.entry(old).or_insert(album_id);
                }
            }
            let artists = if song.artists.is_empty() {
                &album.artists
            } else {
                &song.artists
            };
            set_artists(pool, track_id, "artist", artists).await?;
            write_file(pool, library_id, track_id, file, probe, error.as_deref()).await?;
        }
        let embedded = songs.iter().find_map(|(file, _, probe, _)| {
            probe.cover.clone().map(|stream| EmbeddedCover {
                abs_path: file.abs_path.clone(),
                stream,
            })
        });
        out.push((album_id, embedded));
    }
    Ok(out)
}

/// The song's item: the one with its key, or else the one its file had
/// when no other file is that song, or else a new one.
async fn place_track(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    album_id: Uuid,
    album_key: &str,
    song: &Song,
    had: Option<&StoredFile>,
) -> Result<(Uuid, bool), sqlx::Error> {
    let key = track_key(album_key, song);
    if let Some(had) = had {
        sqlx::query(
            "UPDATE media_items i SET stable_key = $3
             WHERE i.id = $2 AND i.library_id = $1 AND i.kind = 'track' AND i.stable_key <> $3
               AND NOT EXISTS (SELECT 1 FROM media_items o
                               WHERE o.library_id = $1 AND o.stable_key = $3)
               AND (SELECT count(*) FROM media_files f WHERE f.item_id = i.id AND f.available) <= 1",
        )
        .bind(library_id)
        .bind(had.item_id)
        .bind(&key)
        .execute(pool)
        .await?;
    }
    sqlx::query_as(
        "INSERT INTO media_items
             (library_id, parent_id, kind, stable_key, title, sort_title, year,
              season_number, episode_number, genres)
         VALUES ($1, $2, 'track', $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (library_id, stable_key) DO UPDATE
             SET parent_id = EXCLUDED.parent_id, title = EXCLUDED.title,
                 sort_title = EXCLUDED.sort_title, year = EXCLUDED.year,
                 season_number = COALESCE(EXCLUDED.season_number, media_items.season_number),
                 episode_number = EXCLUDED.episode_number,
                 genres = EXCLUDED.genres, updated_at = now()
         RETURNING id, (xmax = 0) AS inserted",
    )
    .bind(library_id)
    .bind(album_id)
    .bind(&key)
    .bind(&song.title)
    .bind(sort_title(&song.title))
    .bind(song.year)
    .bind(song.disc.map(|n| n as i32))
    .bind(song.number.map(|n| n as i32))
    .bind(&song.genres)
    .fetch_one(pool)
    .await
}

async fn set_artists(
    pool: &parlour_db::PgPool,
    item_id: Uuid,
    role: &str,
    names: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM item_people WHERE item_id = $1 AND role = $2")
        .bind(item_id)
        .bind(role)
        .execute(pool)
        .await?;
    for (order, name) in names.iter().enumerate() {
        // People are unique by exact name. An artist tagged "Air" here and
        // "AIR" there is one artist: the first spelling stays.
        let known: Option<(Uuid,)> = sqlx::query_as(
            "SELECT p.id FROM people p WHERE lower(p.name) = lower($1)
             ORDER BY (p.name = $1) DESC, p.id LIMIT 1",
        )
        .bind(name)
        .fetch_optional(pool)
        .await?;
        let person_id = match known {
            Some((id,)) => id,
            None => {
                let (id,): (Uuid,) = sqlx::query_as(
                    "INSERT INTO people (name) VALUES ($1)
                     ON CONFLICT (name) DO UPDATE SET name = EXCLUDED.name
                     RETURNING id",
                )
                .bind(name)
                .fetch_one(pool)
                .await?;
                id
            }
        };
        sqlx::query(
            "INSERT INTO item_people (item_id, person_id, role, sort_order)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (item_id, person_id, role) DO NOTHING",
        )
        .bind(item_id)
        .bind(person_id)
        .bind(role)
        .bind(order as i32)
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn write_file(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    track_id: Uuid,
    file: &DiscoveredAudio,
    probe: &AudioProbe,
    error: Option<&str>,
) -> Result<(), sqlx::Error> {
    let (file_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO media_files
             (item_id, library_id, path, relative_path, size_bytes, mtime,
              container, duration_ms, probe_error, available, last_seen_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, true, now())
         ON CONFLICT (library_id, path) DO UPDATE
             SET item_id = EXCLUDED.item_id, relative_path = EXCLUDED.relative_path,
                 size_bytes = EXCLUDED.size_bytes, mtime = EXCLUDED.mtime,
                 container = EXCLUDED.container, duration_ms = EXCLUDED.duration_ms,
                 probe_error = EXCLUDED.probe_error,
                 loudness = CASE WHEN media_files.size_bytes = EXCLUDED.size_bytes
                                  AND media_files.mtime = EXCLUDED.mtime
                                 THEN media_files.loudness END,
                 loudness_tried_at = CASE WHEN media_files.size_bytes = EXCLUDED.size_bytes
                                           AND media_files.mtime = EXCLUDED.mtime
                                          THEN media_files.loudness_tried_at END,
                 available = true, last_seen_at = now(), updated_at = now()
         RETURNING id",
    )
    .bind(track_id)
    .bind(library_id)
    .bind(&file.abs_path)
    .bind(&file.rel_path)
    .bind(file.size_bytes as i64)
    .bind(mtime_utc(file.mtime))
    .bind(&probe.container)
    .bind(probe.duration_ms)
    .bind(error)
    .fetch_one(pool)
    .await?;
    crate::audiobooks::write_audio_streams(pool, file_id, &probe.streams).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(artist: &str, album_artist: &str, year: Option<i32>) -> Song {
        Song {
            title: "T".into(),
            artists: split_artists(artist),
            album: Some("Album".into()),
            album_artists: split_artists(album_artist),
            year,
            ..Song::default()
        }
    }

    #[test]
    fn artists_split_only_where_a_tag_lists_several() {
        for (tag, want) in [
            ("Air", vec!["Air"]),
            ("AC/DC", vec!["AC/DC"]),
            ("Earth, Wind & Fire", vec!["Earth, Wind & Fire"]),
            ("Air;Beck", vec!["Air", "Beck"]),
            ("Air feat. Beck", vec!["Air", "Beck"]),
            ("Air FT. Beck", vec!["Air", "Beck"]),
            ("Air; air ;", vec!["Air"]),
            ("Left Behind", vec!["Left Behind"]),
            ("İstanbul feat. Beck", vec!["İstanbul feat. Beck"]),
        ] {
            assert_eq!(split_artists(tag), want, "{tag}");
        }
    }

    #[test]
    fn a_name_gives_a_number_only_when_it_is_written_as_one() {
        for (stem, want) in [
            ("01 - Song", (Some(1), "Song")),
            ("1. Song", (Some(1), "Song")),
            ("03 Song", (Some(3), "Song")),
            ("7 Years", (None, "7 Years")),
            ("1999", (None, "1999")),
            ("99 Problems", (None, "99 Problems")),
            ("01", (None, "01")),
            ("Song", (None, "Song")),
        ] {
            assert_eq!(numbered_name(stem), want, "{stem}");
        }
    }

    #[test]
    fn tags_win_and_the_name_fills_in() {
        let mut probe = AudioProbe::default();
        let bare = read_song("Artist/Album/02 - Name.mp3", Some(2), &probe);
        assert_eq!(
            (bare.title.as_str(), bare.disc, bare.number, bare.album),
            ("Name", Some(2), Some(2), None)
        );
        for (k, v) in [
            ("title", "Tagged"),
            ("track", "5/12"),
            ("disc", "1/2"),
            ("date", "2004-05-01"),
        ] {
            probe.tags.insert(k.into(), v.into());
        }
        let tagged = read_song("Artist/Album/02 - Name.mp3", Some(2), &probe);
        assert_eq!(
            (
                tagged.title.as_str(),
                tagged.disc,
                tagged.number,
                tagged.year
            ),
            ("Tagged", Some(1), Some(5), Some(2004))
        );
    }

    #[test]
    fn an_album_without_an_album_artist_is_by_its_songs_artist_or_various() {
        let by = |songs: &[Song]| album_of(&songs.iter().collect::<Vec<_>>(), "X/Folder").artists;
        assert_eq!(
            by(&[song("Air", "", None), song("Air feat. Beck", "", None)]),
            ["Air"]
        );
        assert_eq!(
            by(&[song("Air", "", None), song("Beck", "", None)]),
            [VARIOUS_ARTISTS]
        );
        assert_eq!(
            by(&[song("Air", "", None), song("Beck", "Air", None)]),
            ["Air"]
        );
        assert_eq!(by(&[song("", "", None)]), [UNKNOWN_ARTIST]);
        let mut hits = song("Air", "", None);
        hits.compilation = true;
        assert_eq!(by(&[hits]), [VARIOUS_ARTISTS]);
    }

    #[test]
    fn an_album_is_its_artist_title_and_most_common_year() {
        let of = |songs: &[Song]| album_of(&songs.iter().collect::<Vec<_>>(), "X/Folder");
        let a = of(&[
            song("Air", "", Some(1999)),
            song("Air", "", Some(2001)),
            song("Air", "", Some(2001)),
        ]);
        assert_eq!(album_key(&a), "album:air|album|2001");
        let mut bare = song("Air", "", None);
        bare.album = None;
        assert_eq!(album_key(&of(&[bare.clone()])), "album:air|folder|");
        assert_eq!(album_of(&[&bare], "").title, UNKNOWN_ALBUM);
    }
}

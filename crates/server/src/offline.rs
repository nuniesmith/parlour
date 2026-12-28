//! CL4 (Phase 12; D33/D35/D41): what a native app needs to listen
//! offline. Spec: `docs/AUDIOBOOKS-PODCASTS.md` → "Offline (CL4)".
//!
//! - `GET /api/v1/audiobooks/{id}/download` — a book's **download
//!   manifest**: its track files in order, each with its size, the
//!   SHA-256 of the whole file and a tokenised URL to fetch it with
//!   Range, plus the chapters and a `version` that changes whenever any
//!   file does
//! - `GET /api/v1/podcast-episodes/{id}/download` — the same for an
//!   episode: its one enclosure file, as the server downloaded it
//! - `POST /api/v1/podcast-episodes/{id}/download` — asks the server to
//!   download an episode it only streams, so a phone can keep it (D140)
//! - `GET /api/v1/music/albums/{id}/download` — the same for an album: a
//!   file for each song (D149)
//! - `POST /api/v1/items/{id}/download` — the same for a film or an
//!   episode (D141): one file, the original or a copy in MP4
//! - `POST /api/v1/sync/progress` — the **replay** of progress the app
//!   recorded offline: 1–100 records, each the app's state of one book
//!   or episode at the app's own `client_updated_at`
//!
//! **Who sees what.** The manifests and the replay reach exactly what
//! the per-resource routes reach for the active profile (a device
//! token's own profile): a grant on the library, and for an episode
//! D41's explicit flag. Anything else is the same 404 (`not_found` in a
//! replay result) as a book or episode that doesn't exist.
//!
//! **The replay's rule (reading 1).** Audiobookshelf's own offline
//! progress sync compares the two `lastUpdate`s and keeps the newer
//! (D33, as its documentation describes that endpoint), so a replayed
//! record is applied only when its `client_updated_at` is **newer** than
//! the stored progress's (`client_updated_at`, else `updated_at`), and
//! than the progress's deletion when it was cleared since. Otherwise it
//! is `stale` and the answer carries the stored progress for the app to
//! take. The online `PUT …/progress` stays plain last-arrival-wins.
//!
//! **Never.** A replay writes no listening session (CL3's upload writes
//! no progress), no Activity line and no `user_data`.

use std::collections::HashSet;
use std::sync::OnceLock;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::audiobooks::{
    active_profile, apply_write, clamp_position, track_offsets, FinishRule, FinishedAt,
    NextProgress, ProgressDto, ProgressWrite, StoredProgress,
};
use crate::auth::AuthUser;
use crate::error::AppError;
use crate::http::AppState;
use crate::listening::Target;
use crate::playback::{content_type_for, make_token};

/// The most progress records one replay may carry.
pub const REPLAY_MAX_RECORDS: usize = 100;

/// How old (by its `client_updated_at`) a replayed record may be. It is
/// CL2's tombstone window on purpose: a progress cleared since the
/// listen is known by its tombstone only for that long, so an older
/// record could bring back progress someone cleared.
pub const REPLAY_MAX_AGE_DAYS: i64 = crate::sync::TOMBSTONE_DAYS;

/// How far ahead of the server's clock an app's clock may run before
/// its record counts as being in the future (CL3's allowance). A record
/// from the future would win every later comparison.
pub const REPLAY_CLOCK_SKEW_SECS: i64 = crate::listening::UPLOAD_CLOCK_SKEW_SECS;

/// How many files are hashed at once, server-wide: a first manifest of
/// a large book reads every byte of it once.
const HASHING_AT_ONCE: usize = 2;

/// The stream token's lifetime, which the manifest's URLs share.
const URL_TTL_SECS: i64 = 6 * 3600;

// =============================================================== manifest

/// Why a manifest has no files to fetch right now. The app keeps the
/// copy it has, and asks again later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotDownloadable {
    /// The book is unavailable, or has no track the last scan found.
    Unavailable,
    /// The episode isn't downloaded on the server: it plays through the
    /// redirect to its publisher (D32 as amended), which has no size or
    /// hash to check a copy against.
    NotDownloaded,
    /// D140: the server is downloading the episode. Ask again.
    Downloading,
    /// A file on disk no longer matches the catalog (another size, or
    /// gone or unreadable since the last scan); the next scan settles it.
    Changing,
    /// CL5: with `?client=`, a file the profile can't play is listed as
    /// its AAC copy, and a copy is still being made (a few at a time,
    /// started by these requests). Ask again, as for the stream's 503.
    Converting,
    /// CL5: a copy the profile needs could not be made (ffmpeg failed on
    /// the source); it is tried again when the source changes or the
    /// server restarts.
    ConversionFailed,
    /// D146: the video is larger than [`MAX_DOWNLOAD_KBPS`], or the phone
    /// can't show it, and this server can't convert it: it has no working
    /// encoder, or no tone mapper for an HDR picture.
    NeedsConversion,
    /// D141: a video's copy doesn't fit on the server's cache disk.
    NoRoom,
    /// D159: the film is in several files, and a phone keeps one per film.
    InParts,
}

/// CL5: how many AAC copies one book's manifest keeps in the making at
/// once. A book of fifty Ogg tracks asked for by an iPhone is converted
/// two tracks at a time, each further request starting the next.
pub const MANIFEST_COPIES_AT_ONCE: usize = 2;

#[derive(Debug, Serialize)]
pub struct ManifestFile {
    /// The id the URL serves: a book track's media file, or for an
    /// episode the episode itself.
    pub file_id: Uuid,
    /// An album's: the song this is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<Uuid>,
    /// The track's place in the book or the album (0 for an episode's enclosure).
    pub index: i32,
    /// `track` (a book's or an album's), `enclosure` (an episode's) or `video`.
    pub role: &'static str,
    /// The file's own name, without any folder; for an AAC copy, the
    /// source's name with `.m4a` for its extension.
    pub name: String,
    /// Book-global start, as the detail's tracks have it; 0 for a song.
    pub start_ms: i64,
    pub duration_ms: Option<i64>,
    pub size_bytes: i64,
    /// SHA-256 of the whole file, lowercase hex.
    pub sha256: String,
    pub content_type: &'static str,
    /// The source's, as the detail gives them (also for an AAC copy).
    pub container: Option<String>,
    pub codec: Option<String>,
    /// CL5: `file` (the original), `aac` (the AAC copy, `audio/mp4`) or
    /// `mp4` (a video's copy, D141): what `url`, `size_bytes` and `sha256` describe.
    pub delivery: &'static str,
    /// CL5: with `?client=`, the decision for that profile, as the
    /// detail's tracks have it; `null` without one.
    pub plan: Option<crate::playback::AudioPlanDto>,
    /// Where to fetch it, with HTTP Range: the original file, or with
    /// `?client=` the AAC copy when the profile can't play the original.
    /// It holds a stream token (6 h; revoked with the device token and
    /// by an admin stop).
    pub url: String,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ManifestChapter {
    #[sqlx(rename = "chapter_index")]
    pub index: i32,
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Serialize)]
pub struct Manifest {
    /// `book`, `album`, `episode` (a podcast's) or `video`.
    pub kind: &'static str,
    pub id: Uuid,
    pub library_id: Uuid,
    /// The episode's show; null for a book.
    pub podcast_id: Option<Uuid>,
    pub title: String,
    pub duration_ms: Option<i64>,
    pub downloadable: bool,
    /// Why not, when `downloadable` is false.
    pub reason: Option<NotDownloadable>,
    /// Changes whenever a file is added, removed, reordered or changed.
    /// The app keeps it with its copy: another version means the copy
    /// is stale. Null when not downloadable.
    pub version: Option<String>,
    pub total_bytes: i64,
    pub files: Vec<ManifestFile>,
    /// A book's chapters (book-global times); an episode's come from
    /// `GET /podcast-episodes/{id}/chapters`, so this is empty for one.
    pub chapters: Vec<ManifestChapter>,
    /// When the URLs' tokens run out.
    pub urls_expire_at: DateTime<Utc>,
    /// D141: what a video's player needs beside the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) video: Option<crate::playback::OfflineVideo>,
}

/// A manifest's version: SHA-256 over its kind, its id and every file's
/// id, size and hash in order, lowercase hex.
pub fn manifest_version(kind: &str, id: Uuid, files: &[(Uuid, i64, String)]) -> String {
    let mut h = Sha256::new();
    h.update(format!("parlour-offline-1 {kind} {id}\n"));
    for (file_id, size, sha) in files {
        h.update(format!("{file_id} {size} {sha}\n"));
    }
    hex(&h.finalize())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A file's own name: the last part of its path.
pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn hashing_gate() -> &'static tokio::sync::Semaphore {
    static GATE: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    GATE.get_or_init(|| tokio::sync::Semaphore::new(HASHING_AT_ONCE))
}

/// The file's size and modification time (ns since 1970) on disk now.
async fn stat(path: &str) -> Option<(i64, i64)> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta.modified().ok()?;
    let ns = match mtime.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).ok()?,
        Err(e) => -i64::try_from(e.duration().as_nanos()).ok()?,
    };
    Some((i64::try_from(meta.len()).ok()?, ns))
}

fn sha256_file(path: &str) -> std::io::Result<[u8; 32]> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().into())
}

/// The SHA-256 of the file at `path`, when it is the `size` bytes the
/// catalog says: from the cache while the file's size and time are the
/// ones it was hashed at, else read now (and cached). `None` when the
/// file is gone, unreadable, another size, or changed while being read.
pub async fn file_sha256(
    pool: &parlour_db::PgPool,
    path: &str,
    size: i64,
) -> Result<Option<String>, AppError> {
    let Some((on_disk, mtime_ns)) = stat(path).await else {
        return Ok(None);
    };
    if on_disk != size {
        return Ok(None);
    }
    let cached: Option<(Vec<u8>,)> = sqlx::query_as(
        "SELECT sha256 FROM offline_file_hashes
         WHERE path = $1 AND size_bytes = $2 AND mtime_ns = $3",
    )
    .bind(path)
    .bind(size)
    .bind(mtime_ns)
    .fetch_optional(pool)
    .await
    .map_err(AppError::from)?;
    if let Some((sha,)) = cached {
        return Ok(Some(hex(&sha)));
    }
    let _permit = hashing_gate()
        .acquire()
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let owned = path.to_string();
    let digest = tokio::task::spawn_blocking(move || sha256_file(&owned))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let Ok(digest) = digest else {
        return Ok(None);
    };
    // Changed while it was read: this hash describes neither version.
    if stat(path).await != Some((size, mtime_ns)) {
        return Ok(None);
    }
    sqlx::query(
        "INSERT INTO offline_file_hashes (path, size_bytes, mtime_ns, sha256, hashed_at)
         VALUES ($1, $2, $3, $4, now())
         ON CONFLICT (path) DO UPDATE SET
             size_bytes = $2, mtime_ns = $3, sha256 = $4, hashed_at = now()",
    )
    .bind(path)
    .bind(size)
    .bind(mtime_ns)
    .bind(digest.as_slice())
    .execute(pool)
    .await
    .map_err(AppError::from)?;
    Ok(Some(hex(&digest)))
}

/// Drop cached hashes whose path no book track or downloaded episode
/// names any more. Run by the server's 15-minute tick. CL5: an AAC copy
/// (`…/audio-aac/<id>/audio.m4a`, the download manifests hash those too)
/// or a video's (`…/download/<id>/video.mp4`, D141) keeps its hash while
/// the file or episode it was made from exists, so a long book's copies
/// aren't read again every quarter hour.
pub async fn prune_hashes(pool: &parlour_db::PgPool) -> u64 {
    let done = sqlx::query(
        "DELETE FROM offline_file_hashes h
         WHERE NOT EXISTS (SELECT 1 FROM media_files f WHERE f.path = h.path)
           AND NOT EXISTS (SELECT 1 FROM podcast_episodes e WHERE e.file_path = h.path)
           AND NOT EXISTS (
               SELECT 1
               FROM (SELECT substring(h.path FROM
                       '(?:^|/)(?:audio-aac|download|download-aac|download-h264)/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})(?:-a[0-9]+)?/(?:audio[.]m4a|video[.]mp4)$'
                     ) AS id) c
               WHERE c.id IS NOT NULL
                 AND (EXISTS (SELECT 1 FROM media_files f WHERE f.id = c.id::uuid)
                      OR EXISTS (SELECT 1 FROM podcast_episodes e
                                 WHERE e.id = c.id::uuid AND e.file_path IS NOT NULL)))",
    )
    .execute(pool)
    .await;
    match done {
        Ok(d) => d.rows_affected(),
        Err(e) => {
            tracing::warn!(error = %e, "could not prune offline file hashes");
            0
        }
    }
}

fn parse_id(id: &str, what: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound(format!("no such {what}")))
}

fn urls_expire_at() -> DateTime<Utc> {
    Utc::now() + Duration::seconds(URL_TTL_SECS)
}

#[derive(FromRow)]
struct BookHead {
    id: Uuid,
    library_id: Uuid,
    title: String,
    available: bool,
}

#[derive(FromRow)]
struct TrackFile {
    id: Uuid,
    track_index: i32,
    relative_path: String,
    path: String,
    duration_ms: Option<i64>,
    size_bytes: i64,
    container: Option<String>,
    codec: Option<String>,
}

#[derive(Deserialize, Default)]
struct ManifestQuery {
    /// CL5: the profile the app plays with (AB10's names). Without one,
    /// every file is the original, as CL4 built it.
    client: Option<String>,
}

/// CL5: the copy a file is fetched as, for a profile that can't play
/// the original.
struct CopyFile {
    size_bytes: i64,
    sha256: String,
}

/// CL5: what a manifest does about one source file under the profile.
enum Fetch {
    Original,
    Copy(CopyFile),
    /// Not ready yet: being made, or not started (`Some(source)`).
    Pending(Option<crate::playback::AudioSource>),
    Failed,
}

/// CL5: settle each file a profile can't play against its AAC copy.
/// Copies not yet started are started in order while fewer than
/// [`MANIFEST_COPIES_AT_ONCE`] of this manifest's are in the making.
/// `Err` is the reason the manifest isn't downloadable yet.
fn settle_copies(app: &AppState, fetches: &mut [Fetch]) -> Result<(), NotDownloadable> {
    if fetches.iter().any(|f| matches!(f, Fetch::Failed)) {
        return Err(NotDownloadable::ConversionFailed);
    }
    let mut making = fetches
        .iter()
        .filter(|f| matches!(f, Fetch::Pending(None)))
        .count();
    let mut pending = making > 0;
    for f in fetches.iter_mut() {
        if let Fetch::Pending(src) = f {
            pending = true;
            if let Some(src) = src.take() {
                if making < MANIFEST_COPIES_AT_ONCE {
                    crate::playback::prepare_audio_fallback_for(app, &src);
                    making += 1;
                }
            }
        }
    }
    if pending {
        Err(NotDownloadable::Converting)
    } else {
        Ok(())
    }
}

/// CL5: decide one source for the profile; when it needs the AAC copy,
/// where that copy stands (its size and hash once it is made).
async fn fetch_for(
    app: &AppState,
    plan: Option<parlour_core::PlaybackPlan>,
    src: impl std::future::Future<Output = Result<Option<crate::playback::AudioSource>, AppError>>,
) -> Result<Fetch, AppError> {
    if plan.is_none_or(|p| p.action == parlour_core::PlaybackAction::DirectPlay) {
        return Ok(Fetch::Original);
    }
    let Some(src) = src.await? else {
        return Ok(Fetch::Failed);
    };
    Ok(match crate::playback::audio_copy(app, &src) {
        crate::playback::CopyState::Ready(path) => {
            let path = path.to_string_lossy().to_string();
            let size = match tokio::fs::metadata(&path).await {
                Ok(m) => m.len() as i64,
                Err(_) => return Ok(Fetch::Pending(Some(src))),
            };
            match file_sha256(&app.pool, &path, size).await? {
                Some(sha256) => Fetch::Copy(CopyFile {
                    size_bytes: size,
                    sha256,
                }),
                // Remade while it was read.
                None => Fetch::Pending(None),
            }
        }
        crate::playback::CopyState::Running => Fetch::Pending(None),
        crate::playback::CopyState::NotStarted => Fetch::Pending(Some(src)),
        crate::playback::CopyState::Failed | crate::playback::CopyState::NoRoom => Fetch::Failed,
    })
}

/// The name an AAC copy is saved under: the source's, as `.m4a`.
pub fn copy_name(source_name: &str) -> String {
    renamed(source_name, "m4a")
}

fn renamed(source_name: &str, extension: &str) -> String {
    let stem = match source_name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => source_name,
    };
    format!("{stem}.{extension}")
}

/// `GET /api/v1/audiobooks/{id}/download`: the book's download manifest.
async fn book_manifest(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<ManifestQuery>,
) -> Result<Json<Manifest>, AppError> {
    let profile_id = active_profile(&user)?;
    let book_id = parse_id(&id, "book")?;
    let client = crate::playback::audio_client(q.client.as_deref())?;
    let book: BookHead = sqlx::query_as(
        "SELECT i.id, i.library_id, i.title, i.available
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
         WHERE i.id = $2 AND i.kind = 'audiobook'",
    )
    .bind(profile_id)
    .bind(book_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such book".into()))?;
    // The detail's own tracks: available files with a place in the book.
    let tracks: Vec<TrackFile> = sqlx::query_as(
        "SELECT f.id, f.track_index, f.relative_path, f.path, f.duration_ms, f.size_bytes,
                f.container,
                (SELECT s.codec FROM media_streams s
                 WHERE s.file_id = f.id AND s.kind = 'audio'
                 ORDER BY s.is_default DESC, s.stream_index LIMIT 1) AS codec
         FROM media_files f
         WHERE f.item_id = $1 AND f.available AND f.track_index IS NOT NULL
         ORDER BY f.track_index",
    )
    .bind(book.id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let chapters: Vec<ManifestChapter> = sqlx::query_as(
        "SELECT chapter_index, title, start_ms, end_ms FROM book_chapters
         WHERE item_id = $1 ORDER BY chapter_index",
    )
    .bind(book.id)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    let duration: i64 = tracks.iter().filter_map(|t| t.duration_ms).sum();
    let mut manifest = Manifest {
        kind: "book",
        id: book.id,
        library_id: book.library_id,
        podcast_id: None,
        title: book.title,
        duration_ms: Some(duration).filter(|d| *d > 0),
        downloadable: false,
        reason: None,
        version: None,
        total_bytes: 0,
        files: Vec::new(),
        chapters,
        urls_expire_at: urls_expire_at(),
        video: None,
    };
    if !book.available || tracks.is_empty() {
        manifest.reason = Some(NotDownloadable::Unavailable);
        return Ok(Json(manifest));
    }
    let offsets = track_offsets(&tracks.iter().map(|t| t.duration_ms).collect::<Vec<_>>());
    let sources = tracks
        .into_iter()
        .zip(offsets)
        .map(|(t, start_ms)| ManifestSource {
            plan: client.map(|c| {
                (
                    c,
                    parlour_playback::decide_audio(t.container.as_deref(), t.codec.as_deref(), c),
                )
            }),
            file_id: t.id,
            item_id: None,
            index: t.track_index,
            name: file_name(&t.relative_path),
            path: t.path,
            start_ms,
            duration_ms: t.duration_ms,
            size_bytes: t.size_bytes,
            container: t.container,
            codec: t.codec,
        })
        .collect();
    Ok(Json(
        with_files(&app, profile_id, user.device_id(), manifest, sources).await?,
    ))
}

/// One audio file of a book or an album, decided for the player.
pub(crate) struct ManifestSource {
    pub file_id: Uuid,
    /// The song it is, of an album.
    pub item_id: Option<Uuid>,
    pub index: i32,
    pub name: String,
    pub path: String,
    pub start_ms: i64,
    pub duration_ms: Option<i64>,
    pub size_bytes: i64,
    pub container: Option<String>,
    pub codec: Option<String>,
    pub plan: Option<(parlour_core::ClientKind, parlour_core::PlaybackPlan)>,
}

/// The manifest with `sources` to fetch, or why it can't be yet. The
/// copies the player needs are settled before anything is hashed (CL5).
async fn with_files(
    app: &AppState,
    profile_id: Uuid,
    device: Option<Uuid>,
    mut manifest: Manifest,
    sources: Vec<ManifestSource>,
) -> Result<Manifest, AppError> {
    let mut fetches = Vec::with_capacity(sources.len());
    for s in &sources {
        let src = async {
            match crate::playback::load_audio_source(app, s.file_id).await {
                Ok(src) => Ok(Some(src)),
                Err(AppError::NotFound(_)) => Ok(None),
                Err(e) => Err(e),
            }
        };
        fetches.push(fetch_for(app, s.plan.map(|(_, p)| p), src).await?);
    }
    if let Err(reason) = settle_copies(app, &mut fetches) {
        manifest.reason = Some(reason);
        return Ok(manifest);
    }
    let mut files = Vec::with_capacity(sources.len());
    for (s, fetch) in sources.into_iter().zip(fetches) {
        let token = make_token(&app.playback, s.file_id, profile_id, device);
        let (name, size_bytes, sha256, content_type, delivery, asset) = match fetch {
            Fetch::Copy(copy) => (
                copy_name(&s.name),
                copy.size_bytes,
                copy.sha256,
                "audio/mp4",
                "aac",
                "/aac.m4a",
            ),
            _ => {
                let Some(sha256) = file_sha256(&app.pool, &s.path, s.size_bytes).await? else {
                    manifest.reason = Some(NotDownloadable::Changing);
                    return Ok(manifest);
                };
                let content_type = content_type_for(s.container.as_deref(), &s.path);
                (s.name, s.size_bytes, sha256, content_type, "file", "")
            }
        };
        files.push(ManifestFile {
            file_id: s.file_id,
            item_id: s.item_id,
            index: s.index,
            role: "track",
            name,
            start_ms: s.start_ms,
            duration_ms: s.duration_ms,
            size_bytes,
            sha256,
            content_type,
            container: s.container,
            codec: s.codec,
            delivery,
            plan: s
                .plan
                .map(|(c, p)| crate::playback::AudioPlanDto::new(p, c)),
            url: format!("/api/v1/stream/{}{asset}?token={token}", s.file_id),
        });
    }
    Ok(finish(manifest, files))
}

/// `GET /api/v1/music/albums/{id}/download` (D149): an album's manifest,
/// with the file of each song that `/music/tracks` would stream to this
/// player (`?client=&plays=`), or its AAC copy.
async fn album_manifest(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<crate::music::PlayerQuery>,
) -> Result<Json<Manifest>, AppError> {
    let profile_id = active_profile(&user)?;
    let album_id = parse_id(&id, "album")?;
    let player = crate::music::Player::new(&q, &user, None)?;
    let head: TitleHead = sqlx::query_as(
        "SELECT i.library_id, i.title FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
         WHERE i.id = $2 AND i.kind = 'album'",
    )
    .bind(profile_id)
    .bind(album_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such album".into()))?;
    let sources = crate::music::album_sources(&app, profile_id, &player, album_id).await?;
    let duration: i64 = sources.iter().filter_map(|s| s.duration_ms).sum();
    let mut manifest = Manifest {
        kind: "album",
        id: album_id,
        library_id: head.library_id,
        podcast_id: None,
        title: head.title,
        duration_ms: Some(duration).filter(|d| *d > 0),
        downloadable: false,
        reason: None,
        version: None,
        total_bytes: 0,
        files: Vec::new(),
        chapters: Vec::new(),
        urls_expire_at: urls_expire_at(),
        video: None,
    };
    if sources.is_empty() {
        manifest.reason = Some(NotDownloadable::Unavailable);
        return Ok(Json(manifest));
    }
    Ok(Json(
        with_files(&app, profile_id, player.device, manifest, sources).await?,
    ))
}

fn finish(mut manifest: Manifest, files: Vec<ManifestFile>) -> Manifest {
    let keyed: Vec<(Uuid, i64, String)> = files
        .iter()
        .map(|f| (f.file_id, f.size_bytes, f.sha256.clone()))
        .collect();
    manifest.version = Some(manifest_version(manifest.kind, manifest.id, &keyed));
    manifest.total_bytes = files.iter().map(|f| f.size_bytes).sum();
    manifest.downloadable = true;
    manifest.files = files;
    manifest
}

#[derive(FromRow)]
struct EpisodeHead {
    id: Uuid,
    podcast_id: Uuid,
    library_id: Uuid,
    title: String,
    duration_ms: Option<i64>,
    file_path: Option<String>,
    file_size_bytes: Option<i64>,
    file_duration_ms: Option<i64>,
    file_container: Option<String>,
    file_codec: Option<String>,
}

/// `POST /api/v1/podcast-episodes/{id}/download` (D140): have the server
/// download the episode, so its manifest has a file to offer. 202, also
/// when it has the file or is getting it.
async fn fetch_episode(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let profile_id = active_profile(&user)?;
    let episode_id = parse_id(&id, "episode")?;
    crate::podcast_api::require_episode_access(&app, profile_id, episode_id).await?;
    let (here, allowed): (bool, bool) = sqlx::query_as(
        "SELECT e.file_path IS NOT NULL, u.podcast_downloads
         FROM podcast_episodes e JOIN users u ON u.id = $2
         WHERE e.id = $1",
    )
    .bind(episode_id)
    .bind(user.user_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such episode".into()))?;
    if here {
        return Ok(StatusCode::ACCEPTED);
    }
    if !allowed {
        return Err(AppError::Conflict(
            "An admin has turned off podcast downloads for this account.".into(),
        ));
    }
    if !crate::podcast_admin::episode_coming(&app, episode_id).await? {
        let _job = crate::podcast_admin::queue(&app, "episode_id", episode_id).await?;
    }
    Ok(StatusCode::ACCEPTED)
}

/// `GET /api/v1/podcast-episodes/{id}/download`: the episode's download
/// manifest — its one file, as the server downloaded it.
async fn episode_manifest(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<ManifestQuery>,
) -> Result<Json<Manifest>, AppError> {
    let profile_id = active_profile(&user)?;
    let episode_id = parse_id(&id, "episode")?;
    let client = crate::playback::audio_client(q.client.as_deref())?;
    // POD5's reach: the grant on the show's library, and D41's flag.
    let e: EpisodeHead = sqlx::query_as(
        "SELECT e.id, e.podcast_id, p.library_id, e.title, e.duration_ms, e.file_path,
                e.file_size_bytes, e.file_duration_ms, e.file_container, e.file_codec
         FROM podcast_episodes e
         JOIN podcasts p ON p.id = e.podcast_id
         JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
         JOIN profiles pr ON pr.id = $1
         WHERE e.id = $2 AND (NOT p.explicit OR pr.allow_explicit)",
    )
    .bind(profile_id)
    .bind(episode_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such episode".into()))?;
    let length = e.file_duration_ms.or(e.duration_ms).filter(|d| *d > 0);
    let mut manifest = Manifest {
        kind: "episode",
        id: e.id,
        library_id: e.library_id,
        podcast_id: Some(e.podcast_id),
        title: e.title,
        duration_ms: length,
        downloadable: false,
        reason: None,
        version: None,
        total_bytes: 0,
        files: Vec::new(),
        chapters: Vec::new(),
        urls_expire_at: urls_expire_at(),
        video: None,
    };
    let Some(path) = e.file_path else {
        let coming = crate::podcast_admin::episode_coming(&app, episode_id).await?;
        manifest.reason = Some(if coming {
            NotDownloadable::Downloading
        } else {
            NotDownloadable::NotDownloaded
        });
        return Ok(Json(manifest));
    };
    // CL5: the episode decided for the profile named, as its detail is.
    let plan = client.map(|c| {
        (
            c,
            parlour_playback::decide_audio(e.file_container.as_deref(), e.file_codec.as_deref(), c),
        )
    });
    let src = crate::playback::load_episode_audio_source(&app, e.id);
    let mut fetches = [fetch_for(&app, plan.map(|(_, p)| p), src).await?];
    if let Err(reason) = settle_copies(&app, &mut fetches) {
        manifest.reason = Some(reason);
        return Ok(Json(manifest));
    }
    let [fetch] = fetches;
    let token = make_token(&app.playback, e.id, profile_id, user.device_id());
    let plan = plan.map(|(c, p)| crate::playback::AudioPlanDto::new(p, c));
    let file = match fetch {
        Fetch::Copy(copy) => ManifestFile {
            file_id: e.id,
            item_id: None,
            index: 0,
            role: "enclosure",
            name: copy_name(&file_name(&path)),
            start_ms: 0,
            duration_ms: length,
            size_bytes: copy.size_bytes,
            sha256: copy.sha256,
            content_type: "audio/mp4",
            container: e.file_container,
            codec: e.file_codec,
            delivery: "aac",
            plan,
            url: format!("/api/v1/podcast-episodes/{}/aac.m4a?token={token}", e.id),
        },
        _ => {
            let size = e.file_size_bytes.unwrap_or(0);
            let Some(sha256) = file_sha256(&app.pool, &path, size).await? else {
                manifest.reason = Some(NotDownloadable::Changing);
                return Ok(Json(manifest));
            };
            ManifestFile {
                file_id: e.id,
                item_id: None,
                index: 0,
                role: "enclosure",
                name: file_name(&path),
                start_ms: 0,
                duration_ms: length,
                size_bytes: size,
                sha256,
                content_type: content_type_for(e.file_container.as_deref(), &path),
                container: e.file_container,
                codec: e.file_codec,
                delivery: "file",
                plan,
                url: format!("/api/v1/podcast-episodes/{}/stream?token={token}", e.id),
            }
        }
    };
    Ok(Json(finish(manifest, vec![file])))
}

// ================================================================== video

/// D141: the most a video may average to be kept on a phone as it is:
/// about 4.5 GB for two hours. A larger one is converted.
pub const MAX_DOWNLOAD_KBPS: i64 = 5000;

/// How long a video's manifest waits for its file to be hashed before it
/// says to ask again: reading several gigabytes outlasts a request.
const HASH_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// What of a video a phone fetches.
pub fn video_delivery(
    facts: &parlour_playback::FileFacts,
    caps: &parlour_playback::DeviceCaps,
) -> crate::playback::Delivery {
    use crate::playback::{Delivery, RemuxSound};
    use parlour_core::{PlaybackAction, PlaybackReason};
    // Without a length its size for two hours isn't known.
    if facts.bitrate_kbps.is_none_or(|k| k > MAX_DOWNLOAD_KBPS) {
        return Delivery::Convert;
    }
    let plan = parlour_playback::decide(facts, caps);
    match (plan.action, plan.reason) {
        (PlaybackAction::DirectPlay, _) => Delivery::Original,
        (PlaybackAction::Remux, _) => Delivery::Copy(RemuxSound::Copy),
        (_, PlaybackReason::AudioCodecUnsupported) => Delivery::Copy(RemuxSound::Aac),
        _ => Delivery::Convert,
    }
}

/// [`file_sha256`], in a task of its own that goes on when the request
/// ends. `None` while it is still reading; one task per file.
async fn hash_in_time(
    app: &AppState,
    path: &str,
    size: i64,
) -> Result<Option<Option<String>>, AppError> {
    static READING: OnceLock<std::sync::Mutex<HashSet<String>>> = OnceLock::new();
    let reading = READING.get_or_init(Default::default);
    if !reading.lock().unwrap().insert(path.to_string()) {
        return Ok(None);
    }
    let (pool, owned) = (app.pool.clone(), path.to_string());
    let task = tokio::spawn(async move {
        let hash = file_sha256(&pool, &owned, size).await;
        reading.lock().unwrap().remove(&owned);
        hash
    });
    match tokio::time::timeout(HASH_WAIT, task).await {
        Err(_) => Ok(None),
        Ok(done) => done
            .map_err(|e| AppError::Internal(e.to_string()))?
            .map(Some),
    }
}

#[derive(FromRow)]
struct TitleHead {
    library_id: Uuid,
    title: String,
}

#[derive(Deserialize)]
struct VideoQuery {
    client: Option<String>,
    /// The `stream_index` of the sound to keep (D121).
    audio: Option<i32>,
    /// A file of the edition to keep (D158), as playback-info takes it.
    file_id: Option<Uuid>,
}

/// `POST /api/v1/items/{id}/download` (D141): a film's or an episode's
/// download manifest, one file. The body is playback-info's report of what
/// the device plays. Unlike playback-info it starts no stream and counts
/// no play; it starts the copy, when one is needed.
async fn video_manifest(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<VideoQuery>,
    Json(body): Json<crate::playback::PlaybackInfoBody>,
) -> Result<Json<Manifest>, AppError> {
    use crate::playback::{Delivery, VideoFile};
    let profile_id = active_profile(&user)?;
    let item_id = parse_id(&id, "video")?;
    let client = crate::playback::audio_client(q.client.as_deref())?
        .unwrap_or(parlour_core::ClientKind::Web);
    let caps = match body.caps {
        Some(report) => crate::playback::caps_from_report(report)
            .map_err(|why| AppError::BadRequest(format!("capability report: {why}")))?,
        None => None,
    }
    .unwrap_or_else(|| parlour_playback::DeviceCaps::table(client));
    let head: TitleHead = sqlx::query_as(
        "SELECT library_id, title FROM media_items WHERE id = $1 AND kind IN ('movie', 'episode')",
    )
    .bind(item_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such video".into()))?;
    // 404 for a video this profile can't reach.
    let source =
        crate::playback::load_video(&app, profile_id, item_id, q.file_id, None, q.audio, &caps)
            .await?;
    let mut manifest = Manifest {
        kind: "video",
        id: item_id,
        library_id: head.library_id,
        podcast_id: None,
        title: head.title,
        duration_ms: source.as_ref().and_then(|s| s.facts.duration_ms),
        downloadable: false,
        reason: None,
        version: None,
        total_bytes: 0,
        files: Vec::new(),
        chapters: Vec::new(),
        urls_expire_at: Utc::now() + Duration::seconds(crate::playback::DOWNLOAD_TTL_SECS),
        video: None,
    };
    let no = |mut manifest: Manifest, why| {
        manifest.reason = Some(why);
        Ok(Json(manifest))
    };
    let Some(source) = source else {
        return no(manifest, NotDownloadable::Unavailable);
    };
    if source.in_parts() {
        return no(manifest, NotDownloadable::InParts);
    }
    let delivery = video_delivery(&source.facts, &caps);
    let (path, size_bytes, copy) = match source.download(&app, delivery) {
        VideoFile::Ready(path, size, copy) => (path.to_string_lossy().to_string(), size, copy),
        VideoFile::Making => return no(manifest, NotDownloadable::Converting),
        VideoFile::Failed => return no(manifest, NotDownloadable::ConversionFailed),
        VideoFile::NoRoom => return no(manifest, NotDownloadable::NoRoom),
        VideoFile::Impossible => return no(manifest, NotDownloadable::NeedsConversion),
    };
    let sha256 = match hash_in_time(&app, &path, size_bytes).await? {
        Some(Some(sha256)) => sha256,
        None => return no(manifest, NotDownloadable::Converting),
        Some(None) => return no(manifest, NotDownloadable::Changing),
    };
    if !source.captions_ready(&app).await? {
        return no(manifest, NotDownloadable::Converting);
    }
    let token = crate::playback::make_download_token(
        &app.playback,
        source.file_id(),
        profile_id,
        user.device_id(),
    );
    manifest.video = Some(source.offline(&app, profile_id, &token, copy).await?);
    let name = file_name(source.path());
    let file = ManifestFile {
        file_id: source.file_id(),
        item_id: None,
        index: 0,
        role: "video",
        name: if copy { renamed(&name, "mp4") } else { name },
        start_ms: 0,
        duration_ms: source.facts.duration_ms,
        size_bytes,
        sha256,
        content_type: if copy {
            "video/mp4"
        } else {
            content_type_for(source.facts.container.as_deref(), source.path())
        },
        container: source.facts.container.clone(),
        codec: match delivery {
            Delivery::Convert => Some("h264".into()),
            _ => source.facts.video_codec.clone(),
        },
        delivery: if copy { "mp4" } else { "file" },
        plan: None,
        url: format!("{}token={token}", source.download_url(delivery)),
    };
    Ok(Json(finish(manifest, vec![file])))
}

// ================================================================= replay

/// One progress record the app kept while offline: its state of one
/// book or episode at `client_updated_at`, by its own clock.
#[derive(Debug, Clone, Deserialize)]
pub struct ReplayRecord {
    /// The book, film or episode of a show, or…
    #[serde(default)]
    pub item_id: Option<Uuid>,
    /// …the podcast episode (exactly one of the two).
    #[serde(default)]
    pub episode_id: Option<Uuid>,
    /// The film's file it was in, which says which edition (D158).
    #[serde(default)]
    pub file_id: Option<Uuid>,
    /// Where the app was, book-global for a book. Required.
    pub position_ms: i64,
    /// The app's finished flag. Without it the library's finish rule
    /// decides from the position, as for an online write.
    #[serde(default)]
    pub finished: Option<bool>,
    /// Hidden from Continue Listening. Without it, a moved position
    /// clears the flag and an unmoved one keeps it.
    #[serde(default)]
    pub hidden: Option<bool>,
    /// When the app made this state, by its own clock. Required: it is
    /// what the rule compares.
    pub client_updated_at: DateTime<Utc>,
}

/// A record that passed [`validate_replay`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidReplay {
    pub target: Target,
    pub file_id: Option<Uuid>,
    pub position_ms: i64,
    pub finished: Option<bool>,
    pub hidden: Option<bool>,
    /// Cut to the microsecond the database keeps, so a retry compares
    /// equal to what its first send stored.
    pub at: DateTime<Utc>,
}

/// What happened to one replayed record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayStatus {
    /// Newer than the stored progress: written.
    Applied,
    /// Already stored, as sent (a retry): nothing written.
    Unchanged,
    /// The stored progress is newer (or was cleared after it): nothing
    /// written. The answer carries the stored progress, `null` when it
    /// was cleared, for the app to take.
    Stale,
    /// Not taken. Retrying it as it is would only be refused again.
    Rejected,
}

/// Why a record was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayReject {
    /// No target or two, a negative position, or a time in the future.
    Invalid,
    /// Made more than [`REPLAY_MAX_AGE_DAYS`] ago.
    TooOld,
    /// Its book or episode is gone, or out of this profile's reach now.
    NotFound,
}

/// Check one record against the rules that need no database, at the
/// server's time `now`.
pub fn validate_replay(
    r: &ReplayRecord,
    now: DateTime<Utc>,
) -> Result<ValidReplay, (ReplayReject, String)> {
    use ReplayReject::{Invalid, TooOld};
    let target = match (r.item_id, r.episode_id) {
        (Some(book), None) => Target::Book(book),
        (None, Some(episode)) => Target::Episode(episode),
        (Some(_), Some(_)) => return Err((Invalid, "send item_id or episode_id, not both".into())),
        (None, None) => return Err((Invalid, "send item_id or episode_id".into())),
    };
    if r.position_ms < 0 {
        return Err((Invalid, "position_ms must not be negative".into()));
    }
    let at = DateTime::from_timestamp_micros(r.client_updated_at.timestamp_micros())
        .unwrap_or(r.client_updated_at);
    if at > now + Duration::seconds(REPLAY_CLOCK_SKEW_SECS) {
        return Err((Invalid, "client_updated_at is in the future".into()));
    }
    if at < now - Duration::days(REPLAY_MAX_AGE_DAYS) {
        return Err((
            TooOld,
            format!("progress older than {REPLAY_MAX_AGE_DAYS} days is not taken"),
        ));
    }
    Ok(ValidReplay {
        target,
        file_id: r.file_id,
        position_ms: r.position_ms,
        finished: r.finished,
        hidden: r.hidden,
        at,
    })
}

/// The batch as a whole: 1 to [`REPLAY_MAX_RECORDS`] records, each book
/// or episode once. A batch that fails this is a 400 and nothing in it
/// is applied.
pub fn check_replay_batch(records: &[ReplayRecord]) -> Result<(), AppError> {
    if records.is_empty() || records.len() > REPLAY_MAX_RECORDS {
        return Err(AppError::BadRequest(format!(
            "send 1 to {REPLAY_MAX_RECORDS} progress records"
        )));
    }
    let mut seen = HashSet::new();
    for r in records {
        let key = (r.item_id, r.episode_id);
        if (key.0.is_some() || key.1.is_some()) && !seen.insert(key) {
            let id = key.0.or(key.1).unwrap_or_default();
            return Err(AppError::BadRequest(format!(
                "{id} is in the batch twice: send the app's latest state once"
            )));
        }
    }
    Ok(())
}

/// The stored progress a record is judged against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredClocked {
    pub progress: StoredProgress,
    /// The stored write's own time: its `client_updated_at`, else the
    /// server's `updated_at` (a row from before AB11).
    pub at: DateTime<Utc>,
}

/// D33's rule for a replayed record (reading 1): the newer client time
/// wins. `position_ms` is the record's position already clamped onto the
/// book. `cleared_at` is when this progress was last deleted, if it has
/// a tombstone.
pub fn judge_replay(
    stored: Option<StoredClocked>,
    cleared_at: Option<DateTime<Utc>>,
    rec: &ValidReplay,
    position_ms: i64,
) -> ReplayStatus {
    match stored {
        None => match cleared_at {
            Some(cleared) if cleared >= rec.at => ReplayStatus::Stale,
            _ => ReplayStatus::Applied,
        },
        Some(s) if rec.at > s.at => ReplayStatus::Applied,
        Some(s) => {
            let same = s.progress.position_ms == position_ms
                && rec.finished.is_none_or(|f| f == s.progress.finished)
                && rec.hidden.is_none_or(|h| h == s.progress.hidden);
            if rec.at == s.at && same {
                ReplayStatus::Unchanged
            } else {
                ReplayStatus::Stale
            }
        }
    }
}

/// The row an applied record leaves. A record is the app's **state**,
/// not an action, so it takes the online write's rules
/// ([`apply_write`]) with one exception: `finished: false` on a book
/// stored as finished keeps the record's position, where an online
/// un-finish by hand goes back to 0. And `listened` (the
/// `last_listened_at` stamp, here the app's time) is set only when the
/// position moved.
pub fn apply_replay(
    stored: StoredProgress,
    position_ms: i64,
    finished: Option<bool>,
    hidden: Option<bool>,
    duration_ms: Option<i64>,
    rule: FinishRule,
) -> NextProgress {
    let write = ProgressWrite {
        position_ms: Some(position_ms),
        finished,
        hidden,
    };
    let mut next = apply_write(stored, write, duration_ms, rule);
    if finished == Some(false) && stored.finished {
        next.position_ms = position_ms;
        next.hidden = hidden.unwrap_or(stored.hidden && position_ms == stored.position_ms);
    }
    next.listened = next.position_ms != stored.position_ms;
    next
}

/// What a record's target is, when the profile can reach it: its
/// library (for the finish rule) and length (to clamp and finish
/// against).
#[derive(FromRow)]
struct Reached {
    library_id: Uuid,
    length_ms: Option<i64>,
}

async fn reach(
    app: &AppState,
    profile_id: Uuid,
    target: Target,
) -> Result<Option<Reached>, AppError> {
    let row: Option<Reached> = match target {
        Target::Book(id) => sqlx::query_as(
            "SELECT i.library_id,
                    (SELECT SUM(f.duration_ms) FROM media_files f
                     WHERE f.item_id = i.id AND f.available)::bigint AS length_ms
             FROM media_items i
             JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
             WHERE i.id = $2 AND i.kind = 'audiobook'",
        )
        .bind(profile_id)
        .bind(id)
        .fetch_optional(&app.pool)
        .await
        .map_err(AppError::from)?,
        Target::Episode(id) => sqlx::query_as(
            "SELECT p.library_id, COALESCE(e.file_duration_ms, e.duration_ms) AS length_ms
             FROM podcast_episodes e
             JOIN podcasts p ON p.id = e.podcast_id
             JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
             JOIN profiles pr ON pr.id = $1
             WHERE e.id = $2 AND (NOT p.explicit OR pr.allow_explicit)",
        )
        .bind(profile_id)
        .bind(id)
        .fetch_optional(&app.pool)
        .await
        .map_err(AppError::from)?,
    };
    Ok(row.map(|r| Reached {
        library_id: r.library_id,
        length_ms: r.length_ms.filter(|d| *d > 0),
    }))
}

#[derive(FromRow)]
struct ProgressRow {
    position_ms: i64,
    duration_ms: Option<i64>,
    finished: bool,
    finished_at: Option<DateTime<Utc>>,
    last_listened_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
    hidden: bool,
    client_updated_at: Option<DateTime<Utc>>,
}

impl From<ProgressRow> for ProgressDto {
    fn from(r: ProgressRow) -> Self {
        ProgressDto {
            position_ms: r.position_ms,
            duration_ms: r.duration_ms,
            finished: r.finished,
            finished_at: r.finished_at,
            last_listened_at: r.last_listened_at,
            updated_at: Some(r.updated_at),
            hidden: r.hidden,
            client_updated_at: r.client_updated_at,
        }
    }
}

const STORED_SQL: &str = "
    SELECT position_ms, duration_ms, finished, finished_at, last_listened_at, updated_at,
           hidden, client_updated_at
    FROM book_progress
    WHERE profile_id = $1 AND ($2::uuid IS NULL OR item_id = $2)
      AND ($3::uuid IS NULL OR episode_id = $3)
    FOR UPDATE";

// The guard in each `DO UPDATE … WHERE` repeats the rule, so a write
// that slipped in between the read and this upsert is never overwritten
// by an older record.
const UPSERT_BOOK_SQL: &str = "
    INSERT INTO book_progress
        (profile_id, item_id, position_ms, duration_ms, finished, finished_at,
         last_listened_at, updated_at, hidden, client_updated_at)
    VALUES ($1, $2, $3, $4, $5, CASE WHEN $6 = 'now' THEN $9 END,
            CASE WHEN $7 THEN $9 END, now(), $8, $9)
    ON CONFLICT (profile_id, item_id) DO UPDATE SET
        position_ms = $3,
        duration_ms = COALESCE($4, book_progress.duration_ms),
        finished = $5,
        finished_at = CASE $6 WHEN 'now' THEN $9
                              WHEN 'clear' THEN NULL
                              ELSE book_progress.finished_at END,
        last_listened_at = CASE WHEN $7 THEN $9 ELSE book_progress.last_listened_at END,
        updated_at = now(),
        hidden = $8,
        client_updated_at = $9
    WHERE COALESCE(book_progress.client_updated_at, book_progress.updated_at) < $9
    RETURNING position_ms, duration_ms, finished, finished_at, last_listened_at,
              updated_at, hidden, client_updated_at";

const UPSERT_EPISODE_SQL: &str = "
    INSERT INTO book_progress
        (profile_id, episode_id, position_ms, duration_ms, finished, finished_at,
         last_listened_at, updated_at, hidden, client_updated_at)
    VALUES ($1, $2, $3, $4, $5, CASE WHEN $6 = 'now' THEN $9 END,
            CASE WHEN $7 THEN $9 END, now(), $8, $9)
    ON CONFLICT (profile_id, episode_id) DO UPDATE SET
        position_ms = $3,
        duration_ms = COALESCE($4, book_progress.duration_ms),
        finished = $5,
        finished_at = CASE $6 WHEN 'now' THEN $9
                              WHEN 'clear' THEN NULL
                              ELSE book_progress.finished_at END,
        last_listened_at = CASE WHEN $7 THEN $9 ELSE book_progress.last_listened_at END,
        updated_at = now(),
        hidden = $8,
        client_updated_at = $9
    WHERE COALESCE(book_progress.client_updated_at, book_progress.updated_at) < $9
    RETURNING position_ms, duration_ms, finished, finished_at, last_listened_at,
              updated_at, hidden, client_updated_at";

/// Judge and, when it is newer, apply one checked record for
/// `profile_id`. Returns the outcome and the progress stored after it.
async fn store_replay(
    app: &AppState,
    profile_id: Uuid,
    v: &ValidReplay,
    reached: &Reached,
) -> Result<(ReplayStatus, Option<ProgressDto>), AppError> {
    let mut tx = app.pool.begin().await.map_err(AppError::from)?;
    let (remaining_s, percent): (i32, Option<i32>) = sqlx::query_as(
        "SELECT finish_remaining_seconds, finish_percent FROM libraries WHERE id = $1",
    )
    .bind(reached.library_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(AppError::from)?;
    let rule = FinishRule {
        remaining_ms: i64::from(remaining_s) * 1000,
        percent,
    };
    let stored: Option<ProgressRow> = sqlx::query_as(STORED_SQL)
        .bind(profile_id)
        .bind(v.target.item_id())
        .bind(v.target.episode_id())
        .fetch_optional(&mut *tx)
        .await
        .map_err(AppError::from)?;
    let (kind, id) = match v.target {
        Target::Book(id) => ("book_progress", id),
        Target::Episode(id) => ("episode_progress", id),
    };
    let cleared_at: Option<DateTime<Utc>> = if stored.is_none() {
        let (at,): (Option<DateTime<Utc>>,) = sqlx::query_as(
            "SELECT max(deleted_at) FROM sync_tombstones
             WHERE profile_id = $1 AND kind = $2 AND entity_id = $3",
        )
        .bind(profile_id)
        .bind(kind)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(AppError::from)?;
        at
    } else {
        None
    };
    let position = clamp_position(v.position_ms, reached.length_ms);
    let clocked = stored.as_ref().map(|s| StoredClocked {
        progress: StoredProgress {
            position_ms: s.position_ms,
            finished: s.finished,
            hidden: s.hidden,
        },
        at: s.client_updated_at.unwrap_or(s.updated_at),
    });
    let status = judge_replay(clocked, cleared_at, v, position);
    if status != ReplayStatus::Applied {
        tx.commit().await.map_err(AppError::from)?;
        return Ok((status, stored.map(ProgressDto::from)));
    }
    let next = apply_replay(
        clocked.map(|c| c.progress).unwrap_or_default(),
        position,
        v.finished,
        v.hidden,
        reached.length_ms,
        rule,
    );
    let finished_at = match next.finished_at {
        FinishedAt::Keep => "keep",
        FinishedAt::Now => "now",
        FinishedAt::Clear => "clear",
    };
    let sql = match v.target {
        Target::Book(_) => UPSERT_BOOK_SQL,
        Target::Episode(_) => UPSERT_EPISODE_SQL,
    };
    let row: Option<ProgressRow> = sqlx::query_as(sql)
        .bind(profile_id)
        .bind(id)
        .bind(next.position_ms)
        .bind(reached.length_ms)
        .bind(next.finished)
        .bind(finished_at)
        .bind(next.listened)
        .bind(next.hidden)
        .bind(v.at)
        .fetch_optional(&mut *tx)
        .await
        .map_err(AppError::from)?;
    let outcome = match row {
        Some(row) => (ReplayStatus::Applied, Some(row.into())),
        None => {
            // Lost to a newer write that landed meanwhile: as stale.
            let now: Option<ProgressRow> = sqlx::query_as(STORED_SQL)
                .bind(profile_id)
                .bind(v.target.item_id())
                .bind(v.target.episode_id())
                .fetch_optional(&mut *tx)
                .await
                .map_err(AppError::from)?;
            (ReplayStatus::Stale, now.map(ProgressDto::from))
        }
    };
    tx.commit().await.map_err(AppError::from)?;
    Ok(outcome)
}

#[derive(FromRow)]
struct WatchedRow {
    position_ms: i64,
    duration_ms: Option<i64>,
    played: bool,
    last_played_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
    position_at: Option<DateTime<Utc>>,
}

impl From<WatchedRow> for ProgressDto {
    fn from(r: WatchedRow) -> Self {
        ProgressDto {
            position_ms: r.position_ms,
            duration_ms: r.duration_ms,
            finished: r.played,
            finished_at: None,
            last_listened_at: r.last_played_at,
            updated_at: Some(r.updated_at),
            hidden: false,
            client_updated_at: r.position_at,
        }
    }
}

/// A place reached offline in a film or a show's episode (D142), by the
/// same rule: the newer time wins, against when the position was last
/// set. As online, watched stays watched; no play is counted. `None` when
/// the item is no such video, or out of the profile's reach.
async fn replay_video(
    app: &AppState,
    profile_id: Uuid,
    item_id: Uuid,
    v: &ValidReplay,
) -> Result<Option<(ReplayStatus, Option<ProgressDto>)>, AppError> {
    let reached: Option<(Option<i64>,)> = sqlx::query_as(
        "SELECT COALESCE(
                  (SELECT f.duration_ms FROM media_files f WHERE f.item_id = i.id AND f.id = COALESCE($3,
                      (SELECT u.file_id FROM user_data u WHERE u.profile_id = $1 AND u.item_id = i.id),
                      parlour_main_file(i.id))),
                  (SELECT max(f.duration_ms) FROM media_files f WHERE f.item_id = i.id))
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE i.id = $2 AND i.kind IN ('movie', 'episode')",
    )
    .bind(profile_id)
    .bind(item_id)
    .bind(v.file_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    let Some((length,)) = reached else {
        return Ok(None);
    };
    let length = length.filter(|d| *d > 0);
    let position = clamp_position(v.position_ms, length);
    let played = v.finished == Some(true) || crate::playback::watched(position, length);
    let written: Option<WatchedRow> = sqlx::query_as(
        "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, played,
                                last_played_at, updated_at, position_at, file_id)
         VALUES ($1, $2, $3, $4, $5, $6, now(), $6,
                 (SELECT id FROM media_files WHERE id = $7 AND item_id = $2))
         ON CONFLICT (profile_id, item_id) DO UPDATE SET
            position_ms = EXCLUDED.position_ms,
            duration_ms = COALESCE(EXCLUDED.duration_ms, user_data.duration_ms),
            played = user_data.played OR EXCLUDED.played,
            last_played_at = GREATEST(user_data.last_played_at, EXCLUDED.last_played_at),
            updated_at = now(),
            position_at = EXCLUDED.position_at,
            file_id = COALESCE(EXCLUDED.file_id, user_data.file_id)
         WHERE user_data.position_at IS NULL OR user_data.position_at < EXCLUDED.position_at
         RETURNING position_ms, duration_ms, played, last_played_at, updated_at, position_at",
    )
    .bind(profile_id)
    .bind(item_id)
    .bind(position)
    .bind(length)
    .bind(played)
    .bind(v.at)
    .bind(v.file_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    if let Some(row) = written {
        return Ok(Some((ReplayStatus::Applied, Some(row.into()))));
    }
    let stored: Option<WatchedRow> = sqlx::query_as(
        "SELECT position_ms, duration_ms, played, last_played_at, updated_at, position_at
         FROM user_data WHERE profile_id = $1 AND item_id = $2",
    )
    .bind(profile_id)
    .bind(item_id)
    .fetch_optional(&app.pool)
    .await
    .map_err(AppError::from)?;
    let same = stored
        .as_ref()
        .is_some_and(|s| s.position_at == Some(v.at) && s.position_ms == position);
    let status = if same {
        ReplayStatus::Unchanged
    } else {
        ReplayStatus::Stale
    };
    Ok(Some((status, stored.map(ProgressDto::from))))
}

#[derive(Deserialize)]
struct ReplayBody {
    progress: Vec<ReplayRecord>,
}

#[derive(Debug, Serialize)]
struct ReplayResult {
    item_id: Option<Uuid>,
    episode_id: Option<Uuid>,
    status: ReplayStatus,
    /// Why, when `rejected`; null otherwise.
    reason: Option<ReplayReject>,
    error: Option<String>,
    /// The progress stored after this record: what the app takes as
    /// its own. Null when rejected, or when `stale` because the
    /// progress was cleared after the record was made.
    progress: Option<ProgressDto>,
}

#[derive(Debug, Serialize)]
struct ReplayAnswer {
    /// One per record, in the order sent.
    results: Vec<ReplayResult>,
}

/// `POST /api/v1/sync/progress` (CL4): replay progress the app recorded
/// offline, for the active profile (a device token's own profile). Each
/// record gets its own outcome; the answer is 200 whenever the batch
/// itself could be read.
async fn replay_progress(
    State(app): State<AppState>,
    user: AuthUser,
    Json(body): Json<ReplayBody>,
) -> Result<Json<ReplayAnswer>, AppError> {
    let profile_id = active_profile(&user)?;
    check_replay_batch(&body.progress)?;
    let now = Utc::now();
    let mut results = Vec::with_capacity(body.progress.len());
    for r in &body.progress {
        let rejected = |reason, error: String| ReplayResult {
            item_id: r.item_id,
            episode_id: r.episode_id,
            status: ReplayStatus::Rejected,
            reason: Some(reason),
            error: Some(error),
            progress: None,
        };
        let v = match validate_replay(r, now) {
            Ok(v) => v,
            Err((reason, error)) => {
                results.push(rejected(reason, error));
                continue;
            }
        };
        let stored = match (reach(&app, profile_id, v.target).await?, v.target) {
            (Some(reached), _) => Some(store_replay(&app, profile_id, &v, &reached).await?),
            (None, Target::Book(item)) => replay_video(&app, profile_id, item, &v).await?,
            (None, Target::Episode(_)) => None,
        };
        let Some((status, progress)) = stored else {
            results.push(rejected(
                ReplayReject::NotFound,
                "no such book, video or episode".into(),
            ));
            continue;
        };
        results.push(ReplayResult {
            item_id: r.item_id,
            episode_id: r.episode_id,
            status,
            reason: None,
            error: None,
            progress,
        });
    }
    Ok(Json(ReplayAnswer { results }))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/audiobooks/{id}/download", get(book_manifest))
        .route("/api/v1/music/albums/{id}/download", get(album_manifest))
        .route(
            "/api/v1/podcast-episodes/{id}/download",
            get(episode_manifest).post(fetch_episode),
        )
        .route(
            "/api/v1/items/{id}/download",
            post(video_manifest).layer(axum::extract::DefaultBodyLimit::max(
                crate::playback::CAPS_REPORT_BYTES,
            )),
        )
        .route("/api/v1/sync/progress", post(replay_progress))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-11-30T12:00:00Z";

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn book(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn record(position_ms: i64, when: &str) -> ReplayRecord {
        ReplayRecord {
            item_id: Some(book(1)),
            episode_id: None,
            file_id: None,
            position_ms,
            finished: None,
            hidden: None,
            client_updated_at: at(when),
        }
    }

    fn reason(r: &ReplayRecord) -> ReplayReject {
        validate_replay(r, at(NOW)).unwrap_err().0
    }

    #[test]
    fn replay_validation_refuses_what_is_not_progress() {
        assert!(validate_replay(&record(0, "2026-11-30T11:00:00Z"), at(NOW)).is_ok());
        let mut r = record(5, "2026-11-30T11:00:00Z");
        r.episode_id = Some(book(2));
        assert_eq!(reason(&r), ReplayReject::Invalid, "two targets");
        r.item_id = None;
        r.episode_id = None;
        assert_eq!(reason(&r), ReplayReject::Invalid, "no target");
        assert_eq!(
            reason(&record(-1, "2026-11-30T11:00:00Z")),
            ReplayReject::Invalid
        );
        // The future: 5 min of skew is allowed, a moment more isn't.
        let edge = at(NOW) + Duration::seconds(REPLAY_CLOCK_SKEW_SECS);
        assert!(validate_replay(&record(0, &edge.to_rfc3339()), at(NOW)).is_ok());
        let past_edge = edge + Duration::milliseconds(1);
        assert_eq!(
            reason(&record(0, &past_edge.to_rfc3339())),
            ReplayReject::Invalid
        );
        // 90 days back is taken; a moment older isn't.
        let oldest = at(NOW) - Duration::days(REPLAY_MAX_AGE_DAYS);
        assert!(validate_replay(&record(0, &oldest.to_rfc3339()), at(NOW)).is_ok());
        let older = oldest - Duration::milliseconds(1);
        assert_eq!(
            reason(&record(0, &older.to_rfc3339())),
            ReplayReject::TooOld
        );
        assert_eq!(REPLAY_MAX_AGE_DAYS, crate::sync::TOMBSTONE_DAYS);
    }

    #[test]
    fn replay_times_are_cut_to_the_databases_microsecond() {
        let v = validate_replay(&record(0, "2026-11-30T11:00:00.123456789Z"), at(NOW)).unwrap();
        assert_eq!(v.at, at("2026-11-30T11:00:00.123456Z"));
    }

    #[test]
    fn a_replay_batch_is_one_to_a_hundred_records_each_target_once() {
        assert!(check_replay_batch(&[]).is_err());
        let many: Vec<ReplayRecord> = (1..=REPLAY_MAX_RECORDS as u128)
            .map(|n| ReplayRecord {
                item_id: Some(book(n)),
                ..record(0, NOW)
            })
            .collect();
        assert!(check_replay_batch(&many).is_ok());
        let mut too_many = many.clone();
        too_many.push(ReplayRecord {
            item_id: Some(book(999)),
            ..record(0, NOW)
        });
        assert!(check_replay_batch(&too_many).is_err());
        // The same book twice is refused; a book and an episode that
        // share an id are two targets.
        assert!(check_replay_batch(&[record(0, NOW), record(5, NOW)]).is_err());
        let episode = ReplayRecord {
            item_id: None,
            episode_id: Some(book(1)),
            ..record(0, NOW)
        };
        assert!(check_replay_batch(&[record(0, NOW), episode]).is_ok());
        // A record with no target is the record's own refusal, not the
        // batch's.
        let none = ReplayRecord {
            item_id: None,
            ..record(0, NOW)
        };
        assert!(check_replay_batch(&[none.clone(), none]).is_ok());
    }

    fn stored(position_ms: i64, finished: bool, hidden: bool, when: &str) -> StoredClocked {
        StoredClocked {
            progress: StoredProgress {
                position_ms,
                finished,
                hidden,
            },
            at: at(when),
        }
    }

    fn valid(position_ms: i64, when: &str) -> ValidReplay {
        validate_replay(&record(position_ms, when), at(NOW)).unwrap()
    }

    #[test]
    fn the_newer_client_time_wins() {
        let s = stored(50_000, false, false, "2026-11-29T10:00:00Z");
        // Newer: applied, even backwards (a deliberate rewind).
        assert_eq!(
            judge_replay(
                Some(s),
                None,
                &valid(10_000, "2026-11-29T10:00:01Z"),
                10_000
            ),
            ReplayStatus::Applied
        );
        // Older: the rewind hazard — stale, whatever its position.
        assert_eq!(
            judge_replay(
                Some(s),
                None,
                &valid(10_000, "2026-11-22T10:00:00Z"),
                10_000
            ),
            ReplayStatus::Stale
        );
        assert_eq!(
            judge_replay(
                Some(s),
                None,
                &valid(90_000, "2026-11-22T10:00:00Z"),
                90_000
            ),
            ReplayStatus::Stale,
            "the server doesn't compare positions"
        );
        // The same time and state: a retry, nothing to write.
        assert_eq!(
            judge_replay(
                Some(s),
                None,
                &valid(50_000, "2026-11-29T10:00:00Z"),
                50_000
            ),
            ReplayStatus::Unchanged
        );
        // The same time but another state: the stored write keeps it.
        assert_eq!(
            judge_replay(
                Some(s),
                None,
                &valid(60_000, "2026-11-29T10:00:00Z"),
                60_000
            ),
            ReplayStatus::Stale
        );
        let mut v = valid(50_000, "2026-11-29T10:00:00Z");
        v.finished = Some(true);
        assert_eq!(judge_replay(Some(s), None, &v, 50_000), ReplayStatus::Stale);
        v.finished = Some(false);
        v.hidden = Some(false);
        assert_eq!(
            judge_replay(Some(s), None, &v, 50_000),
            ReplayStatus::Unchanged
        );
    }

    #[test]
    fn progress_cleared_after_the_listen_stays_cleared() {
        let v = valid(10_000, "2026-11-25T10:00:00Z");
        assert_eq!(judge_replay(None, None, &v, 10_000), ReplayStatus::Applied);
        assert_eq!(
            judge_replay(None, Some(at("2026-11-26T00:00:00Z")), &v, 10_000),
            ReplayStatus::Stale,
            "cleared after the offline listen: not brought back"
        );
        assert_eq!(
            judge_replay(None, Some(at("2026-11-25T10:00:00Z")), &v, 10_000),
            ReplayStatus::Stale,
            "a tie goes to the clearing"
        );
        assert_eq!(
            judge_replay(None, Some(at("2026-11-24T00:00:00Z")), &v, 10_000),
            ReplayStatus::Applied,
            "listened after it was cleared: a new start"
        );
    }

    const TEN_S: FinishRule = FinishRule {
        remaining_ms: 10_000,
        percent: None,
    };

    fn sp(position_ms: i64, finished: bool, hidden: bool) -> StoredProgress {
        StoredProgress {
            position_ms,
            finished,
            hidden,
        }
    }

    #[test]
    fn a_replay_is_the_apps_state_not_an_action() {
        let d = Some(100_000);
        // Unfinished on the app, finished on the server: the app's
        // position stands (an online un-finish would go back to 0).
        let n = apply_replay(
            sp(100_000, true, false),
            40_000,
            Some(false),
            None,
            d,
            TEN_S,
        );
        assert_eq!(
            (n.position_ms, n.finished, n.finished_at),
            (40_000, false, FinishedAt::Clear)
        );
        assert!(n.listened);
        // Finished on the app: finished, position as sent.
        let n = apply_replay(sp(40_000, false, false), 60_000, Some(true), None, d, TEN_S);
        assert_eq!(
            (n.position_ms, n.finished, n.finished_at),
            (60_000, true, FinishedAt::Now)
        );
        // No flag: the library's rule decides, as online.
        let n = apply_replay(sp(40_000, false, false), 95_000, None, None, d, TEN_S);
        assert!(n.finished);
        let n = apply_replay(sp(95_000, true, false), 20_000, None, None, d, TEN_S);
        assert!(!n.finished, "moved back before the point");
        // Unmoved: not a listen (`last_listened_at` stays).
        let n = apply_replay(sp(40_000, false, false), 40_000, Some(true), None, d, TEN_S);
        assert!(!n.listened);
    }

    #[test]
    fn the_hide_flag_on_replay_follows_the_online_rule() {
        let d = Some(100_000);
        // Sent: taken, both ways.
        assert!(apply_replay(sp(5_000, false, false), 5_000, None, Some(true), d, TEN_S).hidden);
        assert!(!apply_replay(sp(5_000, false, true), 5_000, None, Some(false), d, TEN_S).hidden);
        // Not sent: a move clears it, no move keeps it.
        assert!(!apply_replay(sp(5_000, false, true), 6_000, None, None, d, TEN_S).hidden);
        assert!(apply_replay(sp(5_000, false, true), 5_000, None, None, d, TEN_S).hidden);
        // The un-finish exception keeps the same hide rule.
        assert!(
            apply_replay(
                sp(100_000, true, true),
                100_000,
                Some(false),
                None,
                d,
                TEN_S
            )
            .hidden
        );
        assert!(!apply_replay(sp(100_000, true, true), 3_000, Some(false), None, d, TEN_S).hidden);
        assert!(
            apply_replay(
                sp(100_000, true, false),
                3_000,
                Some(false),
                Some(true),
                d,
                TEN_S
            )
            .hidden
        );
    }

    #[test]
    fn manifest_versions_change_with_any_file() {
        let a = Uuid::from_u128(10);
        let b = Uuid::from_u128(11);
        let files = vec![(a, 100, "aa".to_string()), (b, 200, "bb".to_string())];
        let v = manifest_version("book", book(1), &files);
        assert_eq!(v.len(), 64);
        assert_eq!(v, manifest_version("book", book(1), &files), "stable");
        let mut changed = files.clone();
        changed[1].2 = "bc".into();
        assert_ne!(v, manifest_version("book", book(1), &changed), "a hash");
        let mut resized = files.clone();
        resized[0].1 = 101;
        assert_ne!(v, manifest_version("book", book(1), &resized), "a size");
        let swapped = vec![files[1].clone(), files[0].clone()];
        assert_ne!(v, manifest_version("book", book(1), &swapped), "the order");
        assert_ne!(
            v,
            manifest_version("book", book(1), &files[..1]),
            "a file gone"
        );
        assert_ne!(v, manifest_version("episode", book(1), &files), "the kind");
    }

    #[test]
    fn file_names_drop_every_folder() {
        assert_eq!(
            file_name("Author/Book/01 - Opening.mp3"),
            "01 - Opening.mp3"
        );
        assert_eq!(file_name("/podcasts/show/ep 12.mp3"), "ep 12.mp3");
        assert_eq!(file_name("single.m4b"), "single.m4b");
    }

    #[test]
    fn hashes_are_whole_file_sha256_in_lowercase_hex() {
        let dir = std::env::temp_dir().join(format!("parlour-cl4-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.bin");
        std::fs::write(&p, b"abc").unwrap();
        let got = hex(&sha256_file(p.to_str().unwrap()).unwrap());
        assert_eq!(
            got,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn outcomes_read_as_snake_case() {
        let j = |v: serde_json::Value| v.as_str().unwrap().to_string();
        assert_eq!(j(serde_json::json!(ReplayStatus::Applied)), "applied");
        assert_eq!(j(serde_json::json!(ReplayStatus::Stale)), "stale");
        assert_eq!(j(serde_json::json!(ReplayReject::TooOld)), "too_old");
        assert_eq!(j(serde_json::json!(ReplayReject::NotFound)), "not_found");
        assert_eq!(
            j(serde_json::json!(NotDownloadable::NotDownloaded)),
            "not_downloaded"
        );
        assert_eq!(
            j(serde_json::json!(NotDownloadable::Converting)),
            "converting"
        );
        assert_eq!(
            j(serde_json::json!(NotDownloadable::ConversionFailed)),
            "conversion_failed"
        );
    }

    #[test]
    fn an_aac_copy_is_named_after_its_source() {
        assert_eq!(copy_name("01 - Opening.ogg"), "01 - Opening.m4a");
        assert_eq!(copy_name("ep 12.final.flac"), "ep 12.final.m4a");
        assert_eq!(copy_name("Book.m4b"), "Book.m4a");
        assert_eq!(copy_name("noext"), "noext.m4a");
        assert_eq!(copy_name(".hidden"), ".hidden.m4a");
    }
}

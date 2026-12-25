//! Music for a listener (D147; `docs/MUSIC.md`). `parlour_catalog::music`
//! makes the albums and tracks these read.
//!
//! - `GET /api/v1/music/albums?library_id=&genre=&q=&sort=&limit=&offset=`
//!   — `sort` is `title` (default), `artist`, `year`, `added` or `played`
//! - `GET /api/v1/music/albums/{id}?client=&plays=` — an album and its
//!   tracks, ready to play
//! - `GET /api/v1/music/artists?library_id=&q=` — everyone with an album
//! - `GET /api/v1/music/artists/{id}` — their albums, and those they only
//!   appear on
//! - `GET /api/v1/music/genres?library_id=`
//! - `GET /api/v1/music/tracks?library_id=&artist_id=&genre=&ids=&q=&liked=&sort=&limit=&offset=`
//!   — tracks ready to play. `artist_id` finds an artist's albums and the
//!   songs they appear on, `genre` the songs of albums of that genre. `ids`
//!   keeps the order asked. `sort` is `title` (default; an artist's songs
//!   come album by album instead), `random`, `played` or `most_played`
//! - `GET /api/v1/music/tracks/{id}/lyrics` — what it says, line by line,
//!   shaped as a transcript
//!
//! **Playing.** A track's `stream_url` carries a token that lasts 6 hours.
//! A queue that outlives it asks for its tracks again by `ids`. `client`
//! names the player's audio profile, as for a book. The profiles leave out
//! FLAC, Opus and Vorbis where some version of the player can't open them;
//! `plays` names the ones this player tested and can, so it gets the
//! original instead of an AAC copy.
//!
//! **Plays.** The players report as they do for a video. A track keeps no
//! position: it counts as played once, when it stops after half its length
//! or 4 minutes (`playback.rs`). Likes are `POST /items/{id}/mark`.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use parlour_core::{ClientKind, PlaybackAction, PlaybackPlan, PlaybackReason};

use crate::audiobooks::active_profile;
use crate::auth::{AuthUser, ClientIp};
use crate::error::AppError;
use crate::http::AppState;
use crate::playback::{
    audio_client, audio_delivery, content_type_for, make_token, remember_book_plan, AudioPlanDto,
    StreamPlan,
};

/// The most one list answers.
const MAX_PAGE: i64 = 500;

#[derive(Debug, Serialize, Deserialize)]
pub struct ArtistRef {
    pub id: Uuid,
    pub name: String,
}

// -------------------------------------------------------------- albums

#[derive(Debug, Serialize, FromRow)]
pub struct AlbumDto {
    id: Uuid,
    library_id: Uuid,
    title: String,
    #[sqlx(json)]
    artists: Vec<ArtistRef>,
    year: Option<i32>,
    genres: Vec<String>,
    /// Its cover is `/api/v1/items/{id}/artwork/poster`.
    has_cover: bool,
    track_count: i64,
    duration_ms: i64,
    is_favorite: bool,
    created_at: DateTime<Utc>,
    last_played_at: Option<DateTime<Utc>>,
}

/// `$1` profile, `$2` album, `$3` library, `$4` genre, `$5` text, `$6`
/// sort, `$7` limit, `$8` offset, `$9` album artist, `$10` an artist who is
/// on a track but isn't an album artist.
const ALBUMS_SQL: &str = "
    WITH picked AS (
        SELECT i.id,
               (SELECT max(u.last_played_at) FROM media_items t
                JOIN user_data u ON u.item_id = t.id AND u.profile_id = $1
                WHERE t.parent_id = i.id) AS last_played_at,
               (SELECT string_agg(lower(p.name), '; ' ORDER BY ip.sort_order) FROM item_people ip
                JOIN people p ON p.id = ip.person_id
                WHERE ip.item_id = i.id AND ip.role = 'album_artist') AS by_name
        FROM media_items i
        JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
        WHERE i.kind = 'album' AND i.available
          AND ($2::uuid IS NULL OR i.id = $2)
          AND ($3::uuid IS NULL OR i.library_id = $3)
          AND ($4::text IS NULL OR $4 = ANY(i.genres))
          AND ($5::text IS NULL OR i.title ILIKE $5)
          AND ($9::uuid IS NULL OR EXISTS (
               SELECT 1 FROM item_people ip WHERE ip.item_id = i.id
                AND ip.person_id = $9 AND ip.role = 'album_artist'))
          AND ($10::uuid IS NULL OR (NOT EXISTS (
               SELECT 1 FROM item_people ip WHERE ip.item_id = i.id
                AND ip.person_id = $10 AND ip.role = 'album_artist')
               AND EXISTS (SELECT 1 FROM item_people ip
                           JOIN media_items t ON t.id = ip.item_id AND t.available
                           WHERE t.parent_id = i.id AND ip.person_id = $10
                             AND ip.role = 'artist')))
    ), page AS (
        SELECT p.*, row_number() OVER (ORDER BY
                 CASE WHEN $6::text = 'added' THEN i.created_at END DESC,
                 CASE WHEN $6::text = 'played' THEN p.last_played_at END DESC,
                 CASE WHEN $6::text = 'year' THEN i.year END DESC NULLS LAST,
                 CASE WHEN $6::text = 'artist' THEN p.by_name END,
                 CASE WHEN $6::text = 'artist' THEN i.year END NULLS LAST,
                 i.sort_title, i.id) AS place
        FROM picked p JOIN media_items i ON i.id = p.id
        WHERE $6::text <> 'played' OR p.last_played_at IS NOT NULL
        ORDER BY place LIMIT $7 OFFSET $8
    )
    SELECT i.id, i.library_id, i.title, i.year, i.genres, i.created_at, g.last_played_at,
           COALESCE((SELECT json_agg(json_build_object('id', p.id, 'name', p.name)
                                     ORDER BY ip.sort_order)
                     FROM item_people ip JOIN people p ON p.id = ip.person_id
                     WHERE ip.item_id = i.id AND ip.role = 'album_artist'), '[]'::json) AS artists,
           EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                   AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_cover,
           (SELECT count(*) FROM media_items t WHERE t.parent_id = i.id AND t.available)
               AS track_count,
           (SELECT COALESCE(sum((SELECT max(f.duration_ms) FROM media_files f
                                 WHERE f.item_id = t.id AND f.available)), 0)::bigint
            FROM media_items t WHERE t.parent_id = i.id AND t.available) AS duration_ms,
           COALESCE((SELECT u.is_favorite FROM user_data u
                     WHERE u.item_id = i.id AND u.profile_id = $1), false) AS is_favorite
    FROM page g JOIN media_items i ON i.id = g.id
    ORDER BY g.place";

/// Which albums to list; everything unset lists them all.
#[derive(Default)]
struct AlbumWish<'a> {
    id: Option<Uuid>,
    library_id: Option<Uuid>,
    genre: Option<&'a str>,
    text: Option<&'a str>,
    sort: Option<&'a str>,
    limit: Option<i64>,
    offset: i64,
    by: Option<Uuid>,
    with: Option<Uuid>,
}

async fn albums(
    app: &AppState,
    profile_id: Uuid,
    wish: AlbumWish<'_>,
) -> Result<Vec<AlbumDto>, AppError> {
    sqlx::query_as::<_, AlbumDto>(ALBUMS_SQL)
        .bind(profile_id)
        .bind(wish.id)
        .bind(wish.library_id)
        .bind(wish.genre)
        .bind(wish.text)
        .bind(wish.sort.unwrap_or("title"))
        .bind(wish.limit)
        .bind(wish.offset)
        .bind(wish.by)
        .bind(wish.with)
        .fetch_all(&app.pool)
        .await
        .map_err(AppError::from)
}

#[derive(Deserialize)]
struct ListQuery {
    library_id: Option<Uuid>,
    genre: Option<String>,
    q: Option<String>,
    sort: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

fn page(limit: Option<i64>, offset: Option<i64>) -> Result<(Option<i64>, i64), AppError> {
    if limit.is_some_and(|n| !(1..=MAX_PAGE).contains(&n)) {
        return Err(AppError::BadRequest(format!(
            "limit must be from 1 to {MAX_PAGE}"
        )));
    }
    match offset.unwrap_or(0) {
        n if n < 0 => Err(AppError::BadRequest("offset must not be negative".into())),
        n => Ok((limit, n)),
    }
}

fn known_sort(sort: Option<&str>, known: &[&str]) -> Result<(), AppError> {
    match sort {
        Some(s) if !known.contains(&s) => Err(AppError::BadRequest(format!(
            "sort must be one of {}",
            known.join(", ")
        ))),
        _ => Ok(()),
    }
}

/// Text to look for anywhere in a name, its own `%` and `_` meant as they
/// are written.
fn containing(q: Option<&str>) -> Option<String> {
    let q = q.map(str::trim).filter(|q| !q.is_empty())?;
    let plain = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    Some(format!("%{plain}%"))
}

async fn list_albums(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<AlbumDto>>, AppError> {
    let profile_id = active_profile(&user)?;
    known_sort(
        q.sort.as_deref(),
        &["title", "artist", "year", "added", "played"],
    )?;
    let (limit, offset) = page(q.limit, q.offset)?;
    let text = containing(q.q.as_deref());
    let wish = AlbumWish {
        library_id: q.library_id,
        genre: q.genre.as_deref().filter(|g| !g.is_empty()),
        text: text.as_deref(),
        sort: q.sort.as_deref(),
        limit,
        offset,
        ..AlbumWish::default()
    };
    Ok(Json(albums(&app, profile_id, wish).await?))
}

// -------------------------------------------------------------- tracks

#[derive(Debug, Deserialize)]
struct FileRow {
    id: Uuid,
    path: String,
    size_bytes: i64,
    container: Option<String>,
    duration_ms: Option<i64>,
    codec: Option<String>,
    channels: Option<i32>,
    loudness: Option<f64>,
}

#[derive(FromRow)]
struct TrackRow {
    id: Uuid,
    library_id: Uuid,
    album_id: Uuid,
    album: String,
    title: String,
    #[sqlx(json)]
    artists: Vec<ArtistRef>,
    disc: Option<i32>,
    number: Option<i32>,
    has_cover: bool,
    is_favorite: bool,
    play_count: i32,
    album_loudness: Option<f64>,
    #[sqlx(json)]
    files: Vec<FileRow>,
}

#[derive(Debug, Serialize)]
pub struct TrackDto {
    id: Uuid,
    library_id: Uuid,
    /// Its cover is this item's poster, when `has_cover`.
    album_id: Uuid,
    album: String,
    title: String,
    artists: Vec<ArtistRef>,
    disc: Option<i32>,
    number: Option<i32>,
    has_cover: bool,
    is_favorite: bool,
    play_count: i32,
    /// The file to name in the playback reports.
    file_id: Uuid,
    duration_ms: Option<i64>,
    size_bytes: i64,
    container: Option<String>,
    codec: Option<String>,
    /// What `stream_url` answers. An AAC copy answers 503 with
    /// `Retry-After` until it is made.
    content_type: &'static str,
    stream_url: String,
    #[serde(flatten)]
    level: Level,
    /// Null when no `client` was named.
    plan: Option<AudioPlanDto>,
}

/// How loud players make songs, in LUFS. Most music is mastered above it.
const LEVEL: f64 = -18.0;

/// How far a player turns the song down so that songs sound equally loud
/// (D152), in dB: 0 or less. Null until measured.
#[derive(Debug, Clone, Copy, Serialize)]
pub(crate) struct Level {
    /// Among other albums' songs.
    gain_db: Option<f64>,
    /// Played along with its album, whose songs keep their differences.
    album_gain_db: Option<f64>,
}

impl Level {
    /// A quieter song is left alone, because turning it up could distort it.
    fn of(song: Option<f64>, album: Option<f64>) -> Self {
        let gain = |loudness: f64| ((LEVEL - loudness) * 10.0).round().min(0.0) / 10.0;
        Level {
            gain_db: song.map(gain),
            album_gain_db: album.map(gain),
        }
    }
}

/// `$1` profile, `$2` track ids, `$3` album, `$4` library, `$5` text, `$6`
/// only liked ones, `$7` sort, `$8` limit, `$9` offset, `$10` artist, `$11`
/// genre. An album's tracks come in its order, `ids` in the order given.
const TRACKS_SQL: &str = "
    WITH page AS (
        SELECT t.id, al.title AS album, u.is_favorite, u.play_count,
               row_number() OVER (ORDER BY
                 array_position($2::uuid[], t.id),
                 CASE WHEN $10::uuid IS NOT NULL AND $7::text = 'title' THEN al.year END
                     DESC NULLS LAST,
                 CASE WHEN $10::uuid IS NOT NULL AND $7::text = 'title' THEN al.sort_title END,
                 CASE WHEN $10::uuid IS NOT NULL AND $7::text = 'title' THEN al.id END,
                 CASE WHEN $3::uuid IS NOT NULL OR ($10::uuid IS NOT NULL AND $7::text = 'title')
                      THEN COALESCE(t.season_number, 1) END,
                 CASE WHEN $3::uuid IS NOT NULL OR ($10::uuid IS NOT NULL AND $7::text = 'title')
                      THEN t.episode_number END NULLS LAST,
                 CASE WHEN $7::text = 'random' THEN random() END,
                 CASE WHEN $7::text = 'played' THEN u.last_played_at END DESC,
                 CASE WHEN $7::text = 'most_played' THEN u.play_count END DESC,
                 t.sort_title, t.id) AS place
        FROM media_items t
        JOIN media_items al ON al.id = t.parent_id
        JOIN library_access a ON a.library_id = t.library_id AND a.profile_id = $1
        LEFT JOIN user_data u ON u.item_id = t.id AND u.profile_id = $1
        WHERE t.kind = 'track' AND t.available
          AND ($2::uuid[] IS NULL OR t.id = ANY($2))
          AND ($3::uuid IS NULL OR t.parent_id = $3)
          AND ($4::uuid IS NULL OR t.library_id = $4)
          AND ($5::text IS NULL OR t.title ILIKE $5)
          AND (NOT $6::boolean OR u.is_favorite)
          AND ($7::text NOT IN ('played', 'most_played') OR u.play_count > 0)
          AND ($10::uuid IS NULL OR EXISTS (
               SELECT 1 FROM item_people ip WHERE ip.person_id = $10
                AND ((ip.item_id = t.id AND ip.role = 'artist')
                     OR (ip.item_id = al.id AND ip.role = 'album_artist'))))
          AND ($11::text IS NULL OR $11 = ANY(al.genres))
        ORDER BY place LIMIT $8 OFFSET $9
    )
    SELECT t.id, t.library_id, t.parent_id AS album_id, g.album, t.title,
           t.season_number AS disc, t.episode_number AS number,
           COALESCE((SELECT json_agg(json_build_object('id', p.id, 'name', p.name)
                                     ORDER BY ip.sort_order)
                     FROM item_people ip JOIN people p ON p.id = ip.person_id
                     WHERE ip.item_id = t.id AND ip.role = 'artist'), '[]'::json) AS artists,
           EXISTS (SELECT 1 FROM images im WHERE im.item_id = t.parent_id AND im.kind = 'poster'
                   AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_cover,
           COALESCE(g.is_favorite, false) AS is_favorite,
           COALESCE(g.play_count, 0) AS play_count,
           (SELECT CASE WHEN bool_and(f.loudness IS NOT NULL)
                        THEN 10 * log(sum(f.duration_ms * power(10, f.loudness::float8 / 10))::float8
                                      / NULLIF(sum(f.duration_ms), 0)::float8) END
            FROM media_items s JOIN media_files f ON f.item_id = s.id
            WHERE s.parent_id = t.parent_id AND s.available AND f.available
              AND f.duration_ms > 0) AS album_loudness,
           (SELECT json_agg(json_build_object(
                       'id', f.id, 'path', f.path, 'size_bytes', f.size_bytes,
                       'container', f.container, 'duration_ms', f.duration_ms,
                       'codec', s.codec, 'channels', s.channels,
                       'loudness', f.loudness)
                    ORDER BY f.size_bytes DESC, f.id)
            FROM media_files f
            LEFT JOIN LATERAL (SELECT codec, channels FROM media_streams
                               WHERE file_id = f.id AND kind = 'audio'
                               ORDER BY is_default DESC, stream_index LIMIT 1) s ON true
            WHERE f.item_id = t.id AND f.available) AS files
    FROM page g JOIN media_items t ON t.id = g.id
    WHERE EXISTS (SELECT 1 FROM media_files f WHERE f.item_id = t.id AND f.available)
    ORDER BY g.place";

/// The player asking: its profile, the formats it tested beyond it, and
/// where it is.
pub(crate) struct Player {
    pub(crate) client: Option<ClientKind>,
    plays: Vec<String>,
    ip: Option<std::net::IpAddr>,
    pub(crate) device: Option<Uuid>,
}

#[derive(Deserialize, Default)]
pub(crate) struct PlayerQuery {
    client: Option<String>,
    /// Comma-separated codecs: `flac`, `opus`, `vorbis`.
    plays: Option<String>,
}

impl Player {
    /// One that doesn't say what it is, and gets no plan.
    pub(crate) fn unnamed(user: &AuthUser) -> Self {
        Player {
            client: None,
            plays: Vec::new(),
            ip: None,
            device: user.device_id(),
        }
    }

    pub(crate) fn new(
        q: &PlayerQuery,
        user: &AuthUser,
        ip: Option<std::net::IpAddr>,
    ) -> Result<Self, AppError> {
        Ok(Player {
            client: audio_client(q.client.as_deref())?,
            plays: q
                .plays
                .iter()
                .flat_map(|p| p.split(','))
                .map(|p| p.trim().to_lowercase())
                .collect(),
            ip,
            device: user.device_id(),
        })
    }

    fn decide(&self, file: &FileRow) -> Option<PlaybackPlan> {
        let tested = matches!(
            (file.container.as_deref(), file.codec.as_deref()),
            (Some("flac"), Some("flac")) | (Some("ogg"), Some("opus" | "vorbis"))
        ) && file
            .codec
            .as_ref()
            .is_some_and(|codec| self.plays.contains(codec));
        let client = self.client?;
        Some(if tested {
            PlaybackPlan {
                action: PlaybackAction::DirectPlay,
                reason: PlaybackReason::Direct,
            }
        } else {
            parlour_playback::decide_audio(file.container.as_deref(), file.codec.as_deref(), client)
        })
    }
}

/// A song's file for this player: the largest it opens as it is, or else
/// the largest, to be copied.
fn choose(
    player: &Player,
    files: Vec<FileRow>,
) -> Option<(FileRow, Option<(PlaybackPlan, ClientKind)>)> {
    let direct = files.iter().position(|f| {
        player
            .decide(f)
            .is_none_or(|p| p.action == PlaybackAction::DirectPlay)
    });
    let file = files.into_iter().nth(direct.unwrap_or(0))?;
    let decision = player.decide(&file).zip(player.client);
    Some((file, decision))
}

/// The track as this player gets it.
fn ready(app: &AppState, profile_id: Uuid, player: &Player, row: TrackRow) -> Option<TrackDto> {
    let (file, decision) = choose(player, row.files)?;
    let token = make_token(&app.playback, file.id, profile_id, player.device);
    let copied = decision.is_some_and(|(plan, _)| audio_delivery(plan) == "aac");
    let (stream_url, content_type) = if copied {
        (
            format!("/api/v1/stream/{}/aac.m4a?token={token}", file.id),
            "audio/mp4",
        )
    } else {
        (
            format!("/api/v1/stream/{}?token={token}", file.id),
            content_type_for(file.container.as_deref(), &file.path),
        )
    };
    if let Some((plan, client)) = decision {
        // For the start report, which names the file, to show in Now Playing.
        let plan = StreamPlan::for_book(
            plan,
            audio_delivery(plan),
            client,
            crate::client_addr::network_of(player.ip),
            file.container.clone(),
            file.duration_ms
                .filter(|ms| *ms > 0)
                .map(|ms| file.size_bytes * 8 / ms),
            file.codec.clone(),
            file.channels,
        );
        remember_book_plan(&app.playback, profile_id, file.id, plan);
    }
    Some(TrackDto {
        id: row.id,
        library_id: row.library_id,
        album_id: row.album_id,
        album: row.album,
        title: row.title,
        artists: row.artists,
        disc: row.disc,
        number: row.number,
        has_cover: row.has_cover,
        is_favorite: row.is_favorite,
        play_count: row.play_count,
        file_id: file.id,
        duration_ms: file.duration_ms,
        size_bytes: file.size_bytes,
        container: file.container,
        codec: file.codec,
        content_type,
        stream_url,
        level: Level::of(file.loudness, row.album_loudness),
        plan: decision.map(|(plan, client)| AudioPlanDto::new(plan, client)),
    })
}

/// Which tracks to list.
#[derive(Default)]
struct TrackWish<'a> {
    ids: Option<Vec<Uuid>>,
    album_id: Option<Uuid>,
    library_id: Option<Uuid>,
    text: Option<&'a str>,
    liked: bool,
    sort: Option<&'a str>,
    limit: Option<i64>,
    offset: i64,
    artist_id: Option<Uuid>,
    genre: Option<&'a str>,
}

async fn track_rows(
    app: &AppState,
    profile_id: Uuid,
    wish: TrackWish<'_>,
) -> Result<Vec<TrackRow>, AppError> {
    sqlx::query_as::<_, TrackRow>(TRACKS_SQL)
        .bind(profile_id)
        .bind(wish.ids)
        .bind(wish.album_id)
        .bind(wish.library_id)
        .bind(wish.text)
        .bind(wish.liked)
        .bind(wish.sort.unwrap_or("title"))
        .bind(wish.limit.unwrap_or(MAX_PAGE))
        .bind(wish.offset)
        .bind(wish.artist_id)
        .bind(wish.genre)
        .fetch_all(&app.pool)
        .await
        .map_err(AppError::from)
}

async fn tracks(
    app: &AppState,
    profile_id: Uuid,
    player: &Player,
    wish: TrackWish<'_>,
) -> Result<Vec<TrackDto>, AppError> {
    Ok(track_rows(app, profile_id, wish)
        .await?
        .into_iter()
        .filter_map(|r| ready(app, profile_id, player, r))
        .collect())
}

/// An album's songs in its order, for a phone to keep (D149).
pub(crate) async fn album_sources(
    app: &AppState,
    profile_id: Uuid,
    player: &Player,
    album_id: Uuid,
) -> Result<Vec<crate::offline::ManifestSource>, AppError> {
    let wish = TrackWish {
        album_id: Some(album_id),
        ..TrackWish::default()
    };
    let rows = track_rows(app, profile_id, wish).await?;
    Ok((0..)
        .zip(rows)
        .filter_map(|(index, row)| {
            let (file, decision) = choose(player, row.files)?;
            Some(crate::offline::ManifestSource {
                file_id: file.id,
                item_id: Some(row.id),
                index,
                name: crate::offline::file_name(&file.path),
                path: file.path,
                start_ms: 0,
                duration_ms: file.duration_ms,
                size_bytes: file.size_bytes,
                container: file.container,
                codec: file.codec,
                plan: decision.map(|(plan, client)| (client, plan)),
            })
        })
        .collect())
}

/// Songs among `ids` that `profile_id` can reach, by id.
pub(crate) async fn tracks_by_ids(
    app: &AppState,
    profile_id: Uuid,
    player: &Player,
    ids: Vec<Uuid>,
) -> Result<HashMap<Uuid, TrackDto>, AppError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let wish = TrackWish {
        limit: Some(ids.len() as i64),
        ids: Some(ids),
        ..TrackWish::default()
    };
    let found = tracks(app, profile_id, player, wish).await?;
    Ok(found.into_iter().map(|t| (t.id, t)).collect())
}

#[derive(Serialize)]
struct AlbumDetailDto {
    #[serde(flatten)]
    album: AlbumDto,
    tracks: Vec<TrackDto>,
}

async fn get_album(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
    Query(q): Query<PlayerQuery>,
) -> Result<Json<AlbumDetailDto>, AppError> {
    let profile_id = active_profile(&user)?;
    let player = Player::new(&q, &user, ip)?;
    let wish = AlbumWish {
        id: Some(id),
        ..AlbumWish::default()
    };
    let album = albums(&app, profile_id, wish)
        .await?
        .pop()
        .ok_or_else(|| AppError::NotFound("no such album".into()))?;
    let wish = TrackWish {
        album_id: Some(id),
        ..TrackWish::default()
    };
    let tracks = tracks(&app, profile_id, &player, wish).await?;
    Ok(Json(AlbumDetailDto { album, tracks }))
}

#[derive(Deserialize)]
struct TracksQuery {
    library_id: Option<Uuid>,
    artist_id: Option<Uuid>,
    genre: Option<String>,
    ids: Option<String>,
    q: Option<String>,
    liked: Option<bool>,
    sort: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
    client: Option<String>,
    plays: Option<String>,
}

async fn list_tracks(
    State(app): State<AppState>,
    user: AuthUser,
    ClientIp(ip): ClientIp,
    Query(q): Query<TracksQuery>,
) -> Result<Json<Vec<TrackDto>>, AppError> {
    let profile_id = active_profile(&user)?;
    known_sort(
        q.sort.as_deref(),
        &["title", "random", "played", "most_played"],
    )?;
    let ids = q
        .ids
        .as_deref()
        .map(|list| {
            list.split(',')
                .map(|id| Uuid::parse_str(id.trim()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| AppError::BadRequest("ids must be track ids".into()))
        })
        .transpose()?;
    if ids
        .as_ref()
        .is_some_and(|ids| ids.len() > MAX_PAGE as usize)
    {
        return Err(AppError::BadRequest(format!(
            "ask for at most {MAX_PAGE} ids"
        )));
    }
    let player = PlayerQuery {
        client: q.client,
        plays: q.plays,
    };
    let player = Player::new(&player, &user, ip)?;
    let (limit, offset) = page(q.limit, q.offset)?;
    let text = containing(q.q.as_deref());
    let wish = TrackWish {
        ids,
        library_id: q.library_id,
        artist_id: q.artist_id,
        genre: q.genre.as_deref().filter(|g| !g.is_empty()),
        text: text.as_deref(),
        liked: q.liked.unwrap_or(false),
        sort: q.sort.as_deref(),
        limit,
        offset,
        ..TrackWish::default()
    };
    Ok(Json(tracks(&app, profile_id, &player, wish).await?))
}

// ------------------------------------------------------------- artists

#[derive(Debug, Serialize, FromRow)]
pub struct ArtistDto {
    id: Uuid,
    name: String,
    album_count: i64,
    /// An album whose cover stands for them.
    cover_item_id: Option<Uuid>,
}

async fn artists(
    app: &AppState,
    profile_id: Uuid,
    library_id: Option<Uuid>,
    text: Option<&str>,
) -> Result<Vec<ArtistDto>, AppError> {
    let mut found = sqlx::query_as::<_, ArtistDto>(
        "SELECT p.id, p.name, count(*) AS album_count,
                (array_agg(i.id ORDER BY i.year DESC NULLS LAST, i.id) FILTER (WHERE EXISTS (
                    SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                     AND im.path <> '' AND im.path NOT LIKE 'pending:%')))[1] AS cover_item_id
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
         JOIN item_people ip ON ip.item_id = i.id AND ip.role = 'album_artist'
         JOIN people p ON p.id = ip.person_id
         WHERE i.kind = 'album' AND i.available
           AND ($2::uuid IS NULL OR i.library_id = $2)
           AND ($3::text IS NULL OR p.name ILIKE $3)
         GROUP BY p.id, p.name",
    )
    .bind(profile_id)
    .bind(library_id)
    .bind(text)
    .fetch_all(&app.pool)
    .await
    .map_err(AppError::from)?;
    // "The Beatles" goes under B, as titles do.
    found.sort_by_cached_key(|a| (parlour_catalog::parse::sort_title(&a.name), a.id));
    Ok(found)
}

#[derive(Deserialize)]
struct ArtistsQuery {
    library_id: Option<Uuid>,
    q: Option<String>,
}

async fn list_artists(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<ArtistsQuery>,
) -> Result<Json<Vec<ArtistDto>>, AppError> {
    let profile_id = active_profile(&user)?;
    let text = containing(q.q.as_deref());
    Ok(Json(
        artists(&app, profile_id, q.library_id, text.as_deref()).await?,
    ))
}

#[derive(Serialize)]
struct ArtistDetailDto {
    id: Uuid,
    name: String,
    /// Newest first.
    albums: Vec<AlbumDto>,
    appears_on: Vec<AlbumDto>,
}

async fn get_artist(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<ArtistDetailDto>, AppError> {
    let profile_id = active_profile(&user)?;
    let wish = || AlbumWish {
        sort: Some("year"),
        ..AlbumWish::default()
    };
    let by = albums(
        &app,
        profile_id,
        AlbumWish {
            by: Some(id),
            ..wish()
        },
    )
    .await?;
    let with = albums(
        &app,
        profile_id,
        AlbumWish {
            with: Some(id),
            ..wish()
        },
    )
    .await?;
    // Someone this profile can reach no music of is unknown to it.
    let name: Option<(String,)> = sqlx::query_as("SELECT name FROM people WHERE id = $1")
        .bind(id)
        .fetch_optional(&app.pool)
        .await
        .map_err(AppError::from)?;
    match name {
        Some((name,)) if !(by.is_empty() && with.is_empty()) => Ok(Json(ArtistDetailDto {
            id,
            name,
            albums: by,
            appears_on: with,
        })),
        _ => Err(AppError::NotFound("no such artist".into())),
    }
}

#[derive(Serialize, FromRow)]
struct GenreDto {
    name: String,
    album_count: i64,
}

#[derive(Deserialize)]
struct GenresQuery {
    library_id: Option<Uuid>,
}

async fn list_genres(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<GenresQuery>,
) -> Result<Json<Vec<GenreDto>>, AppError> {
    let profile_id = active_profile(&user)?;
    sqlx::query_as::<_, GenreDto>(
        "SELECT g.name, count(*) AS album_count
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
         CROSS JOIN LATERAL unnest(i.genres) AS g(name)
         WHERE i.kind = 'album' AND i.available AND ($2::uuid IS NULL OR i.library_id = $2)
         GROUP BY g.name ORDER BY lower(g.name), g.name",
    )
    .bind(profile_id)
    .bind(q.library_id)
    .fetch_all(&app.pool)
    .await
    .map(Json)
    .map_err(AppError::from)
}

// -------------------------------------------------------------- search

/// What search finds in music libraries.
#[derive(Debug, Default, Serialize)]
pub(crate) struct MusicHits {
    artists: Vec<ArtistDto>,
    albums: Vec<AlbumDto>,
    tracks: Vec<TrackDto>,
}

pub(crate) async fn search(
    app: &AppState,
    user: &AuthUser,
    profile_id: Uuid,
    query: &str,
) -> Result<MusicHits, AppError> {
    let text = containing(Some(query));
    let mut artists = artists(app, profile_id, None, text.as_deref()).await?;
    artists.truncate(20);
    let wish = AlbumWish {
        text: text.as_deref(),
        limit: Some(30),
        ..AlbumWish::default()
    };
    let albums = albums(app, profile_id, wish).await?;
    // Search doesn't know the player, so these play through their album or
    // `GET /music/tracks?ids=`.
    let player = Player::unnamed(user);
    let wish = TrackWish {
        text: text.as_deref(),
        limit: Some(30),
        ..TrackWish::default()
    };
    let tracks = tracks(app, profile_id, &player, wish).await?;
    Ok(MusicHits {
        artists,
        albums,
        tracks,
    })
}

// -------------------------------------------------------------- lyrics

#[derive(Serialize)]
struct LyricsDto {
    /// None when the song has no lyrics.
    passages: Vec<parlour_catalog::lyrics::Line>,
}

async fn get_lyrics(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<LyricsDto>, AppError> {
    let profile_id = active_profile(&user)?;
    let wish = TrackWish {
        ids: Some(vec![id]),
        ..TrackWish::default()
    };
    let song = track_rows(&app, profile_id, wish)
        .await?
        .pop()
        .ok_or_else(|| AppError::NotFound("no such song".into()))?;
    // The same song may have lyrics in one of its files only.
    for file in song.files {
        let path = std::path::Path::new(&file.path);
        let passages =
            parlour_catalog::lyrics::lyrics_of(path, parlour_catalog::probe::PROBE_LIMIT).await;
        if !passages.is_empty() {
            return Ok(Json(LyricsDto { passages }));
        }
    }
    Ok(Json(LyricsDto { passages: vec![] }))
}

// ------------------------------------------------------------ loudness

/// How many songs one job measures. The next minute queues another job
/// while there are more.
const SONGS_PER_JOB: i64 = 500;

/// Queue a `measure_loudness` job when there is a song to measure and no
/// such job is waiting or running. Returns the new job's id.
pub async fn tick_loudness(pool: &parlour_db::PgPool) -> Result<Option<Uuid>, sqlx::Error> {
    let (busy,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (
             SELECT 1 FROM jobs
             WHERE kind = 'measure_loudness' AND status IN ('queued', 'running')
         )",
    )
    .fetch_one(pool)
    .await?;
    if busy || !parlour_catalog::loudness::any_pending(pool).await? {
        return Ok(None);
    }
    parlour_jobs::enqueue(
        pool,
        parlour_jobs::JobKind::MeasureLoudness,
        None,
        serde_json::json!({ "trigger": "schedule" }),
    )
    .await
    .map(Some)
}

/// Run one claimed `measure_loudness` job.
pub async fn run_loudness_job_claimed(pool: &parlour_db::PgPool, job: parlour_jobs::Job) {
    match parlour_catalog::loudness::measure_songs(pool, SONGS_PER_JOB, Some(job.id)).await {
        Ok(report) => {
            tracing::info!(job_id = %job.id, measured = report.measured, failed = report.failed,
                "song loudness measured");
            let summary = serde_json::to_value(&report).unwrap_or(serde_json::Value::Null);
            let _ = parlour_jobs::set_result(pool, job.id, summary).await;
            let _ = parlour_jobs::complete(pool, job.id).await;
        }
        Err(e) => {
            tracing::warn!(job_id = %job.id, error = %e, "song loudness job failed");
            let _ = parlour_jobs::fail(pool, job.id, &e.to_string()).await;
        }
    }
}

/// Look for songs to measure once a minute, and measure them. Called once
/// from `main`; tests drive both by hand.
pub fn spawn(pool: parlour_db::PgPool) {
    tokio::spawn(async move {
        loop {
            if let Err(e) = tick_loudness(&pool).await {
                tracing::warn!(error = %e, "song loudness tick failed");
            }
            match parlour_jobs::claim_next(&pool, parlour_jobs::JobKind::MeasureLoudness).await {
                Ok(Some(job)) => run_loudness_job_claimed(&pool, job).await,
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, "song loudness job claim failed"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/music/albums", get(list_albums))
        .route("/api/v1/music/albums/{id}", get(get_album))
        .route("/api/v1/music/artists", get(list_artists))
        .route("/api/v1/music/artists/{id}", get(get_artist))
        .route("/api/v1/music/genres", get(list_genres))
        .route("/api/v1/music/tracks", get(list_tracks))
        .route("/api/v1/music/tracks/{id}/lyrics", get(get_lyrics))
}

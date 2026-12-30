//! Catalog API + background scanning (Milestone 1.3, C6/C7).
//!
//! Admin: trigger a scan (a `scan_library` job, run immediately
//! and also claimable by the background worker after a restart),
//! and inspect jobs (progress + per-file errors while they run).
//!
//! Users: browse the catalog of a library their ACTIVE profile can
//! access, and read one item with its children, files, streams and
//! subtitle tracks. Access is enforced in SQL with the same
//! `library_access` join as libraries (no access = 404).
//!
//! Background (spawned from `main`, never from the router, so tests
//! stay deterministic):
//! - a worker loop claiming queued scan jobs,
//! - a second worker for segment detection (SEG2), which a finished
//!   scan queues when an episode's file is new or changed,
//! - a filesystem watcher (`notify`) over every library path:
//!   events are debounced, then a targeted scan is queued for each
//!   affected library (C7),
//! - a nightly full scan per library as the safety net (C7).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Timelike, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::{AdminUser, AuthUser};
use crate::error::AppError;
use crate::film_collections::{self, FilmCollectionDto};
use crate::http::AppState;

fn parse_id(id: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound("no such item".into()))
}

// ---------------------------------------------------------------- items

#[derive(Debug, Serialize, FromRow)]
pub struct ItemDto {
    pub id: Uuid,
    pub library_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub kind: String,
    pub title: String,
    pub sort_title: String,
    pub year: Option<i32>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    /// The last episode, when the file holds several (D134).
    pub episode_number_end: Option<i32>,
    /// The day it aired, when its file gives that instead of a number (D157).
    pub aired_on: Option<chrono::NaiveDate>,
    pub overview: Option<String>,
    pub content_rating: Option<String>,
    pub genres: Vec<String>,
    pub vote_average: Option<f64>,
    pub metadata_status: String,
    pub metadata_provider: Option<String>,
    pub has_poster: bool,
    pub available: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A title in a list, with what the profile did with it (D163).
#[derive(Debug, Serialize, FromRow)]
pub(crate) struct ListedDto {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub(crate) item: ItemDto,
    /// A series or season is played once no episode is left.
    #[sqlx(flatten)]
    user_state: crate::playback::UserStateDto,
    /// Series and seasons: the episodes left. Null for the rest.
    unwatched_episodes: Option<i64>,
    /// The length of what plays, when known.
    duration_ms: Option<i64>,
    /// A wide picture, as a path under `/api/v1/`: an episode's or an extra's
    /// still, and outside a season's list a backdrop.
    wide_artwork: Option<String>,
    /// Episodes outside their season's list: their show, and whose poster to
    /// show.
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    series_title: Option<String>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    poster_item_id: Option<Uuid>,
    /// Extras: "Trailer", "Deleted scene" (D188). Its path says so.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    what: Option<&'static str>,
    #[sqlx(default)]
    #[serde(skip)]
    relative_path: Option<String>,
}

/// These titles, in this order, without those the profile may not open.
pub(crate) async fn listed(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<ListedDto>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                i.created_at, i.updated_at,
                COALESCE(w.unwatched = 0, u.played, false) AS played,
                COALESCE(u.is_favorite, false) AS is_favorite,
                COALESCE(parlour_resume(u.played, u.position_ms, u.duration_ms), 0) AS position_ms,
                COALESCE(u.play_count, 0) AS play_count,
                w.unwatched AS unwatched_episodes,
                COALESCE((SELECT total_ms FROM parlour_parts(f.id) LIMIT 1), f.duration_ms) AS duration_ms,
                (SELECT 'items/' || im.item_id || '/artwork/' || im.kind || '?v=w780' FROM images im
                  WHERE im.item_id IN (i.id, sr.id) AND im.kind IN ('still', 'backdrop')
                    AND im.path <> '' AND im.path NOT LIKE 'pending:%'
                  ORDER BY (im.item_id = i.id) DESC, im.kind DESC LIMIT 1) AS wide_artwork,
                sr.title AS series_title,
                (SELECT im.item_id FROM images im
                  WHERE im.item_id IN (i.id, sr.id) AND im.kind = 'poster'
                    AND im.path <> '' AND im.path NOT LIKE 'pending:%'
                  ORDER BY (im.item_id = sr.id) DESC LIMIT 1) AS poster_item_id
         FROM unnest($1::uuid[]) WITH ORDINALITY o(id, place)
         JOIN media_items i ON i.id = o.id
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         LEFT JOIN media_items se ON se.id = i.parent_id AND i.kind = 'episode'
         LEFT JOIN media_items sr ON sr.id = se.parent_id
         LEFT JOIN media_files f ON f.id = parlour_main_file(i.id)
         LEFT JOIN user_data u ON u.profile_id = $2 AND u.item_id = i.id
         CROSS JOIN LATERAL (SELECT CASE WHEN i.kind = 'series'
                                    THEN parlour_unwatched(i.id, $2) END AS unwatched) w
         ORDER BY o.place",
    )
    .bind(ids)
    .bind(profile_id)
    .fetch_all(pool)
    .await
}

#[derive(Deserialize)]
struct ItemsQuery {
    kind: Option<String>,
    genre: Option<String>,
    year: Option<i32>,
    rating: Option<String>,
    unwatched: Option<bool>,
    favorite: Option<bool>,
    sort: Option<String>,
    /// Review L14: at most this many items (1 to [`MAX_ITEMS_PAGE`]);
    /// without it, every item.
    limit: Option<i64>,
    /// The last item of the previous page: the page starts after it, in
    /// the same sort. A short page (fewer than `limit`) is the last.
    after: Option<Uuid>,
    /// D163: start at the first title from this letter on. Title order only.
    from: Option<char>,
}

/// The largest page `limit` may ask for.
const MAX_ITEMS_PAGE: i64 = 500;

/// Top-level items (movies, series) of a library the session's
/// active profile can access, optionally one page at a time.
///
/// Every sort is an ascending (key, sort title, id) order, so a page
/// can start strictly after the previous page's last item however many
/// items share a year, rating, date or title. The key turns a
/// descending sort into an ascending one and puts missing years and
/// ratings last.
async fn list_items(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Query(q): Query<ItemsQuery>,
) -> Result<Json<Vec<ListedDto>>, AppError> {
    let Some(profile_id) = user.active_profile_id else {
        return Err(AppError::BadRequest("select a profile first".into()));
    };
    let library_id = parse_id(&id)?;
    if q.limit.is_some_and(|n| !(1..=MAX_ITEMS_PAGE).contains(&n)) {
        return Err(AppError::BadRequest(format!(
            "limit must be from 1 to {MAX_ITEMS_PAGE}"
        )));
    }
    if q.from.is_some_and(|c| !c.is_ascii_alphabetic())
        || q.from.is_some() && q.sort.as_deref().is_some_and(|sort| sort != "title")
    {
        return Err(AppError::BadRequest(
            "from takes a letter from a to z, in title order".into(),
        ));
    }
    if let Some(after) = q.after {
        let (visible,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (
                 SELECT 1 FROM media_items i
                 JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
                   AND parlour_rating_allows(a.max_rating, i.id)
                 WHERE i.id = $3 AND i.library_id = $1 AND i.parent_id IS NULL)",
        )
        .bind(library_id)
        .bind(profile_id)
        .bind(after)
        .fetch_one(&state.pool)
        .await
        .map_err(AppError::from)?;
        if !visible {
            return Err(AppError::BadRequest(
                "after names no item of this library; load the first page again".into(),
            ));
        }
    }
    let rows = sqlx::query_as::<_, ListedDto>(
        "WITH keyed AS (
             SELECT m.*,
                    CASE $8::text
                      WHEN 'added' THEN -extract(epoch FROM m.created_at)::float8
                      WHEN 'year' THEN COALESCE(-m.year::float8, 'Infinity')
                      WHEN 'rating' THEN COALESCE(-m.vote_average, 'Infinity')
                      ELSE 0
                    END AS sort_key
             FROM media_items m
             WHERE m.library_id = $1 AND m.parent_id IS NULL
         )
         SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider, EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster' AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster, i.created_at, i.updated_at,
                COALESCE(w.unwatched = 0, u.played, false) AS played,
                COALESCE(u.is_favorite, false) AS is_favorite,
                COALESCE(parlour_resume(u.played, u.position_ms, u.duration_ms), 0) AS position_ms,
                COALESCE(u.play_count, 0) AS play_count,
                w.unwatched AS unwatched_episodes, NULL::bigint AS duration_ms, NULL::text AS wide_artwork
         FROM keyed i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         LEFT JOIN user_data u ON u.profile_id = $2 AND u.item_id = i.id
         CROSS JOIN LATERAL (SELECT CASE WHEN i.kind = 'series'
                                    THEN parlour_unwatched(i.id, $2) END AS unwatched) w
         WHERE ($3::text IS NULL OR i.kind = $3)
           AND ($4::text IS NULL OR $4 = ANY(i.genres))
           AND ($5::integer IS NULL OR i.year = $5)
           AND ($6::text IS NULL OR i.content_rating = $6)
           AND (NOT $7::boolean OR NOT COALESCE(w.unwatched = 0, u.played, false))
           AND ($11::text IS NULL OR i.sort_title >= $11)
           AND (NOT $12::boolean OR COALESCE(u.is_favorite, false))
           AND ($9::uuid IS NULL OR (i.sort_key, i.sort_title, i.id) >
                (SELECT k.sort_key, k.sort_title, k.id FROM keyed k WHERE k.id = $9))
         ORDER BY i.sort_key, i.sort_title, i.id
         LIMIT $10",
    )
    .bind(library_id)
    .bind(profile_id)
    .bind(&q.kind)
    .bind(&q.genre)
    .bind(q.year)
    .bind(&q.rating)
    .bind(q.unwatched.unwrap_or(false))
    .bind(&q.sort)
    .bind(q.after)
    .bind(q.limit)
    .bind(q.from.map(|c| c.to_ascii_lowercase().to_string()))
    .bind(q.favorite.unwrap_or(false))
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    // An inaccessible library and an empty one both read as empty
    // here; the library row itself is the 404 boundary (libraries.rs).
    Ok(Json(rows))
}

/// What a library can be filtered by, and what else it can show.
#[derive(Debug, Serialize, FromRow)]
struct FiltersDto {
    kinds: Vec<String>,
    genres: Vec<String>,
    ratings: Vec<String>,
    /// Newest first.
    years: Vec<i32>,
    /// Its films' collections, by name (D187).
    #[sqlx(skip)]
    collections: Vec<FilmCollectionDto>,
}

/// The values [`list_items`]' filters can take, from the items it would
/// list, for a client that loads the library a page at a time (D127).
async fn list_filters(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<FiltersDto>, AppError> {
    let Some(profile_id) = user.active_profile_id else {
        return Err(AppError::BadRequest("select a profile first".into()));
    };
    let library_id = parse_id(&id)?;
    let mut filters = sqlx::query_as::<_, FiltersDto>(
        "WITH visible AS (
             SELECT i.kind, i.genres, i.content_rating, i.year
             FROM media_items i
             JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
               AND parlour_rating_allows(a.max_rating, i.id)
             WHERE i.library_id = $1 AND i.parent_id IS NULL
         )
         SELECT ARRAY(SELECT DISTINCT kind FROM visible ORDER BY 1) AS kinds,
                ARRAY(SELECT DISTINCT g FROM visible, unnest(genres) g
                      WHERE g <> '' ORDER BY 1) AS genres,
                ARRAY(SELECT DISTINCT content_rating FROM visible
                      WHERE content_rating <> '' ORDER BY 1) AS ratings,
                ARRAY(SELECT DISTINCT year FROM visible
                      WHERE year IS NOT NULL ORDER BY 1 DESC) AS years",
    )
    .bind(library_id)
    .bind(profile_id)
    .fetch_one(&state.pool)
    .await
    .map_err(AppError::from)?;
    filters.collections = film_collections::of_library(&state.pool, profile_id, library_id).await?;
    Ok(Json(filters))
}

#[derive(Debug, Serialize, FromRow)]
struct StreamDto {
    stream_index: i32,
    kind: String,
    codec: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    hdr_format: Option<String>,
    language: Option<String>,
    title: Option<String>,
    channels: Option<i32>,
    is_default: bool,
}

#[derive(Debug, Serialize, FromRow)]
struct SubtitleDto {
    stream_index: Option<i32>,
    source: String,
    format: Option<String>,
    language: Option<String>,
    title: Option<String>,
    is_forced: bool,
    is_default: bool,
    is_sdh: bool,
}

#[derive(Debug, Serialize, FromRow)]
struct FileDto {
    id: Uuid,
    /// "Final Cut"; null for the plain film (D158).
    edition: Option<String>,
    /// Inside the library's folder. Where that lies on the server is nobody's
    /// business here (R25-32).
    relative_path: String,
    size_bytes: i64,
    container: Option<String>,
    duration_ms: Option<i64>,
    /// Only for an admin: FFprobe names the whole path.
    probe_error: Option<String>,
    available: bool,
    #[sqlx(skip)]
    streams: Vec<StreamDto>,
    #[sqlx(skip)]
    subtitles: Vec<SubtitleDto>,
}

/// One edition of a title. `file_id` names it to playback-info, which may
/// answer with a better copy of the same edition.
#[derive(Debug, Serialize, FromRow)]
struct EditionDto {
    file_id: Uuid,
    /// Null for the plain film.
    name: Option<String>,
    duration_ms: Option<i64>,
    /// The one Play opens by itself.
    selected: bool,
}

/// The editions of a title with more than one, the plain film first.
async fn editions(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    item_id: Uuid,
    files: &[FileDto],
) -> Result<Vec<EditionDto>, AppError> {
    let mut list = files.iter().filter(|f| f.available).map(|f| &f.edition);
    let first = list.next();
    if list.all(|e| Some(e) == first) {
        return Ok(Vec::new());
    }
    let mut editions = sqlx::query_as::<_, EditionDto>(
        "SELECT DISTINCT ON (f.edition IS NOT NULL, f.edition)
                f.id AS file_id, f.edition AS name,
                COALESCE((SELECT max(p.total_ms) FROM parlour_parts(f.id) p), f.duration_ms)
                    AS duration_ms,
                COALESCE((SELECT l.edition IS NOT DISTINCT FROM f.edition
                          FROM user_data u JOIN media_files l
                            ON l.id = u.file_id AND l.item_id = u.item_id
                          WHERE u.profile_id = $2 AND u.item_id = $1), false) AS selected
         FROM media_files f WHERE f.item_id = $1 AND f.available
         ORDER BY f.edition IS NOT NULL, f.edition, f.part_index NULLS FIRST,
                  f.relative_path, f.path",
    )
    .bind(item_id)
    .bind(profile_id)
    .fetch_all(pool)
    .await
    .map_err(AppError::from)?;
    // Nothing played yet, or it is gone: the main file's edition.
    if !editions.iter().any(|e| e.selected) {
        let (main,): (Option<Uuid>,) = sqlx::query_as("SELECT parlour_main_file($1)")
            .bind(item_id)
            .fetch_one(pool)
            .await
            .map_err(AppError::from)?;
        let name = files.iter().find(|f| Some(f.id) == main);
        for edition in &mut editions {
            edition.selected = name.is_some_and(|f| f.edition == edition.name);
        }
    }
    Ok(editions)
}

#[derive(Debug, Serialize, FromRow)]
struct CastDto {
    id: Uuid,
    name: String,
    /// Their picture, as a path under `/api/v1/` (D186).
    photo: Option<String>,
    character_name: Option<String>,
    sort_order: i32,
}

#[derive(Debug, Serialize, FromRow)]
struct ImageDto {
    kind: String,
    variant: String,
    /// The stored file's name; empty or `pending:` until there is one.
    path: String,
}

#[derive(Debug, Serialize)]
struct ItemDetailDto {
    #[serde(flatten)]
    item: ItemDto,
    /// Seasons and episodes: their show. Extras: their film or show.
    series_id: Option<Uuid>,
    series_title: Option<String>,
    children: Vec<ListedDto>,
    /// Films and shows: the trailers first.
    extras: Vec<ListedDto>,
    files: Vec<FileDto>,
    /// What the viewer chooses between (D158). Empty for one edition.
    editions: Vec<EditionDto>,
    images: Vec<ImageDto>,
    cast: Vec<CastDto>,
    /// Films: the collection it is in, with the others in it (D187).
    collection: Option<FilmCollectionDto>,
    similar: Vec<ItemDto>,
    user_state: Option<crate::playback::UserStateDto>,
    /// Series and seasons: the episodes left (D163). Null for the rest.
    unwatched_episodes: Option<i64>,
}

async fn get_item(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<ItemDetailDto>, AppError> {
    let Some(profile_id) = user.active_profile_id else {
        return Err(AppError::BadRequest("select a profile first".into()));
    };
    let item_id = parse_id(&id)?;
    let item = sqlx::query_as::<_, ItemDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider, EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster' AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster, i.created_at, i.updated_at
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE i.id = $1",
    )
    .bind(item_id)
    .bind(profile_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such item".into()))?;

    let below = sqlx::query_as::<_, ListedDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider, EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster' AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster, i.created_at, i.updated_at,
                COALESCE(w.unwatched = 0, u.played, false) AS played,
                COALESCE(u.is_favorite, false) AS is_favorite,
                COALESCE(parlour_resume(u.played, u.position_ms, u.duration_ms), 0) AS position_ms,
                COALESCE(u.play_count, 0) AS play_count,
                w.unwatched AS unwatched_episodes, f.duration_ms, f.relative_path,
                CASE WHEN i.kind = 'extra' OR EXISTS (SELECT 1 FROM images im
                         WHERE im.item_id = i.id AND im.kind = 'still'
                           AND im.path <> '' AND im.path NOT LIKE 'pending:%')
                     THEN 'items/' || i.id || '/artwork/still?v=w780' END AS wide_artwork
         FROM media_items i
         LEFT JOIN media_files f ON f.id = parlour_main_file(i.id)
         LEFT JOIN user_data u ON u.profile_id = $2 AND u.item_id = i.id
         LEFT JOIN LATERAL (SELECT parlour_unwatched(i.id, $2) AS unwatched
                            WHERE i.kind = 'season') w ON true
         WHERE i.parent_id = $1 AND (i.available OR i.kind <> 'extra')
         ORDER BY i.season_number NULLS LAST, i.episode_number NULLS LAST, i.sort_title",
    )
    .bind(item_id)
    .bind(profile_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let (mut extras, children): (Vec<_>, Vec<_>) =
        below.into_iter().partition(|row| row.item.kind == "extra");
    for extra in &mut extras {
        let path = extra.relative_path.as_deref().unwrap_or_default();
        extra.what = parlour_catalog::parse::read_extra(path).map(|read| read.what);
    }
    extras.sort_by_key(|extra| extra.what != Some("Trailer"));

    let mut files = sqlx::query_as::<_, FileDto>(
        "SELECT id, edition, relative_path, size_bytes, container, duration_ms,
                CASE WHEN $2 THEN probe_error END AS probe_error, available
         FROM media_files WHERE item_id = $1 ORDER BY path",
    )
    .bind(item_id)
    .bind(user.is_admin)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    for file in &mut files {
        file.streams = sqlx::query_as::<_, StreamDto>(
            "SELECT stream_index, kind, codec, width, height, hdr_format, language,
                    title, channels, is_default
             FROM media_streams WHERE file_id = $1 ORDER BY stream_index",
        )
        .bind(file.id)
        .fetch_all(&state.pool)
        .await
        .map_err(AppError::from)?;
        file.subtitles = sqlx::query_as::<_, SubtitleDto>(
            "SELECT stream_index, source, format, language, title,
                    is_forced, is_default, is_sdh
             FROM subtitle_tracks WHERE file_id = $1
             ORDER BY source, stream_index NULLS LAST, path",
        )
        .bind(file.id)
        .fetch_all(&state.pool)
        .await
        .map_err(AppError::from)?;
    }

    let images = sqlx::query_as::<_, ImageDto>(
        "SELECT kind, variant, regexp_replace(path, '^.*/', '') AS path FROM images
         WHERE item_id = $1 ORDER BY kind, variant",
    )
    .bind(item_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let cast = sqlx::query_as::<_, CastDto>(
        "SELECT p.id, p.name, ip.character_name, ip.sort_order,
                CASE WHEN p.photo_url IS NOT NULL THEN 'people/' || p.id || '/artwork' END AS photo
         FROM item_people ip JOIN people p ON p.id = ip.person_id
         WHERE ip.item_id = $1 ORDER BY ip.sort_order, p.name",
    )
    .bind(item_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let similar = sqlx::query_as::<_, ItemDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider, EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster' AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster, i.created_at, i.updated_at
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $3
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE i.library_id = $1 AND i.parent_id IS NULL AND i.id <> $2
           AND i.genres && (SELECT g.genres FROM media_items g WHERE g.id = $2)
         ORDER BY i.vote_average DESC NULLS LAST, i.sort_title
         LIMIT 12",
    )
    .bind(item.library_id)
    .bind(item_id)
    .bind(profile_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let user_state = crate::playback::load_user_state(&state.pool, profile_id, item_id).await?;

    let (unwatched_episodes,): (Option<i64>,) = sqlx::query_as("SELECT parlour_unwatched($1, $2)")
        .bind(item_id)
        .bind(profile_id)
        .fetch_one(&state.pool)
        .await
        .map_err(AppError::from)?;

    let (series_id, series_title) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT s.id, s.title
         FROM media_items i
         JOIN media_items p ON p.id = i.parent_id
         JOIN media_items s ON s.id IN (p.id, p.parent_id) AND (s.kind = 'series' OR i.kind = 'extra')
         WHERE i.id = $1",
    )
    .bind(item_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(AppError::from)?
    .unzip();

    let editions = editions(&state.pool, profile_id, item_id, &files).await?;
    let collection = film_collections::of_film(&state.pool, profile_id, item_id).await?;
    Ok(Json(ItemDetailDto {
        item,
        series_id,
        series_title,
        children,
        extras,
        files,
        editions,
        images,
        cast,
        collection,
        similar,
        user_state,
        unwatched_episodes,
    }))
}

// ---------------------------------------------------------------- jobs

/// Run one scan job now: claim it, scan, complete/fail it.
/// Idempotent claiming means the background worker and this direct
/// runner can race safely — only one wins the row.
///
/// `artwork_dir` is the artwork cache: an audiobooks scan extracts
/// embedded covers into it (AB6).
pub async fn run_scan_job(
    pool: parlour_db::PgPool,
    job_id: Uuid,
    metadata: crate::metadata::MetadataSettings,
) {
    match parlour_jobs::claim_by_id(&pool, job_id).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => {
            tracing::warn!(%job_id, error = %e, "could not claim scan job");
            return;
        }
    }
    let job = match parlour_jobs::get(&pool, job_id).await {
        Ok(Some(j)) => j,
        _ => return,
    };
    // Same scan + completion (and activity line) as the worker path.
    run_scan_job_claimed(pool, job, &metadata).await;
}

async fn trigger_scan(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let library_id = parse_id(&id)?;
    let kind: Option<(String,)> = sqlx::query_as("SELECT kind FROM libraries WHERE id = $1")
        .bind(library_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(AppError::from)?;
    let Some((kind,)) = kind else {
        return Err(AppError::NotFound("no such library".into()));
    };
    // Sullivan finding A: an ebooks library has no catalogue
    // yet; say so instead of a scan that finds nothing.
    if parlour_catalog::scan::is_uncatalogued_kind(&kind) {
        return Err(AppError::Conflict(
            parlour_catalog::scan::uncatalogued_message(&kind),
        ));
    }
    let job_id = parlour_jobs::enqueue(
        &state.pool,
        parlour_jobs::JobKind::ScanLibrary,
        Some(library_id),
        serde_json::json!({ "trigger": "manual" }),
    )
    .await
    .map_err(AppError::from)?;
    let pool = state.pool.clone();
    let metadata = state.metadata.clone();
    tokio::spawn(async move { run_scan_job(pool, job_id, metadata).await });
    let job = parlour_jobs::get(&state.pool, job_id)
        .await
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::Internal("job vanished".into()))?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

#[derive(Deserialize)]
struct JobsQuery {
    library_id: Option<String>,
    /// One kind only (`export_bundle`, `import_bundle`, …): XFER8's
    /// Import/Export page lists its own jobs this way.
    kind: Option<String>,
    limit: Option<i64>,
}

async fn list_jobs(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<JobsQuery>,
) -> Result<Json<Vec<parlour_jobs::Job>>, AppError> {
    let library_id = match &q.library_id {
        Some(s) => Some(parse_id(s)?),
        None => None,
    };
    let kind = match q.kind.as_deref() {
        Some(name) => Some(
            parlour_jobs::JobKind::parse(name)
                .ok_or_else(|| AppError::BadRequest(format!("no job kind '{name}'")))?,
        ),
        None => None,
    };
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let jobs = parlour_jobs::list_recent(&state.pool, library_id, kind, limit)
        .await
        .map_err(AppError::from)?;
    Ok(Json(jobs))
}

async fn get_job(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<parlour_jobs::Job>, AppError> {
    let job_id = parse_id(&id)?;
    let job = parlour_jobs::get(&state.pool, job_id)
        .await
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::NotFound("no such job".into()))?;
    Ok(Json(job))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/libraries/{id}/items", get(list_items))
        .route("/api/v1/libraries/{id}/filters", get(list_filters))
        .route("/api/v1/items/{id}", get(get_item))
        .route("/api/v1/admin/libraries/{id}/scan", post(trigger_scan))
        .route("/api/v1/admin/jobs", get(list_jobs))
        .route("/api/v1/admin/jobs/{id}", get(get_job))
}

// ---------------------------------------------------------------- background

async fn library_paths(pool: &parlour_db::PgPool) -> Vec<(Uuid, String)> {
    // Ebooks (no catalogue yet) are not watched.
    sqlx::query_as::<_, (Uuid, String)>(
        "SELECT lp.library_id, lp.path FROM library_paths lp
         JOIN libraries l ON l.id = lp.library_id
         WHERE l.kind <> 'ebooks'
         ORDER BY lp.path",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default()
}

/// Whether a scan of the library waits to start. One that runs has read the
/// folders already, and doesn't find a file that came since (R25-23).
async fn scan_waiting(pool: &parlour_db::PgPool, library_id: Uuid) -> bool {
    let row: Result<(bool,), _> = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = 'scan_library'
                        AND library_id = $1 AND status = 'queued')",
    )
    .bind(library_id)
    .fetch_one(pool)
    .await;
    row.map(|(b,)| b).unwrap_or(false)
}

async fn enqueue_scan(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    trigger: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    if scan_waiting(pool, library_id).await {
        return Ok(None);
    }
    parlour_jobs::enqueue(
        pool,
        parlour_jobs::JobKind::ScanLibrary,
        Some(library_id),
        serde_json::json!({ "trigger": trigger }),
    )
    .await
    .map(Some)
}

/// Start the background worker, watcher, and nightly scan.
/// Called once from `main`; deliberately not part of the router so
/// integration tests control scanning explicitly.
pub fn spawn_background(
    pool: parlour_db::PgPool,
    metadata: crate::metadata::MetadataSettings,
    emby: parlour_catalog::EmbySettings,
    backup: Option<crate::backup::BackupSettings>,
) {
    parlour_catalog::recommendations::spawn(pool.clone(), metadata.tmdb());
    // Worker: claim queued jobs (covers restarts + watcher and
    // nightly enqueues) every few seconds.
    {
        let pool = pool.clone();
        let metadata = metadata.clone();
        let emby = emby.clone();
        tokio::spawn(async move {
            loop {
                let mut claimed = None;
                for kind in [
                    parlour_jobs::JobKind::ScanLibrary,
                    parlour_jobs::JobKind::FetchMetadata,
                    parlour_jobs::JobKind::DownloadArtwork,
                    parlour_jobs::JobKind::ImportEmby,
                    parlour_jobs::JobKind::PurgeActivity,
                ] {
                    match parlour_jobs::claim_next(&pool, kind).await {
                        Ok(Some(job)) => {
                            claimed = Some(job);
                            break;
                        }
                        Ok(None) => {}
                        Err(e) => {
                            tracing::warn!(error = %e, "job claim failed");
                            tokio::time::sleep(Duration::from_secs(10)).await;
                        }
                    }
                }
                match claimed {
                    Some(job) if job.kind == "fetch_metadata" => {
                        crate::metadata::run_metadata_job_claimed(pool.clone(), job, &metadata)
                            .await
                    }
                    Some(job) if job.kind == "download_artwork" => {
                        crate::metadata::run_artwork_job_claimed(pool.clone(), job, &metadata).await
                    }
                    Some(job) if job.kind == "import_emby" => {
                        crate::emby_admin::run_emby_job_claimed(pool.clone(), job, &emby).await
                    }
                    Some(job) if job.kind == "purge_activity" => {
                        run_purge_activity_job(&pool, job).await
                    }
                    Some(job) => run_scan_job_claimed(pool.clone(), job, &metadata).await,
                    None => tokio::time::sleep(Duration::from_secs(3)).await,
                }
            }
        });
    }

    // SEG2/SEG3: segment detection decodes up to 15 minutes of each
    // new episode, fingerprints up to 20 minutes of its audio and
    // re-matches its whole season, so it has a worker of its own — a
    // long first pass over a big library must never hold up scans,
    // metadata or clean-up.
    {
        let pool = pool.clone();
        tokio::spawn(async move {
            loop {
                match parlour_jobs::claim_next(&pool, parlour_jobs::JobKind::DetectSegments).await {
                    Ok(Some(job)) => run_detect_job_claimed(&pool, job).await,
                    Ok(None) => tokio::time::sleep(Duration::from_secs(3)).await,
                    Err(e) => {
                        tracing::warn!(error = %e, "segment detection claim failed");
                        tokio::time::sleep(Duration::from_secs(10)).await;
                    }
                }
            }
        });
    }

    // Nightly safety net (C7): after 07:30 UTC (02:30/03:30 in
    // Toronto), queue one full scan per library per day — and, when
    // a backup folder is set, one nightly backup (XFER7). The same
    // 15-minute tick closes stale listening sessions (AB8), prunes
    // old sync tombstones (CL2) and offline file hashes (CL4), and
    // Live TV programmes that have left the guide's window (LTV5).
    {
        let pool = pool.clone();
        tokio::spawn(async move {
            loop {
                // AB8: a listening session whose player went away
                // without a stop report closes an hour after it was
                // last heard from.
                crate::listening::close_stale(&pool).await;
                // CL2: sync tombstones past their 90 days, or whose
                // profile or library is gone.
                crate::sync::prune_tombstones(&pool).await;
                // CL4: cached file hashes no track or episode names.
                crate::offline::prune_hashes(&pool).await;
                // LTV5: programmes that ended before the window.
                crate::livetv_guide::prune(&pool).await;
                nightly_tick(&pool, backup.as_ref()).await;
                tokio::time::sleep(Duration::from_secs(900)).await;
            }
        });
    }

    // Filesystem watcher (C7), on a blocking thread: `notify`
    // callbacks feed a channel; events are debounced 3 s, then each
    // affected library gets one targeted scan queued.
    {
        let pool = pool.clone();
        let handle = tokio::runtime::Handle::current();
        std::thread::spawn(move || watcher_loop(pool, handle));
    }
}

async fn run_scan_job_claimed(
    pool: parlour_db::PgPool,
    job: parlour_jobs::Job,
    metadata: &crate::metadata::MetadataSettings,
) {
    let artwork_dir = metadata.artwork_dir.as_path();
    let Some(library_id) = job.library_id else {
        let _ = parlour_jobs::fail(&pool, job.id, "scan job without a library").await;
        return;
    };
    let library: Option<(String,)> = sqlx::query_as("SELECT name FROM libraries WHERE id = $1")
        .bind(library_id)
        .fetch_optional(&pool)
        .await
        .unwrap_or(None);
    let library = library
        .map(|(name,)| name)
        .unwrap_or_else(|| "a library".to_string());
    let trigger = job.payload["trigger"].as_str().unwrap_or("manual");
    let options = parlour_catalog::ScanOptions {
        artwork_dir: Some(artwork_dir.to_path_buf()),
        ..Default::default()
    };
    match parlour_catalog::scan_library_with(&pool, library_id, Some(job.id), &options).await {
        Ok(report) => {
            tracing::info!(job_id = %job.id, %library_id, seen = report.seen_files,
                "library scan finished");
            // Queued before the scan reads as finished, so whoever
            // sees the scan succeed also sees its follow-up.
            queue_segment_detection(&pool, library_id, job.id).await;
            // Sullivan finding C: and a match of what the scan brought.
            crate::metadata::queue_match_after_scan(&pool, metadata, library_id, job.id).await;
            let _ = parlour_jobs::complete(&pool, job.id).await;
            crate::activity::record(
                &pool,
                crate::activity::Entry::system(
                    "scan.completed",
                    format!("Scan of {library} finished"),
                )
                .detail(serde_json::json!({
                    "job_id": job.id,
                    "library_id": library_id,
                    "trigger": trigger,
                    "seen_files": report.seen_files,
                    "probed_files": report.probed_files,
                    "reprobed_files": report.reprobed_files,
                    "created_items": report.created_items,
                    "moved_files": report.moved_files,
                    "missing_files": report.missing_files,
                    "errors": report.errors.len(),
                })),
            )
            .await;
        }
        Err(e) => {
            tracing::warn!(job_id = %job.id, error = %e, "library scan failed");
            let _ = parlour_jobs::fail(&pool, job.id, &e.to_string()).await;
            crate::activity::record(
                &pool,
                crate::activity::Entry::system("scan.failed", format!("Scan of {library} failed"))
                    .detail(serde_json::json!({
                        "job_id": job.id,
                        "library_id": library_id,
                        "trigger": trigger,
                    })),
            )
            .await;
        }
    }
}

/// SEG2: after a scan, queue segment detection for the library when
/// any episode's playback file is new or changed — unless a
/// detection job for it is already waiting. Only a *queued* job
/// counts: a running one works from the list it read when it
/// started, and a `running` row left behind by a restart must not
/// block detection for that library forever.
async fn queue_segment_detection(pool: &parlour_db::PgPool, library_id: Uuid, scan_job: Uuid) {
    match parlour_catalog::needs_detection(pool, library_id).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => {
            tracing::warn!(%library_id, error = %e, "segment detection check failed");
            return;
        }
    }
    let waiting: Result<(bool,), _> = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = 'detect_segments'
                        AND library_id = $1 AND status = 'queued')",
    )
    .bind(library_id)
    .fetch_one(pool)
    .await;
    if matches!(waiting, Ok((true,))) {
        return;
    }
    match parlour_jobs::enqueue(
        pool,
        parlour_jobs::JobKind::DetectSegments,
        Some(library_id),
        serde_json::json!({ "trigger": "scan", "scan_job_id": scan_job }),
    )
    .await
    {
        Ok(job_id) => tracing::info!(%library_id, %job_id, "segment detection queued"),
        Err(e) => tracing::warn!(%library_id, error = %e, "could not queue segment detection"),
    }
}

/// SEG2/SEG3: run one claimed `detect_segments` job — the cheap pass
/// over new or changed episodes, then the fingerprint re-match of
/// their seasons. Per-file trouble is listed on the job and does not
/// fail it; only a database error or ffmpeg/ffprobe being impossible
/// to start does (the seasons it had not finished stay queued for the
/// next scan's job).
pub async fn run_detect_job_claimed(pool: &parlour_db::PgPool, job: parlour_jobs::Job) {
    let Some(library_id) = job.library_id else {
        let _ = parlour_jobs::fail(pool, job.id, "segment detection without a library").await;
        return;
    };
    match parlour_catalog::detect_library(pool, library_id, Some(job.id)).await {
        Ok(report) => {
            tracing::info!(job_id = %job.id, %library_id, episodes = report.episodes,
                failed = report.failed, seasons = report.seasons_matched,
                fingerprint_failed = report.fingerprint_failed,
                "segment detection finished");
            let summary = serde_json::to_value(&report).unwrap_or(serde_json::Value::Null);
            let _ = parlour_jobs::set_result(pool, job.id, summary).await;
            let _ = parlour_jobs::complete(pool, job.id).await;
        }
        Err(e) => {
            tracing::warn!(job_id = %job.id, error = %e, "segment detection failed");
            let _ = parlour_jobs::fail(pool, job.id, &e.to_string()).await;
        }
    }
}

/// UI4 retention: drop activity older than 90 days, and (T24) the
/// playback quality measurements with it, and (review L6) jobs that
/// finished more than 30 days ago. The counts land in the job's result
/// so the Jobs page shows what it did.
async fn run_purge_activity_job(pool: &parlour_db::PgPool, job: parlour_jobs::Job) {
    let purged = async {
        let deleted =
            crate::activity::purge_older_than(pool, crate::activity::RETENTION_DAYS).await?;
        let quality_deleted =
            crate::qoe::purge_older_than(pool, crate::qoe::RETENTION_DAYS).await?;
        let jobs_deleted =
            parlour_jobs::purge_finished_older_than(pool, parlour_jobs::RETENTION_DAYS).await?;
        Ok::<_, sqlx::Error>((deleted, quality_deleted, jobs_deleted))
    };
    match purged.await {
        Ok((deleted, quality_deleted, jobs_deleted)) => {
            let _ = parlour_jobs::set_result(
                pool,
                job.id,
                serde_json::json!({
                    "deleted": deleted,
                    "quality_deleted": quality_deleted,
                    "jobs_deleted": jobs_deleted,
                }),
            )
            .await;
            let _ = parlour_jobs::complete(pool, job.id).await;
        }
        Err(e) => {
            let _ = parlour_jobs::fail(pool, job.id, &e.to_string()).await;
        }
    }
}

/// Whether a filesystem event means the library may have changed.
/// Opening or reading a file is not a change — and a scan itself
/// opens every directory it walks, so treating those as changes
/// made each scan queue the next one, forever.
fn is_change(kind: &notify::EventKind) -> bool {
    use notify::event::{AccessKind, AccessMode};
    use notify::EventKind;
    match kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    }
}

async fn nightly_tick(pool: &parlour_db::PgPool, backup: Option<&crate::backup::BackupSettings>) {
    let now = Utc::now();
    if now.hour() < 7 || (now.hour() == 7 && now.minute() < 30) {
        return;
    }
    let start_of_day = now.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
    // Ebooks have no catalogue yet: no nightly scan to fail.
    let libraries: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM libraries WHERE kind <> 'ebooks' ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap_or_default();
    for (library_id,) in libraries {
        match parlour_jobs::exists_since(
            pool,
            parlour_jobs::JobKind::ScanLibrary,
            Some(library_id),
            start_of_day,
            "nightly",
        )
        .await
        {
            Ok(true) => {}
            Ok(false) => {
                let _ = enqueue_scan(pool, library_id, "nightly").await;
            }
            Err(e) => tracing::warn!(error = %e, "nightly scan check failed"),
        }
    }
    // UI4: one activity-retention sweep per day.
    match parlour_jobs::exists_since(
        pool,
        parlour_jobs::JobKind::PurgeActivity,
        None,
        start_of_day,
        "nightly",
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            let _ = parlour_jobs::enqueue(
                pool,
                parlour_jobs::JobKind::PurgeActivity,
                None,
                serde_json::json!({ "trigger": "nightly" }),
            )
            .await;
        }
        Err(e) => tracing::warn!(error = %e, "nightly activity purge check failed"),
    }
    // XFER7: one backup bundle per day into PARLOUR_BACKUP_DIR (none
    // when it is unset). The export worker runs it.
    if let Err(e) = crate::backup::enqueue_nightly(pool, backup, now).await {
        tracing::warn!(error = %e, "nightly backup check failed");
    }
}

/// Watch the library folders in `wanted` and stop watching the others.
/// Review L13: a folder that can't be watched (missing, unreadable, or
/// out of inotify watches) is logged once and tried again at each
/// reload, so it is watched as soon as it works; until then its new
/// files wait for the nightly scan.
fn sync_watches(
    watcher: &mut impl notify::Watcher,
    wanted: &HashSet<String>,
    watched: &mut HashSet<String>,
    failed: &mut HashSet<String>,
) {
    use notify::RecursiveMode;
    for p in wanted.difference(&watched.clone()) {
        match watcher.watch(std::path::Path::new(p), RecursiveMode::Recursive) {
            Ok(()) => {
                watched.insert(p.clone());
                if failed.remove(p) {
                    tracing::info!(path = %p, "now watching a library folder");
                }
            }
            Err(e) => {
                if failed.insert(p.clone()) {
                    tracing::warn!(
                        path = %p, error = %e,
                        "could not watch a library folder; new files there wait for the nightly scan"
                    );
                }
            }
        }
    }
    for p in watched.difference(wanted).cloned().collect::<Vec<_>>() {
        let _ = watcher.unwatch(std::path::Path::new(&p));
        watched.remove(&p);
    }
    failed.retain(|p| wanted.contains(p));
}

fn watcher_loop(pool: parlour_db::PgPool, handle: tokio::runtime::Handle) {
    let (tx, rx) = std::sync::mpsc::channel::<PathBuf>();
    let mut watcher =
        match notify::recommended_watcher(move |res: Result<notify::Event, notify::Error>| {
            if let Ok(event) = res {
                if !is_change(&event.kind) {
                    return;
                }
                for p in event.paths {
                    let _ = tx.send(p);
                }
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!(error = %e, "could not start filesystem watcher");
                return;
            }
        };

    let mut watched: HashSet<String> = HashSet::new();
    let mut failed: HashSet<String> = HashSet::new();
    let mut last_reload = std::time::Instant::now() - Duration::from_secs(120);
    let mut pending: HashSet<PathBuf> = HashSet::new();

    loop {
        // (Re)load the watch set when it may have changed.
        if last_reload.elapsed() > Duration::from_secs(60) {
            last_reload = std::time::Instant::now();
            let paths = handle.block_on(library_paths(&pool));
            let wanted: HashSet<String> = paths.iter().map(|(_, p)| p.clone()).collect();
            sync_watches(&mut watcher, &wanted, &mut watched, &mut failed);
        }

        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(p) => {
                pending.insert(p);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        }

        // Debounce: act after 3 s without new events.
        if !pending.is_empty() {
            match rx.recv_timeout(Duration::from_secs(3)) {
                Ok(p) => {
                    pending.insert(p);
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
            let changed: Vec<PathBuf> = pending.drain().collect();
            handle.block_on(async {
                let paths = library_paths(&pool).await;
                let mut affected: HashSet<Uuid> = HashSet::new();
                for (library_id, root) in &paths {
                    if changed
                        .iter()
                        .any(|p| p.starts_with(std::path::Path::new(root)))
                    {
                        affected.insert(*library_id);
                    }
                }
                for library_id in affected {
                    match enqueue_scan(&pool, library_id, "watcher").await {
                        Ok(Some(job)) => {
                            tracing::info!(%library_id, %job, "watcher queued a rescan")
                        }
                        Ok(None) => {}
                        Err(e) => tracing::warn!(error = %e, "watcher enqueue failed"),
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_that_cannot_be_watched_is_tried_again() {
        use std::collections::HashSet;
        let root = std::env::temp_dir().join(format!("parlour-watch-{}", uuid::Uuid::new_v4()));
        let missing = root.join("films").to_string_lossy().into_owned();
        let mut watcher =
            notify::recommended_watcher(|_: notify::Result<notify::Event>| {}).unwrap();
        let wanted: HashSet<String> = [missing.clone()].into();
        let (mut watched, mut failed) = (HashSet::new(), HashSet::new());

        super::sync_watches(&mut watcher, &wanted, &mut watched, &mut failed);
        assert!(
            watched.is_empty(),
            "a missing folder is not counted as watched"
        );
        assert!(failed.contains(&missing));

        std::fs::create_dir_all(&missing).unwrap();
        super::sync_watches(&mut watcher, &wanted, &mut watched, &mut failed);
        assert!(watched.contains(&missing), "the next reload watches it");
        assert!(failed.is_empty());

        super::sync_watches(&mut watcher, &HashSet::new(), &mut watched, &mut failed);
        assert!(watched.is_empty(), "a removed library is unwatched");
        std::fs::remove_dir_all(&root).unwrap();
    }

    use super::is_change;
    use notify::event::{AccessKind, AccessMode, CreateKind, ModifyKind, RemoveKind};
    use notify::EventKind;

    #[test]
    fn reads_are_not_library_changes() {
        // What a scan's own directory walk and ffprobe produce.
        assert!(!is_change(&EventKind::Access(AccessKind::Open(
            AccessMode::Any
        ))));
        assert!(!is_change(&EventKind::Access(AccessKind::Read)));
        assert!(!is_change(&EventKind::Access(AccessKind::Close(
            AccessMode::Read
        ))));
        assert!(!is_change(&EventKind::Access(AccessKind::Any)));
    }

    #[test]
    fn writes_creates_and_removes_are_changes() {
        assert!(is_change(&EventKind::Access(AccessKind::Close(
            AccessMode::Write
        ))));
        assert!(is_change(&EventKind::Create(CreateKind::File)));
        assert!(is_change(&EventKind::Modify(ModifyKind::Any)));
        assert!(is_change(&EventKind::Remove(RemoveKind::Folder)));
        // Unknown kinds err on the side of rescanning.
        assert!(is_change(&EventKind::Any));
        assert!(is_change(&EventKind::Other));
    }
}

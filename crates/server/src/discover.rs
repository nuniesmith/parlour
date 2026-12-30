//! Home rails + search (Milestone 1.5, W3/W6).
//!
//! `GET /api/v1/home` — Continue Watching (per-profile resume
//! state from `user_data`; rows are written by playback reporting
//! in 1.6, the read side lands now), Next Up, Recently Added, and
//! (UI8) the library tile row plus one Latest rail per library —
//! all limited to libraries the active profile can access.
//! Continue Watching and Next Up rows also carry `series_title`
//! and `poster_item_id` (UI11) so an episode's tile can name its
//! show and use the show's poster, as the Now Playing card does.
//!
//! [`next_episode`] (SEG6, D23) is the episode after a given one in
//! series order, for playback-info's `next_episode`: unlike Next Up
//! it ignores what has been watched, so a rewatch rolls on too.
//!
//! `GET /api/v1/search?q=` — Postgres full-text over item titles
//! plus person matches (cast) with the items they appear in, and (L11,
//! D114) TV episodes by title, podcast shows by title or author, and
//! Live TV channels and radio stations by name, each under the access
//! rule its own list uses.
//!
//! `/api/v1/search/recent` (UI9) — the active profile's recent
//! searches: `GET` lists them newest first, `POST {query}` records
//! one (the web UI calls it when a search is committed — Enter or
//! opening a result — not per keystroke), `DELETE` clears them all
//! and `DELETE /api/v1/search/recent/{id}` forgets one.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::catalog::ItemDto;
use crate::error::AppError;
use crate::http::AppState;

#[derive(Debug, Serialize, FromRow)]
struct ContinueDto {
    #[sqlx(flatten)]
    #[serde(flatten)]
    item: ItemDto,
    position_ms: i64,
    duration_ms: Option<i64>,
    /// The episode's series title; null for anything but an episode.
    series_title: Option<String>,
    /// Which item's poster the tile shows: the series' for an
    /// episode when it has one, else the item's own; null if
    /// neither has a cached poster (same rule as Now Playing).
    poster_item_id: Option<Uuid>,
    /// A wide picture for the tile, as a path under `/api/v1/`: the
    /// episode's still, else its own or its series' backdrop.
    wide_artwork: Option<String>,
}

/// A Next Up row: the episode plus what its tile needs (UI11). Also
/// playback-info's `next_episode` (SEG6), for the countdown card.
#[derive(Debug, Serialize, FromRow)]
pub(crate) struct NextUpDto {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub(crate) item: ItemDto,
    pub(crate) series_title: Option<String>,
    pub(crate) poster_item_id: Option<Uuid>,
}

/// The episode after `item_id` in its series (SEG6, D23): the next by
/// (season, episode), on into later seasons, watched or not — Next Up
/// starts after the furthest episode watched, which would stop a
/// rewatch from rolling — and skipping episodes with no available file,
/// which playback-info would refuse. Episodes without both numbers have
/// no place in that order, so they neither have a next one nor are one.
/// `None` for anything but an episode, for the last one, and when the
/// profile can't reach the item.
pub(crate) async fn next_episode(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    item_id: Uuid,
) -> Result<Option<NextUpDto>, AppError> {
    sqlx::query_as::<_, NextUpDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                sr.title AS series_title,
                (SELECT c.id FROM media_items c
                  WHERE c.id IN (sr.id, i.id)
                    AND EXISTS (SELECT 1 FROM images im
                                 WHERE im.item_id = c.id AND im.kind = 'poster'
                                   AND im.path <> '' AND im.path NOT LIKE 'pending:%')
                  ORDER BY (c.id = sr.id) DESC LIMIT 1) AS poster_item_id,
                i.created_at, i.updated_at
         FROM media_items cur
         JOIN media_items csn ON csn.id = cur.parent_id
         JOIN media_items sr ON sr.id = csn.parent_id
         JOIN media_items se ON se.parent_id = sr.id AND se.kind = 'season'
         JOIN media_items i ON i.parent_id = se.id AND i.kind = 'episode'
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE cur.id = $1 AND cur.kind = 'episode'
           AND cur.season_number IS NOT NULL AND cur.episode_number IS NOT NULL
           AND i.season_number IS NOT NULL AND i.episode_number IS NOT NULL
           AND (i.season_number, i.episode_number)
               > (cur.season_number, COALESCE(cur.episode_number_end, cur.episode_number))
           AND EXISTS (SELECT 1 FROM media_files f WHERE f.item_id = i.id AND f.available)
         ORDER BY i.season_number, i.episode_number, i.id
         LIMIT 1",
    )
    .bind(item_id)
    .bind(profile_id)
    .fetch_optional(pool)
    .await
    .map_err(AppError::from)
}

/// How many episodes "Download next 3 episodes" asks for (D141).
const NEXT_EPISODES: i64 = 3;

/// `GET /api/v1/items/{id}/next-episodes` (D145): what this profile has
/// yet to watch of a series, in order, for a phone to keep. It starts at
/// the furthest episode the profile has started, or at the first; an
/// episode skipped before that one isn't offered, as in Next Up. Specials
/// have no place in the running order, so they are never offered.
async fn next_episodes(
    State(state): State<AppState>,
    user: AuthUser,
    Path(series_id): Path<Uuid>,
) -> Result<Json<Vec<ItemDto>>, AppError> {
    let profile_id = require_profile(&user)?;
    let (reachable,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (
           SELECT 1 FROM media_items i
           JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
             AND parlour_rating_allows(a.max_rating, i.id)
           WHERE i.id = $1)",
    )
    .bind(series_id)
    .bind(profile_id)
    .fetch_one(&state.pool)
    .await?;
    if !reachable {
        return Err(AppError::NotFound("no such item".into()));
    }
    let episodes = sqlx::query_as::<_, ItemDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                i.created_at, i.updated_at
         FROM media_items se
         JOIN media_items i ON i.parent_id = se.id AND i.kind = 'episode'
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE se.parent_id = $1 AND se.kind = 'season'
           AND i.season_number > 0 AND i.episode_number IS NOT NULL
           AND EXISTS (SELECT 1 FROM media_files f WHERE f.item_id = i.id AND f.available)
           AND NOT EXISTS (SELECT 1 FROM user_data u
                            WHERE u.profile_id = $2 AND u.item_id = i.id AND u.played)
           AND NOT EXISTS (
             SELECT 1 FROM user_data u
             JOIN media_items o ON o.id = u.item_id AND o.kind = 'episode' AND o.id <> i.id
             JOIN media_items os ON os.id = o.parent_id AND os.parent_id = $1
             WHERE u.profile_id = $2 AND (u.played OR u.position_ms > 0)
               AND (o.season_number, COALESCE(o.episode_number_end, o.episode_number))
                   >= (i.season_number, COALESCE(i.episode_number_end, i.episode_number)))
         ORDER BY i.season_number, i.episode_number, i.id
         LIMIT $3",
    )
    .bind(series_id)
    .bind(profile_id)
    .bind(NEXT_EPISODES)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(episodes))
}

/// One tile in Home's library row (UI8).
#[derive(Debug, Serialize, FromRow)]
struct LibraryTileDto {
    id: Uuid,
    name: String,
    kind: String,
    /// Top-level items (movies / series) in the library; for a podcasts
    /// library, the shows this profile can reach (POD6: D41's flag
    /// applies, so a hidden show isn't counted); for Live TV and radio,
    /// the channels that aren't hidden.
    item_count: i64,
    /// The newest top-level item with a cached backdrop, whose
    /// backdrop the tile shows; `None` → a plain tile.
    art_item_id: Option<Uuid>,
}

/// A Latest row as fetched: an item plus the library it is in.
#[derive(Debug, FromRow)]
struct LatestRow {
    #[sqlx(flatten)]
    item: ItemDto,
    library_name: String,
    library_kind: String,
}

/// One per-library Latest rail (UI8).
#[derive(Debug, Serialize)]
struct LatestRailDto {
    library_id: Uuid,
    library_name: String,
    library_kind: String,
    items: Vec<ItemDto>,
}

/// Items in a Latest rail, per library.
const LATEST_PER_LIBRARY: i64 = 16;

/// Fold rows already ordered by library, then recency, into one
/// rail per library, keeping that order. Libraries with nothing
/// in them have no rows, so they get no rail.
fn group_latest(rows: Vec<LatestRow>) -> Vec<LatestRailDto> {
    let mut rails: Vec<LatestRailDto> = Vec::new();
    for row in rows {
        match rails.last_mut() {
            Some(rail) if rail.library_id == row.item.library_id => rail.items.push(row.item),
            _ => rails.push(LatestRailDto {
                library_id: row.item.library_id,
                library_name: row.library_name,
                library_kind: row.library_kind,
                items: vec![row.item],
            }),
        }
    }
    rails
}

#[derive(Debug, Serialize)]
struct HomeDto {
    continue_watching: Vec<ContinueDto>,
    recently_added: Vec<ItemDto>,
    next_up: Vec<NextUpDto>,
    libraries: Vec<LibraryTileDto>,
    latest: Vec<LatestRailDto>,
}

async fn home(State(state): State<AppState>, user: AuthUser) -> Result<Json<HomeDto>, AppError> {
    let Some(profile_id) = user.active_profile_id else {
        return Err(AppError::BadRequest("select a profile first".into()));
    };
    let continue_watching = sqlx::query_as::<_, ContinueDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                sr.title AS series_title,
                (SELECT c.id FROM media_items c
                  WHERE c.id IN (sr.id, i.id)
                    AND EXISTS (SELECT 1 FROM images im
                                 WHERE im.item_id = c.id AND im.kind = 'poster'
                                   AND im.path <> '' AND im.path NOT LIKE 'pending:%')
                  ORDER BY (c.id = sr.id) DESC LIMIT 1) AS poster_item_id,
                (SELECT 'items/' || im.item_id || '/artwork/' || im.kind || '?v=w780' FROM images im
                  WHERE im.item_id IN (i.id, sr.id) AND im.kind IN ('still', 'backdrop')
                    AND im.path <> '' AND im.path NOT LIKE 'pending:%'
                  ORDER BY (im.item_id = i.id) DESC, im.kind DESC LIMIT 1) AS wide_artwork,
                i.created_at, i.updated_at, u.position_ms, u.duration_ms
         FROM continue_watching u
         JOIN media_items i ON i.id = u.item_id
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
           AND parlour_rating_allows(a.max_rating, i.id)
         LEFT JOIN media_items se ON se.id = i.parent_id AND i.kind = 'episode'
         LEFT JOIN media_items sr ON sr.id = se.parent_id
         WHERE u.profile_id = $1
         ORDER BY u.last_played_at DESC NULLS LAST, u.updated_at DESC
         LIMIT 24",
    )
    .bind(profile_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    let recently_added = sqlx::query_as::<_, ItemDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                i.created_at, i.updated_at
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE i.parent_id IS NULL AND i.kind <> 'album'
         ORDER BY i.created_at DESC
         LIMIT 24",
    )
    .bind(profile_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    // P7 Next Up: for each series with a played episode, the first one
    // with a file after the furthest played; the series watched last
    // comes first. Specials have no place in the running order. An episode
    // in Continue Watching isn't repeated, unless that row is hidden (D185).
    let next_up = sqlx::query_as::<_, NextUpDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                sr.title AS series_title,
                (SELECT c.id FROM media_items c
                  WHERE c.id IN (sr.id, i.id)
                    AND EXISTS (SELECT 1 FROM images im
                                 WHERE im.item_id = c.id AND im.kind = 'poster'
                                   AND im.path <> '' AND im.path NOT LIKE 'pending:%')
                  ORDER BY (c.id = sr.id) DESC LIMIT 1) AS poster_item_id,
                i.created_at, i.updated_at
         FROM (
           SELECT sn.parent_id AS series_id, max(u.last_played_at) AS watched_at,
                  max(ARRAY[e.season_number, COALESCE(e.episode_number_end, e.episode_number)]) AS furthest
           FROM user_data u
           JOIN media_items e ON e.id = u.item_id AND e.kind = 'episode'
           JOIN media_items sn ON sn.id = e.parent_id
           WHERE u.profile_id = $1 AND u.played
             AND e.season_number IS NOT NULL AND e.episode_number IS NOT NULL
           GROUP BY sn.parent_id
         ) w
         JOIN media_items sr ON sr.id = w.series_id
         CROSS JOIN LATERAL (
           SELECT n.* FROM media_items se
           JOIN media_items n ON n.parent_id = se.id AND n.kind = 'episode' AND n.available
           JOIN library_access a ON a.library_id = n.library_id AND a.profile_id = $1
             AND parlour_rating_allows(a.max_rating, n.id)
           WHERE se.parent_id = w.series_id
             AND n.season_number > 0 AND n.episode_number IS NOT NULL
             AND ARRAY[n.season_number, n.episode_number] > w.furthest
           ORDER BY n.season_number, n.episode_number, n.id
           LIMIT 1
         ) i
         WHERE i.id <> ALL($2)
            OR (SELECT 'continue_watching' = ANY(home_rails_hidden) FROM profiles WHERE id = $1)
         ORDER BY w.watched_at DESC NULLS LAST, sr.sort_title, i.id
         LIMIT 12",
    )
    .bind(profile_id)
    .bind(continue_watching.iter().map(|c| c.item.id).collect::<Vec<_>>())
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    // UI8 library tile row: every library the profile can see, in
    // the same order as the sidebar.
    let libraries = sqlx::query_as::<_, LibraryTileDto>(
        "SELECT l.id, l.name, l.kind,
                CASE WHEN l.kind = 'podcasts' THEN
                    (SELECT count(*) FROM podcasts pc JOIN profiles pr ON pr.id = $1
                     WHERE pc.library_id = l.id AND (NOT pc.explicit OR pr.allow_explicit))
                WHEN l.kind IN ('livetv', 'radio') THEN
                    (SELECT count(*) FROM livetv_channels c WHERE c.library_id = l.id AND NOT c.hidden)
                ELSE
                    (SELECT count(*) FROM media_items i
                     WHERE i.library_id = l.id AND i.parent_id IS NULL
                       AND parlour_rating_allows(a.max_rating, i.id))
                END AS item_count,
                (SELECT i.id FROM media_items i
                 WHERE i.library_id = l.id AND i.parent_id IS NULL
                   AND parlour_rating_allows(a.max_rating, i.id)
                   AND EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id
                               AND im.kind = 'backdrop' AND im.path <> ''
                               AND im.path NOT LIKE 'pending:%')
                 ORDER BY i.created_at DESC, i.id
                 LIMIT 1) AS art_item_id
         FROM libraries l
         JOIN library_access a ON a.library_id = l.id AND a.profile_id = $1
         ORDER BY l.name",
    )
    .bind(profile_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    // UI8 Latest rails: per library, top-level items by their most
    // recent arrival — a series counts as new when any of its
    // seasons or episodes was added, not only when the series row
    // itself was first created.
    let latest_rows = sqlx::query_as::<_, LatestRow>(
        "SELECT r.id, r.library_id, r.parent_id, r.kind, r.title, r.sort_title,
                r.year, r.season_number, r.episode_number, r.episode_number_end, r.aired_on, r.overview, r.content_rating,
                r.available, r.genres, r.vote_average, r.metadata_status, r.metadata_provider,
                r.has_poster, r.created_at, r.updated_at, r.library_name, r.library_kind
         FROM (
           SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                  i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                  i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                  EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                          AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                  i.created_at, i.updated_at,
                  l.name AS library_name, l.kind AS library_kind,
                  ROW_NUMBER() OVER (
                    PARTITION BY i.library_id
                    ORDER BY GREATEST(i.created_at, COALESCE(d.newest, i.created_at)) DESC, i.id
                  ) AS rn
           FROM media_items i
           JOIN libraries l ON l.id = i.library_id
           JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
           AND parlour_rating_allows(a.max_rating, i.id)
           LEFT JOIN LATERAL (
             SELECT max(GREATEST(c.created_at, COALESCE(gc.created_at, c.created_at))) AS newest
             FROM media_items c
             LEFT JOIN media_items gc ON gc.parent_id = c.id
             WHERE c.parent_id = i.id AND c.kind <> 'extra'
           ) d ON true
           WHERE i.parent_id IS NULL AND i.kind <> 'album'
         ) r
         WHERE r.rn <= $2
         ORDER BY r.library_name, r.library_id, r.rn",
    )
    .bind(profile_id)
    .bind(LATEST_PER_LIBRARY)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    let latest = group_latest(latest_rows);

    Ok(Json(HomeDto {
        continue_watching,
        recently_added,
        next_up,
        libraries,
        latest,
    }))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

#[derive(Debug, Serialize, FromRow)]
struct PersonHit {
    id: Uuid,
    name: String,
    #[sqlx(skip)]
    items: Vec<ItemDto>,
}

/// Review L11 (D114): a podcast show, as a search result.
#[derive(Debug, Serialize, FromRow)]
struct PodcastHit {
    id: Uuid,
    title: String,
    author: Option<String>,
    #[serde(skip)]
    image_path: Option<String>,
    /// Parlour's cached artwork (POD6), `null` when none is cached.
    #[sqlx(skip)]
    artwork_url: Option<String>,
}

/// Review L11 (D114): a Live TV channel or radio station, as a search
/// result. Both are channels (LTV1); the library's kind tells them
/// apart.
#[derive(Debug, Serialize, FromRow)]
struct ChannelHit {
    #[serde(skip)]
    kind: String,
    id: Uuid,
    library_id: Uuid,
    number: Option<String>,
    name: String,
    #[serde(skip)]
    logo_path: Option<String>,
    #[sqlx(skip)]
    logo_url: Option<String>,
}

#[derive(Debug, Serialize, Default)]
struct SearchDto {
    items: Vec<ItemDto>,
    people: Vec<PersonHit>,
    /// Review L11 (D114): TV episodes by their own title, each with its
    /// show's title and poster as Next Up has them.
    episodes: Vec<NextUpDto>,
    podcasts: Vec<PodcastHit>,
    channels: Vec<ChannelHit>,
    stations: Vec<ChannelHit>,
    /// D147. The lists above and Home leave music out: an app from before
    /// it can't open an album.
    music: crate::music::MusicHits,
}

async fn search(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<SearchQuery>,
) -> Result<Json<SearchDto>, AppError> {
    let Some(profile_id) = user.active_profile_id else {
        return Err(AppError::BadRequest("select a profile first".into()));
    };
    let query = q.q.trim().to_string();
    if query.len() < 2 {
        return Ok(Json(SearchDto::default()));
    }
    let like = format!("%{query}%");
    let items = sqlx::query_as::<_, ItemDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                i.created_at, i.updated_at
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE i.parent_id IS NULL AND i.kind <> 'album'
           AND (to_tsvector('english', i.title) @@ plainto_tsquery('english', $2)
                OR i.title ILIKE $3
                -- \"James Bond\" is in few of its films' own titles (D187).
                OR EXISTS (SELECT 1 FROM film_collection_items f
                           JOIN film_collections c ON c.tmdb_id = f.collection_id
                           WHERE f.item_id = i.id
                             AND regexp_replace(c.name, ' Collection$', '') ILIKE $3))
         ORDER BY i.sort_title
         LIMIT 60",
    )
    .bind(profile_id)
    .bind(&query)
    .bind(&like)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    // Only who is in something this profile may open (R25-32); the lists
    // below say in what.
    let mut people = sqlx::query_as::<_, PersonHit>(
        "SELECT p.id, p.name FROM people p
         WHERE p.name ILIKE $1
           AND EXISTS (SELECT 1 FROM item_people ip
                       JOIN media_items i ON i.id = ip.item_id
                       JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
                         AND parlour_rating_allows(a.max_rating, i.id)
                       WHERE ip.person_id = p.id AND i.parent_id IS NULL AND i.kind <> 'album')
         ORDER BY p.name LIMIT 20",
    )
    .bind(&like)
    .bind(profile_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    for person in &mut people {
        person.items = sqlx::query_as::<_, ItemDto>(
            "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                i.created_at, i.updated_at
             FROM media_items i
             JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
           AND parlour_rating_allows(a.max_rating, i.id)
             WHERE i.id IN (SELECT item_id FROM item_people WHERE person_id = $2)
               AND i.parent_id IS NULL AND i.kind <> 'album'
             ORDER BY i.sort_title
             LIMIT 24",
        )
        .bind(profile_id)
        .bind(person.id)
        .fetch_all(&state.pool)
        .await
        .map_err(AppError::from)?;
    }

    let episodes = sqlx::query_as::<_, NextUpDto>(
        "SELECT i.id, i.library_id, i.parent_id, i.kind, i.title, i.sort_title,
                i.year, i.season_number, i.episode_number, i.episode_number_end, i.aired_on, i.overview, i.content_rating,
                i.available, i.genres, i.vote_average, i.metadata_status, i.metadata_provider,
                EXISTS (SELECT 1 FROM images im WHERE im.item_id = i.id AND im.kind = 'poster'
                        AND im.path <> '' AND im.path NOT LIKE 'pending:%') AS has_poster,
                sr.title AS series_title,
                (SELECT c.id FROM media_items c
                  WHERE c.id IN (sr.id, i.id)
                    AND EXISTS (SELECT 1 FROM images im
                                 WHERE im.item_id = c.id AND im.kind = 'poster'
                                   AND im.path <> '' AND im.path NOT LIKE 'pending:%')
                  ORDER BY (c.id = sr.id) DESC LIMIT 1) AS poster_item_id,
                i.created_at, i.updated_at
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
           AND parlour_rating_allows(a.max_rating, i.id)
         LEFT JOIN media_items se ON se.id = i.parent_id
         LEFT JOIN media_items sr ON sr.id = se.parent_id
         WHERE i.kind = 'episode'
           AND (to_tsvector('english', i.title) @@ plainto_tsquery('english', $2)
                OR i.title ILIKE $3)
         ORDER BY sr.sort_title, i.season_number, i.episode_number, i.id
         LIMIT 30",
    )
    .bind(profile_id)
    .bind(&query)
    .bind(&like)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;

    // POD1's grant and D41's explicit flag, as the podcast list has them.
    let mut podcasts = sqlx::query_as::<_, PodcastHit>(
        "SELECT p.id, p.title, p.author, p.image_path
         FROM podcasts p
         JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
         JOIN profiles pr ON pr.id = $1
         WHERE (NOT p.explicit OR pr.allow_explicit)
           AND (p.title ILIKE $2 OR p.author ILIKE $2)
         ORDER BY p.sort_title, p.id
         LIMIT 20",
    )
    .bind(profile_id)
    .bind(&like)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    for p in &mut podcasts {
        p.artwork_url =
            parlour_catalog::podcast_artwork::artwork_route(p.id, p.image_path.as_deref());
    }

    // LTV6's rule, as the channel and station lists have it: a grant to
    // the library and the channel not hidden, or an admin.
    let mut found = sqlx::query_as::<_, ChannelHit>(
        "SELECT l.kind, c.id, c.library_id, c.number, c.name, c.logo_path
         FROM livetv_channels c
         JOIN libraries l ON l.id = c.library_id AND l.kind IN ('livetv', 'radio')
         WHERE c.name ILIKE $3
           AND ($2 OR (NOT c.hidden AND EXISTS (
                SELECT 1 FROM library_access a
                WHERE a.library_id = c.library_id AND a.profile_id = $1)))
         ORDER BY c.name, c.id
         LIMIT 40",
    )
    .bind(profile_id)
    .bind(user.is_admin)
    .bind(&like)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    for c in &mut found {
        c.logo_url = parlour_catalog::livetv_channels::logo_route(c.id, c.logo_path.as_deref());
    }
    let (stations, channels) = found.into_iter().partition(|c| c.kind == "radio");

    let music = crate::music::search(&state, &user, profile_id, &query).await?;

    Ok(Json(SearchDto {
        music,
        items,
        people,
        episodes,
        podcasts,
        channels,
        stations,
    }))
}

/// Recent searches kept per profile (UI9).
const RECENT_SEARCHES_KEPT: i64 = 10;
/// Longest query worth remembering, in characters.
const RECENT_QUERY_MAX_CHARS: usize = 200;

/// Trim a query for the recent list; reject what search itself
/// would not run (under 2 characters) and anything absurdly long.
fn recent_query(raw: &str) -> Result<String, AppError> {
    let query = raw.trim();
    let chars = query.chars().count();
    if chars < 2 {
        return Err(AppError::BadRequest(
            "a search needs at least 2 characters".into(),
        ));
    }
    if chars > RECENT_QUERY_MAX_CHARS {
        return Err(AppError::BadRequest(format!(
            "a search can be at most {RECENT_QUERY_MAX_CHARS} characters"
        )));
    }
    Ok(query.to_string())
}

#[derive(Debug, Serialize, FromRow)]
struct RecentSearchDto {
    id: Uuid,
    query: String,
    searched_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Deserialize)]
struct RecentSearchBody {
    query: String,
}

fn require_profile(user: &AuthUser) -> Result<Uuid, AppError> {
    user.active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))
}

async fn fetch_recent(
    state: &AppState,
    profile_id: Uuid,
) -> Result<Vec<RecentSearchDto>, AppError> {
    sqlx::query_as::<_, RecentSearchDto>(
        "SELECT id, query, searched_at FROM recent_searches
         WHERE profile_id = $1
         ORDER BY searched_at DESC, id
         LIMIT $2",
    )
    .bind(profile_id)
    .bind(RECENT_SEARCHES_KEPT)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)
}

async fn list_recent(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<RecentSearchDto>>, AppError> {
    let profile_id = require_profile(&user)?;
    Ok(Json(fetch_recent(&state, profile_id).await?))
}

/// Record a committed search and return the updated list.
async fn add_recent(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<RecentSearchBody>,
) -> Result<Json<Vec<RecentSearchDto>>, AppError> {
    let profile_id = require_profile(&user)?;
    let query = recent_query(&body.query)?;
    let mut tx = state.pool.begin().await.map_err(AppError::from)?;
    sqlx::query(
        "INSERT INTO recent_searches (profile_id, query) VALUES ($1, $2)
         ON CONFLICT (profile_id, lower(query))
         DO UPDATE SET query = EXCLUDED.query, searched_at = now()",
    )
    .bind(profile_id)
    .bind(&query)
    .execute(&mut *tx)
    .await
    .map_err(AppError::from)?;
    sqlx::query(
        "DELETE FROM recent_searches
         WHERE profile_id = $1
           AND id NOT IN (SELECT id FROM recent_searches WHERE profile_id = $1
                          ORDER BY searched_at DESC, id LIMIT $2)",
    )
    .bind(profile_id)
    .bind(RECENT_SEARCHES_KEPT)
    .execute(&mut *tx)
    .await
    .map_err(AppError::from)?;
    tx.commit().await.map_err(AppError::from)?;
    Ok(Json(fetch_recent(&state, profile_id).await?))
}

async fn clear_recent(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<StatusCode, AppError> {
    let profile_id = require_profile(&user)?;
    sqlx::query("DELETE FROM recent_searches WHERE profile_id = $1")
        .bind(profile_id)
        .execute(&state.pool)
        .await
        .map_err(AppError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn forget_recent(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let profile_id = require_profile(&user)?;
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("no such search".into()))?;
    // Scoped to the active profile: another profile's entry is
    // indistinguishable from a missing one.
    let done = sqlx::query("DELETE FROM recent_searches WHERE id = $1 AND profile_id = $2")
        .bind(id)
        .bind(profile_id)
        .execute(&state.pool)
        .await
        .map_err(AppError::from)?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("no such search".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, FromRow)]
struct Pick {
    #[sqlx(default)]
    impression: Uuid,
    #[serde(skip)]
    rail: String,
    #[serde(skip)]
    seed_id: Option<Uuid>,
    #[serde(skip)]
    seed: Option<String>,
    shared_genres: Vec<String>,
    shared_people: Vec<String>,
    #[serde(flatten)]
    #[sqlx(flatten)]
    item: ItemDto,
}

#[derive(Serialize)]
struct RecommendationRow {
    kind: String,
    seed_id: Option<Uuid>,
    seed: Option<String>,
    items: Vec<Pick>,
}

#[derive(Deserialize)]
struct RecommendationsQuery {
    seed: Option<Uuid>,
}

async fn recommendations(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<RecommendationsQuery>,
) -> Result<Json<Vec<RecommendationRow>>, AppError> {
    let profile = user
        .active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))?;
    let mut picks = sqlx::query_as::<_, Pick>(include_str!("recommendations.sql"))
        .bind(profile)
        .bind(query.seed)
        .fetch_all(&state.pool)
        .await?;
    for pick in &mut picks {
        pick.impression = Uuid::new_v4();
    }
    if !picks.is_empty() {
        sqlx::query("INSERT INTO rec_impressions(profile_id,id,item_id,rail) SELECT $1,* FROM unnest($2::uuid[],$3::uuid[],$4::text[])")
            .bind(profile).bind(picks.iter().map(|p|p.impression).collect::<Vec<_>>())
            .bind(picks.iter().map(|p|p.item.id).collect::<Vec<_>>())
            .bind(picks.iter().map(|p|p.rail.as_str()).collect::<Vec<_>>()).execute(&state.pool).await?;
    }
    let mut rows: Vec<RecommendationRow> = Vec::new();
    for pick in picks {
        if let Some(row) = rows
            .last_mut()
            .filter(|r| r.kind == pick.rail && r.seed_id == pick.seed_id)
        {
            row.items.push(pick);
        } else {
            rows.push(RecommendationRow {
                kind: pick.rail.clone(),
                seed_id: pick.seed_id,
                seed: pick.seed.clone(),
                items: vec![pick],
            });
        }
    }
    Ok(Json(rows))
}

#[derive(Serialize, FromRow)]
struct GenrePick {
    genre: String,
    selected: bool,
}

async fn genres(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<GenrePick>>, AppError> {
    let profile = user
        .active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))?;
    Ok(Json(
        sqlx::query_as(
            "SELECT DISTINCT genre,coalesce(genre=ANY(g.genres),false) AS selected
        FROM recommendation_titles($1) i CROSS JOIN LATERAL unnest(i.genres) genre
        LEFT JOIN genre_picks g ON g.profile_id=$1 ORDER BY genre",
        )
        .bind(profile)
        .fetch_all(&state.pool)
        .await?,
    ))
}

async fn choose_genres(
    State(state): State<AppState>,
    user: AuthUser,
    Json(picks): Json<Vec<String>>,
) -> Result<StatusCode, AppError> {
    let profile = user
        .active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))?;
    if picks.len() > 5 {
        return Err(AppError::BadRequest("choose up to five genres".into()));
    }
    let result = sqlx::query(
        "INSERT INTO genre_picks(profile_id,genres) SELECT $1,$2::text[]
        WHERE $2::text[] <@ ARRAY(SELECT unnest(genres) FROM recommendation_titles($1))
        ON CONFLICT(profile_id) DO UPDATE SET genres=excluded.genres",
    )
    .bind(profile)
    .bind(picks)
    .execute(&state.pool)
    .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::BadRequest(
            "choose genres from your library".into(),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Feedback {
    signal: String,
}

async fn feedback(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<std::collections::HashMap<Uuid, String>>, AppError> {
    let profile = user
        .active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))?;
    let rows=sqlx::query_as::<_,(Uuid,String)>("SELECT f.item_id,f.signal FROM profile_feedback f
        JOIN media_items i ON i.id=f.item_id JOIN library_access a ON a.library_id=i.library_id AND a.profile_id=f.profile_id
        WHERE f.profile_id=$1 AND parlour_rating_allows(a.max_rating,i.id)")
        .bind(profile).fetch_all(&state.pool).await?;
    Ok(Json(rows.into_iter().collect()))
}

async fn set_feedback(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<Feedback>,
) -> Result<StatusCode, AppError> {
    if !matches!(body.signal.as_str(), "up" | "down" | "not_interested") {
        return Err(AppError::BadRequest("unknown feedback signal".into()));
    }
    save_feedback(&state, user, id, Some(body.signal)).await
}

async fn clear_feedback(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    save_feedback(&state, user, id, None).await
}

async fn save_feedback(
    state: &AppState,
    user: AuthUser,
    id: Uuid,
    signal: Option<String>,
) -> Result<StatusCode, AppError> {
    let profile = user
        .active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))?;
    let allowed:bool=sqlx::query_scalar("WITH target AS (
        SELECT i.id FROM media_items i JOIN library_access a ON a.library_id=i.library_id AND a.profile_id=$1
        WHERE i.id=$2 AND i.kind IN ('movie','series') AND parlour_rating_allows(a.max_rating,i.id)
    ), cleared AS (
        DELETE FROM profile_feedback WHERE profile_id=$1 AND item_id IN (SELECT id FROM target) AND $3::text IS NULL
    ), saved AS (
        INSERT INTO profile_feedback(profile_id,item_id,signal) SELECT $1,id,$3 FROM target WHERE $3 IS NOT NULL
        ON CONFLICT(profile_id,item_id) DO UPDATE SET signal=excluded.signal,created_at=now()
        WHERE profile_feedback.signal IS DISTINCT FROM excluded.signal
    ) SELECT EXISTS(SELECT FROM target)")
        .bind(profile).bind(id).bind(signal).fetch_one(&state.pool).await?;
    if !allowed {
        return Err(AppError::NotFound("no such item".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn opened(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    sqlx::query("UPDATE rec_impressions SET opened_at=now() WHERE id=$1 AND profile_id=$2 AND opened_at IS NULL AND served_at>now()-interval '30 days'")
        .bind(id).bind(user.active_profile_id).execute(&state.pool).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, FromRow)]
struct RailStats {
    rail: String,
    served: i64,
    opens: i64,
    plays: i64,
}

async fn metrics(
    State(state): State<AppState>,
    _: crate::auth::AdminUser,
) -> Result<Json<Vec<RailStats>>, AppError> {
    Ok(Json(sqlx::query_as("SELECT rail,count(*) served,count(opened_at) opens,count(*) FILTER(WHERE played) plays FROM rec_impressions WHERE served_at>now()-interval '30 days' GROUP BY rail ORDER BY rail").fetch_all(&state.pool).await?))
}

async fn evaluate(
    State(state): State<AppState>,
    _: crate::auth::AdminUser,
) -> Result<Json<Vec<(f64, i64, i64)>>, AppError> {
    Ok(Json(
        parlour_catalog::recommendations::evaluate(&state.pool).await?,
    ))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/recommendations/{id}/open",
            axum::routing::post(opened),
        )
        .route("/api/v1/admin/recommendations", get(metrics).post(evaluate))
        .route("/api/v1/feedback", get(feedback))
        .route(
            "/api/v1/items/{id}/feedback",
            axum::routing::put(set_feedback).delete(clear_feedback),
        )
        .route(
            "/api/v1/recommendations/genres",
            get(genres).put(choose_genres),
        )
        .route("/api/v1/recommendations", get(recommendations))
        .route("/api/v1/home", get(home))
        .route("/api/v1/items/{id}/next-episodes", get(next_episodes))
        .route("/api/v1/search", get(search))
        .route(
            "/api/v1/search/recent",
            get(list_recent).post(add_recent).delete(clear_recent),
        )
        .route("/api/v1/search/recent/{id}", delete(forget_recent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn row(library: Uuid, name: &str, title: &str) -> LatestRow {
        LatestRow {
            item: ItemDto {
                id: Uuid::new_v4(),
                library_id: library,
                parent_id: None,
                kind: "movie".into(),
                title: title.into(),
                sort_title: title.into(),
                year: None,
                season_number: None,
                episode_number: None,
                episode_number_end: None,
                aired_on: None,
                overview: None,
                content_rating: None,
                genres: Vec::new(),
                vote_average: None,
                metadata_status: "matched".into(),
                metadata_provider: None,
                has_poster: false,
                available: true,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            },
            library_name: name.into(),
            library_kind: "movies".into(),
        }
    }

    #[test]
    fn latest_rows_fold_into_one_rail_per_library_in_order() {
        let films = Uuid::new_v4();
        let shows = Uuid::new_v4();
        let rails = group_latest(vec![
            row(films, "Films", "B"),
            row(films, "Films", "A"),
            row(shows, "Shows", "C"),
        ]);
        assert_eq!(rails.len(), 2);
        assert_eq!(rails[0].library_id, films);
        assert_eq!(rails[0].library_name, "Films");
        let titles: Vec<&str> = rails[0].items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["B", "A"]);
        assert_eq!(rails[1].library_id, shows);
        assert_eq!(rails[1].items.len(), 1);
    }

    #[test]
    fn no_rows_means_no_rails() {
        assert!(group_latest(Vec::new()).is_empty());
    }

    #[test]
    fn recent_query_is_trimmed_and_bounded() {
        assert_eq!(recent_query("  dune  ").unwrap(), "dune");
        assert!(recent_query(" a ").is_err());
        assert!(recent_query("   ").is_err());
        // Counted in characters, not bytes: two accented letters pass.
        assert_eq!(recent_query("été").unwrap(), "été");
        assert!(recent_query("é").is_err());
        assert!(recent_query(&"x".repeat(RECENT_QUERY_MAX_CHARS)).is_ok());
        assert!(recent_query(&"x".repeat(RECENT_QUERY_MAX_CHARS + 1)).is_err());
    }
}

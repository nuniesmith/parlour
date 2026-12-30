//! A film and its sequels (D187): TMDB's collections, with the films in
//! them that this profile may open. A single one is no collection, so that a
//! name never tells what else the server has.
//!
//! - `GET /api/v1/film-collections/{id}` — its films, in the order they came
//!   out. `{id}` is TMDB's number.
//! - `GET /api/v1/film-collections/{id}/artwork` — its poster, kept from the
//!   first time someone looks at it, as someone's picture is (D186).
//!
//! A library's collections come with its filters, and a film's with the film.

use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use parlour_db::PgPool;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::audiobooks::active_profile;
use crate::auth::AuthUser;
use crate::catalog::{listed, ListedDto};
use crate::error::AppError;
use crate::http::AppState;

#[derive(Debug, Serialize, FromRow)]
pub(crate) struct FilmCollectionDto {
    id: i64,
    name: String,
    /// Its poster, or that of its first film with one, as a path under
    /// `/api/v1/`.
    picture: Option<String>,
    film_count: i64,
    /// Left out of a library's list. A film's page has the others.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    items: Vec<ListedDto>,
    #[serde(skip)]
    poster_url: Option<String>,
    #[serde(skip)]
    films: Vec<Uuid>,
}

/// `$1` profile, `$2` a library with one of its films or NULL, `$3` a
/// collection or NULL. Two copies of one film are no collection either.
const COLLECTIONS_SQL: &str = "
    SELECT c.tmdb_id AS id, c.name, count(*) AS film_count, c.poster_url,
           CASE WHEN c.poster_url IS NOT NULL THEN 'film-collections/' || c.tmdb_id || '/artwork'
                ELSE (array_agg('items/' || i.id || '/artwork/poster?v=w300'
                                ORDER BY f.released_on, i.year, i.sort_title, i.id)
                      FILTER (WHERE EXISTS (SELECT 1 FROM images im
                          WHERE im.item_id = i.id AND im.kind = 'poster'
                            AND im.path <> '' AND im.path NOT LIKE 'pending:%')))[1]
           END AS picture,
           array_agg(i.id ORDER BY f.released_on, i.year, i.sort_title, i.id) AS films
    FROM film_collections c
    JOIN film_collection_items f ON f.collection_id = c.tmdb_id
    JOIN media_items i ON i.id = f.item_id
    JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
      AND parlour_rating_allows(a.max_rating, i.id)
    WHERE $3::bigint IS NULL OR c.tmdb_id = $3
    GROUP BY c.tmdb_id
    HAVING count(DISTINCT i.tmdb_id) > 1 AND ($2::uuid IS NULL OR bool_or(i.library_id = $2))
    ORDER BY lower(c.name), c.tmdb_id";

/// Those with a film in this library, by name.
pub(crate) async fn of_library(
    pool: &PgPool,
    profile_id: Uuid,
    library_id: Uuid,
) -> Result<Vec<FilmCollectionDto>, sqlx::Error> {
    sqlx::query_as(COLLECTIONS_SQL)
        .bind(profile_id)
        .bind(library_id)
        .bind(None::<i64>)
        .fetch_all(pool)
        .await
}

async fn summary(
    pool: &PgPool,
    profile_id: Uuid,
    id: i64,
) -> Result<Option<FilmCollectionDto>, sqlx::Error> {
    sqlx::query_as(COLLECTIONS_SQL)
        .bind(profile_id)
        .bind(None::<Uuid>)
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// The one this film is in, with its other films.
pub(crate) async fn of_film(
    pool: &PgPool,
    profile_id: Uuid,
    item_id: Uuid,
) -> Result<Option<FilmCollectionDto>, sqlx::Error> {
    let id: Option<i64> =
        sqlx::query_scalar("SELECT collection_id FROM film_collection_items WHERE item_id = $1")
            .bind(item_id)
            .fetch_optional(pool)
            .await?;
    let Some(id) = id else { return Ok(None) };
    let Some(mut found) = summary(pool, profile_id, id).await? else {
        return Ok(None);
    };
    found.films.retain(|film| *film != item_id);
    found.items = listed(pool, profile_id, &found.films).await?;
    Ok(Some(found))
}

fn none() -> AppError {
    AppError::NotFound("no such collection".into())
}

async fn get_collection(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<FilmCollectionDto>, AppError> {
    let profile_id = active_profile(&user)?;
    let found = summary(&state.pool, profile_id, id).await?;
    let mut found = found.ok_or_else(none)?;
    found.items = listed(&state.pool, profile_id, &found.films).await?;
    Ok(Json(found))
}

async fn artwork(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Response, AppError> {
    let found = summary(&state.pool, active_profile(&user)?, id).await?;
    let address = found.ok_or_else(none)?.poster_url;
    let dir = state.metadata.artwork_dir.join("collections");
    crate::livetv_viewer::picture(&state.metadata.picture_http, &dir, address).await
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/film-collections/{id}", get(get_collection))
        .route("/api/v1/film-collections/{id}/artwork", get(artwork))
}

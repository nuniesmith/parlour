//! Someone's page (D186): their picture, and the titles they are in that
//! this profile may open. Someone in none of those is a 404, as search
//! leaves them out (R25-32).
//!
//! - `GET /api/v1/people/{id}` — their films, shows and books, newest first.
//! - `GET /api/v1/people/{id}/artwork` — their picture. TMDB's is kept in
//!   the artwork folder from the first time someone looks at it, as a
//!   programme's icon is.

use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::catalog::ListedDto;
use crate::error::AppError;
use crate::http::AppState;

#[derive(Serialize)]
struct PersonDto {
    id: Uuid,
    name: String,
    /// Their picture, as a path under `/api/v1/`.
    photo: Option<String>,
    items: Vec<ListedDto>,
}

fn nobody() -> AppError {
    AppError::NotFound("no such person".into())
}

fn asked(user: &AuthUser, id: &str) -> Result<(Uuid, Uuid), AppError> {
    let profile_id = user
        .active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))?;
    Ok((id.parse().map_err(|_| nobody())?, profile_id))
}

async fn get_person(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<PersonDto>, AppError> {
    let (id, profile_id) = asked(&user, &id)?;
    let items = sqlx::query_as::<_, ListedDto>(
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
                w.unwatched AS unwatched_episodes, NULL::bigint AS duration_ms, NULL::text AS wide_artwork
         FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         LEFT JOIN user_data u ON u.profile_id = $2 AND u.item_id = i.id
         CROSS JOIN LATERAL (SELECT CASE WHEN i.kind = 'series'
                                    THEN parlour_unwatched(i.id, $2) END AS unwatched) w
         WHERE i.id IN (SELECT item_id FROM item_people WHERE person_id = $1)
           AND i.parent_id IS NULL AND i.kind <> 'album'
         ORDER BY i.year DESC NULLS LAST, i.sort_title, i.id",
    )
    .bind(id)
    .bind(profile_id)
    .fetch_all(&state.pool)
    .await?;
    if items.is_empty() {
        return Err(nobody());
    }
    let (name, photo) = sqlx::query_as(
        "SELECT name, CASE WHEN photo_url IS NOT NULL THEN 'people/' || id || '/artwork' END
         FROM people WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(PersonDto {
        id,
        name,
        photo,
        items,
    }))
}

async fn person_artwork(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let (id, profile_id) = asked(&user, &id)?;
    let address: Option<String> = sqlx::query_scalar(
        "SELECT p.photo_url FROM people p
         WHERE p.id = $1
           AND EXISTS (SELECT 1 FROM item_people ip
                       JOIN media_items i ON i.id = ip.item_id
                       JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
                         AND parlour_rating_allows(a.max_rating, i.id)
                       WHERE ip.person_id = p.id AND i.parent_id IS NULL AND i.kind <> 'album')",
    )
    .bind(id)
    .bind(profile_id)
    .fetch_optional(&state.pool)
    .await?
    .flatten();
    let dir = state.metadata.artwork_dir.join("people");
    crate::livetv_viewer::picture(&state.metadata.picture_http, &dir, address).await
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/people/{id}", get(get_person))
        .route("/api/v1/people/{id}/artwork", get(person_artwork))
}

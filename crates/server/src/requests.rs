//! Request intake and moderation. One season is one independently retryable unit.
use crate::{
    auth::{AdminUser, AuthUser},
    error::AppError,
    http::AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use parlour_metadata::{tmdb::TmdbClient, MediaKind, MetadataProvider};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;
mod books;
#[cfg(feature = "discord")]
pub mod discord;
mod dispatch;
mod events;
pub fn spawn(pool: parlour_db::PgPool) {
    dispatch::spawn(pool.clone());
    books::spawn(pool);
}

fn invalid() -> AppError {
    AppError::BadRequest("Check the title, seasons and request limits.".into())
}
fn provider() -> AppError {
    AppError::Upstream("Could not load title information from TMDB.".into())
}

struct Requester {
    user_id: Uuid,
    profile: Uuid,
}

fn viewer(user: &AuthUser) -> Result<Requester, AppError> {
    Ok(Requester {
        user_id: user.user_id,
        profile: user.active_profile_id.ok_or_else(invalid)?,
    })
}

async fn access(
    s: &AppState,
    profile: Uuid,
    kind: &str,
) -> Result<(MediaKind, TmdbClient), AppError> {
    let (media, library) = match kind {
        "movie" => (MediaKind::Movie, "movies"),
        "series" => (MediaKind::Show, "shows"),
        _ => return Err(invalid()),
    };
    // External search results have no reliable local rating. Fail closed for capped profiles.
    let allowed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM library_access a JOIN libraries l ON l.id=a.library_id WHERE a.profile_id=$1 AND l.kind=$2 AND a.max_rating IS NULL)").bind(profile).bind(library).fetch_one(&s.pool).await?;
    if !allowed {
        return Err(AppError::NotFound(
            "Requests require an unrestricted library of this type.".into(),
        ));
    }
    Ok((
        media,
        s.metadata
            .tmdb()
            .ok_or_else(|| AppError::Unavailable("Configure TMDB to search for titles.".into()))?,
    ))
}
#[derive(Deserialize)]
struct Search {
    kind: String,
    q: String,
}
async fn search(
    State(s): State<AppState>,
    user: AuthUser,
    Query(q): Query<Search>,
) -> Result<Json<Value>, AppError> {
    let profile = viewer(&user)?.profile;
    let (kind, client) = access(&s, profile, &q.kind).await?;
    if q.q.trim().is_empty() || q.q.len() > 200 {
        return Err(invalid());
    }
    let results = client
        .search(kind, q.q.trim(), None)
        .await
        .map_err(|_| provider())?;
    let owned = owned_ids(
        &s,
        profile,
        &q.kind,
        results.iter().map(|r| r.provider_id).collect(),
    )
    .await?;
    Ok(Json(json!({"results":results,"owned":owned})))
}
async fn owned_ids(
    s: &AppState,
    profile: Uuid,
    kind: &str,
    ids: Vec<i64>,
) -> Result<Vec<i64>, AppError> {
    Ok(sqlx::query_scalar("SELECT DISTINCT i.tmdb_id FROM media_items i JOIN library_access a ON i.library_id=a.library_id
        WHERE a.profile_id=$1 AND a.max_rating IS NULL AND i.kind=$2 AND i.available AND i.tmdb_id=ANY($3)")
        .bind(profile).bind(kind).bind(ids).fetch_all(&s.pool).await?)
}
async fn discover(
    State(s): State<AppState>,
    user: AuthUser,
    Path(kind): Path<String>,
) -> Result<Json<Vec<Value>>, AppError> {
    let profile = viewer(&user)?.profile;
    let (media, client) = access(&s, profile, &kind).await?;
    let rows = client.discover(media).await.map_err(|_| provider())?;
    let ids = rows
        .iter()
        .flat_map(|(_, items)| items.iter().map(|i| i.provider_id))
        .collect();
    let mut seen: std::collections::HashSet<_> = owned_ids(&s, profile, &kind, ids)
        .await?
        .into_iter()
        .collect();
    Ok(Json(
        rows.into_iter()
            .filter_map(|(title, mut items)| {
                items.retain(|i| seen.insert(i.provider_id));
                (!items.is_empty()).then(|| json!({"title":title,"items":items}))
            })
            .collect(),
    ))
}
async fn seasons(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<Vec<i32>>, AppError> {
    let (_, client) = access(&s, viewer(&user)?.profile, "series").await?;
    Ok(Json(client.seasons(id).await.map_err(|_| provider())?))
}
#[derive(Deserialize)]
struct Intake {
    kind: String,
    tmdb_id: i64,
    seasons: Vec<i32>,
}
async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Json(input): Json<Intake>,
) -> Result<StatusCode, AppError> {
    submit(&s, viewer(&user)?, input).await
}
async fn submit(s: &AppState, user: Requester, mut input: Intake) -> Result<StatusCode, AppError> {
    let profile = user.profile;
    let (kind, client) = access(s, profile, &input.kind).await?;
    if input.tmdb_id <= 0 || input.seasons.len() > 100 {
        return Err(invalid());
    }
    let details = client
        .details(kind, input.tmdb_id)
        .await
        .map_err(|_| provider())?;
    if details.tmdb_id != Some(input.tmdb_id) {
        return Err(provider());
    }
    let tvdb = if kind == MediaKind::Show {
        let valid = client
            .seasons(input.tmdb_id)
            .await
            .map_err(|_| provider())?;
        input.seasons.sort_unstable();
        input.seasons.dedup();
        if input.seasons.is_empty() || input.seasons.iter().any(|n| !valid.contains(n)) {
            return Err(invalid());
        }
        Some(
            details
                .tvdb_id
                .filter(|id| *id > 0)
                .ok_or_else(|| AppError::BadRequest("No TVDB match for this series.".into()))?,
        )
    } else {
        if !input.seasons.is_empty() {
            return Err(invalid());
        }
        input.seasons.push(0);
        None
    };
    let mut tx = s.pool.begin().await?;
    sqlx::query("INSERT INTO request_limits(user_id) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(user.user_id)
        .execute(&mut *tx)
        .await?;
    let (auto,limit,days):(bool,i32,i32)=sqlx::query_as("SELECT auto_approve,CASE WHEN $2 THEN seasons ELSE movies END,days FROM request_limits WHERE user_id=$1 FOR UPDATE").bind(user.user_id).bind(tvdb.is_some()).fetch_one(&mut *tx).await?;
    let used:i64=sqlx::query_scalar("SELECT count(*) FROM media_requests WHERE user_id=$1 AND (season>0)=$2 AND status<>'declined' AND created_at>=now()-make_interval(days=>$3)").bind(user.user_id).bind(tvdb.is_some()).bind(days).fetch_one(&mut *tx).await?;
    if used + input.seasons.len() as i64 > i64::from(limit) {
        return Err(AppError::Conflict(format!(
            "Request limit: {limit} per {days} days."
        )));
    }
    let owned:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM media_items i JOIN library_access a ON a.library_id=i.library_id WHERE a.profile_id=$1 AND a.max_rating IS NULL AND i.tmdb_id=$2 AND i.kind='movie' AND i.available)").bind(profile).bind(input.tmdb_id).fetch_one(&mut *tx).await?;
    if tvdb.is_none() && owned {
        return Err(AppError::Conflict("Already in your library.".into()));
    }
    let inserted=sqlx::query("INSERT INTO media_requests(user_id,profile_id,title,tmdb_id,tvdb_id,season,status) SELECT $1,$2,$3,$4,$5,n,$7 FROM unnest($6::int[]) n ON CONFLICT DO NOTHING")
        .bind(user.user_id).bind(profile).bind(details.title).bind(input.tmdb_id).bind(tvdb).bind(&input.seasons).bind(if auto{"approved"}else{"pending"}).execute(&mut *tx).await?;
    if inserted.rows_affected() != input.seasons.len() as u64 {
        return Err(AppError::Conflict(
            "Already requested. Remove any overlapping seasons.".into(),
        ));
    }
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}
/// An admin's web session sees every request. A device token is never an
/// admin, so an app sees its profile's own (D125).
async fn list(State(s): State<AppState>, user: AuthUser) -> Result<Json<Vec<Value>>, AppError> {
    Ok(Json(sqlx::query_scalar("SELECT jsonb_build_object('id',r.id,'title',title,'season',season,'status',status,
        'book_kind',book_kind,
        'username',u.username,'reason',CASE WHEN $2 THEN reason WHEN queue_id IS NOT NULL THEN 'Download needs administrator attention.' END,'blocked',$2 AND queue_id IS NOT NULL)
        FROM media_requests r JOIN users u ON u.id=r.user_id
        WHERE r.profile_id=$1 OR $2 ORDER BY r.created_at DESC,season LIMIT 500")
        .bind(user.active_profile_id).bind(user.is_admin).fetch_all(&s.pool).await?))
}
#[derive(Deserialize)]
struct Limits {
    user_id: Uuid,
    movies: i32,
    seasons: i32,
    days: i32,
    auto_approve: bool,
}
async fn limits(State(s): State<AppState>, _: AdminUser) -> Result<Json<Vec<Value>>, AppError> {
    Ok(Json(sqlx::query_scalar("SELECT jsonb_build_object('user_id',u.id,'username',u.username,'movies',coalesce(l.movies,5),'seasons',coalesce(l.seasons,10),'days',coalesce(l.days,30),'auto_approve',coalesce(l.auto_approve,false)) FROM users u LEFT JOIN request_limits l ON l.user_id=u.id WHERE u.disabled_at IS NULL ORDER BY username").fetch_all(&s.pool).await?))
}
async fn configure(
    State(s): State<AppState>,
    _: AdminUser,
    Json(l): Json<Limits>,
) -> Result<StatusCode, AppError> {
    if l.movies < 0 || l.seasons < 0 || !(1..=365).contains(&l.days) {
        return Err(invalid());
    }
    sqlx::query("INSERT INTO request_limits(user_id,auto_approve,movies,seasons,days) VALUES($1,$2,$3,$4,$5) ON CONFLICT(user_id) DO UPDATE SET auto_approve=$2,movies=$3,seasons=$4,days=$5").bind(l.user_id).bind(l.auto_approve).bind(l.movies).bind(l.seasons).bind(l.days).execute(&s.pool).await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn decide(
    State(s): State<AppState>,
    _: AdminUser,
    Path((id, action)): Path<(Uuid, String)>,
) -> Result<StatusCode, AppError> {
    let (from, to) = match action.as_str() {
        "approve" => ("pending", "approved"),
        "decline" => ("pending", "declined"),
        "retry" => ("failed", "approved"),
        "blocklist" => {
            dispatch::blocklist(&s.pool, id).await?;
            return Ok(StatusCode::NO_CONTENT);
        }
        _ => return Err(invalid()),
    };
    if sqlx::query("UPDATE media_requests SET status=$3,reason=NULL,next_check=now() WHERE id=$1 AND status=$2 AND (book_kind IS NULL OR $3='declined')").bind(id).bind(from).bind(to).execute(&s.pool).await?.rows_affected()==0{return Err(AppError::Conflict("Request has changed. Refresh the list.".into()));}
    Ok(StatusCode::NO_CONTENT)
}
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/webhooks/{service}", post(events::receive))
        .route(
            "/api/v1/requests/notifications",
            get(events::notifications).delete(events::dismiss),
        )
        .route("/api/v1/requests", get(list).post(create))
        .route("/api/v1/requests/books", post(books::create))
        .route(
            "/api/v1/admin/requests/books/{id}",
            get(books::search).post(books::approve),
        )
        .route("/api/v1/requests/search", get(search))
        .route("/api/v1/discover/{kind}", get(discover))
        .route("/api/v1/requests/seasons/{id}", get(seasons))
        .route("/api/v1/admin/requests/limits", get(limits).put(configure))
        .route("/api/v1/admin/requests/{id}/{action}", post(decide))
}

use super::*;
use axum::http::HeaderMap;
use hmac::{Hmac, Mac};
use sha2::Sha256;

fn authenticated(headers: &HeaderMap, token: &str) -> bool {
    let Some(input) = headers.get("x-parlour-token") else {
        return false;
    };
    if token.trim().is_empty() {
        return false;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(token.as_bytes()).expect("HMAC accepts any key");
    let expected = mac
        .clone()
        .chain_update(token.as_bytes())
        .finalize()
        .into_bytes();
    mac.update(input.as_bytes());
    mac.verify_slice(&expected).is_ok()
}

pub(super) async fn receive(
    State(s): State<AppState>,
    Path(service): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<StatusCode, AppError> {
    if !authenticated(&headers, &s.webhook_token) {
        return Err(AppError::Unauthorized("Invalid webhook token".into()));
    }
    let tv = match service.as_str() {
        "radarr" => false,
        "sonarr" => true,
        _ => return Err(invalid()),
    };
    let status = match body["eventType"].as_str() {
        Some("Test") => return Ok(StatusCode::NO_CONTENT),
        Some("Download" | "Import" | "Upgrade") => "available",
        Some("Grab") => "processing",
        Some("DownloadFailed" | "DownloadFailure") => "failed",
        _ => return Ok(StatusCode::NO_CONTENT),
    };
    let external = if tv {
        &body["series"]["tvdbId"]
    } else {
        &body["movie"]["tmdbId"]
    };
    let id = external.as_i64().filter(|n| *n > 0).ok_or_else(invalid)?;
    let seasons: Vec<i32> = if tv {
        body["episodes"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .filter_map(|e| i32::try_from(e["seasonNumber"].as_i64()?).ok())
            .filter(|n| *n > 0)
            .collect()
    } else {
        vec![0]
    };
    sqlx::query("UPDATE media_requests SET status=$3, queue_id=NULL,
        reason=CASE WHEN $3='failed' THEN 'Download failed. Check the service before retrying.' END,
        next_check=now()+interval '15 minutes' WHERE season=ANY($2)
        AND CASE WHEN season=0 THEN tmdb_id ELSE tvdb_id END=$1
        AND (status IN ('approved','processing','no-releases') OR (status='failed' AND $3='available'))")
        .bind(id).bind(seasons).bind(status).execute(&s.pool).await?;
    Ok(StatusCode::NO_CONTENT)
}
pub(super) async fn notifications(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Value>>, AppError> {
    Ok(Json(sqlx::query_scalar("SELECT jsonb_build_object('id',id,'title',title,'season',season) FROM media_requests WHERE profile_id=$1 AND unread ORDER BY created_at DESC LIMIT 20").bind(user.active_profile_id).fetch_all(&s.pool).await?))
}
pub(super) async fn dismiss(
    State(s): State<AppState>,
    user: AuthUser,
    Json(ids): Json<Vec<Uuid>>,
) -> Result<StatusCode, AppError> {
    sqlx::query("UPDATE media_requests SET unread=false WHERE profile_id=$1 AND id=ANY($2)")
        .bind(user.active_profile_id)
        .bind(ids)
        .execute(&s.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

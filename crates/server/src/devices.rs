//! CL1 (Phase 12): device tokens for Parlour's native apps.
//!
//! A native app signs in once and then sends `Authorization: Bearer
//! <token>` on every API call. The token is a random value (the same
//! [`new_token`] a web session uses), shown to its creator exactly once;
//! only its SHA-256 hash is stored (D7), and no answer, log line,
//! notice, Activity entry or export bundle ever carries the value again.
//!
//! - A token belongs to one user and is **pinned to one of their
//!   profiles**: it acts as that profile — its grants, D41's explicit
//!   flag, its progress, playlists, bookmarks and listening sessions. A
//!   profile with a PIN needs the PIN to get a token.
//! - It is a **listener credential only**: accepted on the routes in
//!   [`BEARER_ROUTES`] and nowhere else (401 there, as if no credential
//!   were sent), and never an admin — even an admin's token.
//! - It has **no expiry**. It lasts until it is revoked: by its owner on
//!   Settings → Devices, by the app signing out with it
//!   (`POST /api/v1/auth/logout`), by a password change (self-service or
//!   an admin's), or by deleting its profile or user. A disabled user's
//!   tokens are refused while the user stays disabled. Revoking is
//!   immediate: the next request with it is refused, and so is every
//!   stream URL minted under it (the stream token carries the device
//!   token's id; `crate::playback`).
//! - **Each user manages only their own.** Nobody — an admin included —
//!   creates, lists or revokes another user's tokens; an admin stops a
//!   user's apps by disabling the user or setting a new password.
//!
//! Routes (web session only, never a device token):
//! - `GET /api/v1/auth/devices` — my tokens: label, profile, created,
//!   last used. Never the value or its hash.
//! - `POST /api/v1/auth/devices` — make one for one of my profiles,
//!   with my password (and the profile's PIN when it has one); the
//!   answer is the only place the value ever appears.
//! - `DELETE /api/v1/auth/devices/{id}` — revoke one of mine.
//!
//! And for the app itself, with no credential yet:
//! - `POST /api/v1/auth/devices/sign-in` — username + password (+ the
//!   profile and its PIN): the same checks and backoff as the web
//!   sign-in. Without a profile it answers the account's profiles to
//!   pick from and stores nothing.

use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::{new_token, verify_dummy, verify_password, AuthUser, ClientIp, UserDto};
use crate::error::AppError;
use crate::http::AppState;
use crate::profiles::{fetch_row, list_profiles_for, ProfileDto};

/// The routes a device token may use: the listener surface a native
/// audio app needs (CL1). `(route template as registered, methods)`;
/// a `GET` route answers `HEAD` too. Everything else — the admin
/// surface, account edits, making and deleting profiles, and device
/// management itself — refuses a device token.
pub const BEARER_ROUTES: &[(&str, &[&str])] = &[
    // Who am I (the token's user and profile), and signing out.
    ("/api/v1/auth/me", &["GET"]),
    ("/api/v1/auth/logout", &["POST"]),
    ("/api/v1/profiles", &["GET"]),
    ("/api/v1/profiles/{id}/select", &["POST"]),
    ("/api/v1/server/addresses", &["GET"]),
    // Phone browsing and playback. Media requests use signed URLs.
    ("/api/v1/home", &["GET"]),
    ("/api/v1/search", &["GET"]),
    ("/api/v1/libraries/{id}/items", &["GET"]),
    ("/api/v1/libraries/{id}/filters", &["GET"]),
    ("/api/v1/items/{id}", &["GET"]),
    ("/api/v1/items/{id}/playback-info", &["POST"]),
    // The profile's own marks, tastes and preferences (D124). The
    // handler keeps a token to its active profile, and off its PIN.
    ("/api/v1/items/{id}/mark", &["POST"]),
    ("/api/v1/items/{id}/feedback", &["PUT", "DELETE"]),
    ("/api/v1/feedback", &["GET"]),
    ("/api/v1/recommendations", &["GET"]),
    ("/api/v1/recommendations/{id}/open", &["POST"]),
    ("/api/v1/recommendations/genres", &["GET", "PUT"]),
    ("/api/v1/profiles/{id}", &["PATCH"]),
    ("/api/v1/search/recent", &["GET", "POST", "DELETE"]),
    ("/api/v1/search/recent/{id}", &["DELETE"]),
    // Asking for titles (D125). Approving them stays with the web admin.
    ("/api/v1/discover/{kind}", &["GET"]),
    ("/api/v1/requests", &["GET", "POST"]),
    ("/api/v1/requests/books", &["POST"]),
    ("/api/v1/requests/search", &["GET"]),
    ("/api/v1/requests/seasons/{id}", &["GET"]),
    ("/api/v1/requests/notifications", &["GET", "DELETE"]),
    // Live TV, its guide, and radio (D126). The stream itself goes by
    // the token in the address playback-info answers.
    ("/api/v1/livetv/channels", &["GET"]),
    ("/api/v1/livetv/on-now", &["GET"]),
    ("/api/v1/livetv/channels/{id}", &["GET"]),
    ("/api/v1/livetv/channels/{id}/logo", &["GET"]),
    ("/api/v1/livetv/channels/{id}/playback-info", &["GET"]),
    ("/api/v1/livetv/guide", &["GET"]),
    ("/api/v1/livetv/programmes/{id}", &["GET"]),
    ("/api/v1/livetv/programmes/{id}/icon", &["GET"]),
    ("/api/v1/radio/stations", &["GET"]),
    ("/api/v1/radio/stations/{id}/now-playing", &["GET"]),
    ("/api/v1/radio/stations/{id}/favourite", &["PUT", "DELETE"]),
    // Libraries the profile can reach.
    ("/api/v1/libraries", &["GET"]),
    ("/api/v1/libraries/{id}", &["GET"]),
    // Books (AB3/AB4, AB7, AB8, AB11), their covers and tracks.
    ("/api/v1/audiobooks", &["GET"]),
    ("/api/v1/audiobooks/home", &["GET"]),
    ("/api/v1/audiobooks/progress", &["GET"]),
    ("/api/v1/audiobooks/{id}", &["GET"]),
    (
        "/api/v1/audiobooks/{id}/progress",
        &["GET", "PUT", "DELETE"],
    ),
    ("/api/v1/audiobooks/{id}/tracks/{index}/stream", &["GET"]),
    ("/api/v1/series", &["GET"]),
    ("/api/v1/series/{id}", &["GET"]),
    ("/api/v1/authors", &["GET"]),
    ("/api/v1/authors/{id}", &["GET"]),
    // Music (D147).
    ("/api/v1/music/albums", &["GET"]),
    ("/api/v1/music/albums/{id}", &["GET"]),
    ("/api/v1/music/artists", &["GET"]),
    ("/api/v1/music/artists/{id}", &["GET"]),
    ("/api/v1/music/genres", &["GET"]),
    ("/api/v1/music/tracks", &["GET"]),
    ("/api/v1/music/tracks/{id}/lyrics", &["GET"]),
    ("/api/v1/items/{id}/artwork/{kind}", &["GET"]),
    ("/api/v1/stream/{file_id}", &["GET"]),
    ("/api/v1/stream/{file_id}/aac.m4a", &["GET"]),
    // Bookmarks (POD8).
    ("/api/v1/audiobooks/{id}/bookmarks", &["GET", "POST"]),
    (
        "/api/v1/audiobooks/{id}/bookmarks/{bookmark}",
        &["PATCH", "DELETE"],
    ),
    // Podcasts (POD5, POD6).
    ("/api/v1/podcasts", &["GET"]),
    ("/api/v1/podcasts/{id}", &["GET"]),
    ("/api/v1/podcasts/{id}/artwork", &["GET"]),
    ("/api/v1/podcast-episodes/{id}", &["GET"]),
    ("/api/v1/podcast-episodes/{id}/stream", &["GET"]),
    ("/api/v1/podcast-episodes/{id}/aac.m4a", &["GET"]),
    ("/api/v1/podcast-episodes/{id}/chapters", &["GET"]),
    ("/api/v1/podcast-transcripts/{id}", &["GET"]),
    ("/api/v1/podcasts/transcript-search", &["GET"]),
    (
        "/api/v1/podcast-episodes/{id}/progress",
        &["GET", "PUT", "DELETE"],
    ),
    // Listening sessions (AB8, POD5, CL3) and the profile's own history.
    ("/api/v1/playback/start", &["POST"]),
    ("/api/v1/playback/progress", &["POST"]),
    ("/api/v1/playback/stopped", &["POST"]),
    // CL3: sessions an app recorded offline, uploaded later.
    ("/api/v1/listening/sessions", &["GET", "POST"]),
    ("/api/v1/listening/stats", &["GET"]),
    // What the profile paid to podcasts (D54).
    ("/api/v1/value/payments", &["GET", "POST"]),
    // Playlists (the profile's own) and collections (read only) (POD8).
    ("/api/v1/playlists", &["GET", "POST"]),
    ("/api/v1/playlists/{id}", &["GET", "PATCH", "DELETE"]),
    ("/api/v1/playlists/{id}/items", &["POST", "PUT"]),
    ("/api/v1/playlists/{id}/items/{entry}", &["DELETE"]),
    ("/api/v1/collections", &["GET"]),
    ("/api/v1/collections/{id}", &["GET"]),
    // The one sync call (CL2): a native app's catch-up.
    ("/api/v1/sync", &["GET"]),
    // Offline (CL4): download manifests, and the replay of progress
    // recorded offline.
    ("/api/v1/audiobooks/{id}/download", &["GET"]),
    ("/api/v1/music/albums/{id}/download", &["GET"]),
    ("/api/v1/podcast-episodes/{id}/download", &["GET", "POST"]),
    ("/api/v1/items/{id}/download", &["POST"]),
    ("/api/v1/items/{id}/next-episodes", &["GET"]),
    ("/api/v1/sync/progress", &["POST"]),
];

/// Whether a device token may be used for `method` on the route
/// registered as `route`.
pub fn bearer_allowed(method: &Method, route: &str) -> bool {
    let method = if method == Method::HEAD {
        "GET"
    } else {
        method.as_str()
    };
    BEARER_ROUTES
        .iter()
        .any(|(r, methods)| *r == route && methods.contains(&method))
}

/// One of my device tokens, as listed — never its value or hash.
#[derive(Debug, Serialize, FromRow)]
pub struct DeviceDto {
    pub id: Uuid,
    pub label: String,
    pub profile_id: Uuid,
    pub profile_name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

/// The one answer that carries a token's value.
#[derive(Serialize)]
struct Created {
    /// The value to send as `Authorization: Bearer <token>`. Shown
    /// here once; the server keeps only its hash.
    token: String,
    device: DeviceDto,
}

fn validate_label(label: &str) -> Result<String, AppError> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 64 {
        return Err(AppError::BadRequest(
            "device name must be 1-64 characters".into(),
        ));
    }
    Ok(label.to_string())
}

/// Check a profile of `user_id` and its PIN; the profile's name.
async fn check_profile(
    state: &AppState,
    user_id: Uuid,
    profile_id: Uuid,
    pin: Option<&str>,
    limiter_key: &str,
) -> Result<String, AppError> {
    let row = fetch_row(&state.pool, user_id, profile_id).await?;
    if let Some(pin_hash) = &row.pin_hash {
        if !pin.is_some_and(|p| verify_password(p, pin_hash)) {
            state.limiter.record_failure(limiter_key, Instant::now());
            return Err(AppError::Unauthorized("wrong PIN".into()));
        }
    }
    Ok(row.name)
}

/// Make a token for `profile_id` (already checked to be the user's):
/// store its hash, record the Activity line (the label, never the
/// value) and return the value with the listed row.
async fn create(
    state: &AppState,
    user_id: Uuid,
    username: &str,
    profile_id: Uuid,
    profile_name: &str,
    label: &str,
) -> Result<Created, AppError> {
    let (raw, hash) = new_token();
    let device = sqlx::query_as::<_, DeviceDto>(
        "WITH d AS (
             INSERT INTO device_tokens (user_id, profile_id, label, token_hash)
             VALUES ($1, $2, $3, $4)
             RETURNING id, label, profile_id, created_at, last_used_at
         )
         SELECT d.id, d.label, d.profile_id, p.name AS profile_name, d.created_at, d.last_used_at
         FROM d JOIN profiles p ON p.id = d.profile_id",
    )
    .bind(user_id)
    .bind(profile_id)
    .bind(label)
    .bind(&hash)
    .fetch_one(&state.pool)
    .await
    .map_err(AppError::from)?;
    crate::activity::record(
        &state.pool,
        crate::activity::Entry::by_user(
            "auth.device_added",
            user_id,
            username,
            format!("{username} added a device, {label}, for {profile_name}"),
        )
        .profile(profile_id)
        .detail(serde_json::json!({ "device_id": device.id, "label": label })),
    )
    .await;
    Ok(Created { token: raw, device })
}

/// Revoke one of `user`'s device tokens. 404 when it isn't theirs (or
/// is gone already). Records the Activity line.
pub async fn revoke(pool: &sqlx::PgPool, user: &AuthUser, device_id: Uuid) -> Result<(), AppError> {
    let row: Option<(String, Uuid)> = sqlx::query_as(
        "DELETE FROM device_tokens WHERE id = $1 AND user_id = $2 RETURNING label, profile_id",
    )
    .bind(device_id)
    .bind(user.user_id)
    .fetch_optional(pool)
    .await
    .map_err(AppError::from)?;
    let Some((label, profile_id)) = row else {
        return Err(AppError::NotFound("no such device".into()));
    };
    let summary = if user.device_id() == Some(device_id) {
        format!("{} signed out of a device, {label}", user.username)
    } else {
        format!("{} revoked a device, {label}", user.username)
    };
    crate::activity::record(
        pool,
        crate::activity::Entry::by_user(
            "auth.device_revoked",
            user.user_id,
            &user.username,
            summary,
        )
        .profile(profile_id)
        .detail(serde_json::json!({ "device_id": device_id, "label": label })),
    )
    .await;
    Ok(())
}

/// A password change (the user's own, or an admin's set-password)
/// revokes every device token of the account.
pub async fn revoke_all_for_user(pool: &sqlx::PgPool, user_id: Uuid) -> Result<u64, AppError> {
    let done = sqlx::query("DELETE FROM device_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(AppError::from)?;
    Ok(done.rows_affected())
}

// ---------------------------------------------------------------------
// Routes

async fn list(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<DeviceDto>>, AppError> {
    user.session_id()?;
    let rows = sqlx::query_as::<_, DeviceDto>(
        "SELECT d.id, d.label, d.profile_id, p.name AS profile_name, d.created_at, d.last_used_at
         FROM device_tokens d JOIN profiles p ON p.id = d.profile_id
         WHERE d.user_id = $1
         ORDER BY d.created_at DESC, d.id",
    )
    .bind(user.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CreateRequest {
    label: String,
    profile_id: Uuid,
    /// The account's password: a token outlives the web session that
    /// makes it, so making one asks for the password again.
    password: String,
    pin: Option<String>,
}

async fn create_route(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateRequest>,
) -> Result<Response, AppError> {
    user.session_id()?;
    let label = validate_label(&body.label)?;
    let user_key = format!("user:{}", user.username.to_lowercase());
    if let Some(remaining) = state.limiter.locked_for(&user_key, Instant::now()) {
        return Err(AppError::RateLimited(remaining.as_secs().max(1)));
    }
    let row: Option<(String,)> =
        sqlx::query_as("SELECT password_hash FROM users WHERE id = $1 AND disabled_at IS NULL")
            .bind(user.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(AppError::from)?;
    let Some((stored_hash,)) = row else {
        return Err(AppError::Unauthorized("not signed in".into()));
    };
    if !verify_password(&body.password, &stored_hash) {
        state.limiter.record_failure(&user_key, Instant::now());
        return Err(AppError::Unauthorized("password is incorrect".into()));
    }
    let profile_name = check_profile(
        &state,
        user.user_id,
        body.profile_id,
        body.pin.as_deref(),
        &user_key,
    )
    .await?;
    let created = create(
        &state,
        user.user_id,
        &user.username,
        body.profile_id,
        &profile_name,
        &label,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

async fn revoke_route(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    user.session_id()?;
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("no such device".into()))?;
    revoke(&state.pool, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SignInRequest {
    username: String,
    password: String,
    /// What the app calls this device ("Jordan's phone").
    label: String,
    /// Which of the account's profiles the app acts as. Without it the
    /// answer lists the profiles to pick from.
    profile_id: Option<Uuid>,
    pin: Option<String>,
}

#[derive(Serialize)]
struct SignedIn {
    token: String,
    device: DeviceDto,
    user: UserDto,
    profile: ProfileDto,
}

#[derive(Serialize)]
struct PickProfile {
    user: UserDto,
    profiles: Vec<ProfileDto>,
}

/// A native app's sign-in: the web sign-in's checks and backoff (per
/// IP and per account), then a device token for the chosen profile.
async fn sign_in(
    State(state): State<AppState>,
    connect: ClientIp,
    Json(body): Json<SignInRequest>,
) -> Result<Response, AppError> {
    let now = Instant::now();
    let ip_key = format!(
        "ip:{}",
        connect.0.map(|ip| ip.to_string()).unwrap_or_default()
    );
    let user_key = format!("user:{}", body.username.to_lowercase());
    for key in [&ip_key, &user_key] {
        if let Some(remaining) = state.limiter.locked_for(key, now) {
            return Err(AppError::RateLimited(remaining.as_secs().max(1)));
        }
    }
    let label = validate_label(&body.label)?;
    let user: Option<crate::auth::UserRow> = sqlx::query_as(
        "SELECT id, username, password_hash, is_admin FROM users
         WHERE lower(username) = lower($1) AND disabled_at IS NULL",
    )
    .bind(&body.username)
    .fetch_optional(&state.pool)
    .await
    .map_err(AppError::from)?;
    let verified = match &user {
        Some(u) => verify_password(&body.password, &u.password_hash),
        None => verify_dummy(&body.password),
    };
    let Some(user) = user.filter(|_| verified) else {
        state.limiter.record_failure(&ip_key, now);
        state.limiter.record_failure(&user_key, now);
        return Err(AppError::Unauthorized(
            "invalid username or password".into(),
        ));
    };
    let Some(profile_id) = body.profile_id else {
        state.limiter.record_success(&ip_key);
        state.limiter.record_success(&user_key);
        let profiles = list_profiles_for(&state.pool, user.id).await?;
        return Ok(Json(PickProfile {
            user: UserDto::from(&user),
            profiles,
        })
        .into_response());
    };
    let profile_name =
        check_profile(&state, user.id, profile_id, body.pin.as_deref(), &user_key).await?;
    state.limiter.record_success(&ip_key);
    state.limiter.record_success(&user_key);
    let created = create(
        &state,
        user.id,
        &user.username,
        profile_id,
        &profile_name,
        &label,
    )
    .await?;
    let profile = crate::profiles::get_profile_for(&state.pool, user.id, profile_id)
        .await?
        .ok_or_else(|| AppError::NotFound("no such profile".into()))?;
    Ok((
        StatusCode::CREATED,
        Json(SignedIn {
            token: created.token,
            device: created.device,
            user: UserDto {
                id: user.id,
                username: user.username.clone(),
                // What the token may do: never an admin's work.
                is_admin: false,
            },
            profile,
        }),
    )
        .into_response())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/auth/devices", get(list).post(create_route))
        .route("/api/v1/auth/devices/sign-in", post(sign_in))
        .route("/api/v1/auth/devices/{id}", delete(revoke_route))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_methods_on_listed_routes() {
        assert!(bearer_allowed(&Method::GET, "/api/v1/audiobooks"));
        assert!(bearer_allowed(&Method::HEAD, "/api/v1/stream/{file_id}"));
        assert!(bearer_allowed(
            &Method::PUT,
            "/api/v1/podcast-episodes/{id}/progress"
        ));
        // Collections are read-only to a listener.
        assert!(!bearer_allowed(&Method::POST, "/api/v1/admin/collections"));
        // Device management and account changes need the web session.
        assert!(!bearer_allowed(&Method::GET, "/api/v1/auth/devices"));
        assert!(!bearer_allowed(&Method::POST, "/api/v1/auth/devices"));
        assert!(!bearer_allowed(
            &Method::POST,
            "/api/v1/auth/change-password"
        ));
        assert!(!bearer_allowed(&Method::POST, "/api/v1/profiles"));
        assert!(!bearer_allowed(&Method::DELETE, "/api/v1/profiles/{id}"));
        // The admin-only OPML export is not a listener route.
        assert!(!bearer_allowed(&Method::GET, "/api/v1/podcasts/opml"));
        // Phones send capabilities on POST, not the legacy GET.
        assert!(bearer_allowed(
            &Method::POST,
            "/api/v1/items/{id}/playback-info"
        ));
        assert!(!bearer_allowed(
            &Method::GET,
            "/api/v1/items/{id}/playback-info"
        ));
        // A listed route is open only for its listed methods.
        assert!(!bearer_allowed(&Method::POST, "/api/v1/collections"));
        assert!(!bearer_allowed(&Method::DELETE, "/api/v1/audiobooks/{id}"));
        assert!(!bearer_allowed(&Method::GET, "/api/v1/sync/progress"));
    }

    #[test]
    fn no_admin_route_is_open_to_a_device_token() {
        for (route, _) in BEARER_ROUTES {
            assert!(!route.starts_with("/api/v1/admin/"), "{route}");
        }
    }

    #[test]
    fn labels_are_trimmed_and_bounded() {
        assert_eq!(validate_label("  Phone ").unwrap(), "Phone");
        assert!(validate_label("   ").is_err());
        assert!(validate_label(&"x".repeat(65)).is_err());
        assert!(validate_label(&"é".repeat(64)).is_ok());
    }
}

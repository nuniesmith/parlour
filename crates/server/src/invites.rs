//! A4: invite-only sign-up. An admin creates an invite; the raw
//! token is shown exactly once, only its hash is stored. There is
//! deliberately NO open registration route — accepting an invite
//! is the only way a new account comes to exist (besides the
//! one-time env bootstrap).

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::{
    hash_password, new_token, rename_user, token_hash, validate_password, AdminUser, UserDto,
};
use crate::error::AppError;
use crate::http::AppState;

const INVITE_TTL_DAYS: i64 = 7;

#[derive(Serialize, FromRow)]
struct InviteDto {
    id: Uuid,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
    used_by: Option<Uuid>,
}

#[derive(Serialize)]
struct CreatedInvite {
    id: Uuid,
    /// The raw token — returned once, never stored.
    token: String,
    invite_path: String,
    expires_at: DateTime<Utc>,
}

async fn create_invite(
    State(state): State<AppState>,
    admin: AdminUser,
) -> Result<(StatusCode, Json<CreatedInvite>), AppError> {
    let (raw, hash) = new_token();
    let row: (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO invites (token_hash, created_by, expires_at)
         VALUES ($1, $2, now() + ($3 || ' days')::interval)
         RETURNING id, expires_at",
    )
    .bind(&hash)
    .bind(admin.0.user_id)
    .bind(INVITE_TTL_DAYS.to_string())
    .fetch_one(&state.pool)
    .await
    .map_err(AppError::from)?;
    crate::activity::record(
        &state.pool,
        crate::activity::Entry::by_user(
            "invite.created",
            admin.0.user_id,
            &admin.0.username,
            format!("{} created an invite", admin.0.username),
        )
        .detail(serde_json::json!({ "invite_id": row.0, "expires_at": row.1 })),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(CreatedInvite {
            id: row.0,
            invite_path: format!("/invite/{raw}"),
            token: raw,
            expires_at: row.1,
        }),
    ))
}

async fn list_invites(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<Vec<InviteDto>>, AppError> {
    let rows = sqlx::query_as::<_, InviteDto>(
        "SELECT id, created_at, expires_at, used_at, used_by FROM invites ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    Ok(Json(rows))
}

async fn revoke_invite(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("no such invite".into()))?;
    let done = sqlx::query("DELETE FROM invites WHERE id = $1 AND used_at IS NULL")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(AppError::from)?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("no such invite".into()));
    }
    crate::activity::record(
        &state.pool,
        crate::activity::Entry::by_user(
            "invite.revoked",
            admin.0.user_id,
            &admin.0.username,
            format!("{} revoked an unused invite", admin.0.username),
        )
        .detail(serde_json::json!({ "invite_id": id })),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct InviteStatus {
    valid: bool,
}

async fn is_open(state: &AppState, token_hash: &str) -> Result<bool, AppError> {
    let (open,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM invites
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now())",
    )
    .bind(token_hash)
    .fetch_one(&state.pool)
    .await
    .map_err(AppError::from)?;
    Ok(open)
}

/// Lets the invite page check a link before showing the form.
/// Checking never consumes the invite.
async fn invite_status(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<InviteStatus>, AppError> {
    let valid = is_open(&state, &token_hash(&token)).await?;
    Ok(Json(InviteStatus { valid }))
}

#[derive(Deserialize)]
struct AcceptInvite {
    token: String,
    username: String,
    password: String,
}

#[derive(Serialize)]
struct AcceptResponse {
    user: UserDto,
}

/// Accept an invite: creates the account (and default profile)
/// and marks the invite used, atomically. The new user then
/// signs in normally — no session is minted here, so the invite
/// link itself never becomes a login.
async fn accept_invite(
    State(state): State<AppState>,
    Json(body): Json<AcceptInvite>,
) -> Result<(StatusCode, Json<AcceptResponse>), AppError> {
    crate::auth::validate_username(&body.username)?;
    crate::auth::validate_password(&body.password)?;
    let token = token_hash(&body.token);
    let unusable =
        || AppError::BadRequest("this invite is invalid, expired, or already used".into());
    // Hashing a password keeps a processor busy for a while, which nobody
    // gets for a made-up invite (R25-31).
    if !is_open(&state, &token).await? {
        return Err(unusable());
    }
    let hash = crate::auth::hash_password(&body.password)?;
    // T9 (review L15): claim the invite and create the account in one
    // transaction. The row lock makes a second acceptance of the same
    // invite wait, then find it used; a taken username rolls back
    // and leaves the invite unused, so the invitee can retry with
    // another name.
    let mut tx = state.pool.begin().await.map_err(AppError::from)?;
    let invite: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM invites
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
         FOR UPDATE",
    )
    .bind(&token)
    .fetch_optional(&mut *tx)
    .await
    .map_err(AppError::from)?;
    let (invite_id,) = invite.ok_or_else(unusable)?;
    let user_id = crate::auth::insert_user(&mut tx, &body.username, &hash, false).await?;
    sqlx::query("UPDATE invites SET used_at = now(), used_by = $2 WHERE id = $1")
        .bind(invite_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(AppError::from)?;
    tx.commit().await.map_err(AppError::from)?;
    let user: (String, bool) = sqlx::query_as("SELECT username, is_admin FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await
        .map_err(AppError::from)?;
    crate::activity::record(
        &state.pool,
        crate::activity::Entry::by_user(
            "user.joined",
            user_id,
            &user.0,
            format!("{} joined with an invite", user.0),
        )
        .detail(serde_json::json!({ "invite_id": invite_id })),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(AcceptResponse {
            user: UserDto {
                id: user_id,
                username: user.0,
                is_admin: user.1,
            },
        }),
    ))
}

#[derive(Serialize, FromRow)]
struct AdminUserDto {
    id: Uuid,
    username: String,
    is_admin: bool,
    created_at: DateTime<Utc>,
    profile_count: i64,
    /// D37: the account has no usable password (it was imported
    /// from a bundle without hashes) until an admin sets one. The
    /// queries' `split_part(…) LIKE 'parlourLocked000%'` is
    /// `auth::is_locked_hash` in SQL (the salt's fixed marker).
    password_locked: bool,
    /// D140: whether its listeners may have the server download a
    /// podcast episode, to keep it on their phones.
    podcast_downloads: bool,
}

/// Admin: every account with its profile count (W7 user admin).
async fn list_users(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<Vec<AdminUserDto>>, AppError> {
    let rows = sqlx::query_as::<_, AdminUserDto>(
        "SELECT u.id, u.username, u.is_admin, u.created_at,
                (SELECT count(*) FROM profiles p WHERE p.user_id = u.id) AS profile_count,
                split_part(u.password_hash, '$', 5) LIKE 'parlourLocked000%' AS password_locked,
                u.podcast_downloads
         FROM users u ORDER BY u.created_at",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct UpdateUser {
    username: Option<String>,
    podcast_downloads: Option<bool>,
}

/// UI10: an admin renames any account (including their own) —
/// no password, the admin session is the authority, as for every
/// other admin action. Same rules as self-service
/// ([`rename_user`]): case-insensitive unique, sessions survive.
/// D140: also whether the account may have the server download podcast
/// episodes. A field left out stays as it is. Unknown id is a 404.
async fn update_user(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateUser>,
) -> Result<Json<AdminUserDto>, AppError> {
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("no such user".into()))?;
    let gone = || AppError::NotFound("no such user".into());
    if let Some(username) = &body.username {
        let new_username = username.trim();
        let old = rename_user(&state.pool, id, new_username)
            .await?
            .ok_or_else(gone)?;
        crate::activity::record(
            &state.pool,
            crate::activity::Entry::by_user(
                "user.renamed",
                admin.0.user_id,
                &admin.0.username,
                format!("{} renamed {old} to {new_username}", admin.0.username),
            )
            .detail(serde_json::json!({
                "user_id": id,
                "old_username": old,
                "new_username": new_username,
            })),
        )
        .await;
    }
    if let Some(allow) = body.podcast_downloads {
        let (username,): (String,) = sqlx::query_as(
            "UPDATE users SET podcast_downloads = $2 WHERE id = $1 RETURNING username",
        )
        .bind(id)
        .bind(allow)
        .fetch_optional(&state.pool)
        .await
        .map_err(AppError::from)?
        .ok_or_else(gone)?;
        crate::activity::record(
            &state.pool,
            crate::activity::Entry::by_user(
                "user.podcast_downloads",
                admin.0.user_id,
                &admin.0.username,
                format!(
                    "{} {} podcast downloads for {username}",
                    admin.0.username,
                    if allow { "allowed" } else { "turned off" }
                ),
            )
            .detail(serde_json::json!({ "user_id": id, "podcast_downloads": allow })),
        )
        .await;
    }
    let row = sqlx::query_as::<_, AdminUserDto>(
        "SELECT u.id, u.username, u.is_admin, u.created_at,
                (SELECT count(*) FROM profiles p WHERE p.user_id = u.id) AS profile_count,
                split_part(u.password_hash, '$', 5) LIKE 'parlourLocked000%' AS password_locked,
                u.podcast_downloads
         FROM users u WHERE u.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(gone)?;
    Ok(Json(row))
}

#[derive(Deserialize)]
struct SetPassword {
    password: String,
}

/// D37: an admin gives an account a new password — the way out for
/// a user imported without a hash (created locked), and for anyone
/// who has forgotten theirs. No current password: the admin session
/// is the authority, as for every admin action. Like a self-service
/// change it ends the account's other sessions and revokes all its
/// device tokens (CL1); an admin setting their own password stays
/// signed in on this one. Unknown id is a
/// 404.
async fn set_password(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<SetPassword>,
) -> Result<StatusCode, AppError> {
    let id = Uuid::parse_str(&id).map_err(|_| AppError::NotFound("no such user".into()))?;
    validate_password(&body.password)?;
    let hash = hash_password(&body.password)?;
    let row: Option<(String,)> =
        sqlx::query_as("UPDATE users SET password_hash = $1 WHERE id = $2 RETURNING username")
            .bind(&hash)
            .bind(id)
            .fetch_optional(&state.pool)
            .await
            .map_err(AppError::from)?;
    let Some((username,)) = row else {
        return Err(AppError::NotFound("no such user".into()));
    };
    sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND id != $2")
        .bind(id)
        .bind(admin.0.session_id()?)
        .execute(&state.pool)
        .await
        .map_err(AppError::from)?;
    // CL1: a new password is a credential reset; the account's apps
    // sign in again.
    crate::devices::revoke_all_for_user(&state.pool, id).await?;
    crate::activity::record(
        &state.pool,
        crate::activity::Entry::by_user(
            "user.password_set",
            admin.0.user_id,
            &admin.0.username,
            format!("{} set a new password for {username}", admin.0.username),
        )
        .detail(serde_json::json!({ "user_id": id })),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/admin/invites",
            post(create_invite).get(list_invites),
        )
        .route("/api/v1/admin/invites/{id}", delete(revoke_invite))
        .route("/api/v1/admin/users", get(list_users))
        .route("/api/v1/admin/users/{id}", patch(update_user))
        .route("/api/v1/admin/users/{id}/password", put(set_password))
        .route("/api/v1/invites/{token}", get(invite_status))
        .route("/api/v1/invites/accept", post(accept_invite))
}

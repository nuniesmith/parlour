//! A5: profiles under a user — CRUD, optional PIN, avatar colour,
//! and per-profile defaults (languages, subtitle mode, remote
//! bitrate cap). A profile always belongs to exactly one user;
//! asking for someone else's profile is a 404, never a 403.
//!
//! UI7 added the preferences the web Preferences pages edit:
//! Home Screen rail order/visibility and the Playback choices
//! Phase 9 reads (segment skip mode, autoplay next episode).

use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::{hash_password, validate_pin, verify_password, AuthUser, ClientIp};
use crate::error::AppError;
use crate::http::AppState;

#[derive(Debug, Clone, FromRow)]
pub struct ProfileRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub pin_hash: Option<String>,
    pub avatar_color: Option<String>,
    pub audio_lang: Option<String>,
    pub subtitle_lang: Option<String>,
    pub subtitle_mode: String,
    pub home_rail_order: Vec<String>,
    pub home_rails_hidden: Vec<String>,
    pub segment_skip: String,
    pub autoplay_next: bool,
}

/// The Home Screen rails, in the default order. A rail id is
/// what clients render against; adding one here makes it appear,
/// visible, at the end of every profile's list until the profile
/// moves it. `libraries` is the library tile row and `latest` the
/// group of per-library Latest rails (UI8) — one id for the whole
/// group, so the set of ids does not depend on which libraries
/// exist.
///
/// `on_now` (D164) is filled from `GET /api/v1/livetv/on-now`.
///
/// AB8 adds Audiobookshelf's seven book shelves (D29), after the video
/// rails; Home fills them from `GET /api/v1/audiobooks/home`, and an
/// audiobooks library's own Home view shows the same shelves in the
/// same order.
pub const HOME_RAILS: &[&str] = &[
    "libraries",
    "continue_watching",
    "next_up",
    "on_now",
    "recommendations",
    "recently_added",
    "latest",
    "continue_listening",
    "continue_series",
    "recently_added_books",
    "recent_series",
    "discover_books",
    "listen_again",
    "newest_authors",
];

/// Rails a profile can move but not hide: Continue Listening is always
/// shown, as the audio reference has it (UI-AUDIO-REFERENCE §1.7, §4.3).
pub const ALWAYS_SHOWN_RAILS: &[&str] = &["continue_listening"];

/// One rail in a profile's Home Screen, in display order.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct HomeRail {
    pub id: String,
    pub visible: bool,
}

/// Every known rail, in the profile's chosen order, with its
/// visibility. Stored ids the server no longer knows are dropped;
/// known rails missing from the stored order go last, in default
/// order — so the answer is always a full permutation of
/// [`HOME_RAILS`].
pub fn home_rails(order: &[String], hidden: &[String]) -> Vec<HomeRail> {
    let mut ids: Vec<&str> = Vec::with_capacity(HOME_RAILS.len());
    for id in order {
        if let Some(known) = HOME_RAILS.iter().find(|k| **k == id.as_str()) {
            if !ids.contains(known) {
                ids.push(known);
            }
        }
    }
    for known in HOME_RAILS {
        if !ids.contains(known) {
            ids.push(known);
        }
    }
    ids.into_iter()
        .map(|id| HomeRail {
            id: id.to_string(),
            visible: ALWAYS_SHOWN_RAILS.contains(&id) || !hidden.iter().any(|h| h == id),
        })
        .collect()
}

/// Validate a client's rail list and split it into what is
/// stored: the order, and the hidden set. Unknown or repeated ids
/// are a 400; a partial list is fine (the rest keep default
/// order after it, visible).
fn split_home_rails(rails: &[HomeRail]) -> Result<(Vec<String>, Vec<String>), AppError> {
    let mut order = Vec::with_capacity(rails.len());
    let mut hidden = Vec::new();
    for rail in rails {
        if !HOME_RAILS.contains(&rail.id.as_str()) {
            return Err(AppError::BadRequest(format!(
                "unknown home rail '{}'",
                rail.id
            )));
        }
        if order.contains(&rail.id) {
            return Err(AppError::BadRequest(format!(
                "home rail '{}' listed twice",
                rail.id
            )));
        }
        order.push(rail.id.clone());
        if !rail.visible && ALWAYS_SHOWN_RAILS.contains(&rail.id.as_str()) {
            return Err(AppError::BadRequest(format!(
                "home rail '{}' can't be hidden",
                rail.id
            )));
        }
        if !rail.visible {
            hidden.push(rail.id.clone());
        }
    }
    Ok((order, hidden))
}

#[derive(Debug, Serialize, Clone)]
pub struct ProfileDto {
    pub id: Uuid,
    pub name: String,
    pub has_pin: bool,
    pub avatar_color: String,
    /// First letter of the name, for avatar rendering in clients.
    pub initial: String,
    pub audio_lang: Option<String>,
    pub subtitle_lang: Option<String>,
    pub subtitle_mode: String,
    /// Home Screen rails in display order, each with visibility.
    pub home_rails: Vec<HomeRail>,
    /// Inside an intro/credits segment: `button`, `auto` or `off`.
    pub segment_skip: String,
    /// Next-episode countdown at credits / end of file.
    pub autoplay_next: bool,
}

impl From<ProfileRow> for ProfileDto {
    fn from(p: ProfileRow) -> Self {
        Self {
            id: p.id,
            initial: p
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default(),
            name: p.name,
            has_pin: p.pin_hash.is_some(),
            avatar_color: p.avatar_color.unwrap_or_else(|| "#7c5cbf".to_string()),
            audio_lang: p.audio_lang,
            subtitle_lang: p.subtitle_lang,
            subtitle_mode: p.subtitle_mode,
            home_rails: home_rails(&p.home_rail_order, &p.home_rails_hidden),
            segment_skip: p.segment_skip,
            autoplay_next: p.autoplay_next,
        }
    }
}

pub async fn list_profiles_for(
    pool: &sqlx::PgPool,
    user_id: Uuid,
) -> Result<Vec<ProfileDto>, AppError> {
    let rows = sqlx::query_as::<_, ProfileRow>(
        "SELECT id, user_id, name, pin_hash, avatar_color, audio_lang, subtitle_lang, subtitle_mode, home_rail_order, home_rails_hidden, segment_skip, autoplay_next FROM profiles WHERE user_id = $1 ORDER BY created_at",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(AppError::from)?;
    Ok(rows.into_iter().map(ProfileDto::from).collect())
}

pub async fn get_profile_for(
    pool: &sqlx::PgPool,
    user_id: Uuid,
    profile_id: Uuid,
) -> Result<Option<ProfileDto>, AppError> {
    let row = sqlx::query_as::<_, ProfileRow>(
        "SELECT id, user_id, name, pin_hash, avatar_color, audio_lang, subtitle_lang, subtitle_mode, home_rail_order, home_rails_hidden, segment_skip, autoplay_next FROM profiles WHERE id = $1 AND user_id = $2",
    )
    .bind(profile_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(AppError::from)?;
    Ok(row.map(ProfileDto::from))
}

pub(crate) async fn fetch_row(
    pool: &sqlx::PgPool,
    user_id: Uuid,
    profile_id: Uuid,
) -> Result<ProfileRow, AppError> {
    sqlx::query_as::<_, ProfileRow>(
        "SELECT id, user_id, name, pin_hash, avatar_color, audio_lang, subtitle_lang, subtitle_mode, home_rail_order, home_rails_hidden, segment_skip, autoplay_next FROM profiles WHERE id = $1 AND user_id = $2",
    )
    .bind(profile_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such profile".into()))
}

fn parse_id(id: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound("no such profile".into()))
}

fn validate_name(name: &str) -> Result<(), AppError> {
    if name.trim().is_empty() || name.len() > 40 {
        return Err(AppError::BadRequest(
            "profile name must be 1-40 characters".into(),
        ));
    }
    Ok(())
}

fn validate_color(color: &str) -> Result<(), AppError> {
    let ok = color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "avatar_color must look like #RRGGBB".into(),
        ))
    }
}

/// The subtitle modes a profile can hold (`profiles.subtitle_mode`).
/// The export bundle mirrors this set (`bundle::SubtitleMode`).
pub const SUBTITLE_MODES: &[&str] = &["auto", "always", "never"];

/// What the player does inside a segment (`profiles.segment_skip`).
/// The export bundle mirrors this set (`bundle::SegmentSkip`).
pub const SEGMENT_SKIP_MODES: &[&str] = &["button", "auto", "off"];

fn validate_mode(mode: &str) -> Result<(), AppError> {
    if SUBTITLE_MODES.contains(&mode) {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "subtitle_mode must be auto, always or never".into(),
        ))
    }
}

fn validate_segment_skip(mode: &str) -> Result<(), AppError> {
    if SEGMENT_SKIP_MODES.contains(&mode) {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "segment_skip must be button, auto or off".into(),
        ))
    }
}

#[derive(Deserialize)]
struct CreateProfile {
    name: String,
    pin: Option<String>,
    avatar_color: Option<String>,
    audio_lang: Option<String>,
    subtitle_lang: Option<String>,
    subtitle_mode: Option<String>,
}

async fn list_profiles(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ProfileDto>>, AppError> {
    Ok(Json(list_profiles_for(&state.pool, user.user_id).await?))
}

async fn create_profile(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateProfile>,
) -> Result<(StatusCode, Json<ProfileDto>), AppError> {
    validate_name(&body.name)?;
    if let Some(color) = &body.avatar_color {
        validate_color(color)?;
    }
    if let Some(mode) = &body.subtitle_mode {
        validate_mode(mode)?;
    }
    let pin_hash = match &body.pin {
        Some(pin) => {
            validate_pin(pin)?;
            Some(hash_password(pin)?)
        }
        None => None,
    };
    let row = sqlx::query_as::<_, ProfileRow>(
        "INSERT INTO profiles (user_id, name, pin_hash, avatar_color, audio_lang, subtitle_lang, subtitle_mode) VALUES ($1, $2, $3, COALESCE($4, '#7c5cbf'), $5, $6, COALESCE($7, 'auto')) RETURNING id, user_id, name, pin_hash, avatar_color, audio_lang, subtitle_lang, subtitle_mode, home_rail_order, home_rails_hidden, segment_skip, autoplay_next",
    )
    .bind(user.user_id)
    .bind(body.name.trim())
    .bind(pin_hash)
    .bind(&body.avatar_color)
    .bind(&body.audio_lang)
    .bind(&body.subtitle_lang)
    .bind(&body.subtitle_mode)
    .fetch_one(&state.pool)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            AppError::Conflict("you already have a profile with that name".into())
        }
        _ => AppError::from(e),
    })?;
    Ok((StatusCode::CREATED, Json(ProfileDto::from(row))))
}

#[derive(Deserialize)]
struct UpdateProfile {
    name: Option<String>,
    pin: Option<String>,
    #[serde(default)]
    clear_pin: bool,
    avatar_color: Option<String>,
    audio_lang: Option<String>,
    subtitle_lang: Option<String>,
    subtitle_mode: Option<String>,
    /// Back to "no preference" — `null` alone can't say that,
    /// since an absent field means "leave it".
    #[serde(default)]
    clear_audio_lang: bool,
    #[serde(default)]
    clear_subtitle_lang: bool,
    home_rails: Option<Vec<HomeRail>>,
    segment_skip: Option<String>,
    autoplay_next: Option<bool>,
}

async fn update_profile(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateProfile>,
) -> Result<Json<ProfileDto>, AppError> {
    let id = parse_id(&id)?;
    // D124: an app edits only the profile it is using. Without this, a
    // child's phone could take the PIN off a parent's profile.
    if user.device_id().is_some() {
        if user.active_profile_id != Some(id) {
            return Err(AppError::NotFound("no such profile".into()));
        }
        if body.pin.is_some() || body.clear_pin {
            return Err(AppError::BadRequest(
                "a PIN can only be changed on the web".into(),
            ));
        }
    }
    if let Some(name) = &body.name {
        validate_name(name)?;
    }
    if let Some(color) = &body.avatar_color {
        validate_color(color)?;
    }
    if let Some(mode) = &body.subtitle_mode {
        validate_mode(mode)?;
    }
    if let Some(mode) = &body.segment_skip {
        validate_segment_skip(mode)?;
    }
    let rails = body
        .home_rails
        .as_deref()
        .map(split_home_rails)
        .transpose()?;
    let (rail_order, rails_hidden) = match rails {
        Some((order, hidden)) => (Some(order), Some(hidden)),
        None => (None, None),
    };
    let pin_hash: Option<Option<String>> = if body.clear_pin {
        Some(None)
    } else if let Some(pin) = &body.pin {
        validate_pin(pin)?;
        Some(Some(hash_password(pin)?))
    } else {
        None
    };
    let row = sqlx::query_as::<_, ProfileRow>(
        "UPDATE profiles SET name = COALESCE($3, name), pin_hash = CASE WHEN $4 THEN $5 ELSE pin_hash END, avatar_color = COALESCE($6, avatar_color), audio_lang = CASE WHEN $14 THEN NULL ELSE COALESCE($7, audio_lang) END, subtitle_lang = CASE WHEN $15 THEN NULL ELSE COALESCE($8, subtitle_lang) END, subtitle_mode = COALESCE($9, subtitle_mode), home_rail_order = COALESCE($10, home_rail_order), home_rails_hidden = COALESCE($11, home_rails_hidden), segment_skip = COALESCE($12, segment_skip), autoplay_next = COALESCE($13, autoplay_next) WHERE id = $1 AND user_id = $2 RETURNING id, user_id, name, pin_hash, avatar_color, audio_lang, subtitle_lang, subtitle_mode, home_rail_order, home_rails_hidden, segment_skip, autoplay_next",
    )
    .bind(id)
    .bind(user.user_id)
    .bind(body.name.as_deref().map(str::trim))
    .bind(pin_hash.is_some())
    .bind(pin_hash.flatten())
    .bind(&body.avatar_color)
    .bind(&body.audio_lang)
    .bind(&body.subtitle_lang)
    .bind(&body.subtitle_mode)
    .bind(rail_order)
    .bind(rails_hidden)
    .bind(&body.segment_skip)
    .bind(body.autoplay_next)
    .bind(body.clear_audio_lang)
    .bind(body.clear_subtitle_lang)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            AppError::Conflict("you already have a profile with that name".into())
        }
        _ => AppError::from(e),
    })?
    .ok_or_else(|| AppError::NotFound("no such profile".into()))?;
    Ok(Json(ProfileDto::from(row)))
}

async fn delete_profile(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let id = parse_id(&id)?;
    let done = sqlx::query("DELETE FROM profiles WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.user_id)
        .execute(&state.pool)
        .await
        .map_err(AppError::from)?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("no such profile".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SelectProfile {
    pin: Option<String>,
}

/// Select the active profile for this session. A profile with a
/// PIN requires it — that is what keeps a kids' profile (and an
/// adults' one) honest on a shared TV account.
///
/// T9 (review M10): wrong PINs are limited like passwords (A1's
/// limiter), per profile and per client address: four free, then a
/// lock that starts at a minute and doubles. A request without a PIN
/// guesses nothing and isn't counted.
async fn select_profile(
    State(state): State<AppState>,
    user: AuthUser,
    connect: ClientIp,
    Path(id): Path<String>,
    Json(body): Json<SelectProfile>,
) -> Result<Json<ProfileDto>, AppError> {
    let id = parse_id(&id)?;
    let row = fetch_row(&state.pool, user.user_id, id).await?;
    if let Some(pin_hash) = &row.pin_hash {
        let Some(pin) = body.pin.as_deref() else {
            return Err(AppError::Unauthorized("wrong PIN".into()));
        };
        let now = Instant::now();
        let profile_key = format!("pin:{id}");
        let ip_key = format!(
            "pin-ip:{}",
            connect.0.map(|ip| ip.to_string()).unwrap_or_default()
        );
        for key in [&profile_key, &ip_key] {
            if let Some(remaining) = state.limiter.locked_for(key, now) {
                return Err(AppError::RateLimited(remaining.as_secs().max(1)));
            }
        }
        if !verify_password(pin, pin_hash) {
            state.limiter.record_failure(&profile_key, now);
            state.limiter.record_failure(&ip_key, now);
            return Err(AppError::Unauthorized("wrong PIN".into()));
        }
        state.limiter.record_success(&profile_key);
        state.limiter.record_success(&ip_key);
    }
    let update = if let Some(device) = user.device_id() {
        sqlx::query("UPDATE device_tokens SET profile_id = $1 WHERE id = $2 AND user_id = $3")
            .bind(id)
            .bind(device)
            .bind(user.user_id)
    } else {
        sqlx::query("UPDATE sessions SET active_profile_id = $1 WHERE id = $2")
            .bind(id)
            .bind(user.session_id()?)
    };
    if update
        .execute(&state.pool)
        .await
        .map_err(AppError::from)?
        .rows_affected()
        == 0
    {
        return Err(AppError::Unauthorized("sign in again".into()));
    }
    Ok(Json(ProfileDto::from(row)))
}

// ------------------------------------------- admin: D41 (POD5)

#[derive(Serialize, sqlx::FromRow)]
struct AdminProfileDto {
    id: Uuid,
    user_id: Uuid,
    username: String,
    name: String,
    /// D41: may this profile see podcast shows whose feed marks them
    /// explicit? On by default.
    allow_explicit: bool,
}

/// Admin: every account's profiles, with the permissions an admin sets
/// on them (D41's explicit-content flag).
async fn admin_list_profiles(
    State(state): State<AppState>,
    _admin: crate::auth::AdminUser,
) -> Result<Json<Vec<AdminProfileDto>>, AppError> {
    let rows = sqlx::query_as::<_, AdminProfileDto>(
        "SELECT p.id, p.user_id, u.username, p.name, p.allow_explicit
         FROM profiles p JOIN users u ON u.id = p.user_id
         ORDER BY u.created_at, u.username, p.created_at, p.name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExplicitBody {
    allow_explicit: bool,
}

/// D41 (decided 2026-11-27): an admin allows or forbids a profile
/// explicit podcast content, as Audiobookshelf's per-user permission.
/// Off, the profile's explicit shows and their episodes, streams and
/// progress read as not found; on (the default), nothing changes. Only
/// an admin sets it — a profile's own settings can't. Takes effect on
/// the profile's next request.
async fn admin_set_explicit(
    State(state): State<AppState>,
    admin: crate::auth::AdminUser,
    Path(id): Path<String>,
    Json(body): Json<ExplicitBody>,
) -> Result<Json<AdminProfileDto>, AppError> {
    let id = parse_id(&id)?;
    let row = sqlx::query_as::<_, AdminProfileDto>(
        "UPDATE profiles p SET allow_explicit = $2
         FROM users u WHERE u.id = p.user_id AND p.id = $1
         RETURNING p.id, p.user_id, u.username, p.name, p.allow_explicit",
    )
    .bind(id)
    .bind(body.allow_explicit)
    .fetch_optional(&state.pool)
    .await
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::NotFound("no such profile".into()))?;
    crate::activity::record(
        &state.pool,
        crate::activity::Entry::by_user(
            "profile.explicit_changed",
            admin.0.user_id,
            &admin.0.username,
            format!(
                "{} {} explicit podcasts for {}'s profile {}",
                admin.0.username,
                if row.allow_explicit {
                    "allowed"
                } else {
                    "turned off"
                },
                row.username,
                row.name
            ),
        )
        .profile(row.id)
        .detail(serde_json::json!({ "allow_explicit": row.allow_explicit })),
    )
    .await;
    Ok(Json(row))
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/profiles", get(admin_list_profiles))
        .route(
            "/api/v1/admin/profiles/{id}/explicit",
            axum::routing::put(admin_set_explicit),
        )
        .route("/api/v1/profiles", get(list_profiles).post(create_profile))
        .route(
            "/api/v1/profiles/{id}",
            axum::routing::patch(update_profile).delete(delete_profile),
        )
        .route("/api/v1/profiles/{id}/select", post(select_profile))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(rails: &[HomeRail]) -> Vec<&str> {
        rails.iter().map(|r| r.id.as_str()).collect()
    }

    fn strings(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    /// The AB8 book shelves, which follow the video rails by default.
    const BOOK_RAILS: [&str; 7] = [
        "continue_listening",
        "continue_series",
        "recently_added_books",
        "recent_series",
        "discover_books",
        "listen_again",
        "newest_authors",
    ];

    #[test]
    fn default_rails_are_all_visible_in_default_order() {
        let rails = home_rails(&[], &[]);
        assert_eq!(ids(&rails), HOME_RAILS);
        assert!(rails.iter().all(|r| r.visible));
    }

    #[test]
    fn stored_order_wins_and_missing_rails_go_last() {
        let rails = home_rails(&strings(&["recently_added"]), &strings(&["next_up"]));
        assert_eq!(
            ids(&rails)[..7],
            [
                "recently_added",
                "libraries",
                "continue_watching",
                "next_up",
                "on_now",
                "recommendations",
                "latest"
            ]
        );
        assert_eq!(ids(&rails)[7..], BOOK_RAILS);
        let hidden: Vec<&str> = rails
            .iter()
            .filter(|r| !r.visible)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(hidden, ["next_up"]);
    }

    #[test]
    fn unknown_and_repeated_stored_ids_are_dropped() {
        let rails = home_rails(
            &strings(&["gone_rail", "next_up", "next_up", "continue_watching"]),
            &strings(&["gone_rail"]),
        );
        assert_eq!(
            ids(&rails)[..7],
            [
                "next_up",
                "continue_watching",
                "libraries",
                "on_now",
                "recommendations",
                "recently_added",
                "latest"
            ]
        );
        assert_eq!(ids(&rails)[7..], BOOK_RAILS);
        assert!(rails.iter().all(|r| r.visible));
    }

    #[test]
    fn split_round_trips_through_home_rails() {
        let wanted = vec![
            HomeRail {
                id: "next_up".into(),
                visible: true,
            },
            HomeRail {
                id: "recently_added".into(),
                visible: false,
            },
            HomeRail {
                id: "latest".into(),
                visible: false,
            },
            HomeRail {
                id: "continue_watching".into(),
                visible: true,
            },
            HomeRail {
                id: "libraries".into(),
                visible: true,
            },
        ];
        let (order, hidden) = split_home_rails(&wanted).unwrap();
        assert_eq!(hidden, strings(&["recently_added", "latest"]));
        let back = home_rails(&order, &hidden);
        assert_eq!(back[..5], wanted[..]);
        assert_eq!(ids(&back)[5..7], ["on_now", "recommendations"]);
        assert_eq!(ids(&back)[7..], BOOK_RAILS);
        assert!(back[5..].iter().all(|r| r.visible));
    }

    #[test]
    fn continue_listening_moves_but_never_hides() {
        let hide = [HomeRail {
            id: "continue_listening".into(),
            visible: false,
        }];
        assert!(split_home_rails(&hide).is_err());
        let first = [
            HomeRail {
                id: "continue_listening".into(),
                visible: true,
            },
            HomeRail {
                id: "listen_again".into(),
                visible: false,
            },
        ];
        let (order, hidden) = split_home_rails(&first).unwrap();
        assert_eq!(order[0], "continue_listening");
        assert_eq!(hidden, strings(&["listen_again"]));
        // A stored hide (an old bundle, a hand edit) is overruled.
        let rails = home_rails(&[], &strings(&["continue_listening", "newest_authors"]));
        let shown = |id: &str| rails.iter().find(|r| r.id == id).unwrap().visible;
        assert!(shown("continue_listening"));
        assert!(!shown("newest_authors"));
    }

    #[test]
    fn split_rejects_unknown_and_duplicate_ids() {
        let unknown = [HomeRail {
            id: "live_tv".into(),
            visible: true,
        }];
        assert!(split_home_rails(&unknown).is_err());
        let twice = [
            HomeRail {
                id: "next_up".into(),
                visible: true,
            },
            HomeRail {
                id: "next_up".into(),
                visible: false,
            },
        ];
        assert!(split_home_rails(&twice).is_err());
    }

    #[test]
    fn segment_skip_modes() {
        for ok in ["button", "auto", "off"] {
            assert!(validate_segment_skip(ok).is_ok());
        }
        assert!(validate_segment_skip("always").is_err());
    }
}

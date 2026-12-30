//! LTV7: the viewer's side of Live TV — the channel list with what is on
//! now and next, the guide grid, a programme's detail and its cached
//! icon, and the channel up/down order the live player follows. The
//! player itself is `web/src/routes/watch/live/[id]`; playback is LTV6's
//! (`crate::livetv_play`).
//!
//! **Access** is LTV6's rule throughout: a profile with a grant to the
//! channel's library sees the channel when it isn't hidden; an admin
//! sees every channel (a hidden one is marked `hidden`); anyone else
//! gets a 404. A programme (and its icon) is open to whoever may see a
//! channel linked to its guide channel. A list holds exactly the
//! channels its caller could open one by one, so channel up/down never
//! lands on a 404.
//!
//! Routes (a web session with a profile selected):
//! - `GET /api/v1/livetv/channels?library=` — the channels, in channel
//!   order ([`channel_order`]), each with its logo, whether it has a
//!   guide, and the programme on now and the one after ([`now_next`]).
//!   `library` limits the list to one Live TV library.
//! - `GET /api/v1/livetv/on-now` — the first [`ON_NOW`] of the profile's
//!   channels with a programme on, for Home (D164).
//! - `GET /api/v1/livetv/channels/{id}` — one channel as above, with the
//!   channel up and channel down from it in its library's order
//!   ([`neighbours`]: it wraps round, as a TV's does).
//! - `GET /api/v1/livetv/guide?library=&from=&to=` — the grid: every
//!   channel in order with its programmes overlapping `from`..`to`
//!   (RFC 3339; by default the half-hour now is in and three hours on,
//!   at most [`MAX_SPAN_HOURS`] hours; [`guide_span`]), and the first
//!   start and last end the guide holds, for the day picker.
//! - `GET /api/v1/livetv/programmes/{id}` — a programme's detail (its
//!   description, categories and episode).
//! - `GET /api/v1/livetv/programmes/{id}/icon` — its icon, from the
//!   artwork cache. **Icons are cached on first sight** ([`icon`]): the
//!   first viewer to need one has Parlour fetch it into
//!   `ARTWORK_DIR/livetv/icons/<key>.<ext>` (the key a hash of the
//!   address, so programmes sharing an icon share the file); a failure
//!   is remembered for [`ICON_RETRY`] so a dead host isn't asked again
//!   on every page; the hourly prune ([`spawn_icon_prune`]) removes
//!   copies no programme in the window names any more.
//!
//! Secrets (TODO.md Phase 13, reading 5): no answer here carries a
//! guide's, a stream's or an icon's address; an icon is served by
//! Parlour, and its failures are a plain 404.

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, DurationRound, Utc};
use parlour_catalog::livetv_channels::{fetch_logo, logo_key, logo_route, number_sort_key};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::AppError;
use crate::http::AppState;

/// The longest stretch one guide request covers.
pub const MAX_SPAN_HOURS: i64 = 36;
/// What the guide shows when asked for no stretch: from the half hour
/// now is in, this many hours on.
pub const DEFAULT_SPAN_HOURS: i64 = 3;
/// How many channels Home's On now row holds.
const ON_NOW: usize = 20;
/// How long an icon that couldn't be fetched is left before it is tried
/// again.
pub const ICON_RETRY: Duration = Duration::from_secs(6 * 3600);
/// How often cached icons are pruned.
pub const ICON_PRUNE_EVERY: Duration = Duration::from_secs(3600);
/// The image types a cached icon may be, as LTV4's logos.
const ICON_EXTS: [&str; 4] = ["jpg", "png", "webp", "gif"];

fn db(e: sqlx::Error) -> AppError {
    AppError::from(e)
}

fn profile_of(user: &AuthUser) -> Result<Uuid, AppError> {
    user.active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))
}

fn parse_id(id: &str, what: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound(format!("no such {what}")))
}

// ------------------------------------------------------------ the rules

/// A channel as the order needs it.
pub trait Ordered {
    fn number(&self) -> Option<&str>;
    fn name(&self) -> &str;
    fn id(&self) -> Uuid;
}

/// Channel order, the one LTV4's admin list and LTV5's guide overview
/// use: numbered channels by number (`5` < `5.1` < `5.10` < `6`), then
/// the unnumbered by name ignoring case; the id breaks a tie.
pub fn channel_order<T: Ordered>(channels: &mut [T]) {
    channels.sort_by(|a, b| {
        let key = |c: &T| {
            (
                c.number().is_none(),
                c.number().map(number_sort_key),
                c.name().to_lowercase(),
                c.id(),
            )
        };
        key(a).cmp(&key(b))
    });
}

/// Channel down and channel up from `current` in `order` (a library's
/// channels in channel order): the one before and the one after,
/// wrapping round at either end. `None` for both when `current` is the
/// only channel or isn't in the list.
pub fn neighbours(order: &[Uuid], current: Uuid) -> (Option<Uuid>, Option<Uuid>) {
    let Some(at) = order.iter().position(|id| *id == current) else {
        return (None, None);
    };
    if order.len() < 2 {
        return (None, None);
    }
    let down = order[(at + order.len() - 1) % order.len()];
    let up = order[(at + 1) % order.len()];
    (Some(down), Some(up))
}

/// A programme's times, as [`now_next`] needs them.
pub trait Timed {
    fn starts_at(&self) -> DateTime<Utc>;
    fn ends_at(&self) -> DateTime<Utc>;
}

/// What is on `now` and what comes next, from one guide channel's
/// programmes in start order. "Now" is the first programme with
/// `starts_at <= now < ends_at`; "next" is the first to start after
/// `now`. So a gap in the guide shows only what comes next, and when a
/// guide overlaps two programmes the later one is "next" only if it
/// hasn't started yet.
pub fn now_next<T: Timed + Clone>(programmes: &[T], now: DateTime<Utc>) -> (Option<T>, Option<T>) {
    let on = programmes
        .iter()
        .find(|p| p.starts_at() <= now && now < p.ends_at())
        .cloned();
    let next = programmes.iter().find(|p| p.starts_at() > now).cloned();
    (on, next)
}

/// The stretch a guide request covers: `from`..`to` when both are given
/// (`to` after `from`, at most [`MAX_SPAN_HOURS`] apart); otherwise from
/// the half hour `now` is in (or `from`) for [`DEFAULT_SPAN_HOURS`].
pub fn guide_span(
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Result<(DateTime<Utc>, DateTime<Utc>), &'static str> {
    let from = match from {
        Some(from) => from,
        None => now
            .duration_trunc(chrono::Duration::minutes(30))
            .unwrap_or(now),
    };
    let to = to.unwrap_or(from + chrono::Duration::hours(DEFAULT_SPAN_HOURS));
    if to <= from {
        return Err("the guide's end must come after its start");
    }
    if to - from > chrono::Duration::hours(MAX_SPAN_HOURS) {
        return Err("the guide covers at most 36 hours at a time");
    }
    Ok((from, to))
}

// ------------------------------------------------------------ the rows

#[derive(Debug, Clone, sqlx::FromRow)]
struct ChannelRow {
    id: Uuid,
    library_id: Uuid,
    number: Option<String>,
    name: String,
    group_name: Option<String>,
    logo_path: Option<String>,
    hidden: bool,
    guide_channel_id: Option<Uuid>,
}

impl Ordered for ChannelRow {
    fn number(&self) -> Option<&str> {
        self.number.as_deref()
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn id(&self) -> Uuid {
        self.id
    }
}

/// A programme in a list or the grid (no description: that is the
/// detail's).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ProgrammeBrief {
    pub id: Uuid,
    #[serde(skip)]
    pub guide_channel_id: Uuid,
    pub title: String,
    pub subtitle: Option<String>,
    pub episode: Option<String>,
    pub categories: Vec<String>,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    /// Parlour's route to the programme's icon, when the guide names one
    /// (never the icon's own address).
    #[sqlx(skip)]
    pub icon_url: Option<String>,
    #[serde(skip)]
    pub has_icon: bool,
}

impl ProgrammeBrief {
    fn with_icon(mut self) -> Self {
        self.icon_url = self
            .has_icon
            .then(|| format!("/api/v1/livetv/programmes/{}/icon", self.id));
        self
    }
}

impl Timed for ProgrammeBrief {
    fn starts_at(&self) -> DateTime<Utc> {
        self.starts_at
    }
    fn ends_at(&self) -> DateTime<Utc> {
        self.ends_at
    }
}

/// The channels this profile may see — in one library, or in every Live
/// TV library — in channel order. LTV6's rule in SQL: a grant and not
/// hidden, or an admin.
async fn visible_channels(
    app: &AppState,
    profile_id: Uuid,
    admin: bool,
    library: Option<Uuid>,
) -> Result<Vec<ChannelRow>, AppError> {
    let mut rows = sqlx::query_as::<_, ChannelRow>(
        "SELECT c.id, c.library_id, c.number, c.name, c.group_name, c.logo_path, c.hidden,
                c.guide_channel_id
         FROM livetv_channels c
         JOIN libraries l ON l.id = c.library_id AND l.kind = 'livetv'
         WHERE ($1::uuid IS NULL OR c.library_id = $1)
           AND ($3 OR (NOT c.hidden AND EXISTS (
                SELECT 1 FROM library_access a
                WHERE a.library_id = c.library_id AND a.profile_id = $2)))",
    )
    .bind(library)
    .bind(profile_id)
    .bind(admin)
    .fetch_all(&app.pool)
    .await
    .map_err(db)?;
    channel_order(&mut rows);
    Ok(rows)
}

/// The channel when this profile may see it; 404 otherwise.
async fn visible_channel(
    app: &AppState,
    user: &AuthUser,
    channel_id: Uuid,
) -> Result<ChannelRow, AppError> {
    let profile_id = profile_of(user)?;
    sqlx::query_as::<_, ChannelRow>(
        "SELECT c.id, c.library_id, c.number, c.name, c.group_name, c.logo_path, c.hidden,
                c.guide_channel_id
         FROM livetv_channels c
         WHERE c.id = $1
           AND ($3 OR (NOT c.hidden AND EXISTS (
                SELECT 1 FROM library_access a
                WHERE a.library_id = c.library_id AND a.profile_id = $2)))",
    )
    .bind(channel_id)
    .bind(profile_id)
    .bind(user.is_admin)
    .fetch_optional(&app.pool)
    .await
    .map_err(db)?
    .ok_or_else(|| AppError::NotFound("no such channel".into()))
}

/// The first few programmes ending after `now` on each guide channel
/// (four, so an overlap in the guide still leaves a "next").
async fn upcoming(
    app: &AppState,
    guide_channels: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, Vec<ProgrammeBrief>>, AppError> {
    if guide_channels.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, ProgrammeBrief>(
        "SELECT id, guide_channel_id, title, subtitle, episode, categories, starts_at, ends_at,
                has_icon
         FROM (SELECT p.id, p.guide_channel_id, p.title, p.subtitle, p.episode_num AS episode,
                      p.categories, p.starts_at, p.ends_at, (p.icon_url IS NOT NULL) AS has_icon,
                      row_number() OVER (PARTITION BY p.guide_channel_id
                                         ORDER BY p.starts_at) AS n
               FROM livetv_programmes p
               WHERE p.guide_channel_id = ANY($1) AND p.ends_at > $2) x
         WHERE n <= 4
         ORDER BY guide_channel_id, starts_at",
    )
    .bind(guide_channels)
    .bind(now)
    .fetch_all(&app.pool)
    .await
    .map_err(db)?;
    let mut by_channel: HashMap<Uuid, Vec<ProgrammeBrief>> = HashMap::new();
    for p in rows {
        by_channel
            .entry(p.guide_channel_id)
            .or_default()
            .push(p.with_icon());
    }
    Ok(by_channel)
}

// ------------------------------------------------------------ channels

#[derive(Debug, Serialize)]
struct ViewerChannel {
    id: Uuid,
    library_id: Uuid,
    number: Option<String>,
    name: String,
    group: Option<String>,
    logo_url: Option<String>,
    /// Only an admin ever sees a hidden channel.
    hidden: bool,
    /// Whether the channel is linked to a guide channel.
    has_guide: bool,
    now: Option<ProgrammeBrief>,
    next: Option<ProgrammeBrief>,
}

fn viewer_channel(
    c: &ChannelRow,
    upcoming: &HashMap<Uuid, Vec<ProgrammeBrief>>,
    now: DateTime<Utc>,
) -> ViewerChannel {
    let (on, next) = c
        .guide_channel_id
        .and_then(|g| upcoming.get(&g))
        .map(|list| now_next(list, now))
        .unwrap_or((None, None));
    ViewerChannel {
        id: c.id,
        library_id: c.library_id,
        number: c.number.clone(),
        name: c.name.clone(),
        group: c.group_name.clone(),
        logo_url: logo_route(c.id, c.logo_path.as_deref()),
        hidden: c.hidden,
        has_guide: c.guide_channel_id.is_some(),
        now: on,
        next,
    }
}

#[derive(Deserialize)]
struct LibraryQuery {
    library: Option<String>,
}

fn library_param(raw: Option<&str>) -> Result<Option<Uuid>, AppError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => Uuid::parse_str(s)
            .map(Some)
            .map_err(|_| AppError::NotFound("no such library".into())),
    }
}

async fn list_channels(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<LibraryQuery>,
) -> Result<Json<Vec<ViewerChannel>>, AppError> {
    let library = library_param(q.library.as_deref())?;
    let channels = visible_channels(&app, profile_of(&user)?, user.is_admin, library).await?;
    let guides: Vec<Uuid> = channels.iter().filter_map(|c| c.guide_channel_id).collect();
    let now = Utc::now();
    let upcoming = upcoming(&app, &guides, now).await?;
    Ok(Json(
        channels
            .iter()
            .map(|c| viewer_channel(c, &upcoming, now))
            .collect(),
    ))
}

/// Home's On now row (D164): the first [`ON_NOW`] channels with a
/// programme on, in channel order. An admin gets what the profile was
/// granted, as in Home's other rows: no hidden channels.
async fn on_now(
    State(app): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ViewerChannel>>, AppError> {
    let channels = visible_channels(&app, profile_of(&user)?, false, None).await?;
    let now = Utc::now();
    let mut on = Vec::new();
    // In batches: a provider's list has thousands of channels, and the
    // first few fill the row.
    for batch in channels.chunks(100) {
        let guides: Vec<Uuid> = batch.iter().filter_map(|c| c.guide_channel_id).collect();
        let upcoming = upcoming(&app, &guides, now).await?;
        let batch = batch.iter().map(|c| viewer_channel(c, &upcoming, now));
        on.extend(batch.filter(|c| c.now.is_some()));
        if on.len() >= ON_NOW {
            break;
        }
    }
    on.truncate(ON_NOW);
    Ok(Json(on))
}

#[derive(Debug, Serialize)]
struct Neighbour {
    id: Uuid,
    number: Option<String>,
    name: String,
}

#[derive(Debug, Serialize)]
struct ChannelDetail {
    #[serde(flatten)]
    channel: ViewerChannel,
    /// Channel up: the next in the library's order (wrapping round).
    up: Option<Neighbour>,
    /// Channel down: the one before.
    down: Option<Neighbour>,
}

async fn get_channel(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<ChannelDetail>, AppError> {
    let channel_id = parse_id(&id, "channel")?;
    let channel = visible_channel(&app, &user, channel_id).await?;
    let order = visible_channels(
        &app,
        profile_of(&user)?,
        user.is_admin,
        Some(channel.library_id),
    )
    .await?;
    let ids: Vec<Uuid> = order.iter().map(|c| c.id).collect();
    let (down, up) = neighbours(&ids, channel_id);
    let neighbour = |id: Option<Uuid>| {
        id.and_then(|id| order.iter().find(|c| c.id == id))
            .map(|c| Neighbour {
                id: c.id,
                number: c.number.clone(),
                name: c.name.clone(),
            })
    };
    let now = Utc::now();
    let guides: Vec<Uuid> = channel.guide_channel_id.into_iter().collect();
    let upcoming = upcoming(&app, &guides, now).await?;
    Ok(Json(ChannelDetail {
        channel: viewer_channel(&channel, &upcoming, now),
        up: neighbour(up),
        down: neighbour(down),
    }))
}

// ------------------------------------------------------------ the guide

#[derive(Deserialize)]
struct GuideQuery {
    library: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

fn time_param(raw: Option<&str>, what: &str) -> Result<Option<DateTime<Utc>>, AppError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => DateTime::parse_from_rfc3339(s)
            .map(|t| Some(t.with_timezone(&Utc)))
            .map_err(|_| AppError::BadRequest(format!("`{what}` must be an RFC 3339 time"))),
    }
}

#[derive(Debug, Serialize)]
struct GuideRow {
    #[serde(flatten)]
    channel: ViewerChannel,
    programmes: Vec<ProgrammeBrief>,
}

#[derive(Debug, Serialize)]
struct GuideGrid {
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    now: DateTime<Utc>,
    /// The first start and the last end the guide holds for these
    /// channels (the day picker's range); null with no programmes.
    first_start: Option<DateTime<Utc>>,
    last_end: Option<DateTime<Utc>>,
    channels: Vec<GuideRow>,
}

async fn guide(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<GuideQuery>,
) -> Result<Json<GuideGrid>, AppError> {
    let library = library_param(q.library.as_deref())?;
    let now = Utc::now();
    let (from, to) = guide_span(
        time_param(q.from.as_deref(), "from")?,
        time_param(q.to.as_deref(), "to")?,
        now,
    )
    .map_err(|why| AppError::BadRequest(why.into()))?;
    let channels = visible_channels(&app, profile_of(&user)?, user.is_admin, library).await?;
    let guides: Vec<Uuid> = channels.iter().filter_map(|c| c.guide_channel_id).collect();
    let mut in_span: HashMap<Uuid, Vec<ProgrammeBrief>> = HashMap::new();
    let (mut first_start, mut last_end) = (None, None);
    if !guides.is_empty() {
        let rows = sqlx::query_as::<_, ProgrammeBrief>(
            "SELECT p.id, p.guide_channel_id, p.title, p.subtitle, p.episode_num AS episode,
                    p.categories, p.starts_at, p.ends_at, (p.icon_url IS NOT NULL) AS has_icon
             FROM livetv_programmes p
             WHERE p.guide_channel_id = ANY($1) AND p.ends_at > $2 AND p.starts_at < $3
             ORDER BY p.guide_channel_id, p.starts_at",
        )
        .bind(&guides)
        .bind(from)
        .bind(to)
        .fetch_all(&app.pool)
        .await
        .map_err(db)?;
        for p in rows {
            in_span
                .entry(p.guide_channel_id)
                .or_default()
                .push(p.with_icon());
        }
        (first_start, last_end) =
            sqlx::query_as::<_, (Option<DateTime<Utc>>, Option<DateTime<Utc>>)>(
                "SELECT min(starts_at), max(ends_at) FROM livetv_programmes
             WHERE guide_channel_id = ANY($1)",
            )
            .bind(&guides)
            .fetch_one(&app.pool)
            .await
            .map_err(db)?;
    }
    let upcoming = upcoming(&app, &guides, now).await?;
    let rows = channels
        .iter()
        .map(|c| GuideRow {
            channel: viewer_channel(c, &upcoming, now),
            programmes: c
                .guide_channel_id
                .and_then(|g| in_span.get(&g).cloned())
                .unwrap_or_default(),
        })
        .collect();
    Ok(Json(GuideGrid {
        from,
        to,
        now,
        first_start,
        last_end,
        channels: rows,
    }))
}

// ------------------------------------------------------------ programmes

#[derive(Debug, sqlx::FromRow)]
struct ProgrammeRow {
    id: Uuid,
    title: String,
    subtitle: Option<String>,
    description: Option<String>,
    episode: Option<String>,
    categories: Vec<String>,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    icon_address: Option<String>,
}

/// The programme, when this profile may see a channel its guide channel
/// is linked to; 404 otherwise.
async fn visible_programme(
    app: &AppState,
    user: &AuthUser,
    programme_id: Uuid,
) -> Result<ProgrammeRow, AppError> {
    let profile_id = profile_of(user)?;
    sqlx::query_as::<_, ProgrammeRow>(
        "SELECT p.id, p.title, p.subtitle, p.description, p.episode_num AS episode,
                p.categories, p.starts_at, p.ends_at, p.icon_url AS icon_address
         FROM livetv_programmes p
         WHERE p.id = $1
           AND EXISTS (
                SELECT 1 FROM livetv_channels c
                WHERE c.guide_channel_id = p.guide_channel_id
                  AND ($3 OR (NOT c.hidden AND EXISTS (
                       SELECT 1 FROM library_access a
                       WHERE a.library_id = c.library_id AND a.profile_id = $2))))",
    )
    .bind(programme_id)
    .bind(profile_id)
    .bind(user.is_admin)
    .fetch_optional(&app.pool)
    .await
    .map_err(db)?
    .ok_or_else(|| AppError::NotFound("no such programme".into()))
}

#[derive(Debug, Serialize)]
struct ProgrammeDetail {
    id: Uuid,
    title: String,
    subtitle: Option<String>,
    description: Option<String>,
    episode: Option<String>,
    categories: Vec<String>,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
    icon_url: Option<String>,
}

async fn get_programme(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<ProgrammeDetail>, AppError> {
    let p = visible_programme(&app, &user, parse_id(&id, "programme")?).await?;
    Ok(Json(ProgrammeDetail {
        icon_url: p
            .icon_address
            .is_some()
            .then(|| format!("/api/v1/livetv/programmes/{}/icon", p.id)),
        id: p.id,
        title: p.title,
        subtitle: p.subtitle,
        description: p.description,
        episode: p.episode,
        categories: p.categories,
        starts_at: p.starts_at,
        ends_at: p.ends_at,
    }))
}

// ------------------------------------------------------------ icons

/// Where cached programme icons are kept.
pub fn icon_dir(artwork_dir: &FsPath) -> PathBuf {
    artwork_dir.join("livetv").join("icons")
}

/// The marker a failed fetch leaves for `key`.
fn miss_marker(dir: &FsPath, key: &str) -> PathBuf {
    dir.join(format!("{key}.miss"))
}

/// The cached copy for `key`, if there is one.
async fn cached_icon(dir: &FsPath, key: &str) -> Option<(PathBuf, &'static str)> {
    for ext in ICON_EXTS {
        let path = dir.join(format!("{key}.{ext}"));
        if tokio::fs::metadata(&path).await.is_ok_and(|m| m.is_file()) {
            return Some((path, ext));
        }
    }
    None
}

/// Whether a failed fetch for `key` was recorded less than
/// [`ICON_RETRY`] ago.
async fn recently_missed(dir: &FsPath, key: &str) -> bool {
    let Ok(meta) = tokio::fs::metadata(miss_marker(dir, key)).await else {
        return false;
    };
    meta.modified()
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < ICON_RETRY)
}

/// The copy in `dir` of the picture at `address`, fetching it on first
/// sight. `None` when it can't be had (now, or within [`ICON_RETRY`] of a
/// failure).
async fn icon(
    http: &reqwest::Client,
    dir: &FsPath,
    address: &str,
) -> Option<(Vec<u8>, &'static str)> {
    let key = logo_key(address);
    if let Some((path, ext)) = cached_icon(dir, &key).await {
        if let Ok(bytes) = tokio::fs::read(&path).await {
            return Some((bytes, ext));
        }
    }
    if recently_missed(dir, &key).await {
        return None;
    }
    match fetch_logo(http, address).await {
        Ok((bytes, ext)) => {
            let dest = dir.join(format!("{key}.{ext}"));
            let temp = dir.join(format!(".{key}.{}.part", Uuid::new_v4().simple()));
            let written = async {
                tokio::fs::create_dir_all(dir).await?;
                tokio::fs::write(&temp, &bytes).await?;
                tokio::fs::rename(&temp, &dest).await
            }
            .await;
            if written.is_err() {
                let _ = tokio::fs::remove_file(&temp).await;
            } else {
                let _ = tokio::fs::remove_file(miss_marker(dir, &key)).await;
            }
            Some((bytes, ext))
        }
        Err(_) => {
            if tokio::fs::create_dir_all(dir).await.is_ok() {
                let _ = tokio::fs::write(miss_marker(dir, &key), b"").await;
            }
            None
        }
    }
}

fn content_type(ext: &str) -> &'static str {
    match ext {
        "jpg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/gif",
    }
}

async fn programme_icon(
    State(app): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let p = visible_programme(&app, &user, parse_id(&id, "programme")?).await?;
    let dir = icon_dir(&app.metadata.artwork_dir);
    picture(&app.livetv_http, &dir, p.icon_address).await
}

/// [`icon`] as an answer; a 404 without an address or when it can't be had.
pub(crate) async fn picture(
    http: &reqwest::Client,
    dir: &FsPath,
    address: Option<String>,
) -> Result<Response, AppError> {
    let none = || AppError::NotFound("no picture for that".into());
    let address = address.ok_or_else(none)?;
    let (bytes, ext) = icon(http, dir, &address).await.ok_or_else(none)?;
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static(content_type(ext)),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=86400"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// What a prune removed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct IconPrune {
    pub removed: usize,
    pub misses_cleared: usize,
}

/// Remove cached icons no programme names any more, failure markers
/// older than [`ICON_RETRY`], and half-written files.
pub async fn prune_icons(
    pool: &parlour_db::PgPool,
    artwork_dir: &FsPath,
) -> Result<IconPrune, sqlx::Error> {
    let dir = icon_dir(artwork_dir);
    let mut out = IconPrune::default();
    let Ok(mut entries) = tokio::fs::read_dir(&dir).await else {
        return Ok(out);
    };
    let addresses: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT icon_url FROM livetv_programmes WHERE icon_url IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    let wanted: std::collections::HashSet<String> =
        addresses.iter().map(|(a,)| logo_key(a)).collect();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if name.starts_with('.') && name.ends_with(".part") {
            let stale = entry
                .metadata()
                .await
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(600));
            if stale {
                let _ = tokio::fs::remove_file(&path).await;
            }
            continue;
        }
        let Some((key, ext)) = name.split_once('.') else {
            continue;
        };
        if ext == "miss" {
            let old = entry
                .metadata()
                .await
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_none_or(|age| age >= ICON_RETRY);
            if old && tokio::fs::remove_file(&path).await.is_ok() {
                out.misses_cleared += 1;
            }
        } else if ICON_EXTS.contains(&ext)
            && !wanted.contains(key)
            && tokio::fs::remove_file(&path).await.is_ok()
        {
            out.removed += 1;
        }
    }
    Ok(out)
}

/// Prune cached icons every [`ICON_PRUNE_EVERY`].
pub fn spawn_icon_prune(pool: parlour_db::PgPool, artwork_dir: PathBuf) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(ICON_PRUNE_EVERY).await;
            match prune_icons(&pool, &artwork_dir).await {
                Ok(IconPrune {
                    removed: 0,
                    misses_cleared: 0,
                }) => {}
                Ok(p) => tracing::info!(
                    removed = p.removed,
                    misses = p.misses_cleared,
                    "live tv programme icons pruned"
                ),
                Err(e) => tracing::warn!(error = %e, "live tv icon prune failed"),
            }
        }
    });
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/livetv/channels", get(list_channels))
        .route("/api/v1/livetv/on-now", get(on_now))
        .route("/api/v1/livetv/channels/{id}", get(get_channel))
        .route("/api/v1/livetv/guide", get(guide))
        .route("/api/v1/livetv/programmes/{id}", get(get_programme))
        .route("/api/v1/livetv/programmes/{id}/icon", get(programme_icon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[derive(Debug, Clone)]
    struct Ch(Option<&'static str>, &'static str, u128);

    impl Ordered for Ch {
        fn number(&self) -> Option<&str> {
            self.0
        }
        fn name(&self) -> &str {
            self.1
        }
        fn id(&self) -> Uuid {
            Uuid::from_u128(self.2)
        }
    }

    #[test]
    fn channels_go_by_number_then_unnumbered_by_name() {
        let mut list = vec![
            Ch(None, "zebra", 1),
            Ch(Some("10"), "Ten", 2),
            Ch(Some("5.10"), "Five ten", 3),
            Ch(None, "Apple", 4),
            Ch(Some("5.2"), "Five two", 5),
            Ch(Some("5"), "Five", 6),
            Ch(Some("9"), "Nine", 7),
            Ch(None, "apple", 8),
        ];
        channel_order(&mut list);
        let names: Vec<_> = list.iter().map(|c| c.1).collect();
        assert_eq!(
            names,
            ["Five", "Five two", "Five ten", "Nine", "Ten", "Apple", "apple", "zebra"]
        );
        // Two unnumbered channels with one name keep a fixed order (by id).
        assert_eq!(list[5].2, 4);
        assert_eq!(list[6].2, 8);
    }

    #[test]
    fn channel_up_and_down_wrap_round_the_library() {
        let ids: Vec<Uuid> = (1..=4).map(Uuid::from_u128).collect();
        let id = |n| Uuid::from_u128(n);
        assert_eq!(neighbours(&ids, id(2)), (Some(id(1)), Some(id(3))));
        assert_eq!(neighbours(&ids, id(1)), (Some(id(4)), Some(id(2))));
        assert_eq!(neighbours(&ids, id(4)), (Some(id(3)), Some(id(1))));
        assert_eq!(neighbours(&ids[..2], id(1)), (Some(id(2)), Some(id(2))));
        assert_eq!(neighbours(&ids[..1], id(1)), (None, None));
        assert_eq!(neighbours(&ids, id(9)), (None, None));
    }

    #[derive(Debug, Clone, PartialEq)]
    struct P(&'static str, i64, i64);

    impl Timed for P {
        fn starts_at(&self) -> DateTime<Utc> {
            Utc.timestamp_opt(self.1 * 60, 0).unwrap()
        }
        fn ends_at(&self) -> DateTime<Utc> {
            Utc.timestamp_opt(self.2 * 60, 0).unwrap()
        }
    }

    fn at(min: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(min * 60, 0).unwrap()
    }

    #[test]
    fn now_and_next_come_from_the_guide() {
        let list = [P("a", 0, 30), P("b", 30, 60), P("c", 60, 90)];
        let (on, next) = now_next(&list, at(10));
        assert_eq!(on.unwrap().0, "a");
        assert_eq!(next.unwrap().0, "b");
        // At a boundary the new programme is on.
        let (on, next) = now_next(&list, at(30));
        assert_eq!(on.unwrap().0, "b");
        assert_eq!(next.unwrap().0, "c");
        // The last one on has no next.
        let (on, next) = now_next(&list, at(75));
        assert_eq!(on.unwrap().0, "c");
        assert!(next.is_none());
        // A gap: nothing on, the next is what starts after it.
        let gap = [P("a", 0, 30), P("d", 45, 60)];
        let (on, next) = now_next(&gap, at(35));
        assert!(on.is_none());
        assert_eq!(next.unwrap().0, "d");
        // A guide that overlaps: the first on is "now", the next to start
        // after now is "next".
        let overlap = [P("a", 0, 90), P("b", 60, 120), P("c", 120, 180)];
        let (on, next) = now_next(&overlap, at(70));
        assert_eq!(on.unwrap().0, "a");
        assert_eq!(next.unwrap().0, "c");
        // Nothing at all.
        let (on, next) = now_next::<P>(&[], at(0));
        assert!(on.is_none() && next.is_none());
    }

    #[test]
    fn the_guide_spans_three_hours_from_the_half_hour_by_default() {
        let now = Utc.with_ymd_and_hms(2026, 12, 2, 20, 47, 13).unwrap();
        let (from, to) = guide_span(None, None, now).unwrap();
        assert_eq!(from, Utc.with_ymd_and_hms(2026, 12, 2, 20, 30, 0).unwrap());
        assert_eq!(to, Utc.with_ymd_and_hms(2026, 12, 2, 23, 30, 0).unwrap());
        // A day asked for is a day.
        let day = Utc.with_ymd_and_hms(2026, 12, 3, 5, 0, 0).unwrap();
        let (from, to) =
            guide_span(Some(day), Some(day + chrono::Duration::hours(24)), now).unwrap();
        assert_eq!((from, to), (day, day + chrono::Duration::hours(24)));
        // From alone: three hours on.
        let (_, to) = guide_span(Some(day), None, now).unwrap();
        assert_eq!(to, day + chrono::Duration::hours(3));
        // Backwards, empty and too long are refused.
        assert!(guide_span(Some(day), Some(day), now).is_err());
        assert!(guide_span(Some(day), Some(day - chrono::Duration::hours(1)), now).is_err());
        assert!(guide_span(Some(day), Some(day + chrono::Duration::hours(37)), now).is_err());
        assert!(guide_span(Some(day), Some(day + chrono::Duration::hours(36)), now).is_ok());
    }

    #[test]
    fn a_programme_names_parlours_icon_route_never_the_address() {
        let id = Uuid::from_u128(7);
        let p = ProgrammeBrief {
            id,
            guide_channel_id: Uuid::from_u128(1),
            title: "News".into(),
            subtitle: None,
            episode: None,
            categories: vec![],
            starts_at: at(0),
            ends_at: at(30),
            icon_url: None,
            has_icon: true,
        }
        .with_icon();
        assert_eq!(
            p.icon_url.as_deref(),
            Some(format!("/api/v1/livetv/programmes/{id}/icon").as_str())
        );
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("has_icon") && !json.contains("guide_channel_id"));
        let none = ProgrammeBrief {
            has_icon: false,
            ..p.clone()
        }
        .with_icon();
        // with_icon recomputes from has_icon.
        assert!(none.icon_url.is_none());
    }

    #[tokio::test]
    async fn icons_are_named_by_a_hash_and_misses_wait_before_a_retry() {
        let dir = std::env::temp_dir().join(format!("parlour-ltv7-{}", Uuid::new_v4().simple()));
        let icons = icon_dir(&dir);
        tokio::fs::create_dir_all(&icons).await.unwrap();
        let address = "https://img.example.test/p.png?token=fake-feed-token";
        let key = logo_key(address);
        assert_eq!(key.len(), 16);
        assert!(!key.contains("example") && !key.contains("token"));
        assert!(cached_icon(&icons, &key).await.is_none());
        tokio::fs::write(icons.join(format!("{key}.png")), b"x")
            .await
            .unwrap();
        assert_eq!(cached_icon(&icons, &key).await.unwrap().1, "png");
        assert!(!recently_missed(&icons, &key).await);
        tokio::fs::write(miss_marker(&icons, &key), b"")
            .await
            .unwrap();
        assert!(recently_missed(&icons, &key).await);
        // An address that isn't http(s) is never fetched, and is
        // remembered as a miss.
        let http = reqwest::Client::new();
        assert!(icon(&http, &icons, "file:///etc/passwd").await.is_none());
        assert!(recently_missed(&icons, &logo_key("file:///etc/passwd")).await);
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}

//! LTV10: internet radio — FM stations as audio-only live sources. The
//! rules are in `parlour_catalog::radio` and TODO.md, Phase 13, LTV10 and
//! its readings. A station is a channel of a `radio` library, in LTV1's
//! tables; it plays through LTV6's routes (`crate::livetv_play`), whose
//! runner maps its sound alone and reads its ICY title
//! (`crate::live_runner`).
//!
//! Admin routes (admins only; everyone else gets the admin 404):
//! - `GET  /api/v1/admin/livetv/libraries/{id}/stations` — the radio
//!   library's station list: each station's name, group, host (never its
//!   address), whether it came from radio-browser, and its channel.
//! - `POST /api/v1/admin/livetv/libraries/{id}/stations` — add a
//!   station (201): `{"name", "url", "group"?}` by its address, or
//!   `{"stationuuid"}` from radio-browser, whose address the server reads
//!   from the directory itself. Either is read once at once
//!   (`parlour_catalog::radio::probe_station`), and one from the directory
//!   must be at a public address. The library's station list (a source of
//!   kind `stations`, one per library, no address) is made by the first
//!   add. A station already in the list (the same `stationuuid`, or the
//!   same address) is a 409.
//! - `POST /api/v1/admin/livetv/libraries/{id}/stations/search` —
//!   `{"query", "country"?, "tag"?}`: radio-browser.info's search, made by
//!   the server; each result's host, never its address, and whether it
//!   is `added`.
//! - `DELETE /api/v1/admin/livetv/stations/{id}` — remove a station from
//!   the list (its stream, and its channel when it has no other).
//!
//! Viewer routes (a web session with a profile; LTV6's access rule: a
//! grant to the station's library and the station not hidden, or an
//! admin; anyone else a 404 or an empty list):
//! - `GET /api/v1/radio/stations?library=` — the stations of every radio
//!   library (or one), in channel order, each with its logo route, its
//!   group, whether this profile starred it, and what it is playing now
//!   while someone listens (`now_playing`).
//! - `GET /api/v1/radio/stations/{id}/now-playing` — `{title, since}`,
//!   both `null` when the station says nothing or isn't on.
//! - `PUT` / `DELETE /api/v1/radio/stations/{id}/favourite` — star or
//!   unstar it for this profile (204). Favourites are each profile's
//!   own (`radio_favourites`); a TV channel isn't a station (404).
//!
//! Secrets (TODO.md Phase 13, reading 5): no answer, error, log or
//! Activity entry here carries a station's address or a favicon's; a
//! station is shown by its host.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use parlour_catalog::livetv_channels::{self as channels, address_summary, logo_route, Numbering};
use parlour_catalog::radio::{self, DirectoryStation, ProbeError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::activity::{self, Entry};
use crate::auth::{AdminUser, AuthUser};
use crate::error::AppError;
use crate::http::AppState;
use crate::livetv_admin::{clean_name, library_of_channels};
use crate::livetv_viewer::{channel_order, Ordered};

/// The name the station list takes when the library has none of that
/// name already.
pub const STATION_LIST_NAME: &str = "Stations";
/// The longest group kept.
const MAX_GROUP: usize = 200;

fn db(e: sqlx::Error) -> AppError {
    AppError::from(e)
}

fn parse_id(id: &str, what: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound(format!("no such {what}")))
}

/// A radio library `id`, and its name.
async fn radio_library(state: &AppState, id: &str) -> Result<(Uuid, String), AppError> {
    let (library_id, name, radio) = library_of_channels(state, id).await?;
    if !radio {
        return Err(AppError::BadRequest(
            "Only a radio library has stations.".into(),
        ));
    }
    Ok((library_id, name))
}

// ------------------------------------------------------------ the list

/// A station as the admin's Radio stations page shows it: never its
/// address.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct StationDto {
    /// The stream's id (what Remove takes).
    id: Uuid,
    /// The station's channel, when it is on one.
    channel_id: Option<Uuid>,
    name: String,
    group: Option<String>,
    /// The address's host (and port), never the full address.
    #[sqlx(skip)]
    host: Option<String>,
    /// Whether the address holds credentials (reading 5).
    #[sqlx(skip)]
    credentials: bool,
    /// radio-browser's id, for a station added from the directory.
    #[sqlx(skip)]
    stationuuid: Option<String>,
    has_logo: bool,
    available: bool,
    created_at: DateTime<Utc>,
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    identity_key: String,
}

impl StationDto {
    fn finish(mut self) -> Self {
        let summary = address_summary(&self.url);
        self.host = summary.host;
        self.credentials = summary.credentials;
        self.stationuuid = self
            .identity_key
            .strip_prefix("radio-browser:")
            .map(str::to_string);
        self
    }
}

macro_rules! station_select {
    ($where:literal) => {
        concat!(
            "SELECT t.id, cs.channel_id, t.name, t.group_title AS \"group\",
                    (t.tvg_logo IS NOT NULL) AS has_logo, t.available, t.created_at, t.url,
                    t.identity_key
             FROM livetv_streams t
             JOIN livetv_sources s ON s.id = t.source_id AND s.kind = 'stations'
             LEFT JOIN LATERAL (SELECT channel_id FROM livetv_channel_streams
                                WHERE stream_id = t.id ORDER BY position LIMIT 1) cs ON true ",
            $where
        )
    };
}

async fn list_stations(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<StationDto>>, AppError> {
    let (library_id, _) = radio_library(&state, &id).await?;
    let rows: Vec<StationDto> = sqlx::query_as(station_select!(
        "WHERE s.library_id = $1 ORDER BY lower(t.name), t.id"
    ))
    .bind(library_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    Ok(Json(rows.into_iter().map(StationDto::finish).collect()))
}

// ------------------------------------------------------------- adding

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewStation {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    stationuuid: Option<String>,
}

/// What a new station is, once checked.
struct Planned {
    name: String,
    url: String,
    group: Option<String>,
    logo: Option<String>,
    identity_key: String,
    stationuuid: Option<String>,
}

fn clean_group(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(group) = raw.map(str::trim).filter(|g| !g.is_empty()) else {
        return Ok(None);
    };
    if group.chars().count() > MAX_GROUP {
        return Err(AppError::BadRequest(format!(
            "A group can be at most {MAX_GROUP} characters."
        )));
    }
    Ok(Some(group.to_string()))
}

/// Read a station once, so that one that doesn't play is said at once.
async fn check_station(http: &reqwest::Client, url: &str) -> Result<(), AppError> {
    radio::probe_station(http, url, &parlour_metadata::books::user_agent())
        .await
        .map(|_| ())
        .map_err(|e| AppError::BadRequest(e.to_string()))
}

/// A station from radio-browser, read again by its uuid. Anyone can put one
/// there, so it must be at a public address (D181).
async fn plan_from_directory(state: &AppState, raw: &str) -> Result<Planned, AppError> {
    let uuid = radio::check_uuid(raw).ok_or_else(|| {
        AppError::BadRequest("That isn't a radio-browser.info station id.".into())
    })?;
    let station: DirectoryStation = state
        .radio_browser
        .station(&state.livetv_http, &uuid)
        .await
        .map_err(|e| AppError::Upstream(format!("{e}.")))?
        .ok_or_else(|| {
            AppError::NotFound("radio-browser.info doesn't list that station.".into())
        })?;
    let url = station.url.clone().ok_or_else(|| {
        AppError::BadRequest(
            "radio-browser.info lists no http or https stream for that station.".into(),
        )
    })?;
    check_station(&state.podcast_http, &url).await?;
    Ok(Planned {
        identity_key: station.identity_key(),
        name: station.name.clone(),
        url,
        group: station.tags.first().cloned(),
        logo: station.favicon.clone(),
        stationuuid: Some(uuid),
    })
}

/// A station by its address, which may be on the home network.
async fn plan_from_address(state: &AppState, body: &NewStation) -> Result<Planned, AppError> {
    let name = clean_name(body.name.as_deref().unwrap_or(""), "station")?;
    let url = body.url.as_deref().unwrap_or("").trim().to_string();
    if !channels::is_fetchable(&url) {
        return Err(AppError::BadRequest(ProbeError::NotHttp.to_string()));
    }
    check_station(&state.livetv_http, &url).await?;
    Ok(Planned {
        identity_key: format!("name:\n{name}"),
        name,
        url,
        group: clean_group(body.group.as_deref())?,
        logo: None,
        stationuuid: None,
    })
}

/// The library's station list, made (as "Stations", or a free name)
/// when it has none. The caller holds the library's lock.
async fn station_list_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let found: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM livetv_sources WHERE library_id = $1 AND kind = 'stations'
         ORDER BY created_at, id LIMIT 1",
    )
    .bind(library_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((id,)) = found {
        return Ok(id);
    }
    let taken: Vec<(String,)> =
        sqlx::query_as("SELECT name FROM livetv_sources WHERE library_id = $1")
            .bind(library_id)
            .fetch_all(&mut **tx)
            .await?;
    let taken: Vec<String> = taken.into_iter().map(|(n,)| n).collect();
    let name = std::iter::once(STATION_LIST_NAME.to_string())
        .chain((2..).map(|n| format!("{STATION_LIST_NAME} {n}")))
        .find(|n| !taken.contains(n))
        .expect("a free name");
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode)
         VALUES ($1, 'stations', $2, NULL, 'all') RETURNING id",
    )
    .bind(library_id)
    .bind(&name)
    .fetch_one(&mut **tx)
    .await?;
    Ok(id)
}

#[derive(Serialize)]
struct AddedStation {
    #[serde(flatten)]
    station: StationDto,
    /// The station list's source id.
    source_id: Uuid,
}

async fn add_station(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<NewStation>,
) -> Result<(StatusCode, Json<AddedStation>), AppError> {
    let (library_id, library) = radio_library(&state, &id).await?;
    let plan = match body.stationuuid.as_deref() {
        Some(uuid) => {
            if body.url.is_some() || body.name.is_some() || body.group.is_some() {
                return Err(AppError::BadRequest(
                    "Add a station either from radio-browser.info (its id) or by its address \
                     and name, not both."
                        .into(),
                ));
            }
            plan_from_directory(&state, uuid).await?
        }
        None => plan_from_address(&state, &body).await?,
    };

    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    let source_id = station_list_in(&mut tx, library_id).await.map_err(db)?;
    let already: Option<(String,)> = sqlx::query_as(
        "SELECT name FROM livetv_streams
         WHERE source_id = $1
           AND ((identity_key = $2 AND $2 LIKE 'radio-browser:%') OR md5(url) = md5($3))
         LIMIT 1",
    )
    .bind(source_id)
    .bind(&plan.identity_key)
    .bind(&plan.url)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?;
    if let Some((name,)) = already {
        return Err(AppError::Conflict(format!(
            "That station is already in the list, as {name}."
        )));
    }
    let (stream_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_streams
             (source_id, identity_key, tvg_logo, group_title, name, url, position)
         VALUES ($1, $2, $3, $4, $5, $6,
                 (SELECT COALESCE(max(position) + 1, 0) FROM livetv_streams WHERE source_id = $1))
         RETURNING id",
    )
    .bind(source_id)
    .bind(&plan.identity_key)
    .bind(&plan.logo)
    .bind(&plan.group)
    .bind(&plan.name)
    .bind(&plan.url)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    channels::carry_streams_in(&mut tx, library_id, &[stream_id], Numbering::None)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    if plan.logo.is_some() {
        crate::livetv::queue_logos(&state.pool, library_id)
            .await
            .map_err(db)?;
    }
    let from = if plan.stationuuid.is_some() {
        "radio-browser.info"
    } else {
        "its address"
    };
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.station_added",
            admin.0.user_id,
            &admin.0.username,
            format!(
                "{} added radio station {} ({library}) from {from}",
                admin.0.username, plan.name
            ),
        )
        .detail(serde_json::json!({
            "library": library,
            "station": plan.name,
            "stream_id": stream_id,
            "stationuuid": plan.stationuuid,
        })),
    )
    .await;
    let station: StationDto = sqlx::query_as(station_select!("WHERE t.id = $1"))
        .bind(stream_id)
        .fetch_one(&state.pool)
        .await
        .map_err(db)?;
    Ok((
        StatusCode::CREATED,
        Json(AddedStation {
            station: station.finish(),
            source_id,
        }),
    ))
}

// ------------------------------------------------------------ search

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchBody {
    query: String,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    tag: Option<String>,
}

/// One radio-browser result: never its stream's or its icon's address.
#[derive(Debug, Serialize)]
struct SearchResult {
    stationuuid: String,
    name: String,
    host: Option<String>,
    codec: Option<String>,
    bitrate: Option<i64>,
    hls: bool,
    countrycode: Option<String>,
    language: Option<String>,
    tags: Vec<String>,
    votes: i64,
    clickcount: i64,
    last_check_ok: bool,
    /// Whether the web player can play it (AAC, MP3 or HLS).
    playable: bool,
    /// Whether it is in this library's station list already.
    added: bool,
}

impl SearchResult {
    fn from(s: DirectoryStation, added: bool) -> Self {
        let playable = s.playable();
        Self {
            host: s.url.as_deref().and_then(|u| address_summary(u).host),
            stationuuid: s.stationuuid,
            name: s.name,
            codec: s.codec,
            bitrate: s.bitrate,
            hls: s.hls,
            countrycode: s.countrycode,
            language: s.language,
            tags: s.tags,
            votes: s.votes,
            clickcount: s.clickcount,
            last_check_ok: s.last_check_ok,
            playable,
            added,
        }
    }
}

async fn search_stations(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<SearchBody>,
) -> Result<Json<Vec<SearchResult>>, AppError> {
    let (library_id, _) = radio_library(&state, &id).await?;
    let query = radio::check_query(&body.query).map_err(AppError::BadRequest)?;
    let country = radio::check_country(body.country.as_deref()).map_err(AppError::BadRequest)?;
    let tag = radio::check_tag(body.tag.as_deref()).map_err(AppError::BadRequest)?;
    let found = state
        .radio_browser
        .search(
            &state.livetv_http,
            &query,
            country.as_deref(),
            tag.as_deref(),
        )
        .await
        .map_err(|e| AppError::Upstream(format!("{e}.")))?;
    let keys: Vec<(String,)> = sqlx::query_as(
        "SELECT t.identity_key FROM livetv_streams t
         JOIN livetv_sources s ON s.id = t.source_id AND s.kind = 'stations'
         WHERE s.library_id = $1 AND t.identity_key LIKE 'radio-browser:%'",
    )
    .bind(library_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    let keys: std::collections::HashSet<String> = keys.into_iter().map(|(k,)| k).collect();
    tracing::info!(results = found.len(), "radio-browser.info searched");
    Ok(Json(
        found
            .into_iter()
            .map(|s| {
                let added = keys.contains(&s.identity_key());
                SearchResult::from(s, added)
            })
            .collect(),
    ))
}

// ------------------------------------------------------------ removing

#[derive(Serialize)]
struct RemovedStation {
    channels_removed: usize,
}

async fn remove_station(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<RemovedStation>, AppError> {
    let stream_id = parse_id(&id, "station")?;
    let found: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT s.library_id, t.name, l.name FROM livetv_streams t
         JOIN livetv_sources s ON s.id = t.source_id AND s.kind = 'stations'
         JOIN libraries l ON l.id = s.library_id
         WHERE t.id = $1",
    )
    .bind(stream_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(db)?;
    let Some((library_id, name, library)) = found else {
        return Err(AppError::NotFound("no such station".into()));
    };
    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    let touched: Vec<(Uuid,)> =
        sqlx::query_as("SELECT channel_id FROM livetv_channel_streams WHERE stream_id = $1")
            .bind(stream_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
    let touched: Vec<Uuid> = touched.into_iter().map(|(c,)| c).collect();
    sqlx::query("DELETE FROM livetv_streams WHERE id = $1")
        .bind(stream_id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let (removed, files) = channels::drop_empty_channels(&mut tx, &touched)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    channels::remove_logo_files(&files).await;
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.station_removed",
            admin.0.user_id,
            &admin.0.username,
            format!(
                "{} removed radio station {name} ({library})",
                admin.0.username
            ),
        )
        .detail(serde_json::json!({
            "library": library,
            "station": name,
            "stream_id": stream_id,
        })),
    )
    .await;
    Ok(Json(RemovedStation {
        channels_removed: removed,
    }))
}

// ------------------------------------------------------------- viewers

#[derive(sqlx::FromRow)]
struct StationRow {
    id: Uuid,
    library_id: Uuid,
    number: Option<String>,
    name: String,
    group_name: Option<String>,
    logo_path: Option<String>,
    hidden: bool,
    favourite: bool,
}

impl Ordered for StationRow {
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

#[derive(Debug, Serialize)]
struct NowPlayingDto {
    title: Option<String>,
    since: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
struct ViewerStation {
    id: Uuid,
    library_id: Uuid,
    number: Option<String>,
    name: String,
    group: Option<String>,
    logo_url: Option<String>,
    /// Only an admin ever sees a hidden station.
    hidden: bool,
    /// This profile starred it.
    favourite: bool,
    /// What it is playing, while someone listens and its stream says.
    now_playing: Option<NowPlayingDto>,
}

fn profile_of(user: &AuthUser) -> Result<Uuid, AppError> {
    user.active_profile_id
        .ok_or_else(|| AppError::BadRequest("select a profile first".into()))
}

/// The stations this profile may see, in one radio library or all of
/// them: LTV6's rule (a grant and not hidden, or an admin).
async fn visible_stations(
    state: &AppState,
    user: &AuthUser,
    library: Option<Uuid>,
    station: Option<Uuid>,
) -> Result<Vec<StationRow>, AppError> {
    let profile_id = profile_of(user)?;
    let mut rows: Vec<StationRow> = sqlx::query_as(
        "SELECT c.id, c.library_id, c.number, c.name, c.group_name, c.logo_path, c.hidden,
                EXISTS (SELECT 1 FROM radio_favourites f
                        WHERE f.channel_id = c.id AND f.profile_id = $2) AS favourite
         FROM livetv_channels c
         JOIN libraries l ON l.id = c.library_id AND l.kind = 'radio'
         WHERE ($1::uuid IS NULL OR c.library_id = $1)
           AND ($4::uuid IS NULL OR c.id = $4)
           AND ($3 OR (NOT c.hidden AND EXISTS (
                SELECT 1 FROM library_access a
                WHERE a.library_id = c.library_id AND a.profile_id = $2)))",
    )
    .bind(library)
    .bind(profile_id)
    .bind(user.is_admin)
    .bind(station)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    channel_order(&mut rows);
    Ok(rows)
}

async fn visible_station(
    state: &AppState,
    user: &AuthUser,
    id: &str,
) -> Result<StationRow, AppError> {
    let station_id = parse_id(id, "station")?;
    visible_stations(state, user, None, Some(station_id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::NotFound("no such station".into()))
}

fn now_playing_of(state: &AppState, station_id: Uuid) -> Option<NowPlayingDto> {
    state
        .playback
        .live
        .now_playing(station_id)
        .map(|n| NowPlayingDto {
            title: Some(n.title),
            since: Some(n.since),
        })
}

#[derive(Deserialize)]
struct LibraryQuery {
    library: Option<String>,
}

async fn viewer_stations(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<LibraryQuery>,
) -> Result<Json<Vec<ViewerStation>>, AppError> {
    let library = match q
        .library
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => Some(parse_id(s, "library")?),
    };
    let rows = visible_stations(&state, &user, library, None).await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| ViewerStation {
                now_playing: now_playing_of(&state, r.id),
                logo_url: logo_route(r.id, r.logo_path.as_deref()),
                id: r.id,
                library_id: r.library_id,
                number: r.number,
                name: r.name,
                group: r.group_name,
                hidden: r.hidden,
                favourite: r.favourite,
            })
            .collect(),
    ))
}

async fn now_playing(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<NowPlayingDto>, AppError> {
    let station = visible_station(&state, &user, &id).await?;
    Ok(Json(now_playing_of(&state, station.id).unwrap_or(
        NowPlayingDto {
            title: None,
            since: None,
        },
    )))
}

async fn star(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let station = visible_station(&state, &user, &id).await?;
    sqlx::query(
        "INSERT INTO radio_favourites (profile_id, channel_id) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
    )
    .bind(profile_of(&user)?)
    .bind(station.id)
    .execute(&state.pool)
    .await
    .map_err(db)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unstar(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let station = visible_station(&state, &user, &id).await?;
    sqlx::query("DELETE FROM radio_favourites WHERE profile_id = $1 AND channel_id = $2")
        .bind(profile_of(&user)?)
        .bind(station.id)
        .execute(&state.pool)
        .await
        .map_err(db)?;
    Ok(StatusCode::NO_CONTENT)
}

/// radio-browser asks for a click each time a user starts a station it
/// lists. Sent from the server, without waiting, for the stream that is
/// playing when it came from the directory; nothing about the viewer
/// goes with it.
pub(crate) fn count_click(state: &AppState, stream_id: Uuid) {
    let state = state.clone();
    tokio::spawn(async move {
        let key: Option<(String,)> =
            sqlx::query_as("SELECT identity_key FROM livetv_streams WHERE id = $1")
                .bind(stream_id)
                .fetch_optional(&state.pool)
                .await
                .unwrap_or(None);
        let Some(uuid) = key
            .as_ref()
            .and_then(|(k,)| k.strip_prefix("radio-browser:"))
            .and_then(radio::check_uuid)
        else {
            return;
        };
        state.radio_browser.click(&state.livetv_http, &uuid).await;
    });
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/admin/livetv/libraries/{id}/stations",
            get(list_stations).post(add_station),
        )
        .route(
            "/api/v1/admin/livetv/libraries/{id}/stations/search",
            post(search_stations),
        )
        .route("/api/v1/admin/livetv/stations/{id}", delete(remove_station))
        .route("/api/v1/radio/stations", get(viewer_stations))
        .route("/api/v1/radio/stations/{id}/now-playing", get(now_playing))
        .route(
            "/api/v1/radio/stations/{id}/favourite",
            put(star).delete(unstar),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dto(url: &str, key: &str) -> StationDto {
        StationDto {
            id: Uuid::nil(),
            channel_id: None,
            name: "Harbour FM".into(),
            group: None,
            host: None,
            credentials: false,
            stationuuid: None,
            has_logo: false,
            available: true,
            created_at: Utc::now(),
            url: url.into(),
            identity_key: key.into(),
        }
    }

    #[test]
    fn a_station_shows_its_host_never_its_address() {
        let shown = dto(
            "http://stream.example.test:8000/live.mp3?token=fake-feed-token",
            "radio-browser:6f1c2d3e-0000-4000-8000-000000000001",
        )
        .finish();
        let json = serde_json::to_string(&shown).unwrap();
        assert!(!json.contains("fake-feed-token"), "{json}");
        assert!(!json.contains("live.mp3"), "{json}");
        assert!(
            json.contains("\"host\":\"stream.example.test:8000\""),
            "{json}"
        );
        assert!(json.contains("\"credentials\":true"), "{json}");
        assert!(
            json.contains("\"stationuuid\":\"6f1c2d3e-0000-4000-8000-000000000001\""),
            "{json}"
        );
        let by_address = dto("https://radio.example.test/stream", "name:\nHarbour FM").finish();
        assert_eq!(by_address.stationuuid, None);
        assert!(!by_address.credentials);
    }

    #[test]
    fn a_search_result_carries_no_address() {
        let station = parlour_catalog::radio::parse_stations(
            br#"[{"stationuuid":"6f1c2d3e-0000-4000-8000-000000000001","name":"Harbour FM",
                 "url_resolved":"http://stream.example.test/live?k=fake-feed-token",
                 "favicon":"https://icons.example.test/h.png","codec":"MP3","bitrate":128}]"#,
        )
        .unwrap()
        .remove(0);
        let json = serde_json::to_string(&SearchResult::from(station, true)).unwrap();
        assert!(
            !json.contains("fake-feed-token") && !json.contains("icons."),
            "{json}"
        );
        assert!(json.contains("\"host\":\"stream.example.test\""), "{json}");
        assert!(json.contains("\"playable\":true") && json.contains("\"added\":true"));
    }

    #[test]
    fn groups_are_trimmed_and_capped() {
        assert_eq!(
            clean_group(Some("  Jazz ")).unwrap().as_deref(),
            Some("Jazz")
        );
        assert_eq!(clean_group(Some("   ")).unwrap(), None);
        assert!(clean_group(Some(&"g".repeat(MAX_GROUP + 1))).is_err());
    }
}

//! LTV4: Live TV channel management (admins only), Server → Live TV.
//! The rules are in `parlour_catalog::livetv_channels` and TODO.md,
//! Phase 13, LTV4 and its readings. Everyone but an admin gets the admin
//! surface's 404.
//!
//! Sources:
//! - `GET    /api/v1/admin/livetv/libraries/{id}/sources` — a Live TV
//!   library's sources, each with its refresh state (last refresh, last
//!   error, failures in a row, the next scheduled refresh) and counts.
//! - `POST   /api/v1/admin/livetv/libraries/{id}/sources` `{"name",
//!   "kind"?, "address", "selection_mode", "user_agent"?, "max_streams"?,
//!   "refresh_schedule"?}` — add a source (201): an M3U playlist
//!   (`kind` `m3u`, the default) or, since LTV8, an HDHomeRun tuner
//!   (`hdhomerun`: an IP address, a host name, or an http base such as
//!   Dispatcharr's HDHR link). A tuner is read at once (its
//!   `discover.json`): one that doesn't answer is a 400, and its
//!   `TunerCount` is its `max_streams`, which the admin can't set.
//!   `selection_mode` has no default (LTV1 reading 5): `all` or
//!   `chosen` must be sent. A first refresh is queued at once.
//! - `GET    /api/v1/admin/livetv/sources/{id}` — a source, its streams
//!   (never their URLs) and its groups.
//! - `PUT    /api/v1/admin/livetv/sources/{id}` — change any of the add's
//!   fields but the kind (`user_agent: null` clears it). A new address
//!   clears the validators and the failure count; a tuner's new address
//!   is read at once, as on add. A switch from `chosen` to `all`
//!   carries every available stream that isn't carried yet.
//! - `DELETE /api/v1/admin/livetv/sources/{id}` — remove a source, its
//!   streams, and the channels left with no stream.
//! - `POST   /api/v1/admin/livetv/sources/{id}/selection` `{"action":
//!   "tick" | "untick" | "preview", "stream_ids"?, "groups"?, "filters"?,
//!   "numbering"?}` — `chosen` mode's ticking: by stream, a whole group,
//!   or ordered include/exclude filters (or any mix; the union is
//!   taken). "preview" says what would be ticked and changes nothing.
//!   A tuner's `drm` stream (LTV8) is never ticked: it is counted as
//!   `drm` and left.
//!
//! Channels:
//! - `GET    /api/v1/admin/livetv/libraries/{id}/channels` — every
//!   channel, by number, with its streams in failover order.
//! - `PATCH  /api/v1/admin/livetv/channels/{id}` `{"name"?, "group"?,
//!   "number"?, "hidden"?}` — rename, regroup, renumber by hand, hide.
//! - `PUT    /api/v1/admin/livetv/channels/{id}/streams` `{"stream_ids"}`
//!   — the channel's streams, in failover order, from any of the
//!   library's sources.
//! - `POST   /api/v1/admin/livetv/channels/{id}/merge` `{"channel_ids"}`
//!   — move those channels' streams onto this one, after its own, and
//!   remove them.
//! - `POST   /api/v1/admin/livetv/libraries/{id}/channels/bulk`
//!   `{"channel_ids", "action", "group"?, "from"?}` — hide, show, group,
//!   number_from (next free from N), provider_numbers, clear_numbers or
//!   remove, over a selection.
//! - `POST   /api/v1/admin/livetv/libraries/{id}/channels/order`
//!   `{"channel_ids"}` — reorder: the channels' own numbers are dealt out
//!   again in the order given.
//! - `POST   /api/v1/admin/livetv/libraries/{id}/logos` — queue a logos
//!   pass (202, the job).
//! - `GET    /api/v1/livetv/channels/{id}/logo` — a channel's cached
//!   logo, to an admin or a profile with a grant (a hidden channel's to
//!   admins only).
//!
//! In `all` mode nothing is unticked: an edit that would leave an
//! available stream of an `all` source on no channel is refused (409).
//!
//! Secrets (TODO Phase 13, reading 5): a source's address is never sent
//! back (only its host, and whether it holds credentials), nor a
//! stream's URL or a logo's address; no error, log or Activity entry
//! repeats one.

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use parlour_catalog::livetv_channels::{
    self as channels, address_summary, Filter, Filters, Numbering,
};
use parlour_catalog::livetv_refresh::{schedule_of, MAX_FAILED_REFRESHES};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::activity::{self, Entry};
use crate::auth::{AdminUser, AuthUser};
use crate::error::AppError;
use crate::http::AppState;

/// The longest source or channel name kept.
const MAX_NAME: usize = 200;
/// The longest User-Agent kept.
const MAX_USER_AGENT: usize = 500;
/// The most streams one channel fails over across, and the most
/// channels one merge takes.
const MAX_CHANNEL_STREAMS: usize = 50;
/// The most channels one bulk action or reorder takes.
const MAX_BULK: usize = 10_000;

/// LTV10: what a radio library's sources can be.
pub(crate) const RADIO_SOURCE_KINDS: &str =
    "A radio library's sources are M3U playlists of stations, and its station list: add single \
     stations on the Radio stations page.";
/// LTV10: the station list isn't added as a source.
const STATION_LIST_MADE: &str = "The station list is made by adding a station to a radio \
     library, not as a source.";
/// LTV10: what can't change on a station list.
const STATION_LIST_FIXED: &str = "The station list has no address or schedule, and carries every \
     station it holds; only its name, User-Agent and limit can change.";

const ALL_MODE_REFUSAL: &str = "That would leave a stream of a source that carries every channel \
     (\"all\") on no channel. Hide the channel instead, or switch the source to \"chosen\".";

fn db(e: sqlx::Error) -> AppError {
    AppError::from(e)
}

fn parse_id(id: &str, what: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound(format!("no such {what}")))
}

/// `Some(None)` for an explicit `null`, `None` when the key is absent.
fn double<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// The Live TV (or, since LTV10, radio) library `id`, and its name.
pub(crate) async fn livetv_library(state: &AppState, id: &str) -> Result<(Uuid, String), AppError> {
    library_of_channels(state, id)
        .await
        .map(|(library_id, name, _)| (library_id, name))
}

/// LTV10: a library whose channels live in the `livetv_*` tables — a
/// Live TV library, or a radio library (whose channels are stations) —
/// its name, and whether it is a radio library.
pub(crate) async fn library_of_channels(
    state: &AppState,
    id: &str,
) -> Result<(Uuid, String, bool), AppError> {
    let library_id = parse_id(id, "library")?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT name, kind FROM libraries WHERE id = $1")
            .bind(library_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(db)?;
    match row {
        None => Err(AppError::NotFound("no such library".into())),
        Some((_, kind)) if !crate::libraries::is_channel_kind(&kind) => Err(AppError::BadRequest(
            "Only a Live TV or radio library has channels.".into(),
        )),
        Some((name, kind)) => Ok((library_id, name, kind == crate::libraries::RADIO)),
    }
}

pub(crate) fn clean_name(raw: &str, what: &str) -> Result<String, AppError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest(format!("A {what} needs a name.")));
    }
    if name.chars().count() > MAX_NAME {
        return Err(AppError::BadRequest(format!(
            "A {what}'s name can be at most {MAX_NAME} characters."
        )));
    }
    Ok(name.to_string())
}

pub(crate) fn clean_user_agent(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(ua) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if ua.len() > MAX_USER_AGENT || HeaderValue::from_str(ua).is_err() {
        return Err(AppError::BadRequest(format!(
            "The User-Agent must be plain text, at most {MAX_USER_AGENT} characters."
        )));
    }
    Ok(Some(ua.to_string()))
}

pub(crate) fn clean_address(raw: &str) -> Result<String, AppError> {
    // Never quoted back: it can hold the account's credentials.
    if !channels::is_fetchable(raw) {
        return Err(AppError::BadRequest(
            "The address must be a full http or https address.".into(),
        ));
    }
    Ok(raw.trim().to_string())
}

pub(crate) fn clean_mode(raw: &str) -> Result<String, AppError> {
    match raw {
        "all" | "chosen" => Ok(raw.to_string()),
        _ => Err(AppError::BadRequest(
            "The selection mode is \"all\" (carry every channel) or \"chosen\" (carry the ones you tick)."
                .into(),
        )),
    }
}

pub(crate) fn clean_schedule(raw: &str) -> Result<String, AppError> {
    let s = raw.trim();
    parlour_jobs::cron::CronSchedule::parse(s).map_err(|_| {
        AppError::BadRequest(
            "The refresh schedule must be a five-field cron expression, in UTC.".into(),
        )
    })?;
    Ok(s.to_string())
}

fn clean_max_streams(n: i32) -> Result<i32, AppError> {
    if n < 0 {
        return Err(AppError::BadRequest(
            "The most streams at once is 0 (no limit) or more.".into(),
        ));
    }
    Ok(n)
}

/// LTV8: a tuner's limit is its tuner count, read from the tuner.
const TUNER_LIMIT: &str =
    "A tuner's most streams at once is its tuner count, read from the tuner; it can't be set.";

/// LTV8: a tuner's address, as a base URL (never quoted back).
fn clean_tuner_address(raw: &str) -> Result<String, AppError> {
    parlour_catalog::livetv_hdhomerun::tuner_base(raw).ok_or_else(|| {
        AppError::BadRequest(
            "The tuner's address must be an IP address or host name (with a port if it needs \
             one), or a full http address such as an HDHomeRun link."
                .into(),
        )
    })
}

/// LTV8: read a tuner's `discover.json` now. A fixed sentence when it
/// can't be: never the address.
async fn probe_tuner(
    state: &AppState,
    address: &str,
    user_agent: Option<&str>,
) -> Result<parlour_catalog::livetv_hdhomerun::Discover, AppError> {
    parlour_catalog::livetv_hdhomerun::probe(&state.podcast_http, address, user_agent)
        .await
        .map_err(|e| AppError::BadRequest(format!("That tuner can't be added: {e}.")))
}

/// "HDHomeRun 1040ABCD, 3 tuners".
fn tuner_phrase(d: &parlour_catalog::livetv_hdhomerun::Discover) -> String {
    let tuners = format!(
        "{} tuner{}",
        d.tuner_count,
        if d.tuner_count == 1 { "" } else { "s" }
    );
    match &d.device_id {
        Some(id) => format!("HDHomeRun {id}, {tuners}"),
        None => tuners,
    }
}

// ------------------------------------------------------------- sources

/// One source's row and counts, as read (the address only for its
/// summary).
#[derive(sqlx::FromRow)]
struct SourceRead {
    id: Uuid,
    library_id: Uuid,
    kind: String,
    name: String,
    address: String,
    user_agent: Option<String>,
    max_streams: i32,
    selection_mode: String,
    refresh_schedule: String,
    last_checked_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    consecutive_failures: i32,
    created_at: DateTime<Utc>,
    device_id: Option<String>,
    streams: i64,
    available_streams: i64,
    drm_streams: i64,
    carried_streams: i64,
    channels: i64,
}

macro_rules! source_select {
    ($where:literal) => {
        concat!(
            "SELECT s.id, s.library_id, s.kind, s.name, COALESCE(s.address, '') AS address,
                    s.user_agent, s.max_streams,
                    s.selection_mode, s.refresh_schedule, s.last_checked_at, s.last_error,
                    s.consecutive_failures, s.created_at, s.device_id,
                    (SELECT count(*) FROM livetv_streams t WHERE t.source_id = s.id) AS streams,
                    (SELECT count(*) FROM livetv_streams t
                     WHERE t.source_id = s.id AND t.available) AS available_streams,
                    (SELECT count(*) FROM livetv_streams t
                     WHERE t.source_id = s.id AND t.available AND t.drm) AS drm_streams,
                    (SELECT count(*) FROM livetv_streams t
                     WHERE t.source_id = s.id AND EXISTS (
                         SELECT 1 FROM livetv_channel_streams cs WHERE cs.stream_id = t.id
                     )) AS carried_streams,
                    (SELECT count(DISTINCT cs.channel_id) FROM livetv_channel_streams cs
                     JOIN livetv_streams t ON t.id = cs.stream_id
                     WHERE t.source_id = s.id) AS channels
             FROM livetv_sources s ",
            $where
        )
    };
}

/// A source as the admin page shows it: never its address.
#[derive(Debug, Serialize)]
pub struct SourceDto {
    id: Uuid,
    library_id: Uuid,
    kind: String,
    name: String,
    /// The address's host (and port), never the full address.
    host: Option<String>,
    /// Whether the address holds credentials (TODO Phase 13, reading 5).
    credentials: bool,
    user_agent: Option<String>,
    max_streams: i32,
    selection_mode: String,
    refresh_schedule: String,
    last_checked_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    consecutive_failures: i32,
    /// 24 failures in a row stop the schedule (LTV3 reading 1).
    schedule_stopped: bool,
    /// When the schedule next refreshes it: `null` once stopped.
    next_refresh_at: Option<DateTime<Utc>>,
    /// LTV8: a tuner's `DeviceID`; `null` for a playlist.
    device_id: Option<String>,
    streams: i64,
    available_streams: i64,
    /// LTV8: available streams a tuner tags `drm`, which can't be played.
    drm_streams: i64,
    carried_streams: i64,
    channels: i64,
    created_at: DateTime<Utc>,
}

impl From<SourceRead> for SourceDto {
    fn from(s: SourceRead) -> Self {
        let summary = address_summary(&s.address);
        let stopped = s.consecutive_failures >= MAX_FAILED_REFRESHES;
        let refreshed = matches!(s.kind.as_str(), "m3u" | "hdhomerun");
        let next_refresh_at = if !refreshed || stopped {
            None
        } else {
            match s.last_checked_at {
                // Never refreshed: due at the next tick.
                None => Some(Utc::now()),
                Some(last) => schedule_of(&s.refresh_schedule).next_after(last),
            }
        };
        SourceDto {
            id: s.id,
            library_id: s.library_id,
            kind: s.kind,
            name: s.name,
            host: summary.host,
            credentials: summary.credentials,
            user_agent: s.user_agent,
            max_streams: s.max_streams,
            selection_mode: s.selection_mode,
            refresh_schedule: s.refresh_schedule,
            last_checked_at: s.last_checked_at,
            last_error: s.last_error,
            consecutive_failures: s.consecutive_failures,
            schedule_stopped: stopped,
            next_refresh_at,
            device_id: s.device_id,
            streams: s.streams,
            available_streams: s.available_streams,
            drm_streams: s.drm_streams,
            carried_streams: s.carried_streams,
            channels: s.channels,
            created_at: s.created_at,
        }
    }
}

pub(crate) async fn load_source(state: &AppState, id: Uuid) -> Result<SourceDto, AppError> {
    let row: Option<SourceRead> = sqlx::query_as(source_select!("WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(&state.pool)
        .await
        .map_err(db)?;
    row.map(SourceDto::from)
        .ok_or_else(|| AppError::NotFound("no such source".into()))
}

async fn list_sources(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<SourceDto>>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    let rows: Vec<SourceRead> = sqlx::query_as(source_select!(
        "WHERE s.library_id = $1 ORDER BY s.name, s.id"
    ))
    .bind(library_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    Ok(Json(rows.into_iter().map(SourceDto::from).collect()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSource {
    name: String,
    #[serde(default)]
    kind: Option<String>,
    address: String,
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    max_streams: Option<i32>,
    /// No default (LTV1 reading 5): the admin chooses.
    #[serde(default)]
    selection_mode: Option<String>,
    #[serde(default)]
    refresh_schedule: Option<String>,
}

#[derive(Serialize)]
struct CreatedSource {
    #[serde(flatten)]
    source: SourceDto,
    /// The first refresh, queued at once.
    refresh_job_id: Uuid,
}

pub(crate) async fn name_taken(
    state: &AppState,
    library_id: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> Result<bool, AppError> {
    let (taken,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM livetv_sources
                        WHERE library_id = $1 AND name = $2 AND id IS DISTINCT FROM $3)",
    )
    .bind(library_id)
    .bind(name)
    .bind(except)
    .fetch_one(&state.pool)
    .await
    .map_err(db)?;
    Ok(taken)
}

async fn add_source(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<NewSource>,
) -> Result<(StatusCode, Json<CreatedSource>), AppError> {
    let (library_id, library, radio) = library_of_channels(&state, &id).await?;
    let kind = match body.kind.as_deref().unwrap_or("m3u") {
        "m3u" => "m3u",
        // LTV10: a radio library's stations come from playlists and its
        // station list, never a TV tuner.
        "hdhomerun" if radio => return Err(AppError::BadRequest(RADIO_SOURCE_KINDS.into())),
        "hdhomerun" => "hdhomerun",
        "stations" => return Err(AppError::BadRequest(STATION_LIST_MADE.into())),
        _ => {
            return Err(AppError::BadRequest(
                "A source is an M3U playlist (\"m3u\") or an HDHomeRun tuner (\"hdhomerun\")."
                    .into(),
            ))
        }
    };
    let tuner = kind == "hdhomerun";
    let name = clean_name(&body.name, "source")?;
    let address = if tuner {
        clean_tuner_address(&body.address)?
    } else {
        clean_address(&body.address)?
    };
    let user_agent = clean_user_agent(body.user_agent.as_deref())?;
    if tuner && body.max_streams.is_some() {
        return Err(AppError::BadRequest(TUNER_LIMIT.into()));
    }
    let max_streams = clean_max_streams(body.max_streams.unwrap_or(0))?;
    let mode = clean_mode(body.selection_mode.as_deref().unwrap_or(""))?;
    let schedule = clean_schedule(
        body.refresh_schedule
            .as_deref()
            .unwrap_or(parlour_catalog::livetv_refresh::DEFAULT_SCHEDULE),
    )?;
    if name_taken(&state, library_id, &name, None).await? {
        return Err(AppError::Conflict(format!(
            "This library already has a source called {name}."
        )));
    }
    // LTV8: a tuner is read now, so a wrong address is said at once, and
    // its tuner count is its limit from the start.
    let discover = if tuner {
        Some(probe_tuner(&state, &address, user_agent.as_deref()).await?)
    } else {
        None
    };
    let (source_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_sources
             (library_id, kind, name, address, user_agent, max_streams, selection_mode,
              refresh_schedule, device_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(library_id)
    .bind(kind)
    .bind(&name)
    .bind(&address)
    .bind(&user_agent)
    .bind(discover.as_ref().map_or(max_streams, |d| d.tuner_count))
    .bind(&mode)
    .bind(&schedule)
    .bind(discover.as_ref().and_then(|d| d.device_id.as_deref()))
    .fetch_one(&state.pool)
    .await
    .map_err(db)?;
    let job = crate::livetv::queue_refresh(&state.pool, source_id)
        .await
        .map_err(db)?;
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.source_added",
            admin.0.user_id,
            &admin.0.username,
            format!(
                "{} added Live TV {} {name} ({library}){}, carrying {}",
                admin.0.username,
                if tuner { "tuner" } else { "source" },
                discover
                    .as_ref()
                    .map(tuner_phrase)
                    .map(|p| format!(" ({p})"))
                    .unwrap_or_default(),
                if mode == "all" {
                    "every channel"
                } else {
                    "chosen channels"
                }
            ),
        )
        .detail(serde_json::json!({
            "source_id": source_id,
            "source": name,
            "library": library,
            "kind": kind,
            "selection_mode": mode,
            "device_id": discover.as_ref().and_then(|d| d.device_id.clone()),
            "tuners": discover.as_ref().map(|d| d.tuner_count),
        })),
    )
    .await;
    let source = load_source(&state, source_id).await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedSource {
            source,
            refresh_job_id: job,
        }),
    ))
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct StreamDto {
    id: Uuid,
    name: String,
    group: Option<String>,
    tvg_id: Option<String>,
    tvg_chno: Option<String>,
    /// Whether the playlist names a logo (its address is never sent).
    has_logo: bool,
    available: bool,
    /// LTV8: a tuner tags it `drm`: listed, never playable or ticked.
    drm: bool,
    /// LTV8: the tuner's owner marked it a favourite.
    favorite: bool,
    position: i32,
    created_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    /// The channels it is on: none means it isn't carried ("new", in
    /// `chosen` mode).
    channel_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize)]
struct GroupDto {
    /// `null` for streams with no group.
    group: Option<String>,
    streams: usize,
    carried: usize,
}

#[derive(Serialize)]
struct SourceDetail {
    source: SourceDto,
    streams: Vec<StreamDto>,
    groups: Vec<GroupDto>,
}

async fn source_streams(state: &AppState, source_id: Uuid) -> Result<Vec<StreamDto>, AppError> {
    sqlx::query_as(
        "SELECT t.id, t.name, t.group_title AS \"group\", t.tvg_id, t.tvg_chno,
                (btrim(COALESCE(t.tvg_logo, '')) <> '') AS has_logo,
                t.available, t.drm, t.favorite, t.position, t.created_at, t.last_seen_at,
                COALESCE(array_agg(cs.channel_id ORDER BY cs.channel_id)
                         FILTER (WHERE cs.channel_id IS NOT NULL), '{}') AS channel_ids
         FROM livetv_streams t
         LEFT JOIN livetv_channel_streams cs ON cs.stream_id = t.id
         WHERE t.source_id = $1
         GROUP BY t.id
         ORDER BY t.position, t.id",
    )
    .bind(source_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)
}

async fn get_source(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<SourceDetail>, AppError> {
    let id = parse_id(&id, "source")?;
    let source = load_source(&state, id).await?;
    let streams = source_streams(&state, id).await?;
    let mut groups: BTreeMap<Option<String>, (usize, usize)> = BTreeMap::new();
    for s in &streams {
        let g = groups.entry(s.group.clone()).or_default();
        g.0 += 1;
        g.1 += usize::from(!s.channel_ids.is_empty());
    }
    let groups = groups
        .into_iter()
        .map(|(group, (streams, carried))| GroupDto {
            group,
            streams,
            carried,
        })
        .collect();
    Ok(Json(SourceDetail {
        source,
        streams,
        groups,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourcePatch {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default, deserialize_with = "double")]
    user_agent: Option<Option<String>>,
    #[serde(default)]
    max_streams: Option<i32>,
    #[serde(default)]
    selection_mode: Option<String>,
    #[serde(default)]
    refresh_schedule: Option<String>,
}

/// A source's settings before an edit, for the Activity sentence.
#[derive(sqlx::FromRow)]
struct SourceBefore {
    library_id: Uuid,
    kind: String,
    name: String,
    library: String,
    user_agent: Option<String>,
    max_streams: i32,
    refresh_schedule: String,
}

#[derive(Serialize)]
struct UpdatedSource {
    #[serde(flatten)]
    source: SourceDto,
    /// Channels made by a switch to `all`.
    channels_added: usize,
}

async fn put_source(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<SourcePatch>,
) -> Result<Json<UpdatedSource>, AppError> {
    let id = parse_id(&id, "source")?;
    let current: Option<SourceBefore> = sqlx::query_as(
        "SELECT s.library_id, s.kind, s.name, l.name AS library, s.user_agent, s.max_streams,
                s.refresh_schedule
         FROM livetv_sources s JOIN libraries l ON l.id = s.library_id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(db)?;
    let Some(before) = current else {
        return Err(AppError::NotFound("no such source".into()));
    };
    let tuner = before.kind == "hdhomerun";
    // LTV10: a station list has no address, is never refreshed, and
    // carries every station it holds.
    if before.kind == "stations"
        && (body.address.is_some()
            || body.selection_mode.as_deref().is_some_and(|m| m != "all")
            || body
                .refresh_schedule
                .as_deref()
                .is_some_and(|c| c.trim() != before.refresh_schedule))
    {
        return Err(AppError::BadRequest(STATION_LIST_FIXED.into()));
    }
    let name = body
        .name
        .as_deref()
        .map(|n| clean_name(n, "source"))
        .transpose()?;
    let address = body
        .address
        .as_deref()
        .map(|a| {
            if tuner {
                clean_tuner_address(a)
            } else {
                clean_address(a)
            }
        })
        .transpose()?;
    let user_agent = match &body.user_agent {
        None => None,
        Some(v) => Some(clean_user_agent(v.as_deref())?),
    };
    // LTV8: a tuner's limit is read from the tuner. The page sends every
    // field, so the value it already has is let through.
    if tuner && body.max_streams.is_some_and(|n| n != before.max_streams) {
        return Err(AppError::BadRequest(TUNER_LIMIT.into()));
    }
    let max_streams = if tuner {
        None
    } else {
        body.max_streams.map(clean_max_streams).transpose()?
    };
    let mode = body.selection_mode.as_deref().map(clean_mode).transpose()?;
    let schedule = body
        .refresh_schedule
        .as_deref()
        .map(clean_schedule)
        .transpose()?;
    let (library_id, old_name, library) = (
        before.library_id,
        before.name.clone(),
        before.library.clone(),
    );
    if let Some(n) = &name {
        if name_taken(&state, library_id, n, Some(id)).await? {
            return Err(AppError::Conflict(format!(
                "This library already has a source called {n}."
            )));
        }
    }

    // LTV8: a tuner's new address is read now, as on add.
    let discover = match (&address, tuner) {
        (Some(a), true) if address_differs(&state, id, a).await? => {
            let ua = match &user_agent {
                Some(ua) => ua.clone(),
                None => before.user_agent.clone(),
            };
            Some(probe_tuner(&state, a, ua.as_deref()).await?)
        }
        _ => None,
    };

    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    let Some((old_mode, address_changed)): Option<(String, bool)> = sqlx::query_as(
        "SELECT selection_mode, ($2::text IS NOT NULL AND $2 IS DISTINCT FROM address)
         FROM livetv_sources WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .bind(address.as_deref())
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    else {
        return Err(AppError::NotFound("no such source".into()));
    };
    sqlx::query(
        "UPDATE livetv_sources SET
             name = COALESCE($2, name),
             address = COALESCE($3, address),
             user_agent = CASE WHEN $4 THEN $5 ELSE user_agent END,
             max_streams = COALESCE($6, max_streams),
             selection_mode = COALESCE($7, selection_mode),
             refresh_schedule = COALESCE($8, refresh_schedule),
             etag = CASE WHEN $9 THEN NULL ELSE etag END,
             last_modified = CASE WHEN $9 THEN NULL ELSE last_modified END,
             last_error = CASE WHEN $9 THEN NULL ELSE last_error END,
             consecutive_failures = CASE WHEN $9 THEN 0 ELSE consecutive_failures END,
             updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(name.as_deref())
    .bind(address.as_deref())
    .bind(user_agent.is_some())
    .bind(user_agent.clone().flatten())
    .bind(max_streams)
    .bind(mode.as_deref())
    .bind(schedule.as_deref())
    .bind(address_changed)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    if let Some(d) = &discover {
        parlour_catalog::livetv_refresh::keep_tuner_facts(&mut *tx, id, d)
            .await
            .map_err(db)?;
    }
    let switched_to_all = old_mode == "chosen" && mode.as_deref() == Some("all");
    let channels_added = if switched_to_all {
        channels::backfill_in(&mut tx, library_id, id)
            .await
            .map_err(db)?
    } else {
        0
    };
    // LTV5: channels made, renamed or given other streams are matched
    // to the guide again.
    parlour_catalog::livetv_guide::match_library_in(&mut tx, library_id)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    if channels_added > 0 {
        crate::livetv::queue_logos(&state.pool, library_id)
            .await
            .map_err(db)?;
    }

    let mut changed: Vec<String> = Vec::new();
    if name.as_deref().is_some_and(|n| n != old_name) {
        changed.push(format!("renamed from {old_name}"));
    }
    if address_changed {
        changed.push("a new address".to_string());
    }
    // The page sends every field: only what differs is named.
    if user_agent
        .as_ref()
        .is_some_and(|ua| *ua != before.user_agent)
    {
        changed.push("the User-Agent".to_string());
    }
    if max_streams.is_some_and(|n| n != before.max_streams) {
        changed.push("the most streams at once".to_string());
    }
    if schedule
        .as_deref()
        .is_some_and(|s| s != before.refresh_schedule)
    {
        changed.push("the refresh schedule".to_string());
    }
    if let Some(m) = mode.as_deref().filter(|m| *m != old_mode) {
        let mut s = format!(
            "carrying {}",
            if m == "all" {
                "every channel"
            } else {
                "chosen channels"
            }
        );
        if channels_added > 0 {
            s.push_str(&format!(
                " ({channels_added} channel{} added)",
                if channels_added == 1 { "" } else { "s" }
            ));
        }
        changed.push(s);
    }
    let source = load_source(&state, id).await?;
    if !changed.is_empty() {
        activity::record(
            &state.pool,
            Entry::by_user(
                "livetv.source_changed",
                admin.0.user_id,
                &admin.0.username,
                format!(
                    "{} changed Live TV source {} ({library}): {}",
                    admin.0.username,
                    source.name,
                    changed.join(", ")
                ),
            )
            .detail(serde_json::json!({
                "source_id": id,
                "source": source.name,
                "library": library,
                "selection_mode": source.selection_mode,
                "address_changed": address_changed,
                "channels_added": channels_added,
            })),
        )
        .await;
    }
    Ok(Json(UpdatedSource {
        source,
        channels_added,
    }))
}

/// Is `address` other than the source's stored one? (Compared in the
/// database, so the stored address is never read into the handler.)
async fn address_differs(state: &AppState, id: Uuid, address: &str) -> Result<bool, AppError> {
    let row: Option<(bool,)> =
        sqlx::query_as("SELECT address IS DISTINCT FROM $2 FROM livetv_sources WHERE id = $1")
            .bind(id)
            .bind(address)
            .fetch_optional(&state.pool)
            .await
            .map_err(db)?;
    Ok(row.is_some_and(|(d,)| d))
}

#[derive(Serialize)]
struct RemovedSource {
    streams_removed: i64,
    channels_removed: usize,
}

async fn delete_source(
    State(state): State<AppState>,
    admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<RemovedSource>, AppError> {
    let id = parse_id(&id, "source")?;
    let current: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT s.library_id, s.name, l.name
         FROM livetv_sources s JOIN libraries l ON l.id = s.library_id WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(db)?;
    let Some((library_id, name, library)) = current else {
        return Err(AppError::NotFound("no such source".into()));
    };
    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    let touched: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT DISTINCT cs.channel_id FROM livetv_channel_streams cs
         JOIN livetv_streams t ON t.id = cs.stream_id WHERE t.source_id = $1",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    let touched: Vec<Uuid> = touched.into_iter().map(|(c,)| c).collect();
    let (streams,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM livetv_streams WHERE source_id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
    sqlx::query("DELETE FROM livetv_sources WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let (removed, files) = channels::drop_empty_channels(&mut tx, &touched)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    channels::remove_logo_files(&files).await;
    if removed < touched.len() {
        // Merged channels lost a stream: their logo may change.
        crate::livetv::queue_logos(&state.pool, library_id)
            .await
            .map_err(db)?;
    }
    activity::record(
        &state.pool,
        Entry::by_user(
            "livetv.source_removed",
            admin.0.user_id,
            &admin.0.username,
            format!(
                "{} removed Live TV source {name} ({library}): {streams} stream{}, {removed} channel{} removed",
                admin.0.username,
                if streams == 1 { "" } else { "s" },
                if removed == 1 { "" } else { "s" },
            ),
        )
        .detail(serde_json::json!({
            "source_id": id,
            "source": name,
            "library": library,
            "streams_removed": streams,
            "channels_removed": removed,
        })),
    )
    .await;
    Ok(Json(RemovedSource {
        streams_removed: streams,
        channels_removed: removed,
    }))
}

// ----------------------------------------------------------- selection

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SelectionAction {
    Tick,
    Untick,
    Preview,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectionBody {
    action: SelectionAction,
    #[serde(default)]
    stream_ids: Vec<Uuid>,
    /// Whole groups ("tick all in group"); `null` is the streams with
    /// no group.
    #[serde(default)]
    groups: Vec<Option<String>>,
    /// Ordered include/exclude filters.
    #[serde(default)]
    filters: Option<Vec<Filter>>,
    /// How ticked streams' new channels are numbered; the provider's
    /// `tvg-chno` by default.
    #[serde(default)]
    numbering: Option<Numbering>,
}

#[derive(Debug, Default, Serialize)]
struct SelectionReport {
    /// The streams the request named, in playlist order.
    matched: Vec<Uuid>,
    ticked: usize,
    unticked: usize,
    channels_added: usize,
    channels_removed: usize,
    /// Named, but already carried (a tick) or not carried (an untick).
    unchanged: usize,
    /// Named, but unavailable: a tick leaves them.
    unavailable: usize,
    /// Named, but copy-protected (a tuner's `drm`, LTV8): a tick leaves
    /// them.
    drm: usize,
}

type SelStream = (Uuid, String, Option<String>, String, bool, bool, bool);

async fn selection(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<SelectionBody>,
) -> Result<Json<SelectionReport>, AppError> {
    let id = parse_id(&id, "source")?;
    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT library_id, selection_mode FROM livetv_sources WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await
            .map_err(db)?;
    let Some((library_id, mode)) = row else {
        return Err(AppError::NotFound("no such source".into()));
    };
    if body.stream_ids.is_empty() && body.groups.is_empty() && body.filters.is_none() {
        return Err(AppError::BadRequest(
            "Name the streams: by id, by group, or with filters.".into(),
        ));
    }
    let filters = body
        .filters
        .as_deref()
        .map(Filters::new)
        .transpose()
        .map_err(|e| AppError::BadRequest(format!("The filters can't be used: {e}.")))?;
    // Ticking means nothing on an `all` source. An untick is judged
    // below by LTV4 reading 2's rule (refused only when it would leave
    // an available stream on no channel) — LTV9 discrepancy 2, fixed
    // in the review/fix loop (2026-12-02).
    if mode == "all" && body.action == SelectionAction::Tick {
        return Err(AppError::Conflict(
            "This source carries every channel (\"all\"); switch it to \"chosen\" to tick channels."
                .into(),
        ));
    }

    // (id, name, group, url, available, carried, drm), in playlist order.
    let streams: Vec<SelStream> = sqlx::query_as(
        "SELECT t.id, t.name, t.group_title, t.url, t.available,
                EXISTS (SELECT 1 FROM livetv_channel_streams cs WHERE cs.stream_id = t.id),
                t.drm
         FROM livetv_streams t WHERE t.source_id = $1
         ORDER BY t.position, t.id",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await
    .map_err(db)?;
    let known: HashSet<Uuid> = streams.iter().map(|s| s.0).collect();
    if body.stream_ids.iter().any(|s| !known.contains(s)) {
        return Err(AppError::BadRequest(
            "Some of those streams aren't this source's.".into(),
        ));
    }
    let by_id: HashSet<Uuid> = body.stream_ids.iter().copied().collect();
    let groups: HashSet<Option<&str>> = body.groups.iter().map(|g| g.as_deref()).collect();
    let matched: Vec<&SelStream> = streams
        .iter()
        .filter(|(sid, name, group, url, _, _, _)| {
            by_id.contains(sid)
                || groups.contains(&group.as_deref())
                || filters
                    .as_ref()
                    .is_some_and(|f| f.picks(group.as_deref(), name, url))
        })
        .collect();
    let mut report = SelectionReport {
        matched: matched.iter().map(|s| s.0).collect(),
        ..SelectionReport::default()
    };
    match body.action {
        SelectionAction::Preview => {}
        SelectionAction::Tick => {
            let mut wanted = Vec::new();
            for (sid, _, _, _, available, carried, drm) in &matched {
                if *carried {
                    report.unchanged += 1;
                } else if !available {
                    report.unavailable += 1;
                } else if *drm {
                    report.drm += 1;
                } else {
                    wanted.push(*sid);
                }
            }
            let mut tx = state.pool.begin().await.map_err(db)?;
            channels::lock_library(&mut tx, library_id)
                .await
                .map_err(db)?;
            // Still uncarried now the lock is held.
            let still: Vec<(Uuid,)> = sqlx::query_as(
                "SELECT t.id FROM livetv_streams t
                 WHERE t.id = ANY($1) AND t.available AND NOT t.drm
                   AND NOT EXISTS (SELECT 1 FROM livetv_channel_streams cs
                                   WHERE cs.stream_id = t.id)",
            )
            .bind(&wanted)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
            let still: HashSet<Uuid> = still.into_iter().map(|(s,)| s).collect();
            report.unchanged += wanted.len() - still.len();
            wanted.retain(|s| still.contains(s));
            let made = channels::carry_streams_in(
                &mut tx,
                library_id,
                &wanted,
                body.numbering.unwrap_or(Numbering::Provider),
            )
            .await
            .map_err(db)?;
            // LTV5: channels made, renamed or given other streams are matched
            // to the guide again.
            parlour_catalog::livetv_guide::match_library_in(&mut tx, library_id)
                .await
                .map_err(db)?;
            tx.commit().await.map_err(db)?;
            report.ticked = made.len();
            report.channels_added = made.len();
            if !made.is_empty() {
                crate::livetv::queue_logos(&state.pool, library_id)
                    .await
                    .map_err(db)?;
            }
        }
        SelectionAction::Untick => {
            let ids: Vec<Uuid> = matched.iter().map(|s| s.0).collect();
            let mut tx = state.pool.begin().await.map_err(db)?;
            channels::lock_library(&mut tx, library_id)
                .await
                .map_err(db)?;
            let gone: Vec<(Uuid, Uuid)> = sqlx::query_as(
                "DELETE FROM livetv_channel_streams WHERE stream_id = ANY($1)
                 RETURNING stream_id, channel_id",
            )
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
            if channels::uncarried_all_streams(&mut tx, &ids)
                .await
                .map_err(db)?
                > 0
            {
                return Err(AppError::Conflict(ALL_MODE_REFUSAL.into()));
            }
            let unticked: HashSet<Uuid> = gone.iter().map(|g| g.0).collect();
            let touched: Vec<Uuid> = gone
                .iter()
                .map(|g| g.1)
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            let (removed, files) = channels::drop_empty_channels(&mut tx, &touched)
                .await
                .map_err(db)?;
            tx.commit().await.map_err(db)?;
            channels::remove_logo_files(&files).await;
            report.unticked = unticked.len();
            report.unchanged = ids.len() - unticked.len();
            report.channels_removed = removed;
            if removed < touched.len() {
                crate::livetv::queue_logos(&state.pool, library_id)
                    .await
                    .map_err(db)?;
            }
        }
    }
    Ok(Json(report))
}

// ------------------------------------------------------------- channels

#[derive(Debug, Serialize, sqlx::FromRow)]
struct ChannelStreamDto {
    #[serde(skip)]
    channel_id: Uuid,
    stream_id: Uuid,
    source_id: Uuid,
    source: String,
    name: String,
    group: Option<String>,
    tvg_chno: Option<String>,
    available: bool,
    /// LTV8: a tuner's `drm` stream, skipped when the channel plays.
    drm: bool,
}

#[derive(sqlx::FromRow)]
struct ChannelRead {
    id: Uuid,
    number: Option<String>,
    name: String,
    group_name: Option<String>,
    hidden: bool,
    logo_path: Option<String>,
    guide_channel_id: Option<Uuid>,
    guide_match: Option<String>,
    available: bool,
}

#[derive(Debug, Serialize)]
pub struct ChannelDto {
    id: Uuid,
    number: Option<String>,
    name: String,
    group: Option<String>,
    hidden: bool,
    /// Derived: any of its streams is available (LTV3 reading 2).
    available: bool,
    /// Parlour's cached copy, never the provider's address.
    logo_url: Option<String>,
    /// The first stream's `tvg-chno`, for "use the provider's number".
    provider_number: Option<String>,
    guide_channel_id: Option<Uuid>,
    /// LTV5: how the guide link was made (`tvg_id`, `name`, `manual`),
    /// `null` when automatic and unmatched.
    guide_match: Option<String>,
    /// In failover order.
    streams: Vec<ChannelStreamDto>,
}

/// The library's channels (or one), by number, unnumbered last.
async fn load_channels(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    only: Option<Uuid>,
) -> Result<Vec<ChannelDto>, AppError> {
    let rows: Vec<ChannelRead> = sqlx::query_as(
        "SELECT c.id, c.number, c.name, c.group_name, c.hidden, c.logo_path,
                c.guide_channel_id, c.guide_match,
                COALESCE(bool_or(t.available AND NOT t.drm), false) AS available
         FROM livetv_channels c
         LEFT JOIN livetv_channel_streams cs ON cs.channel_id = c.id
         LEFT JOIN livetv_streams t ON t.id = cs.stream_id
         WHERE c.library_id = $1 AND ($2::uuid IS NULL OR c.id = $2)
         GROUP BY c.id
         ORDER BY (c.number IS NULL), string_to_array(c.number, '.')::int[],
                  lower(c.name), c.id",
    )
    .bind(library_id)
    .bind(only)
    .fetch_all(pool)
    .await
    .map_err(db)?;
    let streams: Vec<ChannelStreamDto> = sqlx::query_as(
        "SELECT cs.channel_id, t.id AS stream_id, so.id AS source_id, so.name AS source,
                t.name, t.group_title AS \"group\", t.tvg_chno, t.available, t.drm
         FROM livetv_channel_streams cs
         JOIN livetv_channels c ON c.id = cs.channel_id
         JOIN livetv_streams t ON t.id = cs.stream_id
         JOIN livetv_sources so ON so.id = t.source_id
         WHERE c.library_id = $1 AND ($2::uuid IS NULL OR c.id = $2)
         ORDER BY cs.channel_id, cs.position",
    )
    .bind(library_id)
    .bind(only)
    .fetch_all(pool)
    .await
    .map_err(db)?;
    let mut by_channel: HashMap<Uuid, Vec<ChannelStreamDto>> = HashMap::new();
    for s in streams {
        by_channel.entry(s.channel_id).or_default().push(s);
    }
    Ok(rows
        .into_iter()
        .map(|c| {
            let streams = by_channel.remove(&c.id).unwrap_or_default();
            ChannelDto {
                logo_url: channels::logo_route(c.id, c.logo_path.as_deref()),
                provider_number: streams.first().and_then(|s| s.tvg_chno.clone()),
                id: c.id,
                number: c.number,
                name: c.name,
                group: c.group_name,
                hidden: c.hidden,
                available: c.available,
                guide_channel_id: c.guide_channel_id,
                guide_match: c.guide_match,
                streams,
            }
        })
        .collect())
}

async fn list_channels(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<Json<Vec<ChannelDto>>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    Ok(Json(load_channels(&state.pool, library_id, None).await?))
}

/// A channel's library.
async fn channel_library(state: &AppState, id: &str) -> Result<(Uuid, Uuid), AppError> {
    let channel_id = parse_id(id, "channel")?;
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT library_id FROM livetv_channels WHERE id = $1")
            .bind(channel_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(db)?;
    row.map(|(l,)| (channel_id, l))
        .ok_or_else(|| AppError::NotFound("no such channel".into()))
}

async fn one_channel(state: &AppState, library_id: Uuid, id: Uuid) -> Result<ChannelDto, AppError> {
    load_channels(&state.pool, library_id, Some(id))
        .await?
        .pop()
        .ok_or_else(|| AppError::NotFound("no such channel".into()))
}

fn clean_number(raw: &str) -> Result<String, AppError> {
    channels::normalise_number(raw).ok_or_else(|| {
        AppError::BadRequest(
            "A channel number is a whole number up to 6 digits, or two of them with a dot \
             (such as 5.1)."
                .into(),
        )
    })
}

fn clean_group(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(g) = raw.map(str::trim).filter(|g| !g.is_empty()) else {
        return Ok(None);
    };
    if g.chars().count() > MAX_NAME {
        return Err(AppError::BadRequest(format!(
            "A group's name can be at most {MAX_NAME} characters."
        )));
    }
    Ok(Some(g.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelPatch {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "double")]
    group: Option<Option<String>>,
    #[serde(default, deserialize_with = "double")]
    number: Option<Option<String>>,
    #[serde(default)]
    hidden: Option<bool>,
}

async fn number_holder(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
    number: &str,
    except: Uuid,
) -> Result<Option<String>, AppError> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT name FROM livetv_channels WHERE library_id = $1 AND number = $2 AND id <> $3",
    )
    .bind(library_id)
    .bind(number)
    .bind(except)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db)?;
    Ok(row.map(|(n,)| n))
}

async fn patch_channel(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<ChannelPatch>,
) -> Result<Json<ChannelDto>, AppError> {
    let (channel_id, library_id) = channel_library(&state, &id).await?;
    let name = body
        .name
        .as_deref()
        .map(|n| clean_name(n, "channel"))
        .transpose()?;
    let group = match &body.group {
        None => None,
        Some(g) => Some(clean_group(g.as_deref())?),
    };
    let number = match &body.number {
        None => None,
        Some(None) => Some(None),
        Some(Some(n)) => Some(Some(clean_number(n)?)),
    };
    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    if let Some(Some(n)) = &number {
        if let Some(holder) = number_holder(&mut tx, library_id, n, channel_id).await? {
            return Err(AppError::Conflict(format!(
                "Number {n} is already {holder}'s."
            )));
        }
    }
    sqlx::query(
        "UPDATE livetv_channels SET
             name = COALESCE($2, name),
             group_name = CASE WHEN $3 THEN $4 ELSE group_name END,
             number = CASE WHEN $5 THEN $6 ELSE number END,
             hidden = COALESCE($7, hidden),
             updated_at = now()
         WHERE id = $1",
    )
    .bind(channel_id)
    .bind(name.as_deref())
    .bind(group.is_some())
    .bind(group.clone().flatten())
    .bind(number.is_some())
    .bind(number.clone().flatten())
    .bind(body.hidden)
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    // LTV5: channels made, renamed or given other streams are matched
    // to the guide again.
    parlour_catalog::livetv_guide::match_library_in(&mut tx, library_id)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(Json(one_channel(&state, library_id, channel_id).await?))
}

/// Check a list of ids: not empty, no repeats, at most `max`.
fn check_ids(ids: &[Uuid], max: usize, what: &str) -> Result<(), AppError> {
    if ids.is_empty() {
        return Err(AppError::BadRequest(format!("Name at least one {what}.")));
    }
    if ids.len() > max {
        return Err(AppError::BadRequest(format!(
            "At most {max} {what}s can be used at once."
        )));
    }
    let unique: HashSet<&Uuid> = ids.iter().collect();
    if unique.len() != ids.len() {
        return Err(AppError::BadRequest(format!("A {what} is named twice.")));
    }
    Ok(())
}

/// Are all these channels the library's?
async fn channels_in_library(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
    ids: &[Uuid],
) -> Result<(), AppError> {
    let (n,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM livetv_channels WHERE library_id = $1 AND id = ANY($2)",
    )
    .bind(library_id)
    .bind(ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)?;
    if n as usize != ids.len() {
        return Err(AppError::BadRequest(
            "Some of those channels aren't this library's.".into(),
        ));
    }
    Ok(())
}

/// A channel's streams, in failover order.
async fn channel_streams(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    channel_id: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT stream_id FROM livetv_channel_streams WHERE channel_id = $1 ORDER BY position",
    )
    .bind(channel_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    Ok(rows.into_iter().map(|(s,)| s).collect())
}

/// Replace a channel's streams with `streams`, in that order.
async fn write_channel_streams(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    channel_id: Uuid,
    streams: &[Uuid],
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM livetv_channel_streams WHERE channel_id = $1")
        .bind(channel_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    let positions: Vec<i32> = (0..streams.len() as i32).collect();
    sqlx::query(
        "INSERT INTO livetv_channel_streams (channel_id, stream_id, position)
         SELECT $1, u.stream_id, u.position
         FROM UNNEST($2::uuid[], $3::int4[]) AS u(stream_id, position)",
    )
    .bind(channel_id)
    .bind(streams)
    .bind(&positions)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    sqlx::query("UPDATE livetv_channels SET updated_at = now() WHERE id = $1")
        .bind(channel_id)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StreamsBody {
    stream_ids: Vec<Uuid>,
}

async fn put_channel_streams(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<StreamsBody>,
) -> Result<Json<ChannelDto>, AppError> {
    let (channel_id, library_id) = channel_library(&state, &id).await?;
    check_ids(&body.stream_ids, MAX_CHANNEL_STREAMS, "stream")?;
    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    let (n,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM livetv_streams t JOIN livetv_sources so ON so.id = t.source_id
         WHERE t.id = ANY($1) AND so.library_id = $2",
    )
    .bind(&body.stream_ids)
    .bind(library_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    if n as usize != body.stream_ids.len() {
        return Err(AppError::BadRequest(
            "Some of those streams aren't this library's.".into(),
        ));
    }
    let old = channel_streams(&mut tx, channel_id).await?;
    write_channel_streams(&mut tx, channel_id, &body.stream_ids).await?;
    let removed: Vec<Uuid> = old
        .iter()
        .filter(|s| !body.stream_ids.contains(s))
        .copied()
        .collect();
    if channels::uncarried_all_streams(&mut tx, &removed)
        .await
        .map_err(db)?
        > 0
    {
        return Err(AppError::Conflict(ALL_MODE_REFUSAL.into()));
    }
    // LTV5: channels made, renamed or given other streams are matched
    // to the guide again.
    parlour_catalog::livetv_guide::match_library_in(&mut tx, library_id)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    if old.first() != body.stream_ids.first() {
        crate::livetv::queue_logos(&state.pool, library_id)
            .await
            .map_err(db)?;
    }
    Ok(Json(one_channel(&state, library_id, channel_id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MergeBody {
    channel_ids: Vec<Uuid>,
}

async fn merge_channels(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<MergeBody>,
) -> Result<Json<ChannelDto>, AppError> {
    let (channel_id, library_id) = channel_library(&state, &id).await?;
    check_ids(&body.channel_ids, MAX_CHANNEL_STREAMS, "channel")?;
    if body.channel_ids.contains(&channel_id) {
        return Err(AppError::BadRequest(
            "A channel can't be merged into itself.".into(),
        ));
    }
    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    channels_in_library(&mut tx, library_id, &body.channel_ids).await?;
    let old = channel_streams(&mut tx, channel_id).await?;
    let mut combined = old.clone();
    for other in &body.channel_ids {
        for s in channel_streams(&mut tx, *other).await? {
            if !combined.contains(&s) {
                combined.push(s);
            }
        }
    }
    if combined.len() > MAX_CHANNEL_STREAMS {
        return Err(AppError::BadRequest(format!(
            "A channel can fail over across at most {MAX_CHANNEL_STREAMS} streams."
        )));
    }
    let files: Vec<(Option<String>,)> = sqlx::query_as(
        "DELETE FROM livetv_channels WHERE id = ANY($1) AND library_id = $2 RETURNING logo_path",
    )
    .bind(&body.channel_ids)
    .bind(library_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    write_channel_streams(&mut tx, channel_id, &combined).await?;
    // LTV5: channels made, renamed or given other streams are matched
    // to the guide again.
    parlour_catalog::livetv_guide::match_library_in(&mut tx, library_id)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    let files: Vec<String> = files.into_iter().filter_map(|(p,)| p).collect();
    channels::remove_logo_files(&files).await;
    if old.first() != combined.first() {
        crate::livetv::queue_logos(&state.pool, library_id)
            .await
            .map_err(db)?;
    }
    Ok(Json(one_channel(&state, library_id, channel_id).await?))
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum BulkAction {
    Hide,
    Show,
    Group,
    NumberFrom,
    ProviderNumbers,
    ClearNumbers,
    Remove,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BulkBody {
    channel_ids: Vec<Uuid>,
    action: BulkAction,
    /// For `group`: the group (`null` or blank for none).
    #[serde(default, deserialize_with = "double")]
    group: Option<Option<String>>,
    /// For `number_from`: where the next free numbers start.
    #[serde(default)]
    from: Option<u32>,
}

#[derive(Debug, Default, Serialize)]
struct BulkReport {
    channels: usize,
    changed: usize,
    /// Number actions: channels left with no number.
    unnumbered: usize,
}

/// Set numbers for channels: theirs are cleared first (the unique key
/// is checked row by row), then each takes its new one.
async fn renumber(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ids: &[Uuid],
    numbers: &[Option<String>],
) -> Result<(), AppError> {
    sqlx::query("UPDATE livetv_channels SET number = NULL WHERE id = ANY($1)")
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(db)?;
    sqlx::query(
        "UPDATE livetv_channels c SET number = u.number, updated_at = now()
         FROM UNNEST($1::uuid[], $2::text[]) AS u(id, number)
         WHERE c.id = u.id",
    )
    .bind(ids)
    .bind(numbers)
    .execute(&mut **tx)
    .await
    .map_err(db)?;
    Ok(())
}

/// The library's numbers outside `ids`.
async fn numbers_elsewhere(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    library_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<String>, AppError> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT number FROM livetv_channels
         WHERE library_id = $1 AND number IS NOT NULL AND NOT (id = ANY($2))",
    )
    .bind(library_id)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    Ok(rows.into_iter().map(|(n,)| n).collect())
}

/// (current number, first stream's tvg-chno) for each channel, in the
/// order given.
async fn numbers_of(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ids: &[Uuid],
) -> Result<Vec<(Option<String>, Option<String>)>, AppError> {
    let rows: Vec<(Uuid, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT c.id, c.number,
                (SELECT t.tvg_chno FROM livetv_channel_streams cs
                 JOIN livetv_streams t ON t.id = cs.stream_id
                 WHERE cs.channel_id = c.id ORDER BY cs.position LIMIT 1)
         FROM livetv_channels c WHERE c.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db)?;
    let by_id: HashMap<Uuid, (Option<String>, Option<String>)> =
        rows.into_iter().map(|(id, n, c)| (id, (n, c))).collect();
    Ok(ids
        .iter()
        .map(|id| by_id.get(id).cloned().unwrap_or((None, None)))
        .collect())
}

async fn bulk(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<BulkBody>,
) -> Result<Json<BulkReport>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    check_ids(&body.channel_ids, MAX_BULK, "channel")?;
    let ids = &body.channel_ids;
    let group = match (body.action, &body.group) {
        (BulkAction::Group, None) => {
            return Err(AppError::BadRequest(
                "Say which group (null for none).".into(),
            ))
        }
        (_, g) => g
            .as_ref()
            .map(|g| clean_group(g.as_deref()))
            .transpose()?
            .flatten(),
    };
    let from = match (body.action, body.from) {
        (BulkAction::NumberFrom, None) => {
            return Err(AppError::BadRequest(
                "Say which number to start from.".into(),
            ))
        }
        (_, Some(n)) if n > channels::MAX_NUMBER => {
            return Err(AppError::BadRequest(format!(
                "Channel numbers go up to {}.",
                channels::MAX_NUMBER
            )))
        }
        (_, n) => n.unwrap_or(1),
    };
    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    channels_in_library(&mut tx, library_id, ids).await?;
    let mut report = BulkReport {
        channels: ids.len(),
        ..BulkReport::default()
    };
    let mut files: Vec<String> = Vec::new();
    match body.action {
        BulkAction::Hide | BulkAction::Show => {
            let done = sqlx::query(
                "UPDATE livetv_channels SET hidden = $2, updated_at = now()
                 WHERE id = ANY($1) AND hidden <> $2",
            )
            .bind(ids)
            .bind(body.action == BulkAction::Hide)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
            report.changed = done.rows_affected() as usize;
        }
        BulkAction::Group => {
            let done = sqlx::query(
                "UPDATE livetv_channels SET group_name = $2, updated_at = now()
                 WHERE id = ANY($1) AND group_name IS DISTINCT FROM $2",
            )
            .bind(ids)
            .bind(group.as_deref())
            .execute(&mut *tx)
            .await
            .map_err(db)?;
            report.changed = done.rows_affected() as usize;
        }
        BulkAction::NumberFrom | BulkAction::ProviderNumbers | BulkAction::ClearNumbers => {
            let current = numbers_of(&mut tx, ids).await?;
            let elsewhere = numbers_elsewhere(&mut tx, library_id, ids).await?;
            let elsewhere = elsewhere.iter().map(String::as_str);
            let numbers: Vec<Option<String>> = match body.action {
                BulkAction::NumberFrom => {
                    let mut n: Vec<Option<String>> =
                        channels::next_free(elsewhere, from, ids.len())
                            .into_iter()
                            .map(Some)
                            .collect();
                    n.resize(ids.len(), None);
                    n
                }
                BulkAction::ProviderNumbers => channels::provider_numbers(&current, elsewhere),
                _ => vec![None; ids.len()],
            };
            renumber(&mut tx, ids, &numbers).await?;
            report.changed = current
                .iter()
                .zip(&numbers)
                .filter(|((old, _), new)| old != *new)
                .count();
            report.unnumbered = numbers.iter().filter(|n| n.is_none()).count();
        }
        BulkAction::Remove => {
            let streams: Vec<(Uuid,)> = sqlx::query_as(
                "SELECT DISTINCT stream_id FROM livetv_channel_streams WHERE channel_id = ANY($1)",
            )
            .bind(ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
            let streams: Vec<Uuid> = streams.into_iter().map(|(s,)| s).collect();
            let gone: Vec<(Option<String>,)> = sqlx::query_as(
                "DELETE FROM livetv_channels WHERE id = ANY($1) RETURNING logo_path",
            )
            .bind(ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(db)?;
            if channels::uncarried_all_streams(&mut tx, &streams)
                .await
                .map_err(db)?
                > 0
            {
                return Err(AppError::Conflict(ALL_MODE_REFUSAL.into()));
            }
            report.changed = gone.len();
            files = gone.into_iter().filter_map(|(p,)| p).collect();
        }
    }
    tx.commit().await.map_err(db)?;
    channels::remove_logo_files(&files).await;
    Ok(Json(report))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrderBody {
    channel_ids: Vec<Uuid>,
}

async fn reorder(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<OrderBody>,
) -> Result<Json<Vec<ChannelDto>>, AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    let ids = &body.channel_ids;
    check_ids(ids, MAX_BULK, "channel")?;
    let mut tx = state.pool.begin().await.map_err(db)?;
    channels::lock_library(&mut tx, library_id)
        .await
        .map_err(db)?;
    channels_in_library(&mut tx, library_id, ids).await?;
    let current: Vec<Option<String>> = numbers_of(&mut tx, ids)
        .await?
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let elsewhere = numbers_elsewhere(&mut tx, library_id, ids).await?;
    let numbers = channels::reorder_numbers(&current, elsewhere.iter().map(String::as_str));
    renumber(&mut tx, ids, &numbers).await?;
    tx.commit().await.map_err(db)?;
    Ok(Json(load_channels(&state.pool, library_id, None).await?))
}

async fn fetch_logos(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let (library_id, _) = livetv_library(&state, &id).await?;
    let job_id = crate::livetv::queue_logos(&state.pool, library_id)
        .await
        .map_err(db)?;
    let job = parlour_jobs::get(&state.pool, job_id)
        .await
        .map_err(db)?
        .ok_or_else(|| AppError::Internal("job vanished".into()))?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

/// A channel's cached logo (LTV4; Phase 13 reading 6): to an admin, or
/// to a profile with a grant to its library when the channel isn't
/// hidden. 404 when nothing is cached.
async fn channel_logo(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let channel_id = parse_id(&id, "channel")?;
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT c.logo_path FROM livetv_channels c
         WHERE c.id = $1
           AND ($3 OR (NOT c.hidden AND EXISTS (
                SELECT 1 FROM library_access a
                WHERE a.library_id = c.library_id AND a.profile_id = $2)))",
    )
    .bind(channel_id)
    .bind(user.active_profile_id)
    .bind(user.is_admin)
    .fetch_optional(&state.pool)
    .await
    .map_err(db)?;
    let Some((logo_path,)) = row else {
        return Err(AppError::NotFound("no such channel".into()));
    };
    let no_logo = || AppError::NotFound("no logo cached for that channel".into());
    let path = logo_path.ok_or_else(no_logo)?;
    let content_type =
        parlour_catalog::podcast_artwork::content_type_of(&path).ok_or_else(no_logo)?;
    let bytes = tokio::fs::read(&path).await.map_err(|_| no_logo())?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=604800"),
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

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/admin/livetv/libraries/{id}/sources",
            get(list_sources).post(add_source),
        )
        .route(
            "/api/v1/admin/livetv/sources/{id}",
            get(get_source).put(put_source).delete(delete_source),
        )
        .route(
            "/api/v1/admin/livetv/sources/{id}/selection",
            post(selection),
        )
        .route(
            "/api/v1/admin/livetv/libraries/{id}/channels",
            get(list_channels),
        )
        .route(
            "/api/v1/admin/livetv/libraries/{id}/channels/bulk",
            post(bulk),
        )
        .route(
            "/api/v1/admin/livetv/libraries/{id}/channels/order",
            post(reorder),
        )
        .route(
            "/api/v1/admin/livetv/libraries/{id}/logos",
            post(fetch_logos),
        )
        .route(
            "/api/v1/admin/livetv/channels/{id}",
            axum::routing::patch(patch_channel),
        )
        .route(
            "/api/v1/admin/livetv/channels/{id}/streams",
            put(put_channel_streams),
        )
        .route(
            "/api/v1/admin/livetv/channels/{id}/merge",
            post(merge_channels),
        )
        .route("/api/v1/livetv/channels/{id}/logo", get(channel_logo))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(address: &str, failures: i32, last: Option<DateTime<Utc>>) -> SourceRead {
        SourceRead {
            id: Uuid::nil(),
            library_id: Uuid::nil(),
            kind: "m3u".into(),
            name: "Harbour IPTV".into(),
            address: address.into(),
            user_agent: None,
            max_streams: 0,
            selection_mode: "chosen".into(),
            refresh_schedule: "0 9 * * *".into(),
            last_checked_at: last,
            last_error: None,
            consecutive_failures: failures,
            created_at: Utc::now(),
            device_id: None,
            streams: 0,
            available_streams: 0,
            drm_streams: 0,
            carried_streams: 0,
            channels: 0,
        }
    }

    #[test]
    fn a_source_shows_its_host_never_its_address() {
        let address = "http://iptv.example.test:8080/get.php?username=u&token=fake-feed-token";
        let dto = SourceDto::from(read(address, 0, None));
        let text = serde_json::to_string(&dto).unwrap();
        assert!(!text.contains("fake-feed-token"), "{text}");
        assert!(!text.contains("get.php"), "{text}");
        assert_eq!(dto.host.as_deref(), Some("iptv.example.test:8080"));
        assert!(dto.credentials);
    }

    #[test]
    fn the_next_refresh_follows_the_schedule_until_it_stops() {
        let last = DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let dto = SourceDto::from(read("https://iptv.example.test/x.m3u", 2, Some(last)));
        assert_eq!(
            dto.next_refresh_at.unwrap().to_rfc3339(),
            "2026-12-02T09:00:00+00:00"
        );
        assert!(!dto.schedule_stopped);
        let dto = SourceDto::from(read("https://iptv.example.test/x.m3u", 24, Some(last)));
        assert!(dto.schedule_stopped);
        assert_eq!(dto.next_refresh_at, None);
    }

    #[test]
    fn input_is_checked_without_quoting_the_address() {
        let bad = "ftp://iptv.example.test/fake-feed-token.m3u";
        let err = clean_address(bad).unwrap_err().to_string();
        assert!(!err.contains("fake-feed-token"), "{err}");
        assert!(clean_mode("all").is_ok());
        assert!(clean_mode("").is_err());
        assert!(clean_schedule("0 9 * * *").is_ok());
        assert!(clean_schedule("every day").is_err());
        assert_eq!(clean_user_agent(Some("  ")).unwrap(), None);
        assert!(clean_user_agent(Some("bad\nagent")).is_err());
        assert_eq!(clean_number("007").unwrap(), "7");
        assert!(clean_number("5.1.1").is_err());
        assert_eq!(clean_group(Some("  ")).unwrap(), None);
        let ids = [Uuid::nil(), Uuid::nil()];
        assert!(check_ids(&ids, 5, "channel").is_err());
        assert!(check_ids(&[], 5, "channel").is_err());
    }

    #[test]
    fn a_tuner_is_added_by_address_and_its_count_is_its_limit() {
        assert_eq!(
            clean_tuner_address(" 192.168.1.50 ").unwrap(),
            "http://192.168.1.50/"
        );
        assert_eq!(
            clean_tuner_address("http://dispatcharr.example.test:9191/hdhr").unwrap(),
            "http://dispatcharr.example.test:9191/hdhr/"
        );
        let err = clean_tuner_address("udp://fake-feed-token.example.test/")
            .unwrap_err()
            .to_string();
        assert!(!err.contains("fake-feed-token"), "{err}");
        let d = parlour_catalog::livetv_hdhomerun::parse_discover(
            br#"{"DeviceID":"1040ABCD","TunerCount":3}"#,
        )
        .unwrap();
        assert_eq!(tuner_phrase(&d), "HDHomeRun 1040ABCD, 3 tuners");
        // A tuner's source shows its DeviceID, and is on the schedule.
        let mut r = read("http://192.168.1.50/", 0, None);
        r.kind = "hdhomerun".into();
        r.device_id = d.device_id.clone();
        r.max_streams = d.tuner_count;
        let dto = SourceDto::from(r);
        assert_eq!(dto.device_id.as_deref(), Some("1040ABCD"));
        assert_eq!(dto.max_streams, 3);
        assert!(dto.next_refresh_at.is_some());
    }

    #[test]
    fn a_patch_tells_null_from_absent() {
        let p: ChannelPatch = serde_json::from_str(r#"{"group": null}"#).unwrap();
        assert_eq!(p.group, Some(None));
        assert_eq!(p.number, None);
        let p: ChannelPatch = serde_json::from_str(r#"{"number": "12"}"#).unwrap();
        assert_eq!(p.number, Some(Some("12".to_string())));
    }
}

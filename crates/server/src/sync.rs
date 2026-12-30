//! CL2 (Phase 12; D33/D35/D41): the one sync endpoint a native app
//! catches up with. Spec: `docs/AUDIOBOOKS-PODCASTS.md` → "One sync
//! endpoint (CL2)".
//!
//! - `GET /api/v1/sync?cursor=&tz=` — every change since `cursor` for
//!   the calling profile, and the cursor to send next time. Without a
//!   cursor (or with one that can't be honoured) the answer is the
//!   profile's whole state, marked `reset`.
//!
//! **What it carries** (D35): book and episode progress (finished and
//! the hide flag included), bookmarks, the profile's playlists except those
//! of films and episodes (D189), the collections of its libraries, its listening sessions (with the stats
//! when they changed), and the shows and episodes of the podcasts
//! libraries it can reach. Deletions come as tombstones (`deleted`). The
//! Up Next queue, playback speed, sleep timer and skip intervals stay on
//! the device and are never here.
//!
//! **Who sees what.** Exactly what the per-resource endpoints show the
//! profile: its grants, and D41's explicit flag (an explicit show, its
//! episodes, their progress and sessions are absent with the flag off).
//! A web session or a CL1 device token, which acts as its profile.
//!
//! **Read only** (D33). The feed never writes; progress still goes
//! through `PUT …/progress` under last-arrival-wins with the client's
//! own time stored.
//!
//! **The cursor** is the server's time up to which this answer is
//! complete — the *horizon* — plus a key of the profile's reach. Every
//! carried row is stamped with the server's `now()` when it is written
//! (AB11 item 10), and every delete leaves a tombstone stamped the same
//! way (`migrations/20261207000000_cl2_sync.sql`), so a change is in
//! exactly one answer: the first whose horizon is past its stamp. The
//! horizon trails the clock by [`SETTLE_MS`], and by any write
//! transaction still open, so a write can't commit "behind" a cursor
//! already handed out.

use std::collections::HashSet;

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use chrono::{DateTime, Duration, Utc};
use parlour_catalog::podcast_feed::{Funding, ValueBlock};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::types::Json as DbJson;
use sqlx::FromRow;
use uuid::Uuid;

use crate::audiobooks::active_profile;
use crate::auth::AuthUser;
use crate::error::AppError;
use crate::http::AppState;

/// How long a tombstone is kept. A cursor older than this can't be
/// told about every delete since, so it gets a full resync.
pub const TOMBSTONE_DAYS: i64 = 90;

/// How far the horizon trails the server's clock at least: the slack
/// for a transaction that has taken its timestamp but isn't yet listed
/// as running.
pub const SETTLE_MS: i64 = 1000;

/// The cursor format's version: its first field.
const CURSOR_VERSION: &str = "1";

// ------------------------------------------------------------------ cursor

/// What a cursor says: the horizon of the answer that made it, and the
/// reach of the profile then ([`scope_key`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub at: DateTime<Utc>,
    pub scope: String,
}

/// A cursor as the client sent it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    /// This server's format.
    Current(Cursor),
    /// Well formed, but another format version: resync.
    OtherVersion,
}

/// A cursor that is not a cursor at all (400).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadCursor;

impl Cursor {
    /// Opaque to clients: URL-safe base64 of `1.<µs since 1970>.<scope>`.
    pub fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(format!(
            "{CURSOR_VERSION}.{}.{}",
            self.at.timestamp_micros(),
            self.scope
        ))
    }

    pub fn decode(raw: &str) -> Result<Decoded, BadCursor> {
        let bytes = URL_SAFE_NO_PAD
            .decode(raw.trim().as_bytes())
            .map_err(|_| BadCursor)?;
        let text = String::from_utf8(bytes).map_err(|_| BadCursor)?;
        let (version, rest) = text.split_once('.').ok_or(BadCursor)?;
        if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit()) {
            return Err(BadCursor);
        }
        if version != CURSOR_VERSION {
            return Ok(Decoded::OtherVersion);
        }
        let (micros, scope) = rest.split_once('.').ok_or(BadCursor)?;
        let micros: i64 = micros.parse().map_err(|_| BadCursor)?;
        let at = DateTime::from_timestamp_micros(micros).ok_or(BadCursor)?;
        if !well_formed_scope(scope) {
            return Err(BadCursor);
        }
        Ok(Decoded::Current(Cursor {
            at,
            scope: scope.to_string(),
        }))
    }
}

fn well_formed_scope(scope: &str) -> bool {
    scope.len() == 16
        && scope
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The profile's reach, as a short key: the profile, the audio
/// libraries it has a grant on, and the explicit shows there that D41's
/// flag hides from it. When any of these changes, things the client
/// holds may have left its reach (or old things entered it) without a
/// row changing, so a cursor made under another key gets a full resync.
pub fn scope_key(profile_id: Uuid, libraries: &[Uuid], hidden_shows: &[Uuid]) -> String {
    let mut libraries = libraries.to_vec();
    libraries.sort();
    libraries.dedup();
    let mut hidden = hidden_shows.to_vec();
    hidden.sort();
    hidden.dedup();
    let mut h = Sha256::new();
    h.update(profile_id.as_bytes());
    h.update(b"|libraries|");
    for id in &libraries {
        h.update(id.as_bytes());
    }
    h.update(b"|hidden|");
    for id in &hidden {
        h.update(id.as_bytes());
    }
    let digest = h.finalize();
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Why an answer is a full resync.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetWhy {
    /// No cursor sent: a first sync.
    NoCursor,
    /// A cursor of another format version.
    OtherVersion,
    /// The profile's reach changed (a grant, D41's flag, a show's
    /// explicit mark), or the cursor is another profile's.
    ScopeChanged,
    /// Older than the tombstones kept ([`TOMBSTONE_DAYS`]).
    Expired,
    /// Later than this server's horizon: the database was restored or
    /// moved, or the clock went back.
    Ahead,
}

impl ResetWhy {
    pub fn as_str(self) -> &'static str {
        match self {
            ResetWhy::NoCursor => "no_cursor",
            ResetWhy::OtherVersion => "other_version",
            ResetWhy::ScopeChanged => "scope_changed",
            ResetWhy::Expired => "expired",
            ResetWhy::Ahead => "ahead",
        }
    }
}

/// Where an answer starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// Everything up to the horizon; the client replaces what it holds.
    Reset(ResetWhy),
    /// Changes stamped at or after this time, up to the horizon.
    Since(DateTime<Utc>),
}

/// Decide where an answer starts from the cursor sent (if any), the
/// profile's reach now, and the horizon.
pub fn start_from(cursor: Option<&Decoded>, scope: &str, horizon: DateTime<Utc>) -> Start {
    let cursor = match cursor {
        None => return Start::Reset(ResetWhy::NoCursor),
        Some(Decoded::OtherVersion) => return Start::Reset(ResetWhy::OtherVersion),
        Some(Decoded::Current(c)) => c,
    };
    if cursor.scope != scope {
        Start::Reset(ResetWhy::ScopeChanged)
    } else if cursor.at > horizon {
        Start::Reset(ResetWhy::Ahead)
    } else if cursor.at < horizon - Duration::days(TOMBSTONE_DAYS) {
        Start::Reset(ResetWhy::Expired)
    } else {
        Start::Since(cursor.at)
    }
}

// -------------------------------------------------------------- tombstones

/// A deleted thing, as the feed names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, FromRow)]
pub struct DeletedDto {
    /// `book_progress` (`id` is the book's), `episode_progress` (the
    /// episode's), `bookmark`, `playlist`, `collection`, `show`,
    /// `episode` or `listening_session`.
    pub kind: String,
    pub id: Uuid,
    pub deleted_at: DateTime<Utc>,
}

/// The tombstones an answer carries: one per thing (its latest delete),
/// and none for a thing the same answer carries alive — it was deleted
/// and then made again (a book's progress, cleared and started anew), so
/// the live row is the newer word. `tombstones` come oldest first.
pub fn settle_tombstones(
    tombstones: Vec<DeletedDto>,
    live: &HashSet<(&str, Uuid)>,
) -> Vec<DeletedDto> {
    let mut seen = HashSet::new();
    let mut out: Vec<DeletedDto> = tombstones
        .into_iter()
        .rev()
        .filter(|t| !live.contains(&(t.kind.as_str(), t.id)))
        .filter(|t| seen.insert((t.kind.clone(), t.id)))
        .collect();
    out.reverse();
    out
}

/// Drop tombstones past [`TOMBSTONE_DAYS`], and those whose profile or
/// library is gone. Run by the server's 15-minute tick. Returns how many
/// went.
pub async fn prune_tombstones(pool: &parlour_db::PgPool) -> u64 {
    let done = sqlx::query(
        "DELETE FROM sync_tombstones t
         WHERE t.deleted_at < now() - make_interval(days => $1)
            OR (t.profile_id IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM profiles p WHERE p.id = t.profile_id))
            OR (t.library_id IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM libraries l WHERE l.id = t.library_id))",
    )
    .bind(TOMBSTONE_DAYS as i32)
    .execute(pool)
    .await;
    match done {
        Ok(d) => d.rows_affected(),
        Err(e) => {
            tracing::warn!(error = %e, "could not prune sync tombstones");
            0
        }
    }
}

// ----------------------------------------------------------------- entries

#[derive(Debug, Serialize, FromRow)]
struct BookProgressEntry {
    item_id: Uuid,
    library_id: Uuid,
    position_ms: i64,
    duration_ms: Option<i64>,
    finished: bool,
    finished_at: Option<DateTime<Utc>>,
    last_listened_at: Option<DateTime<Utc>>,
    hidden: bool,
    updated_at: DateTime<Utc>,
    client_updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, FromRow)]
struct EpisodeProgressEntry {
    episode_id: Uuid,
    podcast_id: Uuid,
    position_ms: i64,
    duration_ms: Option<i64>,
    finished: bool,
    finished_at: Option<DateTime<Utc>>,
    last_listened_at: Option<DateTime<Utc>>,
    hidden: bool,
    updated_at: DateTime<Utc>,
    client_updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, FromRow)]
struct BookmarkEntry {
    id: Uuid,
    item_id: Uuid,
    position_ms: i64,
    title: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PlaylistEntryRef {
    /// The entry's own id (what reorder and remove name).
    id: Uuid,
    /// `book`, `episode` or `track`.
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_id: Option<Uuid>,
    added_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct PlaylistEntry {
    id: Uuid,
    library_id: Uuid,
    name: String,
    description: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    /// Every entry the profile can reach, in order.
    items: sqlx::types::Json<Vec<PlaylistEntryRef>>,
}

#[derive(Debug, Serialize, FromRow)]
struct CollectionEntry {
    id: Uuid,
    library_id: Uuid,
    name: String,
    description: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    /// Its books, in order.
    item_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, FromRow)]
struct ShowEntry {
    id: Uuid,
    library_id: Uuid,
    title: String,
    sort_title: String,
    author: Option<String>,
    description: Option<String>,
    language: Option<String>,
    explicit: bool,
    podcast_type: Option<String>,
    genres: Vec<String>,
    podcast_guid: Option<Uuid>,
    medium: Option<String>,
    funding: DbJson<Vec<Funding>>,
    value: Option<DbJson<ValueBlock>>,
    #[serde(skip)]
    image_path: Option<String>,
    /// Parlour's cached copy (never the publisher's address), or `null`.
    #[sqlx(skip)]
    artwork_url: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct EpisodeEntry {
    id: Uuid,
    podcast_id: Uuid,
    library_id: Uuid,
    title: String,
    subtitle: Option<String>,
    description: Option<String>,
    published_at: Option<DateTime<Utc>>,
    season: Option<i32>,
    episode_number: Option<i32>,
    episode_type: Option<String>,
    /// The feed's length.
    duration_ms: Option<i64>,
    /// The length progress uses: the download's, else the feed's.
    length_ms: Option<i64>,
    downloaded: bool,
    downloaded_at: Option<DateTime<Utc>>,
    size_bytes: Option<i64>,
    /// The type the feed announces for its audio.
    enclosure_type: Option<String>,
    /// The episode's own block. `null`: the show's applies.
    value: Option<DbJson<ValueBlock>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct SessionEntry {
    id: Uuid,
    item_id: Option<Uuid>,
    episode_id: Option<Uuid>,
    podcast_id: Option<Uuid>,
    started_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    end_reason: Option<String>,
    start_position_ms: i64,
    position_ms: i64,
    duration_ms: Option<i64>,
    listened_ms: i64,
    client_name: Option<String>,
    client_version: Option<String>,
    device_name: Option<String>,
    /// CL3: when an app uploaded it after listening offline; null for a
    /// session the player reported live.
    uploaded_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct SyncDto {
    /// Send this back as `cursor` next time.
    cursor: String,
    /// The answer holds everything, not changes: replace what you hold.
    reset: bool,
    /// Why, when `reset`: `no_cursor`, `other_version`,
    /// `scope_changed`, `expired` or `ahead`.
    reset_reason: Option<&'static str>,
    /// The server time this answer is complete up to.
    as_of: DateTime<Utc>,
    book_progress: Vec<BookProgressEntry>,
    episode_progress: Vec<EpisodeProgressEntry>,
    bookmarks: Vec<BookmarkEntry>,
    playlists: Vec<PlaylistEntry>,
    collections: Vec<CollectionEntry>,
    shows: Vec<ShowEntry>,
    episodes: Vec<EpisodeEntry>,
    listening_sessions: Vec<SessionEntry>,
    /// What the profile paid to podcasts (D54). Never deleted.
    payments: Vec<crate::payments::PaymentDto>,
    /// The listening stats as `GET /api/v1/listening/stats?tz=` answers
    /// them, when a session changed (or on a reset); `null` otherwise.
    stats: Option<crate::listening::StatsDto>,
    /// Tombstones: what was deleted since the cursor. Empty on a reset.
    deleted: Vec<DeletedDto>,
}

// ------------------------------------------------------------------- SQL

// Each query: `$1` profile, `$2` the start (NULL on a reset), `$3` the
// horizon; rows stamped in [$2, $3). The reach rules are the
// per-resource endpoints' own.

const BOOK_PROGRESS_SQL: &str = "
    SELECT bp.item_id, i.library_id, bp.position_ms, bp.duration_ms, bp.finished,
           bp.finished_at, bp.last_listened_at, bp.hidden, bp.updated_at,
           bp.client_updated_at
    FROM book_progress bp
    JOIN media_items i ON i.id = bp.item_id AND i.kind = 'audiobook'
    JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
    WHERE bp.profile_id = $1
      AND ($2::timestamptz IS NULL OR bp.updated_at >= $2) AND bp.updated_at < $3
    ORDER BY bp.updated_at, bp.item_id";

const EPISODE_PROGRESS_SQL: &str = "
    SELECT bp.episode_id, e.podcast_id, bp.position_ms, bp.duration_ms, bp.finished,
           bp.finished_at, bp.last_listened_at, bp.hidden, bp.updated_at,
           bp.client_updated_at
    FROM book_progress bp
    JOIN podcast_episodes e ON e.id = bp.episode_id
    JOIN podcasts p ON p.id = e.podcast_id
    JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
    JOIN profiles pr ON pr.id = $1
    WHERE bp.profile_id = $1 AND (NOT p.explicit OR pr.allow_explicit)
      AND ($2::timestamptz IS NULL OR bp.updated_at >= $2) AND bp.updated_at < $3
    ORDER BY bp.updated_at, bp.episode_id";

const BOOKMARKS_SQL: &str = "
    SELECT b.id, b.item_id, b.position_ms, b.title, b.created_at, b.updated_at
    FROM bookmarks b
    JOIN media_items i ON i.id = b.item_id AND i.kind = 'audiobook'
    JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $1
    WHERE b.profile_id = $1
      AND ($2::timestamptz IS NULL OR b.updated_at >= $2) AND b.updated_at < $3
    ORDER BY b.updated_at, b.id";

const PLAYLISTS_SQL: &str = "
    SELECT pl.id, pl.library_id, pl.name, pl.description, pl.created_at, pl.updated_at,
           COALESCE((
               SELECT json_agg(json_build_object(
                          'id', pi.id,
                          'kind', CASE WHEN i.kind = 'track' THEN 'track'
                                       WHEN pi.item_id IS NOT NULL THEN 'book' ELSE 'episode' END,
                          'item_id', pi.item_id, 'episode_id', pi.episode_id,
                          'added_at', pi.added_at)
                      ORDER BY pi.position, pi.added_at, pi.id)
               FROM playlist_items pi
               LEFT JOIN media_items i ON i.id = pi.item_id
               LEFT JOIN podcast_episodes e ON e.id = pi.episode_id
               LEFT JOIN podcasts p ON p.id = e.podcast_id
               WHERE pi.playlist_id = pl.id
                 AND (((i.kind = 'audiobook'
                        OR (i.kind = 'track' AND i.available
                            AND EXISTS (SELECT 1 FROM media_files f
                                        WHERE f.item_id = i.id AND f.available)))
                       AND EXISTS (SELECT 1 FROM library_access a2
                                   WHERE a2.library_id = i.library_id AND a2.profile_id = $1))
                      OR (e.id IS NOT NULL AND (NOT p.explicit OR pr.allow_explicit)
                          AND EXISTS (SELECT 1 FROM library_access a2
                                      WHERE a2.library_id = p.library_id
                                        AND a2.profile_id = $1)))
           ), '[]'::json) AS items
    FROM playlists pl
    JOIN library_access a ON a.library_id = pl.library_id AND a.profile_id = $1
    JOIN profiles pr ON pr.id = $1
    WHERE pl.profile_id = $1
      AND ($2::timestamptz IS NULL OR pl.updated_at >= $2) AND pl.updated_at < $3
    ORDER BY pl.updated_at, pl.id";

const COLLECTIONS_SQL: &str = "
    SELECT c.id, c.library_id, c.name, c.description, c.created_at, c.updated_at,
           COALESCE((SELECT array_agg(ci.item_id ORDER BY ci.position)
                     FROM collection_items ci
                     JOIN media_items i ON i.id = ci.item_id AND i.kind = 'audiobook'
                     WHERE ci.collection_id = c.id), '{}') AS item_ids
    FROM collections c
    JOIN library_access a ON a.library_id = c.library_id AND a.profile_id = $1
    WHERE ($2::timestamptz IS NULL OR c.updated_at >= $2) AND c.updated_at < $3
    ORDER BY c.updated_at, c.id";

const SHOWS_SQL: &str = "
    SELECT p.id, p.library_id, p.title, p.sort_title, p.author, p.description, p.language,
           p.explicit, p.podcast_type, p.genres, p.podcast_guid, p.medium, p.funding,
           p.value_block AS value, p.image_path, p.created_at, p.updated_at
    FROM podcasts p
    JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
    JOIN profiles pr ON pr.id = $1
    WHERE (NOT p.explicit OR pr.allow_explicit)
      AND ($2::timestamptz IS NULL OR p.updated_at >= $2) AND p.updated_at < $3
    ORDER BY p.updated_at, p.id";

const EPISODES_SQL: &str = "
    SELECT e.id, e.podcast_id, p.library_id, e.title, e.subtitle, e.description,
           e.published_at, e.season, e.episode_number, e.episode_type, e.duration_ms,
           CASE WHEN COALESCE(e.file_duration_ms, e.duration_ms) > 0
                THEN COALESCE(e.file_duration_ms, e.duration_ms) END AS length_ms,
           e.file_path IS NOT NULL AS downloaded, e.downloaded_at,
           COALESCE(e.file_size_bytes, e.enclosure_length) AS size_bytes,
           e.enclosure_type, e.value_block AS value, e.created_at, e.updated_at
    FROM podcast_episodes e
    JOIN podcasts p ON p.id = e.podcast_id
    JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
    JOIN profiles pr ON pr.id = $1
    WHERE (NOT p.explicit OR pr.allow_explicit)
      AND ($2::timestamptz IS NULL OR e.updated_at >= $2) AND e.updated_at < $3
    ORDER BY e.updated_at, e.id";

const SESSIONS_SQL: &str = "
    SELECT s.id, s.item_id, s.episode_id, e.podcast_id, s.started_at, s.last_seen_at,
           s.ended_at, s.end_reason, s.start_position_ms, s.position_ms, s.duration_ms,
           s.listened_ms, s.client_name, s.client_version, s.device_name, s.uploaded_at,
           s.updated_at
    FROM listening_sessions s
    JOIN profiles pr ON pr.id = s.profile_id
    LEFT JOIN media_items i ON i.id = s.item_id
    LEFT JOIN podcast_episodes e ON e.id = s.episode_id
    LEFT JOIN podcasts pc ON pc.id = e.podcast_id
    JOIN library_access a ON a.library_id = COALESCE(i.library_id, pc.library_id)
                         AND a.profile_id = $1
    WHERE s.profile_id = $1 AND (pc.id IS NULL OR NOT pc.explicit OR pr.allow_explicit)
      AND ($2::timestamptz IS NULL OR s.updated_at >= $2) AND s.updated_at < $3
    ORDER BY s.updated_at, s.id";

/// The profile's own history: kept whole, also for a show out of reach.
const PAYMENTS_SQL: &str = "
    SELECT v.id, v.podcast_id, v.episode_id, v.show_title, v.episode_title, v.action,
           v.sats, v.paid, v.failed, v.unconfirmed, v.message, v.sent_at, v.updated_at
    FROM value_payments v
    WHERE v.profile_id = $1
      AND ($2::timestamptz IS NULL OR v.updated_at >= $2) AND v.updated_at < $3
    ORDER BY v.updated_at, v.id";

/// A profile's own tombstones, and those of the libraries it can reach
/// (an explicit show's only with D41's flag on).
const TOMBSTONES_SQL: &str = "
    SELECT t.kind, t.entity_id AS id, t.deleted_at
    FROM sync_tombstones t
    JOIN profiles pr ON pr.id = $1
    WHERE t.deleted_at >= $2 AND t.deleted_at < $3
      AND (t.profile_id = $1
           OR (t.library_id IS NOT NULL
               AND EXISTS (SELECT 1 FROM library_access a
                           WHERE a.library_id = t.library_id AND a.profile_id = $1)
               AND (NOT t.explicit OR pr.allow_explicit)))
    ORDER BY t.deleted_at, t.id";

/// The horizon: [`SETTLE_MS`] before now, or the start of the oldest
/// transaction still open on this database, whichever is earlier. Every
/// row is stamped with its transaction's start (`now()`), so nothing can
/// still commit with a stamp before the horizon. Background workers
/// (autovacuum) write no carried rows and are not waited for.
const HORIZON_SQL: &str = "
    SELECT LEAST(now() - make_interval(secs => $1),
                 COALESCE((SELECT min(xact_start) FROM pg_stat_activity
                           WHERE datname = current_database()
                             AND backend_type = 'client backend'
                             AND pid <> pg_backend_pid()
                             AND xact_start IS NOT NULL),
                          'infinity'::timestamptz))";

const SCOPE_SQL: &str = "
    SELECT COALESCE((SELECT array_agg(a.library_id)
                     FROM library_access a JOIN libraries l ON l.id = a.library_id
                     WHERE a.profile_id = $1 AND l.kind IN ('audiobooks', 'podcasts')),
                    '{}') AS libraries,
           COALESCE((SELECT array_agg(p.id)
                     FROM podcasts p
                     JOIN library_access a ON a.library_id = p.library_id AND a.profile_id = $1
                     JOIN profiles pr ON pr.id = $1
                     WHERE p.explicit AND NOT pr.allow_explicit), '{}') AS hidden";

// ----------------------------------------------------------------- handler

#[derive(Deserialize)]
struct SyncQuery {
    cursor: Option<String>,
    /// The time zone the stats' days are counted in (UTC by default).
    tz: Option<String>,
}

async fn fetch<T>(
    app: &AppState,
    sql: &'static str,
    profile_id: Uuid,
    since: Option<DateTime<Utc>>,
    horizon: DateTime<Utc>,
) -> Result<Vec<T>, AppError>
where
    T: for<'r> FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
{
    sqlx::query_as::<_, T>(sql)
        .bind(profile_id)
        .bind(since)
        .bind(horizon)
        .fetch_all(&app.pool)
        .await
        .map_err(AppError::from)
}

async fn sync(
    State(app): State<AppState>,
    user: AuthUser,
    Query(q): Query<SyncQuery>,
) -> Result<Json<SyncDto>, AppError> {
    let profile_id = active_profile(&user)?;
    let decoded = match q.cursor.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        None => None,
        Some(raw) => Some(Cursor::decode(raw).map_err(|_| {
            AppError::BadRequest("cursor not recognised; sync without one to get everything".into())
        })?),
    };
    let tz = crate::listening::known_time_zone(&app, q.tz.as_deref()).await?;

    // The horizon first, then the reach, then the rows: a grant changing
    // midway shows as a scope change on the next call.
    let (horizon,): (DateTime<Utc>,) = sqlx::query_as(HORIZON_SQL)
        .bind(SETTLE_MS as f64 / 1000.0)
        .fetch_one(&app.pool)
        .await
        .map_err(AppError::from)?;
    let (libraries, hidden): (Vec<Uuid>, Vec<Uuid>) = sqlx::query_as(SCOPE_SQL)
        .bind(profile_id)
        .fetch_one(&app.pool)
        .await
        .map_err(AppError::from)?;
    let scope = scope_key(profile_id, &libraries, &hidden);
    let start = start_from(decoded.as_ref(), &scope, horizon);
    let since = match start {
        Start::Reset(_) => None,
        Start::Since(t) => Some(t),
    };

    let book_progress: Vec<BookProgressEntry> =
        fetch(&app, BOOK_PROGRESS_SQL, profile_id, since, horizon).await?;
    let episode_progress: Vec<EpisodeProgressEntry> =
        fetch(&app, EPISODE_PROGRESS_SQL, profile_id, since, horizon).await?;
    let bookmarks: Vec<BookmarkEntry> =
        fetch(&app, BOOKMARKS_SQL, profile_id, since, horizon).await?;
    let playlists: Vec<PlaylistEntry> =
        fetch(&app, PLAYLISTS_SQL, profile_id, since, horizon).await?;
    let collections: Vec<CollectionEntry> =
        fetch(&app, COLLECTIONS_SQL, profile_id, since, horizon).await?;
    let mut shows: Vec<ShowEntry> = fetch(&app, SHOWS_SQL, profile_id, since, horizon).await?;
    for show in &mut shows {
        show.artwork_url =
            parlour_catalog::podcast_artwork::artwork_route(show.id, show.image_path.as_deref());
    }
    let episodes: Vec<EpisodeEntry> = fetch(&app, EPISODES_SQL, profile_id, since, horizon).await?;
    let listening_sessions: Vec<SessionEntry> =
        fetch(&app, SESSIONS_SQL, profile_id, since, horizon).await?;
    let payments = fetch(&app, PAYMENTS_SQL, profile_id, since, horizon).await?;

    let deleted = match since {
        None => Vec::new(),
        Some(since) => {
            let tombstones: Vec<DeletedDto> =
                fetch(&app, TOMBSTONES_SQL, profile_id, Some(since), horizon).await?;
            let mut live: HashSet<(&str, Uuid)> = HashSet::new();
            live.extend(book_progress.iter().map(|r| ("book_progress", r.item_id)));
            live.extend(
                episode_progress
                    .iter()
                    .map(|r| ("episode_progress", r.episode_id)),
            );
            live.extend(bookmarks.iter().map(|r| ("bookmark", r.id)));
            live.extend(playlists.iter().map(|r| ("playlist", r.id)));
            live.extend(collections.iter().map(|r| ("collection", r.id)));
            live.extend(shows.iter().map(|r| ("show", r.id)));
            live.extend(episodes.iter().map(|r| ("episode", r.id)));
            live.extend(
                listening_sessions
                    .iter()
                    .map(|r| ("listening_session", r.id)),
            );
            settle_tombstones(tombstones, &live)
        }
    };

    let sessions_changed = since.is_none()
        || !listening_sessions.is_empty()
        || deleted.iter().any(|d| d.kind == "listening_session");
    let stats = if sessions_changed {
        Some(crate::listening::stats_for(&app, profile_id, Some(&tz)).await?)
    } else {
        None
    };

    let reset_reason = match start {
        Start::Reset(why) => Some(why.as_str()),
        Start::Since(_) => None,
    };
    Ok(Json(SyncDto {
        cursor: Cursor { at: horizon, scope }.encode(),
        reset: reset_reason.is_some(),
        reset_reason,
        as_of: horizon,
        book_progress,
        episode_progress,
        bookmarks,
        playlists,
        collections,
        shows,
        episodes,
        listening_sessions,
        payments,
        stats,
        deleted,
    }))
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/sync", get(sync))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn cursor(t: &str, scope: &str) -> Cursor {
        Cursor {
            at: at(t),
            scope: scope.to_string(),
        }
    }

    #[test]
    fn cursors_round_trip_to_the_microsecond() {
        let c = cursor("2026-11-29T10:11:12.345678Z", "0123456789abcdef");
        let raw = c.encode();
        assert!(
            raw.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "URL-safe without escaping: {raw}"
        );
        assert_eq!(Cursor::decode(&raw), Ok(Decoded::Current(c.clone())));
        assert_eq!(
            Cursor::decode(&format!("  {raw}\n")),
            Ok(Decoded::Current(c))
        );
        // Before 1970 still encodes (a negative count).
        let old = Cursor {
            at: Utc.with_ymd_and_hms(1969, 7, 20, 20, 17, 0).unwrap(),
            scope: "ffffffffffffffff".into(),
        };
        assert_eq!(Cursor::decode(&old.encode()), Ok(Decoded::Current(old)));
    }

    #[test]
    fn garbage_is_not_a_cursor() {
        let b64 = |s: &str| URL_SAFE_NO_PAD.encode(s);
        for raw in [
            "".to_string(),
            "not base64 at all!".to_string(),
            b64("hello"),
            b64("1"),
            b64("1.123"),
            b64("1.abc.0123456789abcdef"),
            b64("1.123.0123456789ABCDEF"), // upper-case scope
            b64("1.123.0123456789abcde"),  // short scope
            b64("1.123.0123456789abcdef0"),
            b64("x.123.0123456789abcdef"),
            b64(".123.0123456789abcdef"),
            b64(&format!("1.{}.0123456789abcdef", i64::MAX)),
        ] {
            assert_eq!(Cursor::decode(&raw), Err(BadCursor), "{raw}");
        }
        // Invalid UTF-8 inside valid base64.
        assert_eq!(
            Cursor::decode(&URL_SAFE_NO_PAD.encode([0xff, 0xfe, b'.'])),
            Err(BadCursor)
        );
    }

    #[test]
    fn another_version_is_a_cursor_to_reset() {
        let raw = URL_SAFE_NO_PAD.encode("2.whatever.it.holds");
        assert_eq!(Cursor::decode(&raw), Ok(Decoded::OtherVersion));
    }

    #[test]
    fn the_scope_key_is_the_reach_not_its_order() {
        let p = Uuid::from_u128(1);
        let (a, b, s) = (Uuid::from_u128(2), Uuid::from_u128(3), Uuid::from_u128(4));
        let key = scope_key(p, &[a, b], &[]);
        assert!(well_formed_scope(&key), "{key}");
        assert_eq!(key, scope_key(p, &[b, a, b], &[]));
        assert_ne!(key, scope_key(p, &[a], &[]), "a grant lost");
        assert_ne!(key, scope_key(p, &[a, b], &[s]), "an explicit show hidden");
        assert_ne!(
            key,
            scope_key(Uuid::from_u128(9), &[a, b], &[]),
            "another profile"
        );
        // A library id is never mistaken for a hidden show's.
        assert_ne!(scope_key(p, &[a], &[]), scope_key(p, &[], &[a]));
    }

    #[test]
    fn where_an_answer_starts() {
        let horizon = at("2026-11-29T12:00:00Z");
        let scope = "0123456789abcdef";
        assert_eq!(
            start_from(None, scope, horizon),
            Start::Reset(ResetWhy::NoCursor)
        );
        assert_eq!(
            start_from(Some(&Decoded::OtherVersion), scope, horizon),
            Start::Reset(ResetWhy::OtherVersion)
        );
        // A week offline: changes since then.
        let week = cursor("2026-11-22T12:00:00Z", scope);
        assert_eq!(
            start_from(Some(&Decoded::Current(week.clone())), scope, horizon),
            Start::Since(week.at)
        );
        // The cursor just handed out: nothing yet, but no reset.
        let now = cursor("2026-11-29T12:00:00Z", scope);
        assert_eq!(
            start_from(Some(&Decoded::Current(now)), scope, horizon),
            Start::Since(horizon)
        );
        // The reach changed.
        let other = cursor("2026-11-28T12:00:00Z", "fedcba9876543210");
        assert_eq!(
            start_from(Some(&Decoded::Current(other)), scope, horizon),
            Start::Reset(ResetWhy::ScopeChanged)
        );
        // Ahead of the server: restored or moved database, clock back.
        let ahead = cursor("2026-11-29T12:00:00.000001Z", scope);
        assert_eq!(
            start_from(Some(&Decoded::Current(ahead)), scope, horizon),
            Start::Reset(ResetWhy::Ahead)
        );
        // Exactly as old as the tombstones kept still works; older doesn't.
        let edge = Cursor {
            at: horizon - Duration::days(TOMBSTONE_DAYS),
            scope: scope.into(),
        };
        assert_eq!(
            start_from(Some(&Decoded::Current(edge.clone())), scope, horizon),
            Start::Since(edge.at)
        );
        let expired = Cursor {
            at: edge.at - Duration::microseconds(1),
            scope: scope.into(),
        };
        assert_eq!(
            start_from(Some(&Decoded::Current(expired)), scope, horizon),
            Start::Reset(ResetWhy::Expired)
        );
    }

    fn gone(kind: &str, id: u128, t: &str) -> DeletedDto {
        DeletedDto {
            kind: kind.into(),
            id: Uuid::from_u128(id),
            deleted_at: at(t),
        }
    }

    #[test]
    fn tombstones_settle_against_the_live_rows() {
        let tombstones = vec![
            gone("bookmark", 1, "2026-11-29T10:00:00Z"),
            gone("book_progress", 2, "2026-11-29T10:01:00Z"),
            gone("episode_progress", 3, "2026-11-29T10:02:00Z"),
            gone("episode_progress", 3, "2026-11-29T10:03:00Z"),
            gone("playlist", 4, "2026-11-29T10:04:00Z"),
        ];
        // Book 2's progress was cleared and then started again: alive.
        // The same id under another kind is another thing.
        let live: HashSet<(&str, Uuid)> = [
            ("book_progress", Uuid::from_u128(2)),
            ("bookmark", Uuid::from_u128(4)),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            settle_tombstones(tombstones, &live),
            vec![
                gone("bookmark", 1, "2026-11-29T10:00:00Z"),
                // One per thing: its latest delete.
                gone("episode_progress", 3, "2026-11-29T10:03:00Z"),
                gone("playlist", 4, "2026-11-29T10:04:00Z"),
            ]
        );
        assert!(settle_tombstones(Vec::new(), &live).is_empty());
    }
}

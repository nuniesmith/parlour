//! Metadata API + job runners (Milestone 1.4, MD1–MD4).
//!
//! Settings come from the server config: TMDB key
//! (`PARLOUR_TMDB_API_KEY` or `TMDB_API_KEY`), optional TVDB key
//! (MD5), provider base overrides for tests, and the artwork
//! cache directory. Without any key, the metadata endpoints
//! answer 503 — everything else keeps working.
//!
//! Admin surface (MD4):
//! - `POST /admin/libraries/{id}/metadata` — match a library (job)
//! - `POST /admin/items/{id}/metadata/fetch` — re-match one item (job)
//! - `GET  /admin/metadata/review-queue` — needs_review items +
//!   their stored candidates
//! - `GET  /admin/metadata/search` — live provider search for the
//!   fix-match flow
//! - `POST /admin/items/{id}/metadata/apply` — apply a chosen
//!   provider record (manual fix; it wins over the item's sidecars)
//! - `POST /admin/libraries/{id}/artwork` — cache a library's
//!   artwork (job)
//! - `POST /admin/items/{id}/artwork` — cache artwork (job)
//!
//! Users: `GET /items/{id}/artwork/{kind}` serves the cached file, or
//! with `?v=w300`, `w780` or `w1280` one no wider than that (D166).
//!
//! Audiobooks (AB6, D30) don't use TMDB/TVDB: matching a library of
//! books (the same `POST /admin/libraries/{id}/metadata`) runs a
//! **quick match** against Google Books that only fills gaps, and
//! needs no key. One book is matched by hand with the endpoints in
//! `book_match`.
//!
//! Sidecars (XFER4): after a match, the job (and a manual fix)
//! rewrites the item's `*.parlour.json` files when its library has
//! `write_sidecars` on; with it off nothing touches the media.
//! Where it is on, the artwork step also copies a matched item's
//! poster / backdrop beside its media (XFER5), and the sidecar step
//! writes a `.nfo` beside each `.parlour.json` (XFER6).

use std::path::PathBuf;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use parlour_catalog::artwork;
use parlour_metadata::{AnyProvider, MediaKind, MetadataProvider, ProviderError};

use crate::auth::{AdminUser, AuthUser};
use crate::config::Config;
use crate::error::AppError;
use crate::http::AppState;

#[derive(Debug, Clone)]
pub struct MetadataSettings {
    pub tmdb_api_key: Option<String>,
    pub tvdb_api_key: Option<String>,
    pub tmdb_base: Option<String>,
    pub tvdb_base: Option<String>,
    /// AB6: Google Books key (optional) and the book providers' base
    /// URLs (tests point these at a stub).
    pub google_books_api_key: Option<String>,
    pub google_books_base: Option<String>,
    pub open_library_base: Option<String>,
    pub open_library_covers_base: Option<String>,
    /// AB6: the wait between books in a library-wide quick match, to
    /// stay inside the providers' anonymous rate limits.
    pub quick_match_pace: std::time::Duration,
    pub artwork_dir: PathBuf,
    /// Fetches the pictures. It refuses a private address; tests put in one
    /// that takes their stub's.
    pub picture_http: reqwest::Client,
}

impl Default for MetadataSettings {
    fn default() -> Self {
        Self {
            tmdb_api_key: None,
            tvdb_api_key: None,
            tmdb_base: None,
            tvdb_base: None,
            google_books_api_key: None,
            google_books_base: None,
            open_library_base: None,
            open_library_covers_base: None,
            quick_match_pace: std::time::Duration::from_secs(1),
            artwork_dir: PathBuf::from("artwork"),
            picture_http: artwork::http_client(),
        }
    }
}

impl MetadataSettings {
    pub fn from_config(config: &Config) -> Self {
        Self {
            tmdb_api_key: config.tmdb_api_key.clone(),
            tvdb_api_key: config.tvdb_api_key.clone(),
            tmdb_base: config.tmdb_base.clone(),
            tvdb_base: config.tvdb_base.clone(),
            google_books_api_key: config.google_books_api_key.clone(),
            google_books_base: config.google_books_base.clone(),
            open_library_base: config.open_library_base.clone(),
            open_library_covers_base: config.open_library_covers_base.clone(),
            artwork_dir: config.artwork_dir.clone(),
            ..Self::default()
        }
    }

    /// A book provider by name (AB6): `google` (the default) or
    /// `openlibrary`. Neither needs a key, so both are always there.
    pub fn book_provider(&self, name: &str) -> Option<parlour_metadata::books::BookProvider> {
        use parlour_metadata::books::{BookProvider, GoogleBooksClient, OpenLibraryClient};
        match name {
            "google" => Some(BookProvider::Google(GoogleBooksClient::new(
                self.google_books_api_key.clone(),
                self.google_books_base.as_deref(),
            ))),
            "openlibrary" => Some(BookProvider::OpenLibrary(OpenLibraryClient::new(
                self.open_library_base.as_deref(),
                self.open_library_covers_base.as_deref(),
            ))),
            _ => None,
        }
    }

    pub fn tmdb(&self) -> Option<parlour_metadata::tmdb::TmdbClient> {
        self.tmdb_api_key.as_ref().map(|key| match &self.tmdb_base {
            Some(base) => parlour_metadata::tmdb::TmdbClient::with_base(key.clone(), base),
            None => parlour_metadata::tmdb::TmdbClient::new(key.clone()),
        })
    }

    pub fn tvdb(&self) -> Option<parlour_metadata::tvdb::TvdbClient> {
        self.tvdb_api_key.as_ref().map(|key| match &self.tvdb_base {
            Some(base) => parlour_metadata::tvdb::TvdbClient::with_base(key.clone(), base),
            None => parlour_metadata::tvdb::TvdbClient::new(key.clone()),
        })
    }

    /// The active provider: TMDB when keyed, else TVDB.
    pub fn provider(&self) -> Option<AnyProvider> {
        if let Some(t) = self.tmdb() {
            return Some(AnyProvider::Tmdb(t));
        }
        self.tvdb().map(AnyProvider::Tvdb)
    }

    /// A named provider (for manual apply against a specific one).
    pub fn provider_named(&self, name: &str) -> Option<AnyProvider> {
        match name {
            "tmdb" => self.tmdb().map(AnyProvider::Tmdb),
            "tvdb" => self.tvdb().map(AnyProvider::Tvdb),
            _ => None,
        }
    }
}

fn parse_id(id: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(id).map_err(|_| AppError::NotFound("no such item".into()))
}

/// What a metadata route says when no provider key is set.
pub const NO_PROVIDER: &str = "No metadata provider is configured. Set TMDB_API_KEY \
     (or PARLOUR_TVDB_API_KEY) in the server's environment and restart Parlour; \
     every scan then matches what it finds.";

fn provider_or_503(state: &AppState) -> Result<AnyProvider, AppError> {
    state
        .metadata
        .provider()
        // A 503 that says what to do (sullivan finding C); it was a
        // 500 whose message the error mapping hid.
        .ok_or_else(|| AppError::Unavailable(NO_PROVIDER.into()))
}

/// What an admin's search or choice says when the provider fails.
fn no_answer(provider: &AnyProvider, e: &ProviderError) -> AppError {
    let name = provider.name().to_uppercase();
    tracing::warn!(provider = name, error = %e, "the metadata provider failed");
    AppError::Upstream(match e {
        ProviderError::Status(status) => format!("{name} refused that (HTTP {status})."),
        _ => format!("{name} didn't answer. Try again in a minute."),
    })
}

// ---------------------------------------------------------------- job runners

pub async fn run_metadata_job_claimed(
    pool: parlour_db::PgPool,
    job: parlour_jobs::Job,
    settings: &MetadataSettings,
) {
    // AB6: a library-wide quick match of an audiobooks library.
    if let Some(name) = job.payload.get("quick_match").and_then(|v| v.as_str()) {
        let result = match (job.library_id, settings.book_provider(name)) {
            (Some(library_id), Some(provider)) => parlour_catalog::book_sync::quick_match_library(
                &pool,
                &provider,
                &settings.picture_http,
                &settings.artwork_dir,
                library_id,
                Some(job.id),
                settings.quick_match_pace,
            )
            .await
            .map_err(|e| e.to_string()),
            (None, _) => Err("quick match without a library".to_string()),
            (_, None) => Err(format!("no book provider named {name}")),
        };
        match result {
            Ok(summary) => {
                let _ = parlour_jobs::set_result(&pool, job.id, summary).await;
                let _ = parlour_jobs::complete(&pool, job.id).await;
            }
            Err(e) => {
                let _ = parlour_jobs::fail(&pool, job.id, &e).await;
            }
        }
        return;
    }
    let Some(provider) = settings.provider() else {
        let _ = parlour_jobs::fail(&pool, job.id, "no metadata provider is configured").await;
        return;
    };
    let item_id = job
        .payload
        .get("item_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let result = if let Some(item_id) = item_id {
        match parlour_catalog::match_item(&pool, &provider, item_id).await {
            Ok(o) => {
                // XFER4: rewrite the item's sidecars where its library
                // opted in (nothing happens otherwise).
                let written = parlour_catalog::write_item_sidecars(&pool, item_id)
                    .await
                    .unwrap_or_else(|e| parlour_catalog::SidecarWriteReport {
                        errors: vec![e.to_string()],
                        ..Default::default()
                    });
                for e in &written.errors {
                    let _ = parlour_jobs::add_error(&pool, job.id, None, e).await;
                }
                Ok(serde_json::json!({
                    "item": o,
                    "sidecars_written": written.written,
                    "nfos_written": written.nfos_written,
                    "nfos_left_alone": written.nfos_left_alone,
                }))
            }
            Err(e) => Err(e.to_string()),
        }
    } else if let Some(library_id) = job.library_id {
        // Sullivan finding C: the match a scan queues takes only what
        // no match has looked at yet.
        if job.payload["only_new"].as_bool() == Some(true) {
            parlour_catalog::match_new_in_library(&pool, &provider, library_id, Some(job.id))
                .await
                .map_err(|e| e.to_string())
        } else {
            parlour_catalog::match_library(&pool, &provider, library_id, Some(job.id))
                .await
                .map_err(|e| e.to_string())
        }
    } else {
        Err("metadata job without a library or item".to_string())
    };
    match result {
        Ok(summary) => {
            let _ = parlour_jobs::set_result(&pool, job.id, summary).await;
            let _ = parlour_jobs::complete(&pool, job.id).await;
        }
        Err(e) => {
            let _ = parlour_jobs::fail(&pool, job.id, &e).await;
        }
    }
    if let Some(library_id) = job.library_id {
        let why = serde_json::json!({ "trigger": "match", "match_job_id": job.id });
        queue_wanted_artwork(&pool, library_id, why).await;
    }
}

/// Queue the library's artwork while a match has named pictures that aren't
/// here yet. One that was refused is asked for again after every scan
/// (R25-42).
async fn queue_wanted_artwork(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
    payload: serde_json::Value,
) {
    let wanted: Result<bool, _> = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM images p JOIN media_items i ON i.id = p.item_id
                        WHERE i.library_id = $1 AND p.path LIKE 'pending:%')",
    )
    .bind(library_id)
    .fetch_one(pool)
    .await;
    if matches!(wanted, Ok(true)) {
        let kind = parlour_jobs::JobKind::DownloadArtwork;
        queue_once(pool, kind, library_id, payload).await;
    }
}

/// Queue a job of this kind for the library unless one is already
/// waiting.
async fn queue_once(
    pool: &parlour_db::PgPool,
    kind: parlour_jobs::JobKind,
    library_id: Uuid,
    payload: serde_json::Value,
) {
    let waiting: Result<(bool,), _> = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = $1 AND library_id = $2
                        AND status = 'queued')",
    )
    .bind(kind.as_str())
    .bind(library_id)
    .fetch_one(pool)
    .await;
    if matches!(waiting, Ok((true,))) {
        return;
    }
    if let Err(e) = parlour_jobs::enqueue(pool, kind, Some(library_id), payload).await {
        tracing::warn!(%library_id, error = %e, "could not queue a follow-up job");
    }
}

/// Sullivan finding C: after a scan of a movies or shows library, queue
/// a match of what it brought — when a provider is configured and some
/// top-level item has never been looked at (or a matched series has a
/// new episode). Before, matching only ever ran when an admin pressed
/// "Match metadata", so a fresh library stayed `unmatched` with letter
/// tiles. With no provider configured nothing is queued: the library
/// page says so (the metadata endpoints answer 503). With nothing to match,
/// the pictures still wanted are fetched.
pub async fn queue_match_after_scan(
    pool: &parlour_db::PgPool,
    settings: &MetadataSettings,
    library_id: Uuid,
    scan_job: Uuid,
) {
    if settings.provider().is_none() {
        return;
    }
    let kind: Option<(String,)> = sqlx::query_as("SELECT kind FROM libraries WHERE id = $1")
        .bind(library_id)
        .fetch_optional(pool)
        .await
        .unwrap_or(None);
    if !matches!(kind, Some((ref k,)) if k == "movies" || k == "shows") {
        return;
    }
    match parlour_catalog::new_items_to_match(pool, library_id).await {
        Ok(items) if !items.is_empty() => {}
        Ok(_) => {
            let why = serde_json::json!({ "trigger": "scan", "scan_job_id": scan_job });
            return queue_wanted_artwork(pool, library_id, why).await;
        }
        Err(e) => {
            tracing::warn!(%library_id, error = %e, "could not look for items to match");
            return;
        }
    }
    queue_once(
        pool,
        parlour_jobs::JobKind::FetchMetadata,
        library_id,
        serde_json::json!({ "trigger": "scan", "scan_job_id": scan_job, "only_new": true }),
    )
    .await;
}

pub async fn run_artwork_job_claimed(
    pool: parlour_db::PgPool,
    job: parlour_jobs::Job,
    settings: &MetadataSettings,
) {
    let http = &settings.picture_http;
    let item_id = job
        .payload
        .get("item_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let result = if let Some(item_id) = item_id {
        match parlour_catalog::download_item_artwork(&pool, http, &settings.artwork_dir, item_id)
            .await
        {
            Ok(r) => {
                // Failed downloads and copies (a read-only media
                // mount, say) are listed on the job; the job still
                // succeeds (XFER5).
                for e in &r.errors {
                    let _ = parlour_jobs::add_error(&pool, job.id, None, e).await;
                }
                Ok(serde_json::to_value(r).unwrap_or(serde_json::Value::Null))
            }
            Err(e) => Err(e.to_string()),
        }
    } else if let Some(library_id) = job.library_id {
        parlour_catalog::download_library_artwork(
            &pool,
            http,
            &settings.artwork_dir,
            library_id,
            Some(job.id),
        )
        .await
        .map_err(|e| e.to_string())
    } else {
        Err("artwork job without a library or item".to_string())
    };
    match result {
        Ok(summary) => {
            let _ = parlour_jobs::set_result(&pool, job.id, summary).await;
            let _ = parlour_jobs::complete(&pool, job.id).await;
        }
        Err(e) => {
            let _ = parlour_jobs::fail(&pool, job.id, &e).await;
        }
    }
}

/// Enqueue + immediately spawn a runner for a job (the background
/// worker is the backstop if the process dies in between).
async fn enqueue_and_spawn(
    state: &AppState,
    kind: parlour_jobs::JobKind,
    library_id: Option<Uuid>,
    payload: serde_json::Value,
) -> Result<parlour_jobs::Job, AppError> {
    let job_id = parlour_jobs::enqueue(&state.pool, kind, library_id, payload)
        .await
        .map_err(AppError::from)?;
    let pool = state.pool.clone();
    let settings = state.metadata.clone();
    tokio::spawn(async move {
        if parlour_jobs::claim_by_id(&pool, job_id)
            .await
            .unwrap_or(false)
        {
            if let Ok(Some(job)) = parlour_jobs::get(&pool, job_id).await {
                match kind {
                    parlour_jobs::JobKind::FetchMetadata => {
                        run_metadata_job_claimed(pool, job, &settings).await
                    }
                    parlour_jobs::JobKind::DownloadArtwork => {
                        run_artwork_job_claimed(pool, job, &settings).await
                    }
                    _ => {}
                }
            }
        }
    });
    parlour_jobs::get(&state.pool, job_id)
        .await
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::Internal("job vanished".into()))
}

async fn library_of_item(state: &AppState, item_id: Uuid) -> Result<Uuid, AppError> {
    let row: Option<(Uuid,)> = sqlx::query_as("SELECT library_id FROM media_items WHERE id = $1")
        .bind(item_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(AppError::from)?;
    row.map(|(l,)| l)
        .ok_or_else(|| AppError::NotFound("no such item".into()))
}

// ---------------------------------------------------------------- endpoints

async fn match_library_endpoint(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let library_id = parse_id(&id)?;
    let kind: Option<(String,)> = sqlx::query_as("SELECT kind FROM libraries WHERE id = $1")
        .bind(library_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(AppError::from)?;
    let Some((kind,)) = kind else {
        return Err(AppError::NotFound("no such library".into()));
    };
    if kind == "audiobooks" {
        // AB6: quick match, Google Books (D30's default), gaps only.
        let job = enqueue_and_spawn(
            &state,
            parlour_jobs::JobKind::FetchMetadata,
            Some(library_id),
            serde_json::json!({ "trigger": "manual", "quick_match": "google" }),
        )
        .await?;
        return Ok((StatusCode::ACCEPTED, Json(job)));
    }
    let _ = provider_or_503(&state)?;
    let job = enqueue_and_spawn(
        &state,
        parlour_jobs::JobKind::FetchMetadata,
        Some(library_id),
        serde_json::json!({ "trigger": "manual" }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

async fn match_item_endpoint(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let item_id = parse_id(&id)?;
    let kind: Option<(String,)> = sqlx::query_as("SELECT kind FROM media_items WHERE id = $1")
        .bind(item_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(AppError::from)?;
    if matches!(kind, Some((ref k,)) if k == "audiobook") {
        return Err(AppError::BadRequest(
            "a book is matched by hand: GET /api/v1/admin/audiobooks/{id}/match/search, then POST /api/v1/admin/audiobooks/{id}/match"
                .into(),
        ));
    }
    let _ = provider_or_503(&state)?;
    let library_id = library_of_item(&state, item_id).await?;
    let job = enqueue_and_spawn(
        &state,
        parlour_jobs::JobKind::FetchMetadata,
        Some(library_id),
        serde_json::json!({ "trigger": "manual", "item_id": item_id }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

/// Cache a whole library's artwork (and, where the library writes
/// sidecars, copy each matched item's poster / backdrop beside its
/// media — XFER5).
async fn artwork_library_endpoint(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let library_id = parse_id(&id)?;
    let exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM libraries WHERE id = $1")
        .bind(library_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(AppError::from)?;
    if exists.is_none() {
        return Err(AppError::NotFound("no such library".into()));
    }
    let job = enqueue_and_spawn(
        &state,
        parlour_jobs::JobKind::DownloadArtwork,
        Some(library_id),
        serde_json::json!({ "trigger": "manual" }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

async fn artwork_item_endpoint(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<parlour_jobs::Job>), AppError> {
    let item_id = parse_id(&id)?;
    let library_id = library_of_item(&state, item_id).await?;
    let job = enqueue_and_spawn(
        &state,
        parlour_jobs::JobKind::DownloadArtwork,
        Some(library_id),
        serde_json::json!({ "trigger": "manual", "item_id": item_id }),
    )
    .await?;
    Ok((StatusCode::ACCEPTED, Json(job)))
}

#[derive(Debug, Serialize, FromRow)]
struct CandidateDto {
    provider: String,
    provider_id: i64,
    title: String,
    year: Option<i32>,
    overview: Option<String>,
    poster_url: Option<String>,
    confidence: f64,
}

#[derive(Debug, Serialize, FromRow)]
struct ReviewRow {
    id: Uuid,
    library_id: Uuid,
    kind: String,
    title: String,
    year: Option<i32>,
    #[sqlx(skip)]
    candidates: Vec<CandidateDto>,
}

async fn review_queue(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<Vec<ReviewRow>>, AppError> {
    let mut rows = sqlx::query_as::<_, ReviewRow>(
        "SELECT id, library_id, kind, title, year FROM media_items
         WHERE metadata_status = 'needs_review' ORDER BY title LIMIT 200",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(AppError::from)?;
    for row in &mut rows {
        row.candidates = sqlx::query_as::<_, CandidateDto>(
            "SELECT provider, provider_id, title, year, overview, poster_url, confidence
             FROM metadata_candidates WHERE item_id = $1 ORDER BY confidence DESC",
        )
        .bind(row.id)
        .fetch_all(&state.pool)
        .await
        .map_err(AppError::from)?;
    }
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct SearchQuery {
    kind: String,
    q: String,
    year: Option<i32>,
}

#[derive(Serialize)]
struct ScoredCandidate {
    #[serde(flatten)]
    candidate: parlour_metadata::Candidate,
    confidence: f64,
}

async fn search_endpoint(
    State(state): State<AppState>,
    _admin: AdminUser,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Vec<ScoredCandidate>>, AppError> {
    let provider = provider_or_503(&state)?;
    let kind = match q.kind.as_str() {
        "movie" => MediaKind::Movie,
        "show" | "series" => MediaKind::Show,
        _ => return Err(AppError::BadRequest("kind must be movie or show".into())),
    };
    let results = provider
        .search(kind, &q.q, q.year)
        .await
        .map_err(|e| no_answer(&provider, &e))?;
    let mut scored: Vec<ScoredCandidate> = results
        .into_iter()
        .map(|c| ScoredCandidate {
            confidence: parlour_metadata::score_candidate(&q.q, q.year, &c),
            candidate: c,
        })
        .collect();
    scored.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(Json(scored))
}

#[derive(Deserialize)]
struct ApplyBody {
    provider_id: i64,
    provider: Option<String>,
}

async fn apply_endpoint(
    State(state): State<AppState>,
    _admin: AdminUser,
    Path(id): Path<String>,
    Json(body): Json<ApplyBody>,
) -> Result<Json<serde_json::Value>, AppError> {
    let item_id = parse_id(&id)?;
    let provider = match &body.provider {
        Some(name) => state
            .metadata
            .provider_named(name)
            .ok_or_else(|| AppError::BadRequest(format!("provider {name} is not configured")))?,
        None => provider_or_503(&state)?,
    };
    parlour_catalog::apply_manual(&state.pool, &provider, item_id, body.provider_id)
        .await
        .map_err(|e| match e {
            parlour_catalog::MatchError::NotFound => AppError::NotFound("no such item".into()),
            parlour_catalog::MatchError::Skipped(k) => {
                AppError::BadRequest(format!("{k} items do not take metadata directly"))
            }
            parlour_catalog::MatchError::Provider(e) => no_answer(&provider, &e),
            other => AppError::Internal(other.to_string()),
        })?;
    // XFER4: the admin's fix wins over the item's sidecars; where the
    // library writes sidecars, they now say what the fix says.
    let sidecars = parlour_catalog::write_item_sidecars(&state.pool, item_id)
        .await
        .map_err(AppError::from)?;
    for e in &sidecars.errors {
        tracing::warn!(%item_id, error = %e, "sidecar write failed");
    }
    // Cache the new artwork right away so the fix is visible; where
    // the library writes sidecars this also refreshes Parlour's own
    // poster.jpg / backdrop.jpg beside the media (XFER5).
    let artwork = parlour_catalog::download_item_artwork(
        &state.pool,
        &state.metadata.picture_http,
        &state.metadata.artwork_dir,
        item_id,
    )
    .await
    .ok();
    if let Some(a) = &artwork {
        for e in &a.errors {
            tracing::warn!(%item_id, error = %e, "artwork download or copy failed");
        }
    }
    // A show's episodes have pictures too, which are too many to wait for.
    let library_id = library_of_item(&state, item_id).await?;
    let why = serde_json::json!({ "trigger": "manual" });
    queue_wanted_artwork(&state.pool, library_id, why).await;
    Ok(Json(serde_json::json!({
        "status": "matched",
        "sidecars": sidecars,
        "artwork": artwork,
    })))
}

/// Serve a cached artwork file for an item the profile can access.
#[derive(Deserialize)]
struct ArtworkQuery {
    v: Option<String>,
}

/// What a picture opened as a page of its own may do: draw itself.
const PICTURE_ONLY: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

fn no_artwork() -> AppError {
    AppError::NotFound("no artwork cached for that item".into())
}

/// An extra's picture: a frame of it, made when it is first asked for (D188).
async fn extra_frame(
    state: &AppState,
    profile_id: Uuid,
    item_id: Uuid,
    dir: &std::path::Path,
    width: u32,
) -> Result<PathBuf, AppError> {
    let video: Option<(String, i64)> = sqlx::query_as(
        "SELECT f.path, COALESCE(f.duration_ms, 0) FROM media_items i
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         JOIN media_files f ON f.id = parlour_main_file(i.id)
         WHERE i.id = $1 AND i.kind = 'extra'",
    )
    .bind(item_id)
    .bind(profile_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(AppError::from)?;
    let (path, length_ms) = video.ok_or_else(no_artwork)?;
    let made = artwork::frame(&PathBuf::from(&path), length_ms, dir, width).await;
    made.map_err(|error| {
        tracing::warn!(%path, %error, "could not take a picture from an extra");
        no_artwork()
    })
}

async fn serve_artwork(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, kind)): Path<(String, String)>,
    Query(q): Query<ArtworkQuery>,
    asked: HeaderMap,
) -> Result<Response, AppError> {
    let Some(profile_id) = user.active_profile_id else {
        return Err(AppError::BadRequest("select a profile first".into()));
    };
    if !matches!(kind.as_str(), "poster" | "backdrop" | "logo" | "still") {
        return Err(AppError::NotFound("no such artwork kind".into()));
    }
    let item_id = parse_id(&id)?;
    let preferred = q.v.as_deref().unwrap_or("original");
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT img.path, img.variant FROM images img
         JOIN media_items i ON i.id = img.item_id
         JOIN library_access a ON a.library_id = i.library_id AND a.profile_id = $2
           AND parlour_rating_allows(a.max_rating, i.id)
         WHERE img.item_id = $1 AND img.kind = $3 AND img.path <> '' AND img.path NOT LIKE 'pending:%'
         ORDER BY CASE img.variant WHEN $4 THEN 0 WHEN 'original' THEN 1 ELSE 2 END
         LIMIT 1",
    )
    .bind(item_id)
    .bind(profile_id)
    .bind(&kind)
    .bind(preferred)
    .fetch_optional(&state.pool)
    .await
    .map_err(AppError::from)?;
    let dir = state.metadata.artwork_dir.join(item_id.to_string());
    let width = artwork::width_of(preferred);
    let path = match (row, width) {
        // A logo keeps its transparency.
        (Some((path, variant)), Some(width)) if variant != preferred && kind != "logo" => {
            artwork::shrunk(&PathBuf::from(path), &dir, &kind, width).await
        }
        (Some((path, _)), _) => PathBuf::from(path),
        (None, _) if kind == "still" => {
            extra_frame(&state, profile_id, item_id, &dir, width.unwrap_or(1280)).await?
        }
        (None, _) => return Err(no_artwork()),
    };
    let missing = |_| AppError::NotFound("artwork file is missing".into());
    let tag = format!(
        "\"{}\"",
        artwork::picture_key(&path).await.map_err(missing)?
    );
    let held = asked
        .get(header::IF_NONE_MATCH)
        .is_some_and(|held| held.to_str().is_ok_and(|held| held.contains(&tag)));
    let kept = [
        (header::ETAG, tag),
        // Asked about each time: another match changes it at this address.
        (header::CACHE_CONTROL, "private, no-cache".to_string()),
        // An SVG can carry a script, and opened by itself it would run as
        // whoever is signed in (R25-34).
        (header::CONTENT_SECURITY_POLICY, PICTURE_ONLY.to_string()),
    ];
    if held {
        return Ok((StatusCode::NOT_MODIFIED, kept).into_response());
    }
    let bytes = tokio::fs::read(&path).await.map_err(missing)?;
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Ok((kept, [(header::CONTENT_TYPE, mime.as_ref())], bytes).into_response())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/admin/libraries/{id}/metadata",
            post(match_library_endpoint),
        )
        .route(
            "/api/v1/admin/items/{id}/metadata/fetch",
            post(match_item_endpoint),
        )
        .route(
            "/api/v1/admin/items/{id}/metadata/apply",
            post(apply_endpoint),
        )
        .route(
            "/api/v1/admin/libraries/{id}/artwork",
            post(artwork_library_endpoint),
        )
        .route(
            "/api/v1/admin/items/{id}/artwork",
            post(artwork_item_endpoint),
        )
        .route("/api/v1/admin/metadata/review-queue", get(review_queue))
        .route("/api/v1/admin/metadata/search", get(search_endpoint))
        .route("/api/v1/items/{id}/artwork/{kind}", get(serve_artwork))
}

//! HTTP surface: `/healthz`, `/api/v1/*`, and the web UI.
//!
//! - `/healthz` runs a real database query (task F4) — 200 only
//!   when Postgres actually answers, 503 otherwise.
//! - Unknown `/api/...` paths get a JSON 404 (task F6), never the
//!   SPA or an HTML error page.
//! - Everything else serves the web UI: embedded in the binary via
//!   rust-embed (task F7), or from `PARLOUR_WEB_DIR` on disk in
//!   development. Unknown non-API paths fall back to `index.html`
//!   so the SPA can route client-side.

use std::path::PathBuf;

use axum::extract::State;
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde_json::json;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::TraceLayer;

use crate::error::{AppError, AppResult};

#[derive(Clone)]
pub struct AppState {
    pub pool: parlour_db::PgPool,
    pub web_dir: Option<PathBuf>,
    /// A1 login rate limiting (per-IP + per-account backoff).
    pub limiter: std::sync::Arc<crate::limiter::LoginLimiter>,
    /// Set the Secure flag on session cookies (production, behind
    /// the HTTPS reverse proxy).
    pub cookie_secure: bool,
    pub webhook_token: std::sync::Arc<str>,
    /// T19 (D59): the reverse proxies whose `X-Forwarded-For` the
    /// client address comes from (`crate::auth::ClientIp`). Empty by
    /// default; `main` fills it from `Config`.
    pub trusted_proxies: std::sync::Arc<crate::client_addr::TrustedProxies>,
    /// Milestone 1.4 provider settings (keys, artwork cache).
    /// Defaults to unconfigured; `main` fills it from `Config`.
    pub metadata: crate::metadata::MetadataSettings,
    /// Milestone 1.6 playback state (stream tokens, sessions,
    /// remux cache). `main` configures dir/secret from Config.
    pub playback: std::sync::Arc<crate::playback::PlaybackState>,
    pub transcodes: std::sync::Arc<crate::transcode::Sessions>,
    /// Milestone 1.7 Emby connection (optional).
    pub emby: parlour_catalog::EmbySettings,
    /// UI2 Dashboard facts (name, port, access URLs). Defaults to
    /// unconfigured; `main` fills it from `Config`.
    pub server: crate::dashboard::ServerSettings,
    /// XFER2: where finished export bundles wait for their download
    /// (`<PARLOUR_CACHE_DIR>/exports`; `main` sets it from `Config`).
    pub export_dir: PathBuf,
    /// XFER3: where uploaded bundles wait for their dry run and apply
    /// (`<PARLOUR_CACHE_DIR>/imports`; `main` sets it from `Config`).
    pub import_dir: PathBuf,
    /// XFER7: the environment's nightly backup default, `None` when
    /// `PARLOUR_BACKUP_DIR` is unset (`main` sets it from `Config`).
    /// D39: an admin's saved setting overrides it; read the setting in
    /// force with `backup::effective`.
    pub backup: Option<crate::backup::BackupSettings>,
    /// POD4: the client an admin's add-by-URL and OPML import fetch
    /// feeds with (the same settings as the feed checks). It refuses a
    /// private address (D86); tests put in one that takes their stub's.
    pub podcast_http: reqwest::Client,
    /// Live TV's and radio's: a tuner, a playlist, its guide and what they
    /// name may be on the home network (D86, D181).
    pub livetv_http: reqwest::Client,
    /// POD7: Apple's podcast directory (the iTunes Search API) that an
    /// admin's directory search asks; `main` sets an override from
    /// `PARLOUR_APPLE_SEARCH_BASE`, and tests point it at a stub.
    pub apple_search_base: String,
    /// LTV10: radio-browser.info, whose station search an admin's Radio
    /// stations page asks; `main` pins a base from
    /// `PARLOUR_RADIO_BROWSER_BASE`, and tests point it at a stub.
    pub radio_browser: parlour_catalog::radio::RadioBrowser,
    /// T1 (D67): the last test of what can encode here.
    /// `transcoding::spawn` tests at start.
    pub transcoding: std::sync::Arc<crate::transcoding::TranscodeState>,
    /// D190: the TVs that are on, for the phones that control them.
    pub televisions: std::sync::Arc<crate::televisions::Televisions>,
}

impl AppState {
    pub fn new(pool: parlour_db::PgPool, web_dir: Option<PathBuf>, cookie_secure: bool) -> Self {
        Self {
            pool,
            web_dir,
            limiter: std::sync::Arc::new(crate::limiter::LoginLimiter::new()),
            cookie_secure,
            webhook_token: std::env::var("PARLOUR_WEBHOOK_TOKEN")
                .unwrap_or_default()
                .into(),
            trusted_proxies: std::sync::Arc::default(),
            metadata: crate::metadata::MetadataSettings::default(),
            playback: std::sync::Arc::new(crate::playback::PlaybackState::new()),
            transcodes: std::sync::Arc::default(),
            emby: parlour_catalog::EmbySettings::default(),
            server: crate::dashboard::ServerSettings::default(),
            export_dir: crate::export::export_dir(std::path::Path::new("cache")),
            import_dir: crate::import::import_dir(std::path::Path::new("cache")),
            backup: None,
            podcast_http: parlour_catalog::podcasts::public_http_client(),
            livetv_http: parlour_catalog::podcasts::http_client(),
            apple_search_base: parlour_catalog::podcast_directory::APPLE_SEARCH_BASE.to_string(),
            radio_browser: parlour_catalog::radio::RadioBrowser::new(None),
            transcoding: std::sync::Arc::new(crate::transcoding::TranscodeState::new()),
            televisions: std::sync::Arc::default(),
        }
    }
}

/// The web UI as embedded in the binary. The Docker build copies
/// the SvelteKit `web/build` output over this folder before
/// compiling; the checked-in copy is a placeholder page so the
/// workspace builds and runs before the UI build exists.
#[derive(RustEmbed)]
#[folder = "assets/"]
struct WebAssets;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", axum::routing::get(healthz))
        .route("/api/v1/version", axum::routing::get(version))
        .merge(crate::auth::routes())
        .merge(crate::devices::routes())
        .merge(crate::profiles::routes())
        .merge(crate::invites::routes())
        .merge(crate::libraries::routes())
        .merge(crate::catalog::routes())
        .merge(crate::metadata::routes())
        .merge(crate::discover::routes())
        .merge(crate::people::routes())
        .merge(crate::film_collections::routes())
        .merge(crate::playback::routes())
        .merge(crate::audiobooks::routes())
        .merge(crate::book_match::routes())
        .merge(crate::book_settings::routes())
        .merge(crate::series::routes())
        .merge(crate::music::routes())
        .merge(crate::shelves::routes())
        .merge(crate::listening::routes())
        .merge(crate::qoe::routes())
        .merge(crate::segments::routes())
        .merge(crate::emby_admin::routes())
        .merge(crate::dashboard::routes())
        .merge(crate::activity::routes())
        .merge(crate::notices::routes())
        .merge(crate::export::routes())
        .merge(crate::import::routes())
        .merge(crate::integrations::routes())
        .merge(crate::requests::routes())
        .merge(crate::backup::routes())
        .merge(crate::cache::routes())
        .merge(crate::transcode::routes())
        .merge(crate::transcoding::routes())
        .merge(crate::uplink::routes())
        .merge(crate::trickplay::routes())
        .merge(crate::sidecars::routes())
        .merge(crate::podcast_admin::routes())
        .merge(crate::podcast_api::routes())
        .merge(crate::payments::routes())
        .merge(crate::livetv::routes())
        .merge(crate::livetv_admin::routes())
        .merge(crate::livetv_guide::routes())
        .merge(crate::livetv_inputs::routes())
        .merge(crate::livetv_play::routes())
        .merge(crate::livetv_viewer::routes())
        .merge(crate::radio::routes())
        .merge(crate::playlists::routes())
        .merge(crate::collections::routes())
        .merge(crate::bookmarks::routes())
        .merge(crate::sync::routes())
        .merge(crate::offline::routes())
        .merge(crate::televisions::routes())
        .fallback(fallback)
        // CL6 reading 2: the framework's plain-text rejections answer
        // in the API's JSON error shape too.
        .layer(axum::middleware::from_fn(crate::error::json_rejections))
        .layer(PropagateRequestIdLayer::x_request_id())
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid))
        .layer(TraceLayer::new_for_http())
        // T9 (D86): security headers on every answer, outermost so
        // rewritten rejections get them too.
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            security_headers,
        ))
        .with_state(state)
}

/// T9 (D86): the page's policy. Scripts: the bundle, plus inline
/// ones; the built `index.html` carries its own meta policy that pins
/// its one inline script by hash (`web/svelte.config.js`), and a
/// script must pass both. Images may be remote (TMDB posters and
/// Apple's directory artwork in admin pages); media may be too (a
/// podcast episode that isn't downloaded redirects to its enclosure).
/// hls.js plays through `blob:` sources and a `blob:` worker.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; \
script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob: https:; media-src 'self' blob: https: http:; \
worker-src 'self' blob:; connect-src 'self'; font-src 'self' data:; \
object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

/// T9 (D86): one year, this host only (no `includeSubDomains`: the
/// domain's other hosts aren't Parlour's to commit).
pub const STRICT_TRANSPORT_SECURITY: &str = "max-age=31536000";

/// T9 (D86): CSP (with `frame-ancestors`), `nosniff` and
/// `Referrer-Policy: same-origin` on every answer; HSTS only when the
/// client came over the public route (T19's network kind), so LAN and
/// tailnet use are unchanged. A header a route set itself (the
/// enclosure redirect's `no-referrer`) is kept.
async fn security_headers(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let client = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| {
            crate::client_addr::client_address(c.0.ip(), req.headers(), &state.trusted_proxies)
        });
    let public = crate::client_addr::network_of(client) == parlour_core::NetworkKind::Public;
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    let mut set = |name, value| {
        headers
            .entry(name)
            .or_insert(header::HeaderValue::from_static(value));
    };
    set(header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY);
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "same-origin");
    if public {
        set(header::STRICT_TRANSPORT_SECURITY, STRICT_TRANSPORT_SECURITY);
    }
    res
}

/// Liveness + database truth. 200 `{status:"ok"}` only when a real
/// `SELECT 1` succeeds; otherwise 503. Safe to point Uptime Kuma at.
async fn healthz(State(state): State<AppState>) -> Response {
    let version = env!("CARGO_PKG_VERSION");
    if parlour_db::ping(&state.pool).await {
        (
            StatusCode::OK,
            Json(json!({ "status": "ok", "db": "ok", "version": version })),
        )
            .into_response()
    } else {
        tracing::warn!("health check: database did not answer");
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "error", "db": "unreachable", "version": version })),
        )
            .into_response()
    }
}

async fn version() -> Json<serde_json::Value> {
    Json(json!({ "name": "parlour", "version": env!("CARGO_PKG_VERSION") }))
}

/// Everything that is not a named route: JSON 404 under `/api/`,
/// the web UI (with SPA fallback) everywhere else.
async fn fallback(State(state): State<AppState>, uri: Uri) -> AppResult<Response> {
    let path = uri.path();
    if path.starts_with("/api/") {
        return Err(AppError::NotFound(format!("no such route: {path}")));
    }
    Ok(serve_web(&state, path).await)
}

async fn serve_web(state: &AppState, path: &str) -> Response {
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };

    if let Some(bytes) = read_web_file(state, rel).await {
        return file_response(rel, bytes);
    }
    // SPA fallback: client-side routes have no file on disk.
    if let Some(bytes) = read_web_file(state, "index.html").await {
        return file_response("index.html", bytes);
    }
    AppError::NotFound("web UI is not available".to_string()).into_response()
}

async fn read_web_file(state: &AppState, rel: &str) -> Option<Vec<u8>> {
    if let Some(dir) = &state.web_dir {
        // Development override: read from disk. `rel` comes from the
        // request path; refuse anything that escapes the directory.
        if rel.contains("..") {
            return None;
        }
        return tokio::fs::read(dir.join(rel)).await.ok();
    }
    WebAssets::get(rel).map(|f| f.data.into_owned())
}

fn file_response(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, mime.as_ref())],
        bytes,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn test_router() -> Router {
        // Lazy pool pointed at a port nothing listens on: the
        // health check must honestly report the DB as down.
        let pool = parlour_db::connect_lazy("postgres://parlour:parlour@127.0.0.1:1/parlour")
            .expect("lazy pool builds without connecting");
        router(AppState::new(pool, None, false))
    }

    async fn get(app: Router, path: &str) -> (StatusCode, String) {
        let res = app
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn version_endpoint_answers() {
        let (status, body) = get(test_router(), "/api/v1/version").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"parlour\""), "{body}");
    }

    #[tokio::test]
    async fn healthz_reports_down_database_honestly() {
        let (status, body) = get(test_router(), "/healthz").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("\"unreachable\""), "{body}");
    }

    /// T9 (D86): every answer, an error included, carries CSP, nosniff
    /// and the referrer policy; HSTS goes only to a public client,
    /// judged by the forwarded address when the peer is a trusted
    /// proxy.
    #[tokio::test]
    async fn security_headers_and_hsts_on_the_public_route_only() {
        let pool = parlour_db::connect_lazy("postgres://parlour:parlour@127.0.0.1:1/parlour")
            .expect("lazy pool builds without connecting");
        let mut state = AppState::new(pool, None, false);
        state.trusted_proxies =
            std::sync::Arc::new(crate::client_addr::TrustedProxies::parse("10.0.0.2").unwrap());
        let app = router(state);
        let ask = |peer: &str, forwarded: Option<&str>| {
            let mut req = Request::get("/api/v1/nope").body(Body::empty()).unwrap();
            req.extensions_mut()
                .insert(axum::extract::ConnectInfo(std::net::SocketAddr::new(
                    peer.parse().unwrap(),
                    4000,
                )));
            if let Some(f) = forwarded {
                req.headers_mut()
                    .insert("x-forwarded-for", f.parse().unwrap());
            }
            app.clone().oneshot(req)
        };
        let hsts = |res: &Response| {
            res.headers()
                .contains_key(header::STRICT_TRANSPORT_SECURITY)
        };

        let lan = ask("192.168.1.20", None).await.unwrap();
        assert_eq!(lan.status(), StatusCode::NOT_FOUND);
        let h = lan.headers();
        assert_eq!(h[header::CONTENT_SECURITY_POLICY], CONTENT_SECURITY_POLICY);
        assert!(CONTENT_SECURITY_POLICY.contains("frame-ancestors 'none'"));
        assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(h[header::REFERRER_POLICY], "same-origin");
        assert!(!hsts(&lan), "LAN: no HSTS");
        assert!(
            !hsts(&ask("100.101.1.2", None).await.unwrap()),
            "tailnet: no HSTS"
        );

        let public = ask("203.0.113.9", None).await.unwrap();
        assert_eq!(
            public.headers()[header::STRICT_TRANSPORT_SECURITY],
            STRICT_TRANSPORT_SECURITY
        );
        // Through the trusted proxy: the forwarded client decides.
        assert!(hsts(&ask("10.0.0.2", Some("198.51.100.7")).await.unwrap()));
        assert!(!hsts(&ask("10.0.0.2", Some("192.168.1.30")).await.unwrap()));
        // An untrusted peer's forwarded header is ignored.
        assert!(!hsts(
            &ask("192.168.1.20", Some("198.51.100.7")).await.unwrap()
        ));
    }

    #[tokio::test]
    async fn unknown_api_route_is_json_404() {
        let (status, body) = get(test_router(), "/api/v1/nope").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("\"not_found\""), "{body}");
    }

    #[tokio::test]
    async fn root_serves_the_web_ui() {
        let (status, body) = get(test_router(), "/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Parlour"), "{body}");
    }

    #[tokio::test]
    async fn protected_routes_reject_anonymous_requests() {
        // No cookie: the auth extractor answers 401 before any DB
        // work, so these hold even against the dead test pool.
        for path in [
            "/api/v1/auth/me",
            "/api/v1/profiles",
            "/api/v1/auth/sessions",
            "/api/v1/libraries",
            "/api/v1/admin/server",
            "/api/v1/admin/activity",
            "/api/v1/admin/notices",
            "/api/v1/admin/cache",
            "/api/v1/audiobooks",
            "/api/v1/audiobooks/progress",
            "/api/v1/audiobooks/00000000-0000-0000-0000-000000000000",
            "/api/v1/audiobooks/00000000-0000-0000-0000-000000000000/progress",
            "/api/v1/podcasts",
            "/api/v1/podcasts/opml",
            "/api/v1/podcasts/00000000-0000-0000-0000-000000000000",
            "/api/v1/podcast-episodes/00000000-0000-0000-0000-000000000000",
            "/api/v1/podcast-episodes/00000000-0000-0000-0000-000000000000/progress",
            "/api/v1/podcast-episodes/00000000-0000-0000-0000-000000000000/stream",
            "/api/v1/podcast-episodes/not-a-uuid/aac.m4a",
            "/api/v1/admin/profiles",
            "/api/v1/admin/library-access",
            "/api/v1/playlists",
            "/api/v1/playlists/00000000-0000-0000-0000-000000000000",
            "/api/v1/collections",
            "/api/v1/collections/00000000-0000-0000-0000-000000000000",
            "/api/v1/audiobooks/00000000-0000-0000-0000-000000000000/bookmarks",
        ] {
            let (status, _) = get(test_router(), path).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        }
        for path in ["/api/v1/admin/invites", "/api/v1/admin/cache/sweep"] {
            let res = test_router()
                .oneshot(Request::post(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{path}");
        }
    }

    async fn send(app: Router, method: &str, path: &str, bearer: Option<&str>) -> StatusCode {
        let mut req = Request::builder().method(method).uri(path);
        if let Some(token) = bearer {
            req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        if method != "GET" && method != "DELETE" {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let body = if method == "GET" || method == "DELETE" {
            Body::empty()
        } else {
            Body::from("{}")
        };
        app.oneshot(req.body(body).unwrap()).await.unwrap().status()
    }

    fn concrete(template: &str) -> String {
        template
            .split('/')
            .map(|seg| match seg {
                "{index}" => "0",
                "{kind}" => "primary",
                s if s.starts_with('{') => "00000000-0000-0000-0000-000000000000",
                s => s,
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    #[tokio::test]
    async fn every_device_route_exists_and_wants_a_credential() {
        // CL1: an allowlist entry that names no real route would be a
        // silent gap. Anonymous, each one answers 401 (a real route
        // asking for a credential) — or, for a media route that looks
        // its file up before it checks who asks, the dead test
        // database's 500 — never the fallback's 404 or a 405.
        for (template, methods) in crate::devices::BEARER_ROUTES {
            for method in *methods {
                let status = send(test_router(), method, &concrete(template), None).await;
                assert!(
                    status == StatusCode::UNAUTHORIZED
                        || status == StatusCode::INTERNAL_SERVER_ERROR,
                    "{method} {template}: {status}"
                );
            }
        }
    }

    #[tokio::test]
    async fn a_device_token_is_refused_off_the_listener_surface() {
        // A runtime value shaped like a real token; never a literal.
        let (token, _) = crate::auth::new_token();
        // Off the allowlist: refused before the database is asked.
        for (method, path) in [
            ("POST", "/api/v1/profiles"),
            ("GET", "/api/v1/auth/sessions"),
            ("GET", "/api/v1/auth/devices"),
            ("POST", "/api/v1/auth/devices"),
            (
                "DELETE",
                "/api/v1/auth/devices/00000000-0000-0000-0000-000000000000",
            ),
            ("POST", "/api/v1/auth/change-password"),
            ("GET", "/api/v1/admin/server"),
            ("GET", "/api/v1/admin/profiles"),
            ("POST", "/api/v1/admin/collections"),
            ("GET", "/api/v1/podcasts/opml"),
            (
                "GET",
                "/api/v1/items/00000000-0000-0000-0000-000000000000/playback-info",
            ),
        ] {
            let status = send(test_router(), method, path, Some(&token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
        }
        // On it, the token is looked up — the dead test database is
        // what answers, which proves the allowlist let it through.
        let status = send(test_router(), "GET", "/api/v1/audiobooks", Some(&token)).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        // A malformed bearer is refused without a lookup.
        for bad in ["", "not-a-token", &token.to_uppercase()] {
            let status = send(test_router(), "GET", "/api/v1/audiobooks", Some(bad)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{bad:?}");
        }
    }

    /// CL6 reading 2: the framework's own body rejections answer in the
    /// JSON error shape with their status unchanged. The sign-in reads
    /// its body before it asks the (dead) database anything.
    #[tokio::test]
    async fn framework_rejections_are_json() {
        for (content_type, body, status, code) in [
            (Some("application/json"), "not json", 400, "bad_request"),
            (None, "{}", 415, "unsupported_media_type"),
            (Some("application/json"), "{}", 422, "unprocessable"),
            (
                Some("application/json"),
                r#"{"username": 7}"#,
                422,
                "unprocessable",
            ),
        ] {
            let mut req = Request::post("/api/v1/auth/login");
            if let Some(ct) = content_type {
                req = req.header(header::CONTENT_TYPE, ct);
            }
            let res = test_router()
                .oneshot(req.body(Body::from(body)).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status().as_u16(), status, "{body}");
            assert_eq!(
                res.headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok()),
                Some("application/json"),
                "{body}"
            );
            let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap();
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(v["error"]["code"], code, "{body}: {v}");
            assert!(
                !v["error"]["message"].as_str().unwrap_or("").is_empty(),
                "{v}"
            );
        }
    }

    #[tokio::test]
    async fn spa_fallback_serves_index_for_client_routes() {
        let (status, body) = get(test_router(), "/library/movies").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("Parlour"), "{body}");
    }
}

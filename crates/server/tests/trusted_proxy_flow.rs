//! T19 (D59): the client's address through trusted proxies, and the
//! network the server decides from it.
//!
//! Two servers share one database. Server A lists loopback, where this
//! test connects from, as a trusted proxy, so the test can play a proxy
//! and say who it forwards for. Server B lists another address only, so
//! loopback is an ordinary client there and its forwarded header is a
//! spoof to ignore. Checked on each:
//! - the address in `sessions.ip` and in the sign-in's Activity entry;
//! - the login limiter's per-address key: one client's failures lock
//!   that client out, not everyone behind the proxy (review M9);
//! - the network on a playback session's plan, whatever `?network=`
//!   claims (review M5, S-4), and the address Now Playing shows.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg/ffprobe on PATH.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";

fn make_mp4(dir: &Path, name: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=teal:s=320x240:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(dir.join(name))
        .status()
        .expect("ffmpeg available");
    assert!(status.success(), "ffmpeg failed");
}

/// Serve the router on a free loopback port with `PARLOUR_TRUSTED_PROXIES`
/// set to `trusted`, as `main` would, and return its base URL.
async fn serve(pool: &parlour_db::PgPool, db_url: &str, trusted: &str, cache: PathBuf) -> String {
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), db_url.to_string());
    vars.insert("PARLOUR_TRUSTED_PROXIES".to_string(), trusted.to_string());
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.trusted_proxies = std::sync::Arc::new(cfg.trusted_proxies.clone());
    std::sync::Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(cache, None);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    base
}

struct Server {
    base: String,
    http: reqwest::Client,
}

impl Server {
    /// Sign in, saying the request is forwarded for `xff` when given.
    /// Returns the status and the session cookie, if one was set.
    async fn login(&self, user: &str, password: &str, xff: Option<&str>) -> (u16, Option<String>) {
        let mut req = self
            .http
            .post(format!("{}/api/v1/auth/login", self.base))
            .json(&json!({"username": user, "password": password}));
        if let Some(xff) = xff {
            req = req.header("x-forwarded-for", xff);
        }
        let resp = req.send().await.expect("login");
        let cookie = resp
            .headers()
            .get(SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(str::to_string);
        (resp.status().as_u16(), cookie)
    }

    async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        cookie: &str,
        xff: Option<&str>,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header(COOKIE, cookie);
        if let Some(xff) = xff {
            req = req.header("x-forwarded-for", xff);
        }
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    /// Ask for the movie's playback info claiming `claim` as the network,
    /// start it, and return the session as Now Playing shows it.
    async fn play(&self, cookie: &str, movie: &str, xff: Option<&str>, claim: &str) -> Value {
        let path = format!("/api/v1/items/{movie}/playback-info?client=web&network={claim}");
        let (status, info) = self
            .call(reqwest::Method::GET, &path, cookie, xff, None)
            .await;
        assert_eq!(status, 200, "{info}");
        let body = json!({"item_id": movie, "file_id": info["file_id"], "position_ms": 0});
        let (status, started) = self
            .call(
                reqwest::Method::POST,
                "/api/v1/playback/start",
                cookie,
                xff,
                Some(body),
            )
            .await;
        assert_eq!(status, 200, "{started}");
        let id = started["session_id"].as_str().unwrap().to_string();
        let (status, sessions) = self
            .call(
                reqwest::Method::GET,
                "/api/v1/admin/sessions",
                cookie,
                None,
                None,
            )
            .await;
        assert_eq!(status, 200, "{sessions}");
        sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["session_id"] == id.as_str())
            .cloned()
            .unwrap_or_else(|| panic!("session {id} in {sessions}"))
    }
}

async fn newest_session_ip(pool: &parlour_db::PgPool) -> Option<String> {
    let (ip,): (Option<String>,) =
        sqlx::query_as("SELECT ip FROM sessions ORDER BY created_at DESC LIMIT 1")
            .fetch_one(pool)
            .await
            .expect("newest session");
    ip
}

async fn newest_login_ip(pool: &parlour_db::PgPool) -> Option<String> {
    let (ip,): (Option<String>,) = sqlx::query_as(
        "SELECT detail->>'ip' FROM activity WHERE kind = 'auth.login'
         ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .expect("newest sign-in");
    ip
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn trusted_proxy_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&db_url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");

    let fixtures = std::env::temp_dir().join(format!("parlour-t19-{}", uuid::Uuid::new_v4()));
    make_mp4(
        &fixtures.join("Proxy Movie (2021)"),
        "Proxy Movie (2021).mp4",
    );
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), db_url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), ADMIN.to_string());
    vars.insert("PARLOUR_ADMIN_PASSWORD".to_string(), PASSWORD.to_string());
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");

    // A trusts loopback (this test plays the proxy); B trusts only an
    // address nothing here uses.
    let a = Server {
        base: serve(&pool, &db_url, "127.0.0.1", fixtures.join("cache-a")).await,
        http: reqwest::Client::new(),
    };
    let b = Server {
        base: serve(&pool, &db_url, "192.0.2.1", fixtures.join("cache-b")).await,
        http: reqwest::Client::new(),
    };

    // --- Server A: the proxy appends the real client to what the client
    // sent; the rightmost address that isn't a proxy is the client.
    let (status, cookie) = a
        .login(ADMIN, PASSWORD, Some("198.51.100.9, 203.0.113.7"))
        .await;
    assert_eq!(status, 200);
    let cookie = cookie.expect("session cookie");
    assert_eq!(
        newest_session_ip(&pool).await.as_deref(),
        Some("203.0.113.7")
    );
    assert_eq!(newest_login_ip(&pool).await.as_deref(), Some("203.0.113.7"));

    // One client's bad sign-ins lock out that client only. Each try
    // names a new account, so only the address key counts.
    for n in 0..5 {
        let (status, _) = a
            .login(&format!("nobody-{n}"), "wrong", Some("198.51.100.20"))
            .await;
        assert_eq!(status, 401, "try {n}");
    }
    let (status, _) = a.login(ADMIN, PASSWORD, Some("198.51.100.20")).await;
    assert_eq!(status, 429, "the failing client is locked out");
    let (status, _) = a.login(ADMIN, PASSWORD, Some("198.51.100.21")).await;
    assert_eq!(status, 200, "another client behind the same proxy is not");

    // A library with the movie, granted to the admin's profile.
    let (_, profiles) = a
        .call(
            reqwest::Method::GET,
            "/api/v1/profiles",
            &cookie,
            None,
            None,
        )
        .await;
    let profile_id = profiles[0]["id"].as_str().unwrap().to_string();
    let (status, _) = a
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/profiles/{profile_id}/select"),
            &cookie,
            None,
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 200);
    let paths = json!([fixtures.to_str().unwrap()]);
    let (status, lib) = a
        .call(
            reqwest::Method::POST,
            "/api/v1/admin/libraries",
            &cookie,
            None,
            Some(json!({"name": "Films", "kind": "movies", "paths": paths})),
        )
        .await;
    assert_eq!(status, 201, "{lib}");
    let library_id = lib["id"].as_str().unwrap().to_string();
    let (status, _) = a
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{library_id}/access"),
            &cookie,
            None,
            Some(json!({"profile_id": profile_id})),
        )
        .await;
    assert_eq!(status, 204);
    let (status, job) = a
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{library_id}/scan"),
            &cookie,
            None,
            None,
        )
        .await;
    assert_eq!(status, 202);
    parlour_server::catalog::spawn_background(
        pool.clone(),
        parlour_server::metadata::MetadataSettings::default(),
        parlour_catalog::EmbySettings::default(),
        None,
    );
    let job_path = format!("/api/v1/admin/jobs/{}", job["id"].as_str().unwrap());
    let mut scanned = false;
    for _ in 0..60 {
        let (_, job) = a
            .call(reqwest::Method::GET, &job_path, &cookie, None, None)
            .await;
        match job["status"].as_str() {
            Some("succeeded") => {
                scanned = true;
                break;
            }
            Some("failed") => panic!("scan failed: {job}"),
            _ => sleep(Duration::from_millis(500)).await,
        }
    }
    assert!(scanned, "the scan finished");
    let (_, items) = a
        .call(
            reqwest::Method::GET,
            &format!("/api/v1/libraries/{library_id}/items"),
            &cookie,
            None,
            None,
        )
        .await;
    let movie = items[0]["id"].as_str().expect("the movie").to_string();

    // The network comes from the forwarded address, whatever the client
    // claims; Now Playing shows the address and no unverified claim.
    for (xff, claim, network) in [
        ("203.0.113.7", "lan", "public"),
        ("100.101.102.103", "public", "tailnet"),
        ("192.168.1.20", "public", "lan"),
    ] {
        let s = a.play(&cookie, &movie, Some(xff), claim).await;
        assert_eq!(s["plan"]["network"], network, "{xff}: {s}");
        assert_eq!(s["remote"]["ip"], xff, "{s}");
        assert!(s["remote"]["forwarded_for"].is_null(), "{s}");
    }

    // --- Server B: loopback isn't a listed proxy, so its forwarded
    // header is a spoof and is ignored everywhere.
    let (status, b_cookie) = b.login(ADMIN, PASSWORD, Some("203.0.113.50")).await;
    assert_eq!(status, 200);
    let b_cookie = b_cookie.expect("session cookie");
    assert_eq!(newest_session_ip(&pool).await.as_deref(), Some("127.0.0.1"));
    assert_eq!(newest_login_ip(&pool).await.as_deref(), Some("127.0.0.1"));
    let (status, _) = b
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/profiles/{profile_id}/select"),
            &b_cookie,
            None,
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 200);
    let s = b
        .play(&b_cookie, &movie, Some("203.0.113.50"), "public")
        .await;
    assert_eq!(
        s["plan"]["network"], "lan",
        "loopback, whatever is claimed: {s}"
    );
    assert_eq!(s["remote"]["ip"], "127.0.0.1", "{s}");
    assert!(
        s["remote"]["forwarded_for"].is_null(),
        "with proxies listed, no unverified claim is shown: {s}"
    );

    let _ = std::fs::remove_dir_all(&fixtures);
}

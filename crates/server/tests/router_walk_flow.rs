//! T9: walk the whole router. Every route is read out of the server's
//! source (each `.route("…", get(…).post(…))` call), so a route added
//! later is walked without anyone listing it here.
//!
//! - With no session, every route that isn't in `OPEN` refuses (401).
//! - With a signed-in non-admin, every `/api/v1/admin` route answers
//!   A7's 404 ("no such route"), while the admin's own request reaches
//!   the handler (it doesn't get that answer), so the 404 is the
//!   guard's and not a missing route's.
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL to a throwaway
//! database and run `cargo test -- --ignored`.

use std::net::SocketAddr;

use parlour_server::config::Config;
use parlour_server::http::AppState;
use serde_json::{json, Value};

/// Routes anyone may call without signing in, and why.
const OPEN: &[(&str, &str)] = &[
    ("GET", "/healthz"),                      // Uptime Kuma
    ("GET", "/api/v1/version"),               // the sign-in page
    ("POST", "/api/v1/auth/login"),           // signing in
    ("POST", "/api/v1/auth/devices/sign-in"), // an app signing in (A1's limits)
    ("GET", "/api/v1/server/identity"),       // N11: apps match addresses before signing in
    ("POST", "/api/v1/auth/logout"),          // ends whatever session there is
    ("GET", "/api/v1/invites/{token}"),       // the invite page checks its link
    ("POST", "/api/v1/invites/accept"),       // accepting one
];

/// Routes keyed by an id nobody can guess that look the id up before
/// authorising, so an unknown one is a 404 to everyone; a real one
/// still needs a stream token or a session (`authorise_media`).
const UNKNOWN_ID_FIRST: &[(&str, &str)] = &[
    ("GET", "/api/v1/subtitles/{track_id}"),
    ("GET", "/api/v1/transcode/{session}/{*path}"),
];

const METHODS: &[&str] = &["get", "post", "put", "patch", "delete"];

/// Every `(METHOD, path)` the source registers with `.route(`.
fn routes() -> Vec<(String, String)> {
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut out = Vec::new();
    let mut calls = 0;
    // Nested modules too (`import/mod.rs`, `export/mod.rs`…).
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            for (at, _) in src.match_indices(".route(") {
                let rest = &src[at + ".route(".len()..];
                let rest = rest.trim_start();
                // Not a router call (e.g. `RemuxSound::route()`).
                let Some(rest) = rest.strip_prefix('"') else {
                    continue;
                };
                calls += 1;
                let end = rest.find('"').unwrap();
                let route = &rest[..end];
                // Stub servers inside unit tests (such as the fake
                // Sonarr's `/api/v3/…` in `requests/`) aren't Parlour's routes.
                if !(route.starts_with("/api/v1/") || route == "/healthz") {
                    continue;
                }
                // The method router: up to the `)` closing `.route(`.
                let mut depth = 1;
                let mut close = 0;
                for (i, c) in rest[end..].char_indices() {
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                close = end + i;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let methods = &rest[end + 1..close];
                let before = out.len();
                // Each `get(`, `post(`… at the top level of the router.
                let mut depth = 0;
                let mut word = String::new();
                for c in methods.chars() {
                    match c {
                        '(' => {
                            if depth == 0 && METHODS.contains(&word.as_str()) {
                                out.push((word.to_uppercase(), route.to_string()));
                            }
                            depth += 1;
                            word.clear();
                        }
                        ')' => {
                            depth -= 1;
                            word.clear();
                        }
                        c if c.is_ascii_alphanumeric() || c == '_' => word.push(c),
                        _ => word.clear(),
                    }
                }
                assert!(out.len() > before, "no method read for {route}");
            }
        }
    }
    for nested in ["/api/v1/admin/import/{id}/apply", "/api/v1/admin/export"] {
        assert!(
            out.iter().any(|(_, r)| r == nested),
            "{nested} not collected: are nested modules read?"
        );
    }
    assert!(
        calls >= 150,
        "only {calls} routes found: is the source there?"
    );
    out.sort();
    out
}

/// A concrete path: a UUID for every parameter but numeric ones.
fn concrete(route: &str) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    let mut out = String::new();
    for seg in route.split('/').skip(1) {
        out.push('/');
        if seg.starts_with('{') {
            let name = seg.trim_matches(|c| c == '{' || c == '}' || c == '*');
            out.push_str(if name == "index" { "0" } else { &id });
        } else {
            out.push_str(seg);
        }
    }
    out
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn every_route_is_guarded() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    let cfg = Config::from_vars(&vars).expect("config");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let state = AppState::new(pool, None, false);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let base = format!("http://{addr}");
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let send = |method: &str, path: &str, cookie: Option<&str>| {
        let mut rb = http
            .request(method.parse().unwrap(), format!("{base}{path}"))
            .json(&json!({}));
        if let Some(c) = cookie {
            rb = rb.header("Cookie", format!("parlour_session={c}"));
        }
        async move {
            let res = rb.send().await.expect("request");
            let status = res.status().as_u16();
            let body: Value = res.json().await.unwrap_or(Value::Null);
            (status, body)
        }
    };
    let login = |user: &str, pass: &str| {
        let rb = http
            .post(format!("{base}/api/v1/auth/login"))
            .json(&json!({ "username": user, "password": pass }));
        async move {
            let res = rb.send().await.unwrap();
            assert_eq!(res.status(), 200);
            let cookie = res.headers()["set-cookie"].to_str().unwrap().to_string();
            cookie
                .split(';')
                .next()
                .and_then(|kv| kv.split_once('='))
                .map(|(_, v)| v.to_string())
                .unwrap()
        }
    };

    let admin = login("jordan", "admin-pass-123").await;
    let (s, invite) = send("POST", "/api/v1/admin/invites", Some(&admin)).await;
    assert_eq!(s, 201, "{invite}");
    let res = http
        .post(format!("{base}/api/v1/invites/accept"))
        .json(&json!({
            "token": invite["token"], "username": "sam", "password": "sam-pass-1234"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 201);
    let sam = login("sam", "sam-pass-1234").await;

    let routes = routes();
    let mut problems = Vec::new();
    for (method, route) in &routes {
        let path = concrete(route);
        let open = OPEN.iter().any(|(m, r)| m == method && r == route);
        let unknown_first = UNKNOWN_ID_FIRST
            .iter()
            .any(|(m, r)| m == method && r == route);
        if !open {
            let (s, body) = send(method, &path, None).await;
            if s != 401 && !(unknown_first && s == 404) {
                problems.push(format!("{method} {route}: no session got {s} {body}"));
            }
        }
        if route.starts_with("/api/v1/admin") {
            let (s, body) = send(method, &path, Some(&sam)).await;
            if s != 404 || body["error"]["message"] != "no such route" {
                problems.push(format!("{method} {route}: non-admin got {s} {body}"));
            }
            // Control: the admin reaches the route (whatever it says).
            let (s, body) = send(method, &path, Some(&admin)).await;
            if body["error"]["message"] == "no such route" || s == 401 {
                problems.push(format!("{method} {route}: admin got {s} {body}"));
            }
        }
    }
    for (m, r) in OPEN.iter().chain(UNKNOWN_ID_FIRST) {
        assert!(
            routes.iter().any(|(rm, rr)| rm == m && rr == r),
            "{m} {r} is listed here but no longer exists"
        );
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

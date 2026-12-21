//! R21-09: the read-only MCP tools against a real server and Postgres.
//!
//! A disposable profile's device token sees exactly its fixture titles,
//! results carry no credential, media URL or file path, and the admin
//! context reads a job. Every table is hashed before and after the
//! calls, so a tool that wrote recent searches, impressions, playback
//! state, jobs or anything else would fail the comparison.
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL to a throwaway
//! database and run `cargo test -- --ignored`.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use parlour_mcp::{Context, Server};
use parlour_server::config::Config;
use parlour_server::http::AppState;
use serde_json::{json, Value};
use uuid::Uuid;

fn test_config(url: &str) -> Config {
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.to_string());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    Config::from_vars(&vars).expect("config")
}

async fn post(
    http: &reqwest::Client,
    url: String,
    cookie: Option<&str>,
    body: Value,
) -> (u16, Value, Option<String>) {
    let mut req = http.post(url).json(&body);
    if let Some(c) = cookie {
        req = req.header("Cookie", format!("parlour_session={c}"));
    }
    let res = req.send().await.unwrap();
    let status = res.status().as_u16();
    let cookie = res
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.split(';')
                .next()?
                .split_once('=')
                .map(|(_, v)| v.to_string())
        });
    (status, res.json().await.unwrap_or(Value::Null), cookie)
}

async fn item(
    pool: &sqlx::PgPool,
    library: Uuid,
    parent: Option<Uuid>,
    kind: &str,
    title: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO media_items (library_id, parent_id, kind, stable_key, title, sort_title)
         VALUES ($1, $2, $3, $4, $5, $5) RETURNING id",
    )
    .bind(library)
    .bind(parent)
    .bind(kind)
    .bind(format!("{kind}:{title}"))
    .bind(title)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A hash of every table's rows. Credential tables are left out: using a
/// device token stamps its `last_used_at`, which is not one of the
/// writes R21-09 forbids. Their row counts are checked separately.
async fn snapshot(pool: &sqlx::PgPool) -> BTreeMap<String, Option<String>> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT table_name::text,
                md5(query_to_xml(format('SELECT * FROM %I t ORDER BY t::text', table_name),
                                 true, false, '')::text)
         FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
           AND table_name NOT IN ('device_tokens', 'sessions')",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter().collect()
}

async fn call(outputs: &mut Vec<String>, server: &Server, name: &str, args: Value) -> Value {
    let out = server.call(name, &args).await;
    outputs.push(out.to_string());
    out
}

fn titles(items: &Value) -> Vec<&str> {
    let mut out: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    out.sort();
    out
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn mcp_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let config = test_config(&url);
    let pool = parlour_db::connect(&config.database_url).await.unwrap();
    parlour_db::migrate(&pool).await.unwrap();
    parlour_server::auth::bootstrap_admin(&pool, &config)
        .await
        .unwrap();
    let app = parlour_server::http::router(AppState::new(pool.clone(), None, false));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let base = format!("http://{addr}");
    let http = reqwest::Client::new();

    // ------------------------------------------------ fixtures
    let (s, _, cookie) = post(
        &http,
        format!("{base}/api/v1/auth/login"),
        None,
        json!({"username": "jordan", "password": "admin-pass-123"}),
    )
    .await;
    assert_eq!(s, 200);
    let cookie = cookie.unwrap();
    let (s, tester, _) = post(
        &http,
        format!("{base}/api/v1/profiles"),
        Some(&cookie),
        json!({"name": "MCP tester"}),
    )
    .await;
    assert_eq!(s, 201, "{tester}");
    let tester: Uuid = tester["id"].as_str().unwrap().parse().unwrap();
    let films: Uuid = sqlx::query_scalar(
        "INSERT INTO libraries (name, kind) VALUES ('Films', 'movies') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let private: Uuid = sqlx::query_scalar(
        "INSERT INTO libraries (name, kind) VALUES ('Private', 'movies') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO library_access (profile_id, library_id) VALUES ($1, $2)")
        .bind(tester)
        .bind(films)
        .execute(&pool)
        .await
        .unwrap();
    let movie = item(&pool, films, None, "movie", "Harbour Lights").await;
    item(&pool, films, None, "movie", "Tide Tables").await;
    let hidden = item(&pool, private, None, "movie", "Hidden Harbour").await;
    sqlx::query("INSERT INTO media_files (item_id, library_id, path, relative_path, size_bytes, mtime, container)
                 VALUES ($1, $2, '/media/films/Harbour Lights.mkv', 'Harbour Lights.mkv', 10, now(), 'matroska')")
        .bind(movie).bind(films).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO images (item_id, kind, path, source_url) VALUES ($1, 'poster', '/artwork/h.jpg', 'https://images.example/h.jpg')")
        .bind(movie).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms) VALUES ($1, $2, 60000, 600000)")
        .bind(tester).bind(movie).execute(&pool).await.unwrap();
    let job: Uuid = sqlx::query_scalar(
        "INSERT INTO jobs (kind, library_id) VALUES ('scan_library', $1) RETURNING id",
    )
    .bind(films)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (s, made, _) = post(
        &http,
        format!("{base}/api/v1/auth/devices"),
        Some(&cookie),
        json!({"label": "MCP", "profile_id": tester, "password": "admin-pass-123"}),
    )
    .await;
    assert_eq!(s, 201, "{made}");
    let token = made["token"].as_str().unwrap().to_string();

    let profile = Server::new(Context::Profile, &base, &token).unwrap();
    let admin = Server::new(Context::Admin, &base, &cookie).unwrap();
    let tokens: i64 = sqlx::query_scalar("SELECT count(*) FROM device_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    let before = snapshot(&pool).await;

    // ------------------------------------------------ the tools
    let mut outputs = Vec::new();
    let rpc = profile
        .handle(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "identity", "arguments": {}}}))
        .await
        .unwrap();
    let server_id: Uuid = sqlx::query_scalar("SELECT server_id FROM server_identity")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        rpc["result"]["structuredContent"]["server_id"],
        server_id.to_string()
    );

    let home = call(&mut outputs, &profile, "home", json!({})).await;
    assert!(home.get("isError").is_none(), "{home}");
    let home = &home["structuredContent"];
    assert_eq!(home["libraries"][0]["name"], "Films");
    assert_eq!(home["libraries"].as_array().unwrap().len(), 1);
    assert_eq!(titles(&home["continue_watching"]), ["Harbour Lights"]);

    let found = call(&mut outputs, &profile, "search", json!({"q": "Harbour"})).await;
    assert_eq!(
        titles(&found["structuredContent"]["items"]),
        ["Harbour Lights"],
        "{found}"
    );

    let detail = call(&mut outputs, &profile, "item", json!({"id": movie})).await;
    let detail = &detail["structuredContent"];
    assert_eq!(detail["title"], "Harbour Lights");
    assert_eq!(detail["user_state"]["position_ms"], 60000);
    assert_eq!(detail["files"][0]["container"], "matroska");
    assert_eq!(detail["images"][0]["kind"], "poster");

    let refused = call(&mut outputs, &profile, "item", json!({"id": hidden})).await;
    assert_eq!(
        refused["isError"], true,
        "another library stays invisible: {refused}"
    );
    let unknown = call(&mut outputs, &profile, "job_status", json!({"id": job})).await;
    assert_eq!(
        unknown["isError"], true,
        "the profile context has no admin tool"
    );

    let status = call(&mut outputs, &admin, "job_status", json!({"id": job})).await;
    assert_eq!(
        status["structuredContent"]["kind"], "scan_library",
        "{status}"
    );
    assert_eq!(status["structuredContent"]["status"], "queued");
    let viewer = Server::new(Context::Admin, &base, &token).unwrap();
    assert_eq!(
        call(&mut outputs, &viewer, "job_status", json!({"id": job})).await["isError"],
        true,
        "a device token is never admin"
    );

    // ------------------------------------------------ nothing leaked, nothing written
    for out in &outputs {
        for secret in [
            token.as_str(),
            cookie.as_str(),
            "/api/v1/",
            "/media/",
            "/artwork/",
            "images.example",
            "Hidden Harbour",
        ] {
            assert!(!out.contains(secret), "{secret:?} in {out}");
        }
    }
    let after = snapshot(&pool).await;
    let changed: Vec<_> = before.keys().filter(|t| before[*t] != after[*t]).collect();
    assert!(
        changed.is_empty(),
        "tables written by read-only tools: {changed:?}"
    );
    assert!(
        before.contains_key("recent_searches")
            && before.contains_key("rec_impressions")
            && before.contains_key("jobs")
    );
    let tokens_after: i64 = sqlx::query_scalar("SELECT count(*) FROM device_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    let sessions_after: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((tokens, sessions), (tokens_after, sessions_after));
}

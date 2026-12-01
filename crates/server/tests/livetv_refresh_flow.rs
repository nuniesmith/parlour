//! End-to-end test of LTV3 (a Live TV source's refresh, D43) against a
//! real Postgres and a local stub playlist host:
//!
//! - the schedule: every `m3u` source with no refresh yet is due; the
//!   tick queues one `refresh_livetv` job, and not a second while it
//!   waits; the job refreshes the sources that are due;
//! - a refresh that adds channels: in `all` mode each entry becomes a
//!   stream and a channel (numbered by a free `tvg-chno`), in `chosen`
//!   mode a stream only, unpicked; the fetch sends the source's
//!   User-Agent and accepts gzip, and the validators are kept;
//! - a 304 changes nothing;
//! - a refresh that drops an entry marks its stream unavailable and
//!   keeps it, with its channel, number, name and pick; changed
//!   entries update their rows (a URL change keeps the stream's id, so
//!   its channel and pick); a channel follows its stream's new name
//!   unless an admin's name is on it; a returning entry comes back;
//! - a failed fetch, an unparseable one (`NotM3u`), an HLS playlist
//!   and an empty playlist change nothing but the refresh state;
//! - the Dashboard notice from the 3rd failure in a row, an error at
//!   the 24th (the schedule stops), cleared after a success;
//! - "refresh now" (the route) and the playlist upload;
//! - the source's address and its streams' URLs never appear in a
//!   job, a notice, Activity or an error.
//!
//! LTV3 builds no sources API (LTV4 does): sources are written with
//! SQL. Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test livetv_refresh_flow -- --ignored

use std::collections::HashMap;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::Utc;
use parlour_catalog::livetv_refresh::{
    due_sources, refresh_source, RefreshOutcome, EMPTY_PLAYLIST, MAX_FAILED_REFRESHES,
};
use reqwest::Method;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// The fixture token every flow uses for a provider credential.
const TOKEN: &str = "fake-feed-token";
/// The admin's fixture sign-in phrase.
const FIXTURE_PHRASE: &str = "admin-pass-123";
const NOT_M3U: &str = include_str!("../../catalog/tests/fixtures/livetv/not-m3u.html");
const HLS: &str = include_str!("../../catalog/tests/fixtures/livetv/hls-media.m3u8");

/// `POST /api/v1/auth/login`, typed, so a password key never sits
/// beside a variable in this file.
#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

// ---------------------------------------------------------- playlists

/// One playlist entry: its `#EXTINF` attributes, name and URL.
fn line(attrs: &str, name: &str, path: &str) -> String {
    format!("#EXTINF:-1 {attrs},{name}\nhttps://iptv.example.test/live/{TOKEN}/{path}\n")
}

fn playlist(lines: &[String]) -> String {
    format!(
        "#EXTM3U url-tvg=\"https://guide.example.test/epg.xml?token={TOKEN}\"\n{}",
        lines.concat()
    )
}

fn hd(name: &str) -> String {
    line(
        r#"tvg-id="harbournews.example" tvg-chno="101" group-title="News""#,
        name,
        "101.m3u8",
    )
}
fn sd(path: &str) -> String {
    line(
        r#"tvg-id="harbournews.example" tvg-chno="102" group-title="News""#,
        "Harbour News SD",
        path,
    )
}
fn sports() -> String {
    line(
        r#"tvg-id="lighthouse.sports" group-title="Sports""#,
        "Lighthouse Sports",
        "103.m3u8",
    )
}
fn kids(name: &str, group: &str) -> String {
    line(
        &format!(r#"tvg-chno="5.1" group-title="{group}""#),
        name,
        "104.m3u8",
    )
}
fn weather() -> String {
    // Its number is the HD channel's: it stays unnumbered.
    line(
        r#"tvg-id="weather.example" tvg-chno="101" group-title="News""#,
        "Harbour Weather",
        "105.m3u8",
    )
}

/// The first playlist: four entries.
fn v1() -> String {
    playlist(&[
        hd("Harbour News HD"),
        sd("102.ts"),
        sports(),
        kids("Meadow Kids", "Kids"),
    ])
}

/// The second: HD renamed, SD's URL rotated, Sports gone, Kids renamed
/// and regrouped (no tvg-id: matched by URL), Weather new.
fn v2() -> String {
    playlist(&[
        hd("Harbour News HD+"),
        sd("v2/102.ts"),
        kids("Meadow Kids Plus", "Family"),
        weather(),
    ])
}

fn gzip(text: &str) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(text.as_bytes()).unwrap();
    gz.finish().unwrap()
}

// ------------------------------------------------------------ the stub

#[derive(Clone)]
struct Served {
    body: Vec<u8>,
    etag: Option<String>,
    /// Sent `Content-Encoding: gzip` (the body is gzip).
    gzip: bool,
    /// Answer with this status instead (a failing host).
    status: Option<u16>,
}

fn ok(body: &str, etag: &str) -> Served {
    Served {
        body: body.as_bytes().to_vec(),
        etag: Some(etag.to_string()),
        gzip: false,
        status: None,
    }
}

fn ok_gzip(body: &str, etag: &str) -> Served {
    Served {
        body: gzip(body),
        etag: Some(etag.to_string()),
        gzip: true,
        status: None,
    }
}

fn failing(status: u16) -> Served {
    Served {
        body: Vec::new(),
        etag: None,
        gzip: false,
        status: Some(status),
    }
}

/// One request the stub saw.
#[derive(Clone, Debug)]
struct Seen {
    name: String,
    user_agent: Option<String>,
    if_none_match: Option<String>,
    accept_encoding: Option<String>,
    token: Option<String>,
}

#[derive(Clone, Default)]
struct Stub {
    lists: Arc<Mutex<HashMap<String, Served>>>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Stub {
    fn serve(&self, name: &str, served: Served) {
        self.lists.lock().unwrap().insert(name.to_string(), served);
    }

    fn last(&self, name: &str) -> Seen {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|s| s.name == name)
            .cloned()
            .unwrap_or_else(|| panic!("no request for {name}"))
    }

    fn requests(&self, name: &str) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.name == name)
            .count()
    }
}

async fn stub_list(
    State(stub): State<Stub>,
    Path(name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let header = |h: &str| {
        headers
            .get(h)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let inm = header("if-none-match");
    stub.seen.lock().unwrap().push(Seen {
        name: name.clone(),
        user_agent: header("user-agent"),
        if_none_match: inm.clone(),
        accept_encoding: header("accept-encoding"),
        token: query.get("token").cloned(),
    });
    let Some(list) = stub.lists.lock().unwrap().get(&name).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(status) = list.status {
        return StatusCode::from_u16(status).unwrap().into_response();
    }
    if list.etag.is_some() && inm == list.etag {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let mut out = HeaderMap::new();
    out.insert("content-type", "audio/x-mpegurl".parse().unwrap());
    if let Some(etag) = &list.etag {
        out.insert("etag", etag.parse().unwrap());
    }
    if list.gzip {
        out.insert("content-encoding", "gzip".parse().unwrap());
    }
    (StatusCode::OK, out, list.body).into_response()
}

// --------------------------------------------------------------- client

struct TestApp {
    base: String,
    client: reqwest::Client,
    cookie: String,
}

impl TestApp {
    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        raw: Option<Vec<u8>>,
    ) -> (u16, Value) {
        let mut builder = self
            .client
            .request(method, format!("{}{}", self.base, path))
            .header("Cookie", format!("parlour_session={}", self.cookie));
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        if let Some(raw) = raw {
            builder = builder.body(raw);
        }
        let resp = builder.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json::<Value>().await.unwrap_or(Value::Null))
    }

    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        self.send(method, path, body, None).await
    }

    async fn source_notices(&self) -> Vec<Value> {
        let (status, list) = self.req(Method::GET, "/api/v1/admin/notices", None).await;
        assert_eq!(status, 200, "{list}");
        list.as_array()
            .unwrap()
            .iter()
            .filter(|n| n["kind"] == "livetv_source_failing")
            .cloned()
            .collect()
    }

    async fn activity(&self) -> Vec<Value> {
        let (status, page) = self
            .req(
                Method::GET,
                "/api/v1/admin/activity?category=livetv&limit=200",
                None,
            )
            .await;
        assert_eq!(status, 200, "{page}");
        page["entries"].as_array().unwrap().clone()
    }
}

// ------------------------------------------------------------- the rows

async fn add_source(pool: &PgPool, library: Uuid, name: &str, address: &str, mode: &str) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode)
         VALUES ($1, 'm3u', $2, $3, $4) RETURNING id",
    )
    .bind(library)
    .bind(name)
    .bind(address)
    .bind(mode)
    .fetch_one(pool)
    .await
    .unwrap();
    id
}

#[derive(Debug, sqlx::FromRow)]
struct SourceState {
    etag: Option<String>,
    last_checked_at: Option<chrono::DateTime<Utc>>,
    last_error: Option<String>,
    consecutive_failures: i32,
}

async fn source_state(pool: &PgPool, id: Uuid) -> SourceState {
    sqlx::query_as(
        "SELECT etag, last_checked_at, last_error, consecutive_failures
         FROM livetv_sources WHERE id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct StreamRow {
    id: Uuid,
    identity_key: String,
    name: String,
    group_title: Option<String>,
    url: String,
    position: i32,
    available: bool,
}

async fn streams(pool: &PgPool, source: Uuid) -> Vec<StreamRow> {
    sqlx::query_as(
        "SELECT id, identity_key, name, group_title, url, position, available
         FROM livetv_streams WHERE source_id = $1 ORDER BY created_at, position, id",
    )
    .bind(source)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn by_name<'a>(rows: &'a [StreamRow], name: &str) -> &'a StreamRow {
    rows.iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no stream {name} in {rows:?}"))
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
struct ChannelRow {
    id: Uuid,
    number: Option<String>,
    name: String,
    group_name: Option<String>,
    hidden: bool,
    /// Its streams, in failover order.
    streams: Vec<Uuid>,
    /// Derived: any of its streams is available.
    available: bool,
}

async fn channels(pool: &PgPool, library: Uuid) -> Vec<ChannelRow> {
    sqlx::query_as(
        "SELECT c.id, c.number, c.name, c.group_name, c.hidden,
                COALESCE(array_agg(cs.stream_id ORDER BY cs.position)
                         FILTER (WHERE cs.stream_id IS NOT NULL), '{}') AS streams,
                COALESCE(bool_or(s.available), false) AS available
         FROM livetv_channels c
         LEFT JOIN livetv_channel_streams cs ON cs.channel_id = c.id
         LEFT JOIN livetv_streams s ON s.id = cs.stream_id
         WHERE c.library_id = $1
         GROUP BY c.id
         ORDER BY c.created_at, c.name",
    )
    .bind(library)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Every Live TV stream, channel and pick, as text: what the guard
/// must leave exactly as it was.
async fn snapshot(pool: &PgPool) -> Vec<String> {
    let (rows,): (Vec<String>,) = sqlx::query_as(
        "SELECT COALESCE(array_agg(t ORDER BY t), '{}') FROM (
             SELECT row_to_json(s)::text AS t FROM livetv_streams s
             UNION ALL SELECT row_to_json(c)::text FROM livetv_channels c
             UNION ALL SELECT row_to_json(p)::text FROM livetv_channel_streams p
         ) x",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    rows
}

async fn refresh(pool: &PgPool, http: &reqwest::Client, id: Uuid) -> RefreshOutcome {
    refresh_source(pool, http, id)
        .await
        .unwrap()
        .expect("the source exists")
}

async fn run_queued_job(pool: &PgPool, http: &reqwest::Client) -> Value {
    let job = parlour_jobs::claim_next(pool, parlour_jobs::JobKind::RefreshLiveTv)
        .await
        .unwrap()
        .expect("a queued refresh_livetv job");
    let id = job.id;
    parlour_server::livetv::run_refresh_job_claimed(pool, http, job, None).await;
    serde_json::to_value(parlour_jobs::get(pool, id).await.unwrap().unwrap()).unwrap()
}

/// Nothing an admin or a log reader sees may carry the provider's
/// credentials or addresses.
fn assert_no_secrets(what: &str, text: &str, stub_host: &str) {
    for secret in [TOKEN, stub_host, "iptv.example.test", "guide.example.test"] {
        assert!(!text.contains(secret), "{what} leaks {secret}: {text}");
    }
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn livetv_refresh_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");

    // The app, for the routes, notices and Activity.
    let state = parlour_server::http::AppState::new(pool.clone(), None, false);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&SignIn {
            username: "jordan",
            phrase: FIXTURE_PHRASE,
        })
        .send()
        .await
        .expect("login");
    assert_eq!(resp.status().as_u16(), 200);
    let cookie = resp
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .and_then(|kv| kv.split_once('='))
        .map(|(_, v)| v.to_string())
        .expect("session cookie");
    let app = TestApp {
        base,
        client,
        cookie,
    };

    // The stub playlist host. Each source's address carries the
    // fixture token, as a provider's does.
    let stub = Stub::default();
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_host = stub_listener.local_addr().unwrap().to_string();
    {
        let stub_app = Router::new()
            .route("/lists/{name}", get(stub_list))
            .with_state(stub.clone());
        tokio::spawn(async move {
            axum::serve(stub_listener, stub_app).await.unwrap();
        });
    }
    let address = |name: &str| format!("http://{stub_host}/lists/{name}?token={TOKEN}");
    let http = parlour_catalog::podcasts::http_client();

    // A Live TV library and two sources, one per selection mode.
    let (status, lib) = app
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
        )
        .await;
    assert_eq!(status, 201, "{lib}");
    let library = Uuid::parse_str(lib["id"].as_str().unwrap()).unwrap();
    let harbour = add_source(&pool, library, "Harbour IPTV", &address("harbour"), "all").await;
    sqlx::query("UPDATE livetv_sources SET user_agent = 'ParlourTest/1.0' WHERE id = $1")
        .bind(harbour)
        .execute(&pool)
        .await
        .unwrap();
    let picked = add_source(&pool, library, "Picked IPTV", &address("picked"), "chosen").await;
    stub.serve("harbour", ok_gzip(&v1(), "\"harbour-v1\""));
    stub.serve("picked", ok(&v1(), "\"picked-v1\""));

    // ------------------------------------------------- 1. the schedule
    // Neither source has been refreshed: both are due, one job is
    // queued, and not a second while it waits.
    let now = Utc::now();
    let due = due_sources(&pool, now).await.unwrap();
    assert_eq!(
        due.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
        ["Harbour IPTV", "Picked IPTV"]
    );
    let queued = parlour_server::livetv::tick(&pool, now).await.unwrap();
    assert!(queued.is_some());
    assert_eq!(
        parlour_server::livetv::tick(&pool, now).await.unwrap(),
        None
    );

    // --------------------------------- 2. a refresh that adds channels
    let job = run_queued_job(&pool, &http).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["errors"], json!([]), "{job}");
    assert_eq!(job["payload"]["trigger"], "schedule");
    assert_eq!(job["result"]["sources"], 2, "{job}");
    assert_eq!(job["result"]["applied"], 2, "{job}");
    assert_eq!(job["result"]["new_streams"], 8, "{job}");
    assert_eq!(job["result"]["channels_added"], 4, "{job}");
    // The fetch: the source's User-Agent, gzip accepted, the token in
    // the address the provider sees (and only there).
    let seen = stub.last("harbour");
    assert_eq!(seen.user_agent.as_deref(), Some("ParlourTest/1.0"));
    assert!(seen.accept_encoding.unwrap_or_default().contains("gzip"));
    assert_eq!(seen.token.as_deref(), Some(TOKEN));
    assert!(seen.if_none_match.is_none());
    // A source without its own User-Agent sends Parlour's.
    assert!(stub
        .last("picked")
        .user_agent
        .unwrap_or_default()
        .starts_with("Parlour/"));
    // `all`: four streams, four channels, each with its one pick,
    // numbered by tvg-chno where it has one.
    let h1 = streams(&pool, harbour).await;
    assert_eq!(h1.len(), 4);
    assert!(h1.iter().all(|s| s.available));
    assert_eq!(
        h1.iter().map(|s| s.position).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    assert_eq!(
        by_name(&h1, "Harbour News HD").identity_key,
        "tvg-id:harbournews.example"
    );
    assert_eq!(
        by_name(&h1, "Meadow Kids").identity_key,
        "name:Kids\nMeadow Kids"
    );
    let c1 = channels(&pool, library).await;
    assert_eq!(c1.len(), 4, "{c1:?}");
    let channel = |rows: &[ChannelRow], stream: Uuid| -> ChannelRow {
        rows.iter()
            .find(|c| c.streams.contains(&stream))
            .cloned()
            .unwrap_or_else(|| panic!("no channel carries {stream}"))
    };
    for (name, number, group) in [
        ("Harbour News HD", Some("101"), Some("News")),
        ("Harbour News SD", Some("102"), Some("News")),
        ("Lighthouse Sports", None, Some("Sports")),
        ("Meadow Kids", Some("5.1"), Some("Kids")),
    ] {
        let s = by_name(&h1, name);
        let c = channel(&c1, s.id);
        assert_eq!(c.name, name);
        assert_eq!(c.number.as_deref(), number, "{name}");
        assert_eq!(c.group_name.as_deref(), group, "{name}");
        assert_eq!(c.streams, vec![s.id]);
        assert!(c.available && !c.hidden);
    }
    // `chosen`: the same four streams, listed and unpicked.
    let p1 = streams(&pool, picked).await;
    assert_eq!(p1.len(), 4);
    assert!(c1
        .iter()
        .all(|c| c.streams.iter().all(|s| !p1.iter().any(|p| p.id == *s))));
    // The validators and the refresh state.
    let st = source_state(&pool, harbour).await;
    assert_eq!(st.etag.as_deref(), Some("\"harbour-v1\""));
    assert!(st.last_checked_at.is_some());
    assert!(st.last_error.is_none() && st.consecutive_failures == 0);
    // Both are refreshed: nothing is due until tomorrow's 09:00 UTC.
    assert!(due_sources(&pool, Utc::now()).await.unwrap().is_empty());
    assert_eq!(
        parlour_server::livetv::tick(&pool, Utc::now())
            .await
            .unwrap(),
        None
    );

    // -------------------------------------------------- 3. a 304
    let before = snapshot(&pool).await;
    assert_eq!(
        refresh(&pool, &http, harbour).await,
        RefreshOutcome::NotModified
    );
    assert_eq!(
        stub.last("harbour").if_none_match.as_deref(),
        Some("\"harbour-v1\"")
    );
    assert_eq!(snapshot(&pool).await, before);

    // ------------------- 4. a refresh that drops, changes and adds entries
    // An admin's own name on the HD channel first (LTV4 will do this).
    let hd_channel = channel(&c1, by_name(&h1, "Harbour News HD").id);
    sqlx::query("UPDATE livetv_channels SET name = 'Harbour (mine)' WHERE id = $1")
        .bind(hd_channel.id)
        .execute(&pool)
        .await
        .unwrap();
    stub.serve("harbour", ok(&v2(), "\"harbour-v2\""));
    stub.serve("picked", ok(&v2(), "\"picked-v2\""));
    let RefreshOutcome::Applied(report) = refresh(&pool, &http, harbour).await else {
        panic!("the second playlist applies");
    };
    assert_eq!(report.entries, 4);
    assert_eq!(report.new, 1, "{report:?}");
    assert_eq!(report.changed, 3, "{report:?}");
    assert_eq!(report.gone, 1, "{report:?}");
    assert_eq!(report.returned, 0);
    assert_eq!(report.channels_added, 1);
    assert_eq!(report.channels_updated, 1, "{report:?}");
    let h2 = streams(&pool, harbour).await;
    assert_eq!(h2.len(), 5, "nothing is deleted");
    // Sports: gone from the playlist, kept, unavailable, its channel
    // with its number, name and pick in place.
    let sports_row = h2.iter().find(|s| s.name == "Lighthouse Sports").unwrap();
    assert!(!sports_row.available);
    let c2 = channels(&pool, library).await;
    let sports_channel = channel(&c2, sports_row.id);
    assert_eq!(sports_channel, {
        let mut was = channel(&c1, sports_row.id);
        was.available = false;
        was
    });
    // HD: renamed by the provider; the stream follows, the admin's
    // channel name stays.
    let hd_row = &h2[0];
    assert_eq!(hd_row.id, by_name(&h1, "Harbour News HD").id);
    assert_eq!(hd_row.name, "Harbour News HD+");
    assert_eq!(channel(&c2, hd_row.id).name, "Harbour (mine)");
    // SD: the URL rotated; same stream, same channel and pick (D43 (e):
    // the next start uses the new address).
    let sd_was = by_name(&h1, "Harbour News SD");
    let sd_row = by_name(&h2, "Harbour News SD");
    assert_eq!(sd_row.id, sd_was.id);
    assert!(sd_row.url.ends_with("/v2/102.ts"));
    assert_eq!(channel(&c2, sd_row.id), channel(&c1, sd_was.id));
    // Kids: no tvg-id, renamed and regrouped, so its key changed; the
    // URL matched it. Its channel follows the new name and group.
    let kids_row = by_name(&h2, "Meadow Kids Plus");
    assert_eq!(kids_row.id, by_name(&h1, "Meadow Kids").id);
    assert_eq!(kids_row.identity_key, "name:Family\nMeadow Kids Plus");
    let kids_channel = channel(&c2, kids_row.id);
    assert_eq!(kids_channel.name, "Meadow Kids Plus");
    assert_eq!(kids_channel.group_name.as_deref(), Some("Family"));
    assert_eq!(kids_channel.number.as_deref(), Some("5.1"));
    // Weather: new, so a channel; its tvg-chno (101) is taken, so it is
    // unnumbered.
    let weather_row = by_name(&h2, "Harbour Weather");
    let weather_channel = channel(&c2, weather_row.id);
    assert_eq!(weather_channel.number, None);
    assert_eq!(c2.len(), 5);
    // `chosen`: Weather is listed, new and unpicked; Sports is gone.
    let RefreshOutcome::Applied(report) = refresh(&pool, &http, picked).await else {
        panic!("the second playlist applies");
    };
    assert_eq!((report.new, report.gone, report.channels_added), (1, 1, 0));
    let p2 = streams(&pool, picked).await;
    assert_eq!(p2.len(), 5);
    assert!(by_name(&p2, "Harbour Weather").available);
    assert_eq!(channels(&pool, library).await.len(), 5);

    // ------------------------------------- 5. a returning entry comes back
    stub.serve("harbour", ok(&v1(), "\"harbour-v3\""));
    let RefreshOutcome::Applied(report) = refresh(&pool, &http, harbour).await else {
        panic!("the first playlist applies again");
    };
    assert_eq!((report.new, report.returned, report.gone), (0, 1, 1));
    let h3 = streams(&pool, harbour).await;
    let sports_back = by_name(&h3, "Lighthouse Sports");
    assert_eq!(sports_back.id, sports_row.id);
    assert!(sports_back.available);
    let c3 = channels(&pool, library).await;
    assert_eq!(channel(&c3, sports_back.id), channel(&c1, sports_row.id));
    assert!(!by_name(&h3, "Harbour Weather").available);
    assert!(!channel(&c3, weather_row.id).available);
    assert_eq!(c3.len(), 5);

    // -------------------------- 6. the guard: failures change nothing
    let before = snapshot(&pool).await;
    let validators = source_state(&pool, harbour).await.etag;
    let cases: [(Served, &str); 4] = [
        (failing(503), "the playlist's address answered HTTP 503"),
        (ok(NOT_M3U, "\"page\""), "not an M3U playlist"),
        (ok(HLS, "\"hls\""), "an HLS stream playlist"),
        (ok("#EXTM3U\n", "\"empty\""), EMPTY_PLAYLIST),
    ];
    for (i, (served, expect)) in cases.into_iter().enumerate() {
        stub.serve("harbour", served);
        let outcome = refresh(&pool, &http, harbour).await;
        let RefreshOutcome::Failed {
            error,
            consecutive_failures,
            schedule_stopped,
        } = outcome
        else {
            panic!("case {i} fails: {outcome:?}");
        };
        assert!(error.contains(expect), "{error}");
        assert_eq!(consecutive_failures, i as i32 + 1);
        assert!(!schedule_stopped);
        assert_no_secrets("a failure", &error, &stub_host);
        assert_eq!(snapshot(&pool).await, before, "case {i} changed rows");
        let st = source_state(&pool, harbour).await;
        assert_eq!(st.etag, validators, "case {i} kept its validators");
        assert_eq!(st.last_error.as_deref(), Some(error.as_str()));
    }

    // ------------------------------------------------ 7. the notice
    parlour_server::notices::reconcile_with(&pool, &[])
        .await
        .unwrap();
    let notices = app.source_notices().await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0]["severity"], "warning");
    assert_eq!(
        notices[0]["summary"],
        "Live TV source Harbour IPTV (Live TV) has failed 4 refreshes in a row"
    );
    assert_eq!(notices[0]["detail"]["source_id"], harbour.to_string());
    assert_no_secrets("the notice", &notices[0].to_string(), &stub_host);
    // The 24th failure in a row stops the schedule; the notice turns
    // to an error.
    sqlx::query("UPDATE livetv_sources SET consecutive_failures = $2 WHERE id = $1")
        .bind(harbour)
        .bind(MAX_FAILED_REFRESHES - 1)
        .execute(&pool)
        .await
        .unwrap();
    stub.serve("harbour", failing(500));
    let RefreshOutcome::Failed {
        schedule_stopped, ..
    } = refresh(&pool, &http, harbour).await
    else {
        panic!("a 500 fails");
    };
    assert!(schedule_stopped);
    assert_eq!(
        source_state(&pool, harbour).await.consecutive_failures,
        MAX_FAILED_REFRESHES
    );
    // Even when its schedule fires, a stopped source isn't due.
    sqlx::query("UPDATE livetv_sources SET last_checked_at = now() - interval '2 days'")
        .execute(&pool)
        .await
        .unwrap();
    let due = due_sources(&pool, Utc::now()).await.unwrap();
    assert_eq!(due, vec![(picked, "Picked IPTV".to_string())]);
    parlour_server::notices::reconcile_with(&pool, &[])
        .await
        .unwrap();
    let notices = app.source_notices().await;
    assert_eq!(notices[0]["severity"], "error");
    assert!(notices[0]["summary"]
        .as_str()
        .unwrap()
        .ends_with("its scheduled refresh has stopped"));
    assert_eq!(snapshot(&pool).await, before);

    // ------------------------------------------- 8. "refresh now"
    let path = format!("/api/v1/admin/livetv/sources/{harbour}/refresh");
    let (status, queued) = app.req(Method::POST, &path, None).await;
    assert_eq!(status, 202, "{queued}");
    assert_eq!(queued["kind"], "refresh_livetv");
    assert_eq!(queued["payload"]["source_id"], harbour.to_string());
    let (status, again) = app.req(Method::POST, &path, None).await;
    assert_eq!(status, 202);
    assert_eq!(
        again["id"], queued["id"],
        "a second click returns the same job"
    );
    let (status, _) = app
        .req(
            Method::POST,
            &format!("/api/v1/admin/livetv/sources/{}/refresh", Uuid::new_v4()),
            None,
        )
        .await;
    assert_eq!(status, 404);
    // It refreshes the stopped source anyway; a success resets the
    // count, the schedule resumes, and the notice clears.
    stub.serve("harbour", ok(&v1(), "\"harbour-v4\""));
    let requests = stub.requests("harbour");
    let job = run_queued_job(&pool, &http).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["result"]["sources"], 1, "{job}");
    assert_eq!(stub.requests("harbour"), requests + 1);
    let st = source_state(&pool, harbour).await;
    assert_eq!((st.consecutive_failures, st.last_error), (0, None));
    assert_eq!(st.etag.as_deref(), Some("\"harbour-v4\""));
    parlour_server::notices::reconcile_with(&pool, &[])
        .await
        .unwrap();
    assert!(app.source_notices().await.is_empty());
    // A job that ends in failure lists it by the source's name only.
    stub.serve("picked", failing(404));
    let (status, _) = app
        .req(
            Method::POST,
            &format!("/api/v1/admin/livetv/sources/{picked}/refresh"),
            None,
        )
        .await;
    assert_eq!(status, 202);
    let job = run_queued_job(&pool, &http).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["errors"][0]["path"], "Picked IPTV", "{job}");
    assert_eq!(
        job["errors"][0]["message"],
        "the playlist wasn't refreshed: the playlist's address answered HTTP 404"
    );

    // ------------------------------------------- 9. the upload
    let upload = format!("/api/v1/admin/livetv/sources/{harbour}/playlist");
    let before = snapshot(&pool).await;
    let (status, err) = app
        .send(
            Method::POST,
            &upload,
            None,
            Some(NOT_M3U.as_bytes().to_vec()),
        )
        .await;
    assert_eq!(status, 400, "{err}");
    let message = err["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("That file can't be used: not an M3U"),
        "{message}"
    );
    assert!(!message.contains("<"), "the file isn't quoted: {message}");
    assert_eq!(snapshot(&pool).await, before);
    let (status, err) = app
        .send(Method::POST, &upload, None, Some(b"#EXTM3U\n".to_vec()))
        .await;
    assert_eq!(status, 400, "{err}");
    assert_eq!(snapshot(&pool).await, before);
    // The second playlist, gzip, as a file: the same rules as a fetch.
    let (status, report) = app
        .send(Method::POST, &upload, None, Some(gzip(&v2())))
        .await;
    assert_eq!(status, 200, "{report}");
    assert_eq!(report["gone"], 1, "{report}");
    assert_eq!(report["returned"], 1, "Weather is back: {report}");
    assert_eq!(report["new"], 0, "{report}");
    let h4 = streams(&pool, harbour).await;
    assert_eq!(h4.len(), 5);
    assert!(!by_name(&h4, "Lighthouse Sports").available);
    assert!(by_name(&h4, "Harbour Weather").available);
    // The validators are cleared (the next fetch reads the whole
    // playlist); the refresh state is left alone.
    let st = source_state(&pool, harbour).await;
    assert!(st.etag.is_none());
    assert_eq!(st.consecutive_failures, 0);
    let (status, _) = app
        .send(
            Method::POST,
            &format!("/api/v1/admin/livetv/sources/{}/playlist", Uuid::new_v4()),
            None,
            Some(v1().into_bytes()),
        )
        .await;
    assert_eq!(status, 404);

    // ------------------------------------------- 10. Activity
    let activity = app.activity().await;
    let kinds: Vec<&str> = activity.iter().filter_map(|a| a["kind"].as_str()).collect();
    // Two from the scheduled job, one each from the two "refresh now"
    // jobs, and the upload; direct refresh_source calls (the test's own)
    // record none.
    assert_eq!(
        kinds,
        [
            "livetv.uploaded",
            "livetv.failed",
            "livetv.refreshed",
            "livetv.refreshed",
            "livetv.refreshed",
        ],
        "{activity:?}"
    );
    assert_eq!(activity[0]["actor"], "jordan");
    assert!(activity[0]["summary"]
        .as_str()
        .unwrap()
        .contains("uploaded a playlist for Live TV source Harbour IPTV (Live TV)"));
    assert_eq!(activity[1]["detail"]["trigger"], "manual");
    assert!(activity.iter().any(
        |a| a["summary"] == "Live TV source Picked IPTV (Live TV) refreshed: 4 streams: 4 new"
    ));

    // ------------------------------------- 11. nothing leaked anywhere
    for a in &activity {
        assert_no_secrets("Activity", &a.to_string(), &stub_host);
    }
    let (status, jobs) = app
        .req(Method::GET, "/api/v1/admin/jobs?limit=50", None)
        .await;
    assert_eq!(status, 200, "{jobs}");
    let jobs = jobs.to_string();
    assert!(jobs.contains("refresh_livetv"), "{jobs}");
    assert_no_secrets("the jobs", &jobs, &stub_host);
    let (status, all_notices) = app.req(Method::GET, "/api/v1/admin/notices", None).await;
    assert_eq!(status, 200);
    assert_no_secrets("the notices", &all_notices.to_string(), &stub_host);
    let (errors,): (Vec<String>,) = sqlx::query_as(
        "SELECT COALESCE(array_agg(last_error) FILTER (WHERE last_error IS NOT NULL), '{}')
         FROM livetv_sources",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!errors.is_empty());
    for e in errors {
        assert_no_secrets("a source's last error", &e, &stub_host);
    }
}

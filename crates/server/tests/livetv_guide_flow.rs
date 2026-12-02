//! End-to-end test of LTV5 (the Live TV guide, XMLTV, D43) against a
//! real Postgres and a local stub host that serves a playlist and its
//! guides (every address in it, and in the guides, is a fixture: the
//! stub's loopback address or an `.example.test` host):
//!
//! - suggestions: the playlist's `url-tvg` is offered (its host and a
//!   key, never the address) and added only when the admin picks it;
//! - the add form's checks; the first refresh queued at once on its
//!   own job kind (`refresh_livetv_guide`);
//! - a gzipped guide applied: guide channels, programmes kept to the
//!   window (about 6 hours back), and the channels matched by `tvg-id`
//!   (ignoring case), then by normalised name (`FHD` ignored), with the
//!   unmatched one listed; what is on now;
//! - a 304; one Activity entry per refresh;
//! - two guide sources and their priority (lower first, `tvg-id`
//!   beating a name in a higher source), changed by the admin;
//! - the override by hand (a guide channel, "no guide"), kept across
//!   refreshes, and handed back to automatic matching;
//! - the guard: a failed fetch, an HTML page, a cut-off guide and an
//!   empty one each keep the old guide byte for byte; the notice at 3
//!   and its clearing;
//! - a channel the guide drops keeps its link; programmes are replaced
//!   from the first new start on;
//! - an uploaded guide, and a refused one;
//! - a channel a playlist refresh adds is matched at once;
//! - the 15-minute prune, the schedule's tick;
//! - removing a guide source hands its links back to matching;
//! - the token and the stub's address appear in no response, job,
//!   notice, Activity entry or `last_error`.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test livetv_guide_flow -- --ignored

use std::collections::HashMap;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Duration, DurationRound, Utc};
use reqwest::Method;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// The fixture token every flow uses for a provider credential.
const TOKEN: &str = "fake-feed-token";
/// The admin's fixture sign-in phrase.
const FIXTURE_PHRASE: &str = "admin-pass-123";

/// `POST /api/v1/auth/login`, typed, so a password key never sits
/// beside a variable in this file.
#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(bytes).unwrap();
    gz.finish().unwrap()
}

// ------------------------------------------------------------ the stub

#[derive(Clone)]
struct Served {
    body: Vec<u8>,
    etag: Option<String>,
    status: Option<u16>,
}

fn ok(body: Vec<u8>, etag: &str) -> Served {
    Served {
        body,
        etag: Some(etag.to_string()),
        status: None,
    }
}

fn failing(status: u16) -> Served {
    Served {
        body: Vec::new(),
        etag: None,
        status: Some(status),
    }
}

#[derive(Clone, Default)]
struct Stub {
    files: Arc<Mutex<HashMap<String, Served>>>,
}

impl Stub {
    fn serve(&self, name: &str, served: Served) {
        self.files.lock().unwrap().insert(name.to_string(), served);
    }
}

async fn stub_file(
    State(stub): State<Stub>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Response {
    let inm = headers
        .get("if-none-match")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let Some(file) = stub.files.lock().unwrap().get(&name).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(status) = file.status {
        return StatusCode::from_u16(status).unwrap().into_response();
    }
    if file.etag.is_some() && inm == file.etag {
        return StatusCode::NOT_MODIFIED.into_response();
    }
    let mut out = HeaderMap::new();
    if let Some(etag) = &file.etag {
        out.insert("etag", etag.parse().unwrap());
    }
    (StatusCode::OK, out, file.body).into_response()
}

// ------------------------------------------------------------ guides

/// One guide channel: its XMLTV id and display names.
struct GuideChannel<'a> {
    id: &'a str,
    names: &'a [&'a str],
}

/// The first programme hour the fixture guides list: ten hours before
/// the current hour.
fn first_hour(now: DateTime<Utc>) -> DateTime<Utc> {
    now.duration_trunc(Duration::hours(1)).unwrap() - Duration::hours(10)
}

fn xmltv_time(t: DateTime<Utc>) -> String {
    t.format("%Y%m%d%H%M%S +0000").to_string()
}

/// An XMLTV guide: each channel, with hourly programmes `<prefix> <n>`
/// from `first_hour` for `hours` hours.
fn guide_xml(
    now: DateTime<Utc>,
    channels: &[GuideChannel<'_>],
    prefix: &str,
    hours: i64,
) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tv generator-info-name=\"fixture\">\n",
    );
    for c in channels {
        xml.push_str(&format!("<channel id=\"{}\">", c.id));
        for n in c.names {
            xml.push_str(&format!("<display-name>{n}</display-name>"));
        }
        xml.push_str("<icon src=\"https://img.example.test/logo.png\"/></channel>\n");
    }
    let first = first_hour(now);
    for c in channels {
        for h in 0..hours {
            let start = first + Duration::hours(h);
            xml.push_str(&format!(
                "<programme start=\"{}\" stop=\"{}\" channel=\"{}\"><title>{prefix} {h}</title>\
                 <desc>About {prefix} {h}.</desc><category>News</category>\
                 <episode-num system=\"xmltv_ns\">0.{h}.</episode-num></programme>\n",
                xmltv_time(start),
                xmltv_time(start + Duration::hours(1)),
                c.id
            ));
        }
    }
    xml.push_str("</tv>\n");
    xml
}

/// How many of `hours` hourly programmes from `first_hour` the window
/// keeps: those ending more than six hours ago.
fn kept(now: DateTime<Utc>, hours: i64) -> i64 {
    let from = now - Duration::hours(6);
    let first = first_hour(now);
    (0..hours)
        .filter(|h| first + Duration::hours(h + 1) > from)
        .count() as i64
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

    async fn ok(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (status, value) = self.req(method, path, body).await;
        assert!((200..300).contains(&status), "{path}: {status} {value}");
        value
    }

    async fn guide_notices(&self) -> Vec<Value> {
        let list = self.ok(Method::GET, "/api/v1/admin/notices", None).await;
        list.as_array()
            .unwrap()
            .iter()
            .filter(|n| n["kind"] == "livetv_guide_failing")
            .cloned()
            .collect()
    }

    async fn activity(&self) -> Vec<Value> {
        let page = self
            .ok(
                Method::GET,
                "/api/v1/admin/activity?category=livetv&limit=200",
                None,
            )
            .await;
        page["entries"].as_array().cloned().unwrap_or_default()
    }
}

/// Run every queued `refresh_livetv` job (playlists); their rows.
async fn run_playlist_jobs(pool: &PgPool, http: &reqwest::Client) -> Vec<Value> {
    let mut out = Vec::new();
    while let Some(job) = parlour_jobs::claim_next(pool, parlour_jobs::JobKind::RefreshLiveTv)
        .await
        .unwrap()
    {
        let id = job.id;
        parlour_server::livetv::run_refresh_job_claimed(pool, http, job, None).await;
        let row =
            serde_json::to_value(parlour_jobs::get(pool, id).await.unwrap().unwrap()).unwrap();
        assert_eq!(row["status"], "succeeded", "{row}");
        out.push(row);
    }
    out
}

/// Run every queued `refresh_livetv_guide` job; their rows.
async fn run_guide_jobs(pool: &PgPool, http: &reqwest::Client) -> Vec<Value> {
    let mut out = Vec::new();
    while let Some(job) = parlour_jobs::claim_next(pool, parlour_jobs::JobKind::RefreshLiveTvGuide)
        .await
        .unwrap()
    {
        let id = job.id;
        parlour_server::livetv_guide::run_guide_job_claimed(pool, http, job).await;
        let row =
            serde_json::to_value(parlour_jobs::get(pool, id).await.unwrap().unwrap()).unwrap();
        assert_eq!(row["status"], "succeeded", "{row}");
        out.push(row);
    }
    out
}

/// "Refresh now" for a guide, run at once; the job's row.
async fn refresh(app: &TestApp, pool: &PgPool, http: &reqwest::Client, source: &str) -> Value {
    let (status, job) = app
        .req(
            Method::POST,
            &format!("/api/v1/admin/livetv/guide-sources/{source}/refresh"),
            None,
        )
        .await;
    assert_eq!(status, 202, "{job}");
    assert_eq!(job["kind"], "refresh_livetv_guide");
    let jobs = run_guide_jobs(pool, http).await;
    assert_eq!(jobs.len(), 1);
    jobs.into_iter().next().unwrap()
}

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("an id").to_string()
}

/// A channel of the guide overview, by name.
fn channel<'a>(overview: &'a Value, name: &str) -> &'a Value {
    overview["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {overview}"))
}

/// (how it matched, the XMLTV id, the guide source) of a channel.
fn link(overview: &Value, name: &str) -> (Option<String>, Option<String>, Option<String>) {
    let c = channel(overview, name);
    (
        c["guide_match"].as_str().map(str::to_string),
        c["guide"]["xmltv_id"].as_str().map(str::to_string),
        c["guide"]["source"].as_str().map(str::to_string),
    )
}

fn l(
    kind: Option<&str>,
    id: Option<&str>,
    source: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    (
        kind.map(str::to_string),
        id.map(str::to_string),
        source.map(str::to_string),
    )
}

/// Every guide row of the library, for "nothing changed" checks.
async fn snapshot(pool: &PgPool) -> Vec<String> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT row_to_json(x)::text FROM (
             SELECT 'c' AS t, g.id::text, g.xmltv_id AS a, g.display_names::text AS b,
                    g.available::text AS d, g.updated_at::text AS e
             FROM livetv_guide_channels g
             UNION ALL
             SELECT 'p', p.id::text, p.title, p.starts_at::text, p.ends_at::text,
                    p.guide_channel_id::text
             FROM livetv_programmes p
             UNION ALL
             SELECT 'l', c.id::text, c.name, c.guide_channel_id::text, c.guide_match, ''
             FROM livetv_channels c
         ) x ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter().map(|(r,)| r).collect()
}

async fn programmes_of(
    pool: &PgPool,
    source: &str,
    xmltv_id: &str,
) -> Vec<(String, DateTime<Utc>)> {
    sqlx::query_as(
        "SELECT p.title, p.starts_at FROM livetv_programmes p
         JOIN livetv_guide_channels g ON g.id = p.guide_channel_id
         WHERE g.guide_source_id = $1::uuid AND g.xmltv_id = $2
         ORDER BY p.starts_at",
    )
    .bind(source)
    .bind(xmltv_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Nothing an admin or a log reader sees may carry the guide's
/// credentials or its address. A source's own row shows its host.
fn assert_no_secrets(what: &str, text: &str, stub_host: &str) {
    for secret in [TOKEN, "/files/", "/live/", stub_host] {
        assert!(!text.contains(secret), "{what} leaks {secret}: {text}");
    }
}

fn assert_no_address(what: &str, text: &str) {
    for secret in [TOKEN, "/files/", "/live/", "img.example.test"] {
        assert!(!text.contains(secret), "{what} leaks {secret}: {text}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn livetv_guide_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        FIXTURE_PHRASE.to_string(),
    );
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");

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

    let stub = Stub::default();
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_host = stub_listener.local_addr().unwrap().to_string();
    {
        let stub_app = Router::new()
            .route("/files/{name}", get(stub_file))
            .with_state(stub.clone());
        tokio::spawn(async move {
            axum::serve(stub_listener, stub_app).await.unwrap();
        });
    }
    let at = |name: &str| format!("http://{stub_host}/files/{name}?token={TOKEN}");
    let entry = |attrs: &str, name: &str, path: &str| {
        format!("#EXTINF:-1 {attrs},{name}\nhttp://{stub_host}/live/{TOKEN}/{path}\n")
    };
    let playlist = |extra: &str| {
        format!(
            "#EXTM3U url-tvg=\"{}\"\n{}{}{}{}{}{extra}",
            at("main.xml.gz"),
            entry(
                r#"tvg-id="harbournews.example" tvg-chno="1""#,
                "Harbour News",
                "news.ts"
            ),
            entry(
                r#"tvg-id="LIGHTHOUSE.Sports" tvg-chno="2""#,
                "Lighthouse Sports",
                "sports.ts"
            ),
            entry(r#"tvg-chno="3""#, "Meadow Kids FHD", "kids.ts"),
            entry(
                r#"tvg-id="reel.unknown" tvg-chno="4""#,
                "Reel Movies",
                "movies.ts"
            ),
            entry(r#"tvg-chno="5""#, "Quiet Channel", "quiet.ts"),
        )
    };
    let http = parlour_catalog::podcasts::http_client();
    let now = Utc::now();
    let main_channels = [
        GuideChannel {
            id: "harbournews.example",
            names: &["Harbour News HD", "Harbour News"],
        },
        GuideChannel {
            id: "lighthouse.sports",
            names: &["Lighthouse Sports"],
        },
        GuideChannel {
            id: "meadow.kids",
            names: &["Meadow Kids"],
        },
        GuideChannel {
            id: "reel.movies",
            names: &["Reel Movies HD"],
        },
    ];
    let hours = 58; // ten back, two days ahead
    stub.serve(
        "main.xml.gz",
        ok(
            gzip(guide_xml(now, &main_channels, "Main", hours).as_bytes()),
            "\"m1\"",
        ),
    );

    // ------------------------------------------- 0. a playlist's channels
    let lib = app
        .ok(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
        )
        .await;
    let library = id_of(&lib);
    stub.serve("harbour.m3u", ok(playlist("").into_bytes(), "\"p1\""));
    let added = app
        .ok(
            Method::POST,
            &format!("/api/v1/admin/livetv/libraries/{library}/sources"),
            Some(json!({"name": "Harbour IPTV", "address": at("harbour.m3u"),
                        "selection_mode": "all"})),
        )
        .await;
    let playlist_source = id_of(&added);
    run_playlist_jobs(&pool, &http).await;
    let guide_path = format!("/api/v1/admin/livetv/libraries/{library}/guide");
    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_eq!(overview["channels"].as_array().unwrap().len(), 5);
    assert_eq!(overview["counts"]["unmatched"], 5, "no guide yet");

    // ------------------------------------------------ 1. suggestions
    let suggestions_path = format!("/api/v1/admin/livetv/libraries/{library}/guide-suggestions");
    let found = app.ok(Method::GET, &suggestions_path, None).await;
    assert_no_secrets(
        "suggestions",
        &found
            .to_string()
            .replace(&format!("\"host\":\"{stub_host}\""), ""),
        &stub_host,
    );
    let list = found["suggestions"].as_array().unwrap();
    assert_eq!(list.len(), 1, "{found}");
    let suggestion = &list[0];
    assert_eq!(suggestion["source"], "Harbour IPTV");
    assert_eq!(suggestion["host"], stub_host.as_str());
    assert_eq!(suggestion["credentials"], true);
    assert_eq!(suggestion["added"], false);
    let key = suggestion["key"].as_str().unwrap().to_string();
    // Offered, never added by itself.
    let sources_path = format!("/api/v1/admin/livetv/libraries/{library}/guide-sources");
    let sources = app.ok(Method::GET, &sources_path, None).await;
    assert_eq!(sources, json!([]));

    // ------------------------------------------------ 2. the add form
    for (body, want) in [
        (json!({"name": "Main"}), 400),
        (
            json!({"name": "Main", "address": at("main.xml.gz"),
                "suggestion": {"source_id": playlist_source, "key": key}}),
            400,
        ),
        (
            json!({"name": "Main", "address": format!("ftp://{stub_host}/{TOKEN}.xml")}),
            400,
        ),
        (
            json!({"name": "Main", "suggestion": {"source_id": playlist_source,
                                                "key": "0000000000000000"}}),
            400,
        ),
        (json!({"name": "  ", "address": at("main.xml.gz")}), 400),
        (
            json!({"name": "Main", "address": at("main.xml.gz"), "priority": -1}),
            400,
        ),
        (
            json!({"name": "Main", "address": at("main.xml.gz"), "refresh_schedule": "daily"}),
            400,
        ),
    ] {
        let (status, err) = app
            .req(Method::POST, &sources_path, Some(body.clone()))
            .await;
        assert_eq!(status, want, "{body}: {err}");
        assert_no_secrets("an add error", &err.to_string(), &stub_host);
    }
    let created = app
        .ok(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Main guide",
                        "suggestion": {"source_id": playlist_source, "key": key}})),
        )
        .await;
    let main = id_of(&created);
    assert_eq!(
        created["refresh_schedule"], "30 9 * * *",
        "daily at 09:30 UTC"
    );
    assert_eq!(created["priority"], 0);
    assert_eq!(created["host"], stub_host.as_str());
    assert!(created["refresh_job_id"].is_string());
    let (status, _) = app
        .req(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Main guide", "address": at("other.xml")})),
        )
        .await;
    assert_eq!(status, 409, "names are unique in a library");
    let found = app.ok(Method::GET, &suggestions_path, None).await;
    assert_eq!(found["suggestions"][0]["added"], true);
    let (address,): (String,) =
        sqlx::query_as("SELECT address FROM livetv_guide_sources WHERE id = $1::uuid")
            .bind(&main)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(address, at("main.xml.gz"), "the suggestion's own address");

    // ------------------------------------------- 3. the first refresh
    let jobs = run_guide_jobs(&pool, &http).await;
    assert_eq!(jobs.len(), 1, "the first refresh, queued at once");
    assert_eq!(jobs[0]["payload"]["guide_source_id"], main.as_str());
    assert_eq!(jobs[0]["result"]["applied"], 1);
    let per_channel = kept(now, hours);
    assert_eq!(jobs[0]["result"]["programmes"], 4 * per_channel);
    let news = programmes_of(&pool, &main, "harbournews.example").await;
    assert_eq!(news.len() as i64, per_channel);
    assert!(
        news.iter()
            .all(|(_, start)| *start + Duration::hours(1) > now - Duration::hours(6)),
        "the window starts about six hours back"
    );
    let (categories, episode, icon): (Vec<String>, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT p.categories, p.episode_num, g.icon_url FROM livetv_programmes p
         JOIN livetv_guide_channels g ON g.id = p.guide_channel_id
         WHERE g.xmltv_id = 'harbournews.example' ORDER BY p.starts_at LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(categories, ["News"]);
    assert!(episode.unwrap().starts_with("S1 E"));
    assert_eq!(icon.as_deref(), Some("https://img.example.test/logo.png"));

    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_no_address("the overview", &overview.to_string());
    assert_eq!(
        link(&overview, "Harbour News"),
        l(
            Some("tvg_id"),
            Some("harbournews.example"),
            Some("Main guide")
        )
    );
    assert_eq!(
        link(&overview, "Lighthouse Sports"),
        l(
            Some("tvg_id"),
            Some("lighthouse.sports"),
            Some("Main guide")
        ),
        "tvg-id ignores case"
    );
    assert_eq!(
        link(&overview, "Meadow Kids FHD"),
        l(Some("name"), Some("meadow.kids"), Some("Main guide")),
        "FHD is ignored"
    );
    assert_eq!(
        link(&overview, "Reel Movies"),
        l(Some("name"), Some("reel.movies"), Some("Main guide")),
        "an unknown tvg-id falls back to the name"
    );
    assert_eq!(link(&overview, "Quiet Channel"), l(None, None, None));
    assert_eq!(
        overview["counts"],
        json!({"channels": 5, "by_tvg_id": 2, "by_name": 2, "manual": 0,
               "unmatched": 1, "changed": 0})
    );
    let on_now = &channel(&overview, "Harbour News")["now"];
    assert_eq!(on_now["title"], "Main 10", "{on_now}");
    let src = &overview["sources"][0];
    assert_eq!(src["channels"], 4);
    assert_eq!(src["programmes"], 4 * per_channel);
    assert_eq!(src["linked_channels"], 4);
    assert_eq!(src["last_error"], Value::Null);
    let activity = app.activity().await;
    let refreshed: Vec<&Value> = activity
        .iter()
        .filter(|a| a["kind"] == "livetv.guide_refreshed")
        .collect();
    assert_eq!(refreshed.len(), 1);
    assert_eq!(
        refreshed[0]["summary"],
        format!(
            "Live TV guide Main guide (Live TV) refreshed: 4 channels, {} programmes (4 new); \
             4 of 5 channels matched",
            4 * per_channel
        )
    );
    assert!(activity
        .iter()
        .any(|a| a["kind"] == "livetv.guide_source_added"));

    // ------------------------------------------------ 4. a 304
    let job = refresh(&app, &pool, &http, &main).await;
    assert_eq!(job["result"]["not_modified"], 1);
    let activity = app.activity().await;
    assert_eq!(
        activity
            .iter()
            .filter(|a| a["kind"] == "livetv.guide_refreshed")
            .count(),
        2,
        "one entry per refresh"
    );
    assert!(activity[0]["summary"]
        .as_str()
        .unwrap()
        .ends_with("unchanged since the last refresh"));

    // ------------------------------------------- 5. a second guide, priority
    let backup_channels = [
        GuideChannel {
            id: "kids.backup",
            names: &["MEADOW KIDS"],
        },
        GuideChannel {
            id: "quiet.backup",
            names: &["Quiet-Channel"],
        },
        GuideChannel {
            id: "news.backup",
            names: &["Harbour News"],
        },
    ];
    stub.serve(
        "backup.xml",
        ok(
            guide_xml(now, &backup_channels, "Backup", hours).into_bytes(),
            "\"b1\"",
        ),
    );
    let created = app
        .ok(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Backup guide", "address": at("backup.xml"), "priority": 5})),
        )
        .await;
    let backup = id_of(&created);
    run_guide_jobs(&pool, &http).await;
    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_eq!(
        link(&overview, "Meadow Kids FHD"),
        l(Some("name"), Some("meadow.kids"), Some("Main guide")),
        "priority 0 comes before 5"
    );
    assert_eq!(
        link(&overview, "Quiet Channel"),
        l(Some("name"), Some("quiet.backup"), Some("Backup guide"))
    );
    // The admin puts the backup first.
    let changed = app
        .ok(
            Method::PUT,
            &format!("/api/v1/admin/livetv/guide-sources/{main}"),
            Some(json!({"priority": 10})),
        )
        .await;
    assert_eq!(changed["priority"], 10);
    assert!(changed["matching"]["changed"].as_u64().unwrap() >= 1);
    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_eq!(
        link(&overview, "Meadow Kids FHD"),
        l(Some("name"), Some("kids.backup"), Some("Backup guide")),
        "now the backup comes first"
    );
    assert_eq!(
        link(&overview, "Harbour News"),
        l(
            Some("tvg_id"),
            Some("harbournews.example"),
            Some("Main guide")
        ),
        "a tvg-id match beats a name match in a higher source"
    );
    let sources = app.ok(Method::GET, &sources_path, None).await;
    let order: Vec<&str> = sources
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["Backup guide", "Main guide"], "listed by priority");
    assert!(app
        .activity()
        .await
        .iter()
        .any(|a| a["kind"] == "livetv.guide_source_changed"
            && a["summary"].as_str().unwrap().contains("priority 0 → 10")));

    // ------------------------------------------------ 6. by hand
    let picker = app
        .ok(
            Method::GET,
            &format!("/api/v1/admin/livetv/libraries/{library}/guide-channels?q=meadow"),
            None,
        )
        .await;
    let ids: Vec<&str> = picker
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["xmltv_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["kids.backup", "meadow.kids"], "by priority");
    assert_no_address("the picker", &picker.to_string());
    let movies_id = channel(&overview, "Reel Movies")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let quiet_id = channel(&overview, "Quiet Channel")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let backup_news: (Uuid,) =
        sqlx::query_as("SELECT id FROM livetv_guide_channels WHERE xmltv_id = 'news.backup'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let set = app
        .ok(
            Method::PUT,
            &format!("/api/v1/admin/livetv/channels/{movies_id}/guide"),
            Some(json!({"link": "manual", "guide_channel_id": backup_news.0})),
        )
        .await;
    assert_eq!(set["guide_match"], "manual");
    app.ok(
        Method::PUT,
        &format!("/api/v1/admin/livetv/channels/{quiet_id}/guide"),
        Some(json!({"link": "none"})),
    )
    .await;
    for (body, want) in [
        (json!({"link": "manual"}), 400),
        (
            json!({"link": "auto", "guide_channel_id": backup_news.0}),
            400,
        ),
        (
            json!({"link": "manual", "guide_channel_id": Uuid::new_v4()}),
            400,
        ),
    ] {
        let (status, err) = app
            .req(
                Method::PUT,
                &format!("/api/v1/admin/livetv/channels/{movies_id}/guide"),
                Some(body.clone()),
            )
            .await;
        assert_eq!(status, want, "{body}: {err}");
    }
    // Kept by a refresh and a match pass.
    stub.serve(
        "main.xml.gz",
        ok(
            gzip(guide_xml(now, &main_channels, "Main", hours).as_bytes()),
            "\"m2\"",
        ),
    );
    refresh(&app, &pool, &http, &main).await;
    app.ok(
        Method::POST,
        &format!("/api/v1/admin/livetv/libraries/{library}/guide/match"),
        None,
    )
    .await;
    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_eq!(
        link(&overview, "Reel Movies"),
        l(Some("manual"), Some("news.backup"), Some("Backup guide"))
    );
    assert_eq!(
        link(&overview, "Quiet Channel"),
        l(Some("manual"), None, None)
    );
    assert_eq!(overview["counts"]["manual"], 2);
    // Back to automatic: matched again at once.
    let set = app
        .ok(
            Method::PUT,
            &format!("/api/v1/admin/livetv/channels/{quiet_id}/guide"),
            Some(json!({"link": "auto"})),
        )
        .await;
    assert_eq!(set["guide_match"], "name");
    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_eq!(
        link(&overview, "Quiet Channel"),
        l(Some("name"), Some("quiet.backup"), Some("Backup guide"))
    );

    // ------------------------------------------------ 7. the guard
    let before = snapshot(&pool).await;
    let main_xml = guide_xml(now, &main_channels, "Main", hours);
    let cut = main_xml[..main_xml.len() / 2].to_string();
    let cases: Vec<(Served, &str)> = vec![
        (failing(503), "the guide's address answered HTTP 503"),
        (
            ok(
                b"<!DOCTYPE html><html><body>Expired</body></html>".to_vec(),
                "\"h\"",
            ),
            "the file isn't an XMLTV guide",
        ),
        (
            ok(gzip(cut.as_bytes()), "\"c\""),
            "the guide ends before its last element is closed (cut off?)",
        ),
        (
            ok(b"<?xml version=\"1.0\"?><tv></tv>".to_vec(), "\"e\""),
            "the guide lists no channels; nothing was changed",
        ),
    ];
    for (i, (served, want)) in cases.into_iter().enumerate() {
        stub.serve("main.xml.gz", served);
        let job = refresh(&app, &pool, &http, &main).await;
        assert_eq!(job["result"]["failed"], 1, "case {i}");
        assert_no_secrets("a job", &job.to_string(), &stub_host);
        let errors = job["errors"].to_string();
        assert!(errors.contains("Main guide"), "{errors}");
        let (error, failures): (Option<String>, i32) = sqlx::query_as(
            "SELECT last_error, consecutive_failures FROM livetv_guide_sources WHERE id = $1::uuid",
        )
        .bind(&main)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(error.as_deref(), Some(want), "case {i}");
        assert_eq!(failures, i as i32 + 1);
        assert_eq!(snapshot(&pool).await, before, "case {i} kept the old guide");
    }
    let failed = app.activity().await;
    let failed: Vec<&Value> = failed
        .iter()
        .filter(|a| a["kind"] == "livetv.guide_failed")
        .collect();
    assert_eq!(failed.len(), 4);
    assert!(failed[0]["summary"]
        .as_str()
        .unwrap()
        .ends_with("The old guide is kept"));
    parlour_server::notices::reconcile_with(&pool, &[])
        .await
        .unwrap();
    let notices = app.guide_notices().await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0]["severity"], "warning");
    assert_eq!(
        notices[0]["summary"],
        "Live TV guide Main guide (Live TV) has failed 4 refreshes in a row; the old guide is kept"
    );
    assert_eq!(notices[0]["detail"]["guide_source_id"], main.as_str());
    assert_eq!(notices[0]["detail"]["library_id"], library.as_str());
    assert_no_secrets("the notice", &notices[0].to_string(), &stub_host);

    // ------------------------------------------- 8. a channel dropped
    // The guide now starts six hours later (inside the window) and no
    // longer lists the sports channel, which no other guide has; a
    // success clears the notice. Main goes back to priority 0 first.
    app.ok(
        Method::PUT,
        &format!("/api/v1/admin/livetv/guide-sources/{main}"),
        Some(json!({"priority": 0})),
    )
    .await;
    let later = now + Duration::hours(6);
    let fewer = [
        GuideChannel {
            id: "harbournews.example",
            names: &["Harbour News"],
        },
        GuideChannel {
            id: "meadow.kids",
            names: &["Meadow Kids"],
        },
        GuideChannel {
            id: "reel.movies",
            names: &["Reel Movies"],
        },
    ];
    let sports_before = programmes_of(&pool, &main, "lighthouse.sports").await;
    assert!(!sports_before.is_empty());
    stub.serve(
        "main.xml.gz",
        ok(
            gzip(guide_xml(later, &fewer, "Fresh", 20).as_bytes()),
            "\"m3\"",
        ),
    );
    let job = refresh(&app, &pool, &http, &main).await;
    assert_eq!(job["result"]["applied"], 1);
    parlour_server::notices::reconcile_with(&pool, &[])
        .await
        .unwrap();
    assert!(app.guide_notices().await.is_empty(), "cleared by a success");
    let overview = app.ok(Method::GET, &guide_path, None).await;
    let sports = channel(&overview, "Lighthouse Sports");
    assert_eq!(
        sports["guide"]["xmltv_id"], "lighthouse.sports",
        "the link is kept"
    );
    assert_eq!(sports["guide"]["available"], false);
    assert_eq!(sports["guide_match"], "tvg_id");
    assert_eq!(
        programmes_of(&pool, &main, "lighthouse.sports").await,
        sports_before,
        "a channel with no new programme keeps its old ones"
    );
    assert_eq!(
        link(&overview, "Meadow Kids FHD"),
        l(Some("name"), Some("meadow.kids"), Some("Main guide")),
        "priority 0 again"
    );
    // Replaced from the first new start on; what aired before it stays.
    let news = programmes_of(&pool, &main, "harbournews.example").await;
    let fresh_from = first_hour(later);
    assert!(news
        .iter()
        .filter(|(_, s)| *s >= fresh_from)
        .all(|(t, _)| t.starts_with("Fresh ")));
    assert!(news
        .iter()
        .filter(|(_, s)| *s < fresh_from)
        .all(|(t, _)| t.starts_with("Main ")));
    assert!(news.iter().any(|(t, _)| t.starts_with("Main ")));

    // ------------------------------------------------ 9. an upload
    let upload = format!("/api/v1/admin/livetv/guide-sources/{backup}/guide");
    let body = gzip(guide_xml(now, &backup_channels, "Uploaded", 20).as_bytes());
    let (status, report) = app.send(Method::POST, &upload, None, Some(body)).await;
    assert_eq!(status, 200, "{report}");
    assert_eq!(report["channels"], 3);
    let (status, err) = app
        .send(Method::POST, &upload, None, Some(b"#EXTM3U\n".to_vec()))
        .await;
    assert_eq!(status, 400);
    assert_eq!(
        err["error"]["message"],
        "That file can't be used: the file isn't an XMLTV guide."
    );
    let (etag,): (Option<String>,) =
        sqlx::query_as("SELECT etag FROM livetv_guide_sources WHERE id = $1::uuid")
            .bind(&backup)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(etag, None, "an upload clears the validators");
    assert!(app
        .activity()
        .await
        .iter()
        .any(|a| a["kind"] == "livetv.guide_uploaded"));

    // ---------------------------------- 10. a new channel is matched at once
    stub.serve(
        "harbour.m3u",
        ok(
            playlist(&entry(r#"tvg-chno="6""#, "Meadow Kids", "kids2.ts")).into_bytes(),
            "\"p2\"",
        ),
    );
    app.ok(
        Method::POST,
        &format!("/api/v1/admin/livetv/sources/{playlist_source}/refresh"),
        None,
    )
    .await;
    run_playlist_jobs(&pool, &http).await;
    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_eq!(
        link(&overview, "Meadow Kids"),
        l(Some("name"), Some("meadow.kids"), Some("Main guide")),
        "matched by the playlist refresh that made it"
    );

    // ------------------------------------------------ 11. prune and tick
    let (gc,): (Uuid,) = sqlx::query_as(
        "SELECT id FROM livetv_guide_channels WHERE xmltv_id = 'harbournews.example'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO livetv_programmes (guide_channel_id, starts_at, ends_at, title)
         VALUES ($1, now() - interval '9 hours', now() - interval '7 hours', 'Long Gone')",
    )
    .bind(gc)
    .execute(&pool)
    .await
    .unwrap();
    let pruned = parlour_catalog::livetv_guide::prune_programmes(&pool, Utc::now())
        .await
        .unwrap();
    assert!(pruned >= 1);
    let (left,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM livetv_programmes WHERE ends_at <= now() - interval '6 hours'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left, 0);
    // Both guides were refreshed just now: nothing is due.
    assert_eq!(
        parlour_server::livetv_guide::tick(&pool, Utc::now())
            .await
            .unwrap(),
        None
    );
    sqlx::query(
        "UPDATE livetv_guide_sources SET last_checked_at = now() - interval '2 days'
         WHERE id = $1::uuid",
    )
    .bind(&backup)
    .execute(&pool)
    .await
    .unwrap();
    let queued = parlour_server::livetv_guide::tick(&pool, Utc::now())
        .await
        .unwrap();
    assert!(queued.is_some(), "a day's schedule has fired");
    assert_eq!(
        parlour_server::livetv_guide::tick(&pool, Utc::now())
            .await
            .unwrap(),
        None,
        "not a second while one waits"
    );
    stub.serve(
        "backup.xml",
        ok(
            guide_xml(now, &backup_channels, "Backup", hours).into_bytes(),
            "\"b2\"",
        ),
    );
    let jobs = run_guide_jobs(&pool, &http).await;
    assert_eq!(jobs[0]["payload"]["trigger"], "schedule");
    assert_eq!(jobs[0]["result"]["sources"], 1, "only the due guide");
    let scheduled = app.activity().await;
    assert_eq!(scheduled[0]["detail"]["trigger"], "schedule");

    // ------------------------------------------------ 12. removal
    let removed = app
        .ok(
            Method::DELETE,
            &format!("/api/v1/admin/livetv/guide-sources/{backup}"),
            None,
        )
        .await;
    assert_eq!(removed["channels_removed"], 3);
    let overview = app.ok(Method::GET, &guide_path, None).await;
    assert_eq!(
        link(&overview, "Reel Movies"),
        l(Some("name"), Some("reel.movies"), Some("Main guide")),
        "a link by hand into the removed guide goes back to matching"
    );
    assert_eq!(link(&overview, "Quiet Channel"), l(None, None, None));
    assert_eq!(
        link(&overview, "Lighthouse Sports"),
        l(
            Some("tvg_id"),
            Some("lighthouse.sports"),
            Some("Main guide")
        ),
        "still kept while unavailable"
    );
    assert!(app
        .activity()
        .await
        .iter()
        .any(|a| a["kind"] == "livetv.guide_source_removed"));
    let (status, _) = app
        .req(
            Method::GET,
            &format!("/api/v1/admin/livetv/guide-sources/{backup}"),
            None,
        )
        .await;
    assert_eq!(status, 404);

    // ------------------------------------------------ 13. secrets
    let sources = app.ok(Method::GET, &sources_path, None).await;
    assert_no_secrets(
        "the sources",
        &sources
            .to_string()
            .replace(&format!("\"host\":\"{stub_host}\""), ""),
        &stub_host,
    );
    for a in app.activity().await {
        assert_no_secrets("Activity", &a.to_string(), &stub_host);
    }
    let jobs: Vec<(Value, Value, Option<Value>)> = sqlx::query_as(
        "SELECT payload, errors, result FROM jobs WHERE kind = 'refresh_livetv_guide'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for (payload, errors, result) in jobs {
        let text = format!("{payload} {errors} {result:?}");
        assert_no_secrets("a guide job", &text, &stub_host);
    }
    let errors: Vec<(Option<String>,)> =
        sqlx::query_as("SELECT last_error FROM livetv_guide_sources")
            .fetch_all(&pool)
            .await
            .unwrap();
    for (e,) in errors {
        assert_no_secrets("last_error", &e.unwrap_or_default(), &stub_host);
    }
    let notices = app.ok(Method::GET, "/api/v1/admin/notices", None).await;
    assert_no_secrets("the notices", &notices.to_string(), &stub_host);
}

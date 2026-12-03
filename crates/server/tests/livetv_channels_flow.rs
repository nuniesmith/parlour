//! End-to-end test of LTV4 (Live TV channel management) against a real
//! Postgres and a local stub host that serves playlists and logos:
//!
//! - sources: the add form's checks (`selection_mode` has no default),
//!   the first refresh queued at once, the list's refresh state and
//!   counts, and an address that never comes back (its host only);
//! - `chosen` mode: ticking by stream and a whole group, the ordered
//!   include/exclude filters (preview, then tick, numbered "next free
//!   from N"), and unticking;
//! - numbering: by hand (`007` is `7`; a taken number is refused), next
//!   free from N, the provider's `tvg-chno`, cleared, and a reorder;
//! - editing: rename, regroup, hide, bulk hide/show and group; an
//!   admin's rename survives a refresh that renames the stream, an
//!   untouched channel follows its stream;
//! - a mode change: `chosen` → `all` carries every available stream
//!   not yet carried, and `all` refuses unticking; `all` → `chosen`
//!   keeps the channels and leaves new entries unpicked;
//! - failover: a second source's channel merged into one channel, the
//!   failover order changed, availability derived from any stream;
//! - logos: fetched into the artwork cache and served from Parlour's
//!   route; an SVG is refused and listed by the channel's name;
//! - removing a source drops the channels left with no stream;
//! - the token and the stub's address appear in no response, job or
//!   Activity entry.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test livetv_channels_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use reqwest::Method;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// The fixture token every flow uses for a provider credential.
const TOKEN: &str = "fake-feed-token";
/// The admin's fixture sign-in phrase.
const FIXTURE_PHRASE: &str = "admin-pass-123";
/// A PNG's signature and a few bytes: enough for the cache's sniffing.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDRfixture-logo";
const SVG: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg'/>";

/// `POST /api/v1/auth/login`, typed, so a password key never sits
/// beside a variable in this file.
#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

// ------------------------------------------------------------ the stub

/// A file's body and content type.
type Served = (Vec<u8>, &'static str);

#[derive(Clone, Default)]
struct Stub {
    files: Arc<Mutex<HashMap<String, Served>>>,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    fn serve(&self, name: &str, body: &[u8], content_type: &'static str) {
        self.files
            .lock()
            .unwrap()
            .insert(name.to_string(), (body.to_vec(), content_type));
    }

    fn hits(&self, name: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|h| *h == name)
            .count()
    }
}

async fn stub_file(State(stub): State<Stub>, Path(name): Path<String>) -> Response {
    stub.hits.lock().unwrap().push(name.clone());
    match stub.files.lock().unwrap().get(&name).cloned() {
        Some((body, content_type)) => {
            (StatusCode::OK, [("content-type", content_type)], body).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// --------------------------------------------------------------- client

struct TestApp {
    base: String,
    client: reqwest::Client,
    cookie: String,
}

impl TestApp {
    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut builder = self
            .client
            .request(method, format!("{}{}", self.base, path))
            .header("Cookie", format!("parlour_session={}", self.cookie));
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        let resp = builder.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json::<Value>().await.unwrap_or(Value::Null))
    }

    async fn ok(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (status, value) = self.req(method, path, body).await;
        assert!((200..300).contains(&status), "{path}: {status} {value}");
        value
    }

    async fn raw(&self, path: &str) -> (u16, Option<String>, Vec<u8>) {
        let resp = self
            .client
            .get(format!("{}{}", self.base, path))
            .header("Cookie", format!("parlour_session={}", self.cookie))
            .send()
            .await
            .expect("request");
        let status = resp.status().as_u16();
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        (status, ct, resp.bytes().await.unwrap().to_vec())
    }
}

/// Run every queued `refresh_livetv` job; their rows, in order.
async fn run_jobs(pool: &PgPool, http: &reqwest::Client, art: &std::path::Path) -> Vec<Value> {
    let mut out = Vec::new();
    while let Some(job) = parlour_jobs::claim_next(pool, parlour_jobs::JobKind::RefreshLiveTv)
        .await
        .unwrap()
    {
        let id = job.id;
        parlour_server::livetv::run_refresh_job_claimed(pool, http, job, Some(art)).await;
        let row =
            serde_json::to_value(parlour_jobs::get(pool, id).await.unwrap().unwrap()).unwrap();
        assert_eq!(row["status"], "succeeded", "{row}");
        out.push(row);
    }
    out
}

/// The one refresh (not logos) job among those run.
fn refresh_of(jobs: &[Value]) -> &Value {
    let mut refreshes = jobs
        .iter()
        .filter(|j| j["payload"]["source_id"].is_string());
    let job = refreshes.next().expect("a refresh job");
    assert!(refreshes.next().is_none(), "one refresh job: {jobs:?}");
    job
}

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("an id").to_string()
}

fn find<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {list}"))
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect()
}

/// (number, name) in the list's order.
fn numbered(list: &Value) -> Vec<(Option<String>, String)> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["number"].as_str().map(str::to_string),
                c["name"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn stream_ids_of(channel: &Value) -> Vec<String> {
    channel["streams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["stream_id"].as_str().unwrap().to_string())
        .collect()
}

/// Nothing an admin or a log reader sees may carry the provider's
/// credentials or addresses. A source's own page shows its host
/// (TODO Phase 13, reading 5), never the rest.
fn assert_no_secrets(what: &str, text: &str, stub_host: &str) {
    assert_no_address(what, text);
    assert!(
        !text.contains(stub_host),
        "{what} leaks {stub_host}: {text}"
    );
}

fn assert_no_address(what: &str, text: &str) {
    for secret in [TOKEN, "/live/", "/files/"] {
        assert!(!text.contains(secret), "{what} leaks {secret}: {text}");
    }
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn livetv_channels_flow() {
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

    // The stub host: playlists and logos, each address with the token.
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
    let news_attrs = format!(
        r#"tvg-id="harbournews.example" tvg-chno="101" tvg-logo="{}" group-title="News""#,
        at("logo-news.png")
    );
    let news = |name: &str| entry(&news_attrs, name, "news.ts");
    let news_sd = |name: &str| {
        entry(
            r#"tvg-id="harbournews.sd" tvg-chno="102" group-title="News""#,
            name,
            "news-sd.ts",
        )
    };
    let sports = entry(
        &format!(
            r#"tvg-id="lighthouse.sports" tvg-chno="103" tvg-logo="{}" group-title="Sports""#,
            at("logo-sports.svg")
        ),
        "Lighthouse Sports",
        "sports.ts",
    );
    let sports_sd = entry(
        r#"tvg-id="lighthouse.sd" group-title="Sports""#,
        "Lighthouse Sports SD",
        "sports-sd.ts",
    );
    let kids = |name: &str| entry(r#"tvg-chno="5.1" group-title="Kids""#, name, "kids.ts");
    let movies = entry(
        r#"tvg-id="reel.movies" group-title="Movies""#,
        "Reel Movies",
        "vod/movies.ts",
    );
    let extra = |name: &str, path: &str| entry(r#"group-title="Extra""#, name, path);
    let m3u = |lines: &[String]| format!("#EXTM3U\n{}", lines.concat());
    stub.serve("logo-news.png", PNG, "image/png");
    stub.serve("logo-sports.svg", SVG, "image/svg+xml");

    let art = std::env::temp_dir().join(format!("parlour-ltv4-{}", Uuid::new_v4().simple()));
    let http = parlour_catalog::podcasts::http_client();

    // A Live TV library.
    let lib = app
        .ok(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
        )
        .await;
    let library = id_of(&lib);
    let sources_path = format!("/api/v1/admin/livetv/libraries/{library}/sources");
    let channels_path = format!("/api/v1/admin/livetv/libraries/{library}/channels");
    let bulk_path = format!("/api/v1/admin/livetv/libraries/{library}/channels/bulk");

    // ---------------------------------------------------- 1. sources
    stub.serve(
        "harbour.m3u",
        m3u(&[
            news("Harbour News"),
            news_sd("Harbour News SD"),
            sports.clone(),
            sports_sd.clone(),
            kids("Meadow Kids"),
            movies.clone(),
        ])
        .as_bytes(),
        "audio/x-mpegurl",
    );
    // No selection mode: the admin must choose.
    let (status, err) = app
        .req(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Harbour IPTV", "address": at("harbour.m3u")})),
        )
        .await;
    assert_eq!(status, 400, "{err}");
    // Not an http address: refused, and the address isn't quoted.
    let (status, err) = app
        .req(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Harbour IPTV", "selection_mode": "chosen",
                        "address": format!("ftp://{stub_host}/{TOKEN}.m3u")})),
        )
        .await;
    assert_eq!(status, 400);
    assert_no_secrets("a refused address", &err.to_string(), &stub_host);
    // A tuner (LTV8) is added by address; one with a query string is refused.
    let (status, _) = app
        .req(
            Method::POST,
            &sources_path,
            Some(
                json!({"name": "Tuner", "kind": "hdhomerun", "selection_mode": "all",
                        "address": at("tuner")}),
            ),
        )
        .await;
    assert_eq!(status, 400);
    let harbour = app
        .ok(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Harbour IPTV", "selection_mode": "chosen",
                        "address": at("harbour.m3u"), "user_agent": "ParlourTest/1.0"})),
        )
        .await;
    assert_no_address("the added source", &harbour.to_string());
    assert_eq!(harbour["host"], stub_host.as_str());
    assert_eq!(harbour["credentials"], true);
    assert_eq!(harbour["selection_mode"], "chosen");
    assert!(harbour["refresh_job_id"].is_string());
    let harbour_id = id_of(&harbour);
    let (status, _) = app
        .req(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Harbour IPTV", "selection_mode": "all",
                        "address": at("other.m3u")})),
        )
        .await;
    assert_eq!(status, 409);

    // The first refresh runs: six streams, nothing carried (`chosen`).
    let jobs = run_jobs(&pool, &http, &art).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0]["result"]["new_streams"], 6, "{}", jobs[0]);
    assert_eq!(jobs[0]["result"]["channels_added"], 0);
    let list = app.ok(Method::GET, &sources_path, None).await;
    let s = &list[0];
    assert_eq!(s["streams"], 6);
    assert_eq!(s["available_streams"], 6);
    assert_eq!(s["carried_streams"], 0);
    assert_eq!(s["channels"], 0);
    assert_eq!(s["consecutive_failures"], 0);
    assert!(s["last_checked_at"].is_string());
    assert!(s["next_refresh_at"].is_string());
    assert_eq!(s["schedule_stopped"], false);
    assert_eq!(s["user_agent"], "ParlourTest/1.0");
    let source_path = format!("/api/v1/admin/livetv/sources/{harbour_id}");
    let detail = app.ok(Method::GET, &source_path, None).await;
    let streams = &detail["streams"];
    assert_eq!(streams.as_array().unwrap().len(), 6);
    assert!(streams
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["channel_ids"] == json!([])));
    assert_eq!(find(streams, "Harbour News")["has_logo"], true);
    let groups: Vec<(Value, Value)> = detail["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["group"].clone(), g["streams"].clone()))
        .collect();
    assert_eq!(
        groups,
        [
            (json!("Kids"), json!(1)),
            (json!("Movies"), json!(1)),
            (json!("News"), json!(2)),
            (json!("Sports"), json!(2)),
        ]
    );
    let stream = |name: &str| find(streams, name)["id"].as_str().unwrap().to_string();
    let (news_s, sports_sd_s, kids_s) = (
        stream("Harbour News"),
        stream("Lighthouse Sports SD"),
        stream("Meadow Kids"),
    );

    // ------------------------------------------- 2. ticking (chosen)
    let select = format!("{source_path}/selection");
    let r = app
        .ok(
            Method::POST,
            &select,
            Some(json!({"action": "tick", "stream_ids": [kids_s]})),
        )
        .await;
    assert_eq!(
        (r["ticked"].clone(), r["channels_added"].clone()),
        (json!(1), json!(1))
    );
    // Tick all in a group.
    let r = app
        .ok(
            Method::POST,
            &select,
            Some(json!({"action": "tick", "groups": ["News"]})),
        )
        .await;
    assert_eq!(r["ticked"], 2, "{r}");
    let r = app
        .ok(
            Method::POST,
            &select,
            Some(json!({"action": "tick", "groups": ["News"]})),
        )
        .await;
    assert_eq!(
        (r["ticked"].clone(), r["unchanged"].clone()),
        (json!(0), json!(2))
    );
    // The filters, in order: the first match decides.
    let preview = |filters: Value| json!({"action": "preview", "filters": filters});
    let r = app
        .ok(
            Method::POST,
            &select,
            Some(preview(json!([
                {"action": "exclude", "field": "name", "pattern": "SD$"},
                {"action": "include", "field": "group", "pattern": "^(sports|news)$"},
            ]))),
        )
        .await;
    let matched: Vec<String> = r["matched"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(matched, [news_s.clone(), stream("Lighthouse Sports")]);
    let r = app
        .ok(
            Method::POST,
            &select,
            Some(preview(
                json!([{"action": "exclude", "field": "url", "pattern": "/vod/"}]),
            )),
        )
        .await;
    assert_eq!(r["matched"].as_array().unwrap().len(), 5);
    assert!(!r["matched"].to_string().contains(&stream("Reel Movies")));
    // A pattern that isn't a regex: refused, nothing changed.
    let (status, err) = app
        .req(
            Method::POST,
            &select,
            Some(json!({"action": "tick", "filters": [
                {"action": "include", "field": "url", "pattern": format!("{TOKEN}(")}]})),
        )
        .await;
    assert_eq!(status, 400);
    assert_no_secrets("a refused filter", &err.to_string(), &stub_host);
    // Tick by filter, numbered "next free from 101": 101 and 102 are
    // taken, so 103 and 104.
    let r = app
        .ok(
            Method::POST,
            &select,
            Some(json!({"action": "tick",
                        "filters": [{"action": "include", "field": "group", "pattern": "^sports$"}],
                        "numbering": {"mode": "next_free", "from": 101}})),
        )
        .await;
    assert_eq!(r["ticked"], 2, "{r}");
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(
        numbered(&list),
        [
            (Some("5.1".into()), "Meadow Kids".into()),
            (Some("101".into()), "Harbour News".into()),
            (Some("102".into()), "Harbour News SD".into()),
            (Some("103".into()), "Lighthouse Sports".into()),
            (Some("104".into()), "Lighthouse Sports SD".into()),
        ]
    );
    // Untick: the channel goes with its only stream.
    let r = app
        .ok(
            Method::POST,
            &select,
            Some(json!({"action": "untick", "stream_ids": [sports_sd_s]})),
        )
        .await;
    assert_eq!(
        (r["unticked"].clone(), r["channels_removed"].clone()),
        (json!(1), json!(1))
    );
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(list.as_array().unwrap().len(), 4);
    let ch = |list: &Value, name: &str| id_of(find(list, name));
    let (kids_c, news_c, news_sd_c, sports_c) = (
        ch(&list, "Meadow Kids"),
        ch(&list, "Harbour News"),
        ch(&list, "Harbour News SD"),
        ch(&list, "Lighthouse Sports"),
    );
    let channel_path = |id: &str| format!("/api/v1/admin/livetv/channels/{id}");

    // ------------------------------------------------- 3. numbering
    let c = app
        .ok(
            Method::PATCH,
            &channel_path(&sports_c),
            Some(json!({"number": "007"})),
        )
        .await;
    assert_eq!(c["number"], "7");
    let (status, _) = app
        .req(
            Method::PATCH,
            &channel_path(&news_sd_c),
            Some(json!({"number": "101"})),
        )
        .await;
    assert_eq!(status, 409);
    let r = app
        .ok(
            Method::POST,
            &bulk_path,
            Some(json!({"channel_ids": [news_sd_c, kids_c], "action": "number_from", "from": 200})),
        )
        .await;
    assert_eq!(r["changed"], 2);
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(find(&list, "Harbour News SD")["number"], "200");
    assert_eq!(find(&list, "Meadow Kids")["number"], "201");
    assert_eq!(find(&list, "Lighthouse Sports")["provider_number"], "103");
    let r = app
        .ok(
            Method::POST,
            &bulk_path,
            Some(json!({"channel_ids": [news_sd_c, kids_c, sports_c],
                        "action": "provider_numbers"})),
        )
        .await;
    assert_eq!(
        (r["changed"].clone(), r["unnumbered"].clone()),
        (json!(3), json!(0))
    );
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(
        numbered(&list),
        [
            (Some("5.1".into()), "Meadow Kids".into()),
            (Some("101".into()), "Harbour News".into()),
            (Some("102".into()), "Harbour News SD".into()),
            (Some("103".into()), "Lighthouse Sports".into()),
        ]
    );
    let r = app
        .ok(
            Method::POST,
            &bulk_path,
            Some(json!({"channel_ids": [sports_c], "action": "clear_numbers"})),
        )
        .await;
    assert_eq!(r["unnumbered"], 1);
    // A reorder deals the channels' own numbers out again.
    let list = app
        .ok(
            Method::POST,
            &format!("{channels_path}/order"),
            Some(json!({"channel_ids": [news_sd_c, news_c, kids_c]})),
        )
        .await;
    assert_eq!(
        numbered(&list),
        [
            (Some("5.1".into()), "Harbour News SD".into()),
            (Some("101".into()), "Harbour News".into()),
            (Some("102".into()), "Meadow Kids".into()),
            (None, "Lighthouse Sports".into()),
        ]
    );
    let list = app
        .ok(
            Method::POST,
            &format!("{channels_path}/order"),
            Some(json!({"channel_ids": [kids_c, news_c, news_sd_c, sports_c]})),
        )
        .await;
    assert_eq!(
        numbered(&list),
        [
            (Some("5.1".into()), "Meadow Kids".into()),
            (Some("101".into()), "Harbour News".into()),
            (Some("102".into()), "Harbour News SD".into()),
            (Some("103".into()), "Lighthouse Sports".into()),
        ]
    );

    // --------------------------------------------------- 4. editing
    let c = app
        .ok(
            Method::PATCH,
            &channel_path(&news_sd_c),
            Some(json!({"name": "Harbour News (SD)", "group": "Local"})),
        )
        .await;
    assert_eq!(
        (c["name"].clone(), c["group"].clone()),
        (json!("Harbour News (SD)"), json!("Local"))
    );
    let (status, _) = app
        .req(
            Method::PATCH,
            &channel_path(&news_sd_c),
            Some(json!({"name": "  "})),
        )
        .await;
    assert_eq!(status, 400);
    let c = app
        .ok(
            Method::PATCH,
            &channel_path(&kids_c),
            Some(json!({"hidden": true})),
        )
        .await;
    assert_eq!(c["hidden"], true);
    let r = app
        .ok(
            Method::POST,
            &bulk_path,
            Some(json!({"channel_ids": [kids_c, sports_c], "action": "show"})),
        )
        .await;
    assert_eq!(r["changed"], 1);
    let r = app
        .ok(
            Method::POST,
            &bulk_path,
            Some(json!({"channel_ids": [kids_c, sports_c], "action": "hide"})),
        )
        .await;
    assert_eq!(r["changed"], 2);
    let r = app
        .ok(
            Method::POST,
            &bulk_path,
            Some(
                json!({"channel_ids": [news_c, news_sd_c], "action": "group", "group": "Harbour"}),
            ),
        )
        .await;
    assert_eq!(r["changed"], 2);
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert!(find(&list, "Meadow Kids")["hidden"].as_bool().unwrap());
    assert_eq!(find(&list, "Harbour News (SD)")["group"], "Harbour");
    assert_eq!(find(&list, "Harbour News")["group"], "Harbour");
    // A refresh renames two streams: the admin's rename sticks, the
    // untouched channel follows its stream; a new entry waits unpicked.
    stub.serve(
        "harbour.m3u",
        m3u(&[
            news("Harbour News"),
            news_sd("Harbour News SD2"),
            sports.clone(),
            sports_sd.clone(),
            kids("Meadow Kids+"),
            movies.clone(),
            extra("Harbour Extra", "extra.ts"),
        ])
        .as_bytes(),
        "audio/x-mpegurl",
    );
    app.ok(Method::POST, &format!("{source_path}/refresh"), None)
        .await;
    let jobs = run_jobs(&pool, &http, &art).await;
    let refresh = refresh_of(&jobs);
    assert_eq!(refresh["result"]["new_streams"], 1, "{refresh}");
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(
        names(&list),
        [
            "Meadow Kids+",
            "Harbour News",
            "Harbour News (SD)",
            "Lighthouse Sports"
        ]
    );
    let detail = app.ok(Method::GET, &source_path, None).await;
    assert_eq!(
        find(&detail["streams"], "Harbour Extra")["channel_ids"],
        json!([])
    );

    // ----------------------------------------------- 5. mode changes
    // chosen → all: every available stream not carried gets a channel.
    let s = app
        .ok(
            Method::PUT,
            &source_path,
            Some(json!({"selection_mode": "all"})),
        )
        .await;
    assert_eq!(s["channels_added"], 3, "{s}");
    assert_eq!(s["carried_streams"], 7);
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(list.as_array().unwrap().len(), 7);
    let movies_c = ch(&list, "Reel Movies");
    // `all` unticks nothing.
    let (status, _) = app
        .req(
            Method::POST,
            &select,
            Some(json!({"action": "untick", "groups": ["Movies"]})),
        )
        .await;
    assert_eq!(status, 409);
    let (status, _) = app
        .req(
            Method::POST,
            &bulk_path,
            Some(json!({"channel_ids": [movies_c], "action": "remove"})),
        )
        .await;
    assert_eq!(status, 409);
    assert_eq!(
        app.ok(Method::GET, &channels_path, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        7
    );
    // all → chosen: the channels stay; a new entry waits unpicked.
    let s = app
        .ok(
            Method::PUT,
            &source_path,
            Some(json!({"selection_mode": "chosen"})),
        )
        .await;
    assert_eq!(s["channels_added"], 0);
    assert_eq!(s["channels"], 7);
    stub.serve(
        "harbour.m3u",
        m3u(&[
            news("Harbour News"),
            news_sd("Harbour News SD2"),
            sports.clone(),
            sports_sd.clone(),
            kids("Meadow Kids+"),
            movies.clone(),
            extra("Harbour Extra", "extra.ts"),
            extra("Harbour Late", "late.ts"),
        ])
        .as_bytes(),
        "audio/x-mpegurl",
    );
    app.ok(Method::POST, &format!("{source_path}/refresh"), None)
        .await;
    run_jobs(&pool, &http, &art).await;
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(list.as_array().unwrap().len(), 7);
    let detail = app.ok(Method::GET, &source_path, None).await;
    assert_eq!(
        find(&detail["streams"], "Harbour Late")["channel_ids"],
        json!([])
    );
    // In `chosen` mode a channel can be removed in bulk.
    let r = app
        .ok(
            Method::POST,
            &bulk_path,
            Some(json!({"channel_ids": [movies_c], "action": "remove"})),
        )
        .await;
    assert_eq!(r["changed"], 1);

    // ------------------------------------------------- 6. failover
    stub.serve(
        "beacon.m3u",
        m3u(&[
            entry(
                r#"tvg-id="harbournews.example" tvg-chno="101" group-title="Nachrichten""#,
                "Harbour News Backup",
                "beacon/news.ts",
            ),
            entry(
                r#"tvg-id="tide.weather" tvg-chno="900" group-title="Weather""#,
                "Tide Weather",
                "beacon/weather.ts",
            ),
        ])
        .as_bytes(),
        "audio/x-mpegurl",
    );
    let beacon = app
        .ok(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Beacon IPTV", "selection_mode": "all",
                        "address": at("beacon.m3u")})),
        )
        .await;
    let beacon_id = id_of(&beacon);
    run_jobs(&pool, &http, &art).await;
    let list = app.ok(Method::GET, &channels_path, None).await;
    // 101 is taken: the backup arrives unnumbered.
    assert!(find(&list, "Harbour News Backup")["number"].is_null());
    assert_eq!(find(&list, "Tide Weather")["number"], "900");
    let backup_c = ch(&list, "Harbour News Backup");
    let backup_s = find(&list, "Harbour News Backup")["streams"][0]["stream_id"]
        .as_str()
        .unwrap()
        .to_string();
    // Merge the backup into Harbour News: its stream fails over second.
    let c = app
        .ok(
            Method::POST,
            &format!("{}/merge", channel_path(&news_c)),
            Some(json!({"channel_ids": [backup_c]})),
        )
        .await;
    assert_eq!(stream_ids_of(&c), [news_s.clone(), backup_s.clone()]);
    let sources_of: Vec<&str> = c["streams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["source"].as_str().unwrap())
        .collect();
    assert_eq!(sources_of, ["Harbour IPTV", "Beacon IPTV"]);
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert!(!names(&list).contains(&"Harbour News Backup".to_string()));
    // The failover order, changed.
    let c = app
        .ok(
            Method::PUT,
            &format!("{}/streams", channel_path(&news_c)),
            Some(json!({"stream_ids": [backup_s, news_s]})),
        )
        .await;
    assert_eq!(stream_ids_of(&c), [backup_s.clone(), news_s.clone()]);
    // Beacon carries everything: its stream can't be left on no channel.
    let (status, _) = app
        .req(
            Method::PUT,
            &format!("{}/streams", channel_path(&news_c)),
            Some(json!({"stream_ids": [news_s]})),
        )
        .await;
    assert_eq!(status, 409);
    // A stream of another library, or a repeat: refused.
    let (status, _) = app
        .req(
            Method::PUT,
            &format!("{}/streams", channel_path(&news_c)),
            Some(json!({"stream_ids": [news_s, news_s]})),
        )
        .await;
    assert_eq!(status, 400);
    // Availability is derived: Harbour drops News, the backup carries it.
    stub.serve(
        "harbour.m3u",
        m3u(&[
            news_sd("Harbour News SD2"),
            sports.clone(),
            sports_sd.clone(),
            kids("Meadow Kids+"),
            movies.clone(),
            extra("Harbour Extra", "extra.ts"),
            extra("Harbour Late", "late.ts"),
        ])
        .as_bytes(),
        "audio/x-mpegurl",
    );
    app.ok(Method::POST, &format!("{source_path}/refresh"), None)
        .await;
    run_jobs(&pool, &http, &art).await;
    let c = &app.ok(Method::GET, &channels_path, None).await;
    let news_now = find(c, "Harbour News");
    assert_eq!(news_now["available"], true);
    assert_eq!(news_now["streams"][1]["available"], false);
    assert_eq!(news_now["streams"][0]["available"], true);

    // ---------------------------------------------------- 7. logos
    // Every refresh above cached the library's logos. The news logo is
    // the first stream's (in failover order) that lists one: Harbour's,
    // since the backup lists none.
    let list = app.ok(Method::GET, &channels_path, None).await;
    let logo = find(&list, "Harbour News")["logo_url"]
        .as_str()
        .expect("a cached logo")
        .to_string();
    assert!(logo.starts_with(&format!("/api/v1/livetv/channels/{news_c}/logo?v=")));
    let (status, ct, bytes) = app.raw(&logo).await;
    assert_eq!(status, 200);
    assert_eq!(ct.as_deref(), Some("image/png"));
    assert_eq!(bytes, PNG);
    let (path,): (Option<String>,) =
        sqlx::query_as("SELECT logo_path FROM livetv_channels WHERE id = $1::uuid")
            .bind(&news_c)
            .fetch_one(&pool)
            .await
            .unwrap();
    let path = PathBuf::from(path.unwrap());
    assert!(
        path.starts_with(art.join("livetv").join(&news_c)),
        "{path:?}"
    );
    assert!(path.is_file());
    // A cached logo isn't fetched again.
    let before = stub.hits("logo-news.png");
    assert!(before >= 1);
    let job = app
        .ok(
            Method::POST,
            &format!("/api/v1/admin/livetv/libraries/{library}/logos"),
            None,
        )
        .await;
    let again = app
        .ok(
            Method::POST,
            &format!("/api/v1/admin/livetv/libraries/{library}/logos"),
            None,
        )
        .await;
    assert_eq!(job["id"], again["id"]);
    let jobs = run_jobs(&pool, &http, &art).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(stub.hits("logo-news.png"), before);
    assert_eq!(jobs[0]["result"]["logos_cached"], 0, "{}", jobs[0]);
    // The SVG is refused, and listed by the channel's name only.
    assert_eq!(jobs[0]["result"]["logos_failed"], 1, "{}", jobs[0]);
    assert_eq!(
        jobs[0]["errors"],
        json!([{"path": "Lighthouse Sports",
                "message": "the logo wasn't cached: the logo isn't a JPEG, PNG, WebP or GIF image"}])
    );
    assert!(find(&list, "Lighthouse Sports")["logo_url"].is_null());
    // A channel with no logo cached answers 404.
    let (status, _, _) = app
        .raw(&format!("/api/v1/livetv/channels/{sports_c}/logo"))
        .await;
    assert_eq!(status, 404);

    // LTV9 discrepancy 2 (review/fix loop, 2026-12-02): on an `all`
    // source a tick is refused with the tick sentence; an untick only
    // when it would leave an available stream on no channel (LTV4
    // reading 2), with that sentence; an untick it can spare goes
    // through.
    let beacon_select = format!("/api/v1/admin/livetv/sources/{beacon_id}/selection");
    let list = app.ok(Method::GET, &channels_path, None).await;
    let weather_s = find(&list, "Tide Weather")["streams"][0]["stream_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, v) = app
        .req(
            Method::POST,
            &beacon_select,
            Some(json!({"action": "tick", "stream_ids": [weather_s]})),
        )
        .await;
    assert_eq!(status, 409, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("to tick channels"),
        "{v}"
    );
    let (status, v) = app
        .req(
            Method::POST,
            &beacon_select,
            Some(json!({"action": "untick", "stream_ids": [weather_s]})),
        )
        .await;
    assert_eq!(status, 409, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("on no channel"),
        "{v}"
    );
    // Gone from the playlist, the stream can be spared.
    sqlx::query("UPDATE livetv_streams SET available = false WHERE id = $1")
        .bind(uuid::Uuid::parse_str(&weather_s).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let r = app
        .ok(
            Method::POST,
            &beacon_select,
            Some(json!({"action": "untick", "stream_ids": [weather_s]})),
        )
        .await;
    assert_eq!(
        (r["unticked"].clone(), r["channels_removed"].clone()),
        (json!(1), json!(1)),
        "{r}"
    );

    // ------------------------------------------ 8. removing a source
    let r = app
        .ok(
            Method::DELETE,
            &format!("/api/v1/admin/livetv/sources/{beacon_id}"),
            None,
        )
        .await;
    assert_eq!(r["streams_removed"], 2);
    // Tide Weather's channel went with the untick above.
    assert_eq!(r["channels_removed"], 0);
    let list = app.ok(Method::GET, &channels_path, None).await;
    assert!(!names(&list).contains(&"Tide Weather".to_string()));
    assert_eq!(stream_ids_of(find(&list, "Harbour News")), [news_s]);
    run_jobs(&pool, &http, &art).await;
    // An applied playlist upload queues a logos pass, as a refresh does.
    let file = stub.files.lock().unwrap()["harbour.m3u"].0.clone();
    let resp = app
        .client
        .post(format!("{}{source_path}/playlist", app.base))
        .header("Cookie", format!("parlour_session={}", app.cookie))
        .body(file)
        .send()
        .await
        .expect("upload");
    assert_eq!(resp.status().as_u16(), 200);
    let jobs = run_jobs(&pool, &http, &art).await;
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    assert_eq!(jobs[0]["payload"]["logos"], library.as_str());

    // ------------------------------------------------- 9. secrets
    // The sources' pages show the host only.
    for page in [&sources_path, &source_path] {
        let text = app.ok(Method::GET, page, None).await.to_string();
        assert_no_address("a source page", &text);
    }
    let mut seen = Vec::new();
    seen.push(app.ok(Method::GET, &channels_path, None).await.to_string());
    let (status, activity) = app
        .req(
            Method::GET,
            "/api/v1/admin/activity?category=livetv&limit=200",
            None,
        )
        .await;
    assert_eq!(status, 200);
    let kinds: Vec<&str> = activity["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    for kind in [
        "livetv.source_added",
        "livetv.source_changed",
        "livetv.source_removed",
    ] {
        assert!(kinds.contains(&kind), "{kind} in {kinds:?}");
    }
    seen.push(activity.to_string());
    let (jobs,): (Vec<String>,) = sqlx::query_as(
        "SELECT COALESCE(array_agg(row_to_json(j)::text), '{}') FROM jobs j
         WHERE kind = 'refresh_livetv'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    seen.extend(jobs);
    for text in &seen {
        assert_no_secrets("a response or job", text, &stub_host);
    }

    let _ = std::fs::remove_dir_all(&art);
}

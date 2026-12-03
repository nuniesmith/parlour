//! End-to-end test of LTV8 (optional external inputs: HDHomeRun and the
//! Dispatcharr preset) against a real Postgres and a local stub that
//! plays an HDHomeRun (`discover.json`, `lineup.json`, a busy tuner),
//! an HDHomeRun emulation at a path (as Dispatcharr's HDHR link is), and
//! Dispatcharr's M3U and XMLTV outputs. Dead hosts are `.example.test`.
//!
//! - nothing exists until the admin adds it (D42);
//! - a tuner is added by address: refused when it isn't one (a dead
//!   host, a page that isn't `discover.json`, a non-http scheme) with
//!   nothing made; read at once when it is: `TunerCount` is its
//!   `max_streams`, `DeviceID` is shown, a limit can't be set by hand;
//! - its first refresh reads the lineup into streams: numbers from
//!   `GuideNumber`, `drm` and `favorite` from `Tags`; in `chosen` mode
//!   nothing is picked; a `drm` stream can't be ticked;
//! - a later refresh: a new `TunerCount` (also on a 304), a channel
//!   that turns `drm` is refused by playback-info with the reason, a
//!   dropped entry is unavailable, a new one unpicked; a switch to
//!   `all` carries every playable stream and no `drm` one;
//! - the lineup's URL is what plays: a busy tuner (503 / 805) reads
//!   "all tuners in use";
//! - a dead tuner, an empty lineup and a lineup that isn't one are
//!   failures that change no stream and no channel; an upload is
//!   refused; the schedule refreshes tuners;
//! - an HDHomeRun emulation at a path, added by a bare host and path;
//! - the Dispatcharr preset: both links needed, a taken name refused
//!   with nothing made, then one call makes a playlist source and a
//!   guide source whose first refreshes carry and guide the channels,
//!   and the tuner's channel finds its guide by name;
//! - the credential and the stub's paths appear in no response, job,
//!   Activity entry or `last_error`.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test livetv_inputs_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use chrono::{Duration, Utc};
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

// ------------------------------------------------------------ the stub

#[derive(Clone)]
struct Reply {
    status: u16,
    body: Vec<u8>,
    content_type: &'static str,
    etag: Option<&'static str>,
    hdhomerun_error: Option<&'static str>,
}

fn json_reply(body: &Value) -> Reply {
    Reply {
        status: 200,
        body: body.to_string().into_bytes(),
        content_type: "application/json",
        etag: None,
        hdhomerun_error: None,
    }
}

fn text_reply(status: u16, body: &str, content_type: &'static str) -> Reply {
    Reply {
        status,
        body: body.as_bytes().to_vec(),
        content_type,
        etag: None,
        hdhomerun_error: None,
    }
}

#[derive(Clone, Default)]
struct Stub {
    replies: Arc<Mutex<HashMap<String, Reply>>>,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    fn serve(&self, path: &str, reply: Reply) {
        self.replies.lock().unwrap().insert(path.to_string(), reply);
    }

    fn hits(&self, path: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|h| *h == path)
            .count()
    }
}

async fn stub_any(State(stub): State<Stub>, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().to_string();
    stub.hits.lock().unwrap().push(path.clone());
    let Some(r) = stub.replies.lock().unwrap().get(&path).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let inm = headers
        .get("if-none-match")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if let (Some(etag), Some(inm)) = (r.etag, inm) {
        if etag == inm {
            return StatusCode::NOT_MODIFIED.into_response();
        }
    }
    let mut resp = (
        StatusCode::from_u16(r.status).unwrap(),
        [("content-type", r.content_type)],
        r.body,
    )
        .into_response();
    if let Some(e) = r.etag {
        resp.headers_mut().insert("etag", e.parse().unwrap());
    }
    if let Some(e) = r.hdhomerun_error {
        resp.headers_mut()
            .insert("x-hdhomerun-error", e.parse().unwrap());
    }
    resp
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
}

/// Run every queued `refresh_livetv` job; the refresh jobs' rows (not
/// LTV4's logos passes), in order.
async fn run_jobs(pool: &PgPool, http: &reqwest::Client) -> Vec<Value> {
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
        if row["payload"].get("logos").is_none() {
            out.push(row);
        }
    }
    out
}

/// Run every queued `refresh_livetv_guide` job.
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
    let mut v: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect();
    v.sort();
    v
}

/// Nothing an admin or a viewer sees may carry the credential or a
/// stream's path.
fn assert_no_address(what: &str, text: &str) {
    for secret in [TOKEN, "/tuner/", "/hdhr/", "/disp/", "/auto/"] {
        assert!(!text.contains(secret), "{what} leaks {secret}: {text}");
    }
}

/// Jobs, Activity and errors don't even name the host.
fn assert_no_secrets(what: &str, text: &str, stub_host: &str) {
    assert_no_address(what, text);
    assert!(
        !text.contains(stub_host),
        "{what} leaks {stub_host}: {text}"
    );
    assert!(
        !text.contains("example.test"),
        "{what} leaks a host: {text}"
    );
}

/// Every stream and channel row of the library, as text, to show a
/// failure changed nothing.
async fn snapshot(pool: &PgPool) -> String {
    let (streams,): (String,) = sqlx::query_as(
        "SELECT COALESCE(string_agg(row_to_json(t)::text, E'\\n' ORDER BY t.id), '')
         FROM (SELECT id, identity_key, name, url, tvg_chno, available, drm, favorite,
                      position, updated_at, last_seen_at FROM livetv_streams) t",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let (channels,): (String,) = sqlx::query_as(
        "SELECT COALESCE(string_agg(row_to_json(c)::text, E'\\n' ORDER BY c.id), '')
         FROM (SELECT id, number, name, group_name, hidden, updated_at FROM livetv_channels) c",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let (picks,): (String,) = sqlx::query_as(
        "SELECT COALESCE(string_agg(channel_id::text || stream_id::text || position::text,
                                    ',' ORDER BY channel_id, position), '')
         FROM livetv_channel_streams",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    format!("{streams}\n--\n{channels}\n--\n{picks}")
}

fn discover(stub_host: &str, path: &str, device: &str, tuners: i64, lineup: bool) -> Value {
    let mut d = json!({
        "FriendlyName": "HDHomeRun CONNECT",
        "ModelNumber": "HDHR5-4US",
        "DeviceID": device,
        "DeviceAuth": "fixture-device-auth",
        "BaseURL": format!("http://{stub_host}{path}"),
        "TunerCount": tuners,
    });
    if lineup {
        d["LineupURL"] = json!(format!("http://{stub_host}{path}lineup.json"));
    }
    d
}

fn line(stub_host: &str, path: &str, number: &str, name: &str, tags: &str) -> Value {
    json!({
        "GuideNumber": number,
        "GuideName": name,
        "VideoCodec": "MPEG2",
        "AudioCodec": "AC3",
        "Tags": tags,
        "URL": format!("http://{stub_host}{path}auto/v{number}"),
    })
}

/// XMLTV time: `YYYYMMDDHHMMSS +0000`.
fn xmltv_time(t: chrono::DateTime<Utc>) -> String {
    t.format("%Y%m%d%H%M%S +0000").to_string()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn livetv_inputs_flow() {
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

    let lab = std::env::temp_dir().join(format!("parlour-ltv8-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&lab).unwrap();
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    {
        let playback = Arc::get_mut(&mut state.playback).expect("fresh playback state");
        playback.configure(lab.join("cache"), None);
    }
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
    let me: Value = resp.json().await.unwrap();
    let app = TestApp {
        base,
        client,
        cookie,
    };
    let profile = me["profiles"][0]["id"].as_str().unwrap().to_string();
    app.ok(
        Method::POST,
        &format!("/api/v1/profiles/{profile}/select"),
        Some(json!({})),
    )
    .await;

    // The stub.
    let stub = Stub::default();
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_host = stub_listener.local_addr().unwrap().to_string();
    {
        let stub_app = Router::new().fallback(stub_any).with_state(stub.clone());
        tokio::spawn(async move {
            axum::serve(stub_listener, stub_app).await.unwrap();
        });
    }
    let h = stub_host.as_str();
    stub.serve(
        "/tuner/discover.json",
        json_reply(&discover(h, "/tuner/", "1040ABCD", 3, true)),
    );
    let first_lineup = json!([
        line(h, "/tuner/", "5.1", "KHBR-HD", "favorite"),
        line(h, "/tuner/", "5.2", "KHBR-SD", ""),
        line(h, "/tuner/", "7.1", "Lighthouse", "drm"),
        line(h, "/tuner/", "8.1", "Premium Movies", "favorite,drm"),
        {"GuideNumber": "10.1", "GuideName": "Multicast", "URL": "udp://239.1.1.1:1234"},
    ]);
    let mut lineup_reply = json_reply(&first_lineup);
    lineup_reply.etag = Some("\"lineup-1\"");
    stub.serve("/tuner/lineup.json", lineup_reply);
    stub.serve(
        "/router/discover.json",
        text_reply(200, "<html>router login</html>", "text/html"),
    );
    let http = parlour_catalog::podcasts::http_client();

    // A Live TV library, and nothing in it the admin didn't add (D42).
    let lib = app
        .ok(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
        )
        .await;
    let library = id_of(&lib);
    let sources_path = format!("/api/v1/admin/livetv/libraries/{library}/sources");
    let guides_path = format!("/api/v1/admin/livetv/libraries/{library}/guide-sources");
    let channels_path = format!("/api/v1/admin/livetv/libraries/{library}/channels");
    assert_eq!(app.ok(Method::GET, &sources_path, None).await, json!([]));
    assert_eq!(app.ok(Method::GET, &guides_path, None).await, json!([]));
    let mut seen: Vec<String> = Vec::new();

    // ------------------------------------------- 1. adding a tuner
    // A credential in the tuner's address (user info), never shown.
    let userinfo = ["viewer", TOKEN].join(":");
    let tuner_address = format!("http://{userinfo}@{h}/tuner/");
    let add = |name: &str, address: &str| {
        json!({"name": name, "kind": "hdhomerun", "selection_mode": "chosen",
               "address": address})
    };
    for (what, body) in [
        (
            "no mode",
            json!({"name": "T", "kind": "hdhomerun", "address": tuner_address}),
        ),
        ("not http", add("T", &format!("rtsp://{h}/{TOKEN}"))),
        ("a dead host", add("T", "hdhr-1040abcd.example.test")),
        ("not a tuner", add("T", &format!("{h}/router"))),
        (
            "a limit by hand",
            json!({"name": "T", "kind": "hdhomerun", "selection_mode": "chosen",
                   "address": tuner_address, "max_streams": 9}),
        ),
    ] {
        let (status, err) = app.req(Method::POST, &sources_path, Some(body)).await;
        assert_eq!(status, 400, "{what}: {err}");
        assert_no_secrets(what, &err.to_string(), h);
    }
    let (_, err) = app
        .req(
            Method::POST,
            &sources_path,
            Some(add("T", &format!("{h}/router"))),
        )
        .await;
    assert!(
        err.to_string().contains("doesn't answer as an HDHomeRun"),
        "{err}"
    );
    assert_eq!(app.ok(Method::GET, &sources_path, None).await, json!([]));

    let tuner = app
        .ok(
            Method::POST,
            &sources_path,
            Some(add("Harbour HDHomeRun", &tuner_address)),
        )
        .await;
    seen.push(tuner.to_string());
    assert_eq!(tuner["kind"], "hdhomerun");
    assert_eq!(tuner["max_streams"], 3, "TunerCount is the limit");
    assert_eq!(tuner["device_id"], "1040ABCD");
    assert_eq!(tuner["host"], h);
    assert_eq!(tuner["credentials"], true);
    assert!(tuner["next_refresh_at"].is_string(), "{tuner}");
    assert!(tuner["refresh_job_id"].is_string());
    let tuner_id = id_of(&tuner);
    let source_path = format!("/api/v1/admin/livetv/sources/{tuner_id}");
    assert_eq!(
        stub.hits("/tuner/lineup.json"),
        0,
        "the lineup waits for the job"
    );
    let (stored,): (String,) = sqlx::query_as("SELECT address FROM livetv_sources WHERE id = $1")
        .bind(Uuid::parse_str(&tuner_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, tuner_address, "kept as a base URL");

    // ------------------------------------------- 2. the first refresh
    let jobs = run_jobs(&pool, &http).await;
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    assert_eq!(jobs[0]["result"]["applied"], 1, "{jobs:?}");
    let detail = app.ok(Method::GET, &source_path, None).await;
    seen.push(detail.to_string());
    let streams = &detail["streams"];
    assert_eq!(
        names(streams),
        ["KHBR-HD", "KHBR-SD", "Lighthouse", "Premium Movies"]
    );
    let hd = find(streams, "KHBR-HD");
    assert_eq!(hd["tvg_chno"], "5.1");
    assert_eq!(
        (hd["favorite"].clone(), hd["drm"].clone()),
        (json!(true), json!(false))
    );
    assert_eq!(find(streams, "Lighthouse")["drm"], true);
    let premium = find(streams, "Premium Movies");
    assert_eq!(
        (premium["favorite"].clone(), premium["drm"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(detail["source"]["drm_streams"], 2);
    // `chosen` mode: nothing picked (D42).
    assert!(streams
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["channel_ids"] == json!([])));
    assert_eq!(app.ok(Method::GET, &channels_path, None).await, json!([]));

    // ------------------------------------------------- 3. ticking
    let all_ids: Vec<Value> = streams
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].clone())
        .collect();
    let report = app
        .ok(
            Method::POST,
            &format!("{source_path}/selection"),
            Some(json!({"action": "tick", "stream_ids": all_ids})),
        )
        .await;
    assert_eq!(report["ticked"], 2, "{report}");
    assert_eq!(report["drm"], 2, "{report}");
    let channels = app.ok(Method::GET, &channels_path, None).await;
    let numbered: Vec<(Value, Value)> = channels
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["number"].clone(), c["name"].clone()))
        .collect();
    assert_eq!(
        numbered,
        [
            (json!("5.1"), json!("KHBR-HD")),
            (json!("5.2"), json!("KHBR-SD"))
        ]
    );
    let hd_channel = id_of(find(&channels, "KHBR-HD"));

    // -------------------------------- 4. a refresh that changes things
    stub.serve(
        "/tuner/discover.json",
        json_reply(&discover(h, "/tuner/", "1040ABCD", 2, true)),
    );
    let mut lineup_reply = json_reply(&json!([
        line(h, "/tuner/", "5.1", "KHBR-HD", "favorite,drm"),
        line(h, "/tuner/", "7.1", "Lighthouse", "drm"),
        line(h, "/tuner/", "8.1", "Premium Movies", "favorite,drm"),
        line(h, "/tuner/", "9.1", "Meadow", ""),
    ]));
    lineup_reply.etag = Some("\"lineup-2\"");
    stub.serve("/tuner/lineup.json", lineup_reply);
    let job = app
        .ok(Method::POST, &format!("{source_path}/refresh"), None)
        .await;
    assert_eq!(job["payload"]["source_id"], tuner_id.as_str());
    run_jobs(&pool, &http).await;
    let detail = app.ok(Method::GET, &source_path, None).await;
    assert_eq!(detail["source"]["max_streams"], 2, "a new TunerCount");
    let streams = &detail["streams"];
    assert_eq!(
        find(streams, "KHBR-SD")["available"],
        false,
        "dropped: kept"
    );
    assert_eq!(find(streams, "KHBR-HD")["drm"], true);
    assert_eq!(
        find(streams, "Meadow")["channel_ids"],
        json!([]),
        "new: unpicked"
    );
    // The channel that turned copy-protected is refused, with the reason,
    // before anything starts; its tuner is never asked.
    let before = stub.hits("/tuner/auto/v5.1");
    let (status, err) = app
        .req(
            Method::GET,
            &format!("/api/v1/livetv/channels/{hd_channel}/playback-info?client=web"),
            None,
        )
        .await;
    assert_eq!(status, 422, "{err}");
    assert_eq!(err["error"]["code"], "unplayable", "{err}");
    assert!(err.to_string().contains("copy-protected"), "{err}");
    assert_eq!(stub.hits("/tuner/auto/v5.1"), before);
    let channels = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(find(&channels, "KHBR-HD")["streams"][0]["drm"], true);
    // LTV9 discrepancy 4 (review/fix loop): a channel whose only stream
    // is copy-protected doesn't read as available, as playback refuses it.
    assert_eq!(find(&channels, "KHBR-HD")["available"], false);

    // A 304 still reads the tuner count.
    stub.serve(
        "/tuner/discover.json",
        json_reply(&discover(h, "/tuner/", "1040ABCD", 4, true)),
    );
    app.ok(Method::POST, &format!("{source_path}/refresh"), None)
        .await;
    let jobs = run_jobs(&pool, &http).await;
    assert_eq!(jobs[0]["result"]["not_modified"], 1, "{jobs:?}");
    let detail = app.ok(Method::GET, &source_path, None).await;
    assert_eq!(detail["source"]["max_streams"], 4);

    // ------------------------------------- 5. `all` and a busy tuner
    app.ok(
        Method::PUT,
        &source_path,
        Some(json!({"selection_mode": "all", "max_streams": 4})),
    )
    .await;
    let channels = app.ok(Method::GET, &channels_path, None).await;
    assert_eq!(
        names(&channels),
        ["KHBR-HD", "KHBR-SD", "Meadow"],
        "every playable stream is carried, no drm one"
    );
    let meadow = id_of(find(&channels, "Meadow"));
    assert_eq!(find(&channels, "Meadow")["number"], "9.1");
    stub.serve(
        "/tuner/auto/v9.1",
        Reply {
            status: 503,
            body: Vec::new(),
            content_type: "text/plain",
            etag: None,
            hdhomerun_error: Some("805 All Tuners In Use"),
        },
    );
    let (status, err) = app
        .req(
            Method::GET,
            &format!("/api/v1/livetv/channels/{meadow}/playback-info?client=web"),
            None,
        )
        .await;
    assert_eq!(status, 503, "{err}");
    assert_eq!(err["error"]["code"], "all_tuners_in_use", "{err}");
    assert_eq!(
        stub.hits("/tuner/auto/v9.1"),
        1,
        "the lineup's URL is what plays"
    );
    seen.push(err.to_string());

    // A tuner's limit can't be set by hand; the page's own value passes.
    let (status, err) = app
        .req(Method::PUT, &source_path, Some(json!({"max_streams": 9})))
        .await;
    assert_eq!(status, 400, "{err}");
    // A new address is read at once: a dead one is refused, unchanged.
    let (status, err) = app
        .req(
            Method::PUT,
            &source_path,
            Some(json!({"address": "tuner-2.example.test"})),
        )
        .await;
    assert_eq!(status, 400, "{err}");
    assert_no_secrets("a refused edit", &err.to_string(), h);
    let (stored,): (String,) = sqlx::query_as("SELECT address FROM livetv_sources WHERE id = $1")
        .bind(Uuid::parse_str(&tuner_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, tuner_address);

    // ------------------------------- 6. failures change nothing
    let unchanged = snapshot(&pool).await;
    let failing: [(Option<Reply>, Option<Reply>, &str); 3] = [
        (
            Some(text_reply(500, "oops", "text/plain")),
            None,
            "the tuner's discover.json answered HTTP 500",
        ),
        (
            None,
            Some(json_reply(&json!([]))),
            "the tuner's lineup lists no channels",
        ),
        (
            None,
            Some(text_reply(200, "<html>busy</html>", "text/html")),
            "the tuner's lineup can't be read",
        ),
    ];
    for (n, (disc, lineup, reason)) in failing.into_iter().enumerate() {
        stub.serve(
            "/tuner/discover.json",
            disc.unwrap_or_else(|| json_reply(&discover(h, "/tuner/", "1040ABCD", 4, true))),
        );
        if let Some(l) = lineup {
            stub.serve("/tuner/lineup.json", l);
        }
        app.ok(Method::POST, &format!("{source_path}/refresh"), None)
            .await;
        let jobs = run_jobs(&pool, &http).await;
        assert_eq!(jobs[0]["result"]["failed"], 1, "{jobs:?}");
        assert!(
            jobs[0]["errors"]
                .to_string()
                .contains("the lineup wasn't refreshed"),
            "{jobs:?}"
        );
        let detail = app.ok(Method::GET, &source_path, None).await;
        let error = detail["source"]["last_error"].as_str().unwrap();
        assert!(error.starts_with(reason), "{error}");
        assert_eq!(detail["source"]["consecutive_failures"], n + 1);
        assert_eq!(
            snapshot(&pool).await,
            unchanged,
            "{reason}: nothing changed"
        );
        seen.push(detail.to_string());
    }
    // An upload is refused: a tuner's lineup comes from the tuner.
    let resp = app
        .client
        .post(format!("{}{source_path}/playlist", app.base))
        .header("Cookie", format!("parlour_session={}", app.cookie))
        .body("#EXTM3U\n#EXTINF:-1,X\nhttp://x.example.test/x.ts\n")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 400);
    // LTV9 discrepancy 1 (review/fix loop): one sentence, one full stop.
    let refusal: Value = resp.json().await.unwrap();
    assert_eq!(
        refusal["error"]["message"],
        "That file can't be used: only an M3U source takes a playlist file."
    );
    // Back to a good lineup: the failures reset.
    stub.serve(
        "/tuner/lineup.json",
        json_reply(&json!([
            line(h, "/tuner/", "5.1", "KHBR-HD", "favorite"),
            line(h, "/tuner/", "5.2", "KHBR-SD", ""),
            line(h, "/tuner/", "9.1", "Meadow", ""),
        ])),
    );

    // ------------------------------------------- 7. the schedule
    sqlx::query("UPDATE livetv_sources SET last_checked_at = now() - interval '2 days'")
        .execute(&pool)
        .await
        .unwrap();
    let job = parlour_server::livetv::tick(&pool, Utc::now())
        .await
        .unwrap();
    assert!(job.is_some(), "a tuner is due on its schedule");
    let jobs = run_jobs(&pool, &http).await;
    assert_eq!(jobs[0]["payload"]["trigger"], "schedule");
    assert_eq!(jobs[0]["result"]["applied"], 1, "{jobs:?}");
    let detail = app.ok(Method::GET, &source_path, None).await;
    assert_eq!(detail["source"]["consecutive_failures"], 0);
    assert_eq!(
        find(&detail["streams"], "KHBR-SD")["available"],
        true,
        "back"
    );
    assert_eq!(find(&detail["streams"], "KHBR-HD")["drm"], false);

    // --------------------- 8. an HDHomeRun emulation at a path (HDHR link)
    stub.serve(
        "/hdhr/discover.json",
        json_reply(&discover(h, "/hdhr/", "DISPATCHARR1", 6, false)),
    );
    stub.serve(
        "/hdhr/lineup.json",
        json_reply(&json!([
            line(h, "/hdhr/", "101", "Harbour News", ""),
            line(h, "/hdhr/", "102", "Lighthouse Sports", ""),
        ])),
    );
    let emulated = app
        .ok(
            Method::POST,
            &sources_path,
            Some(add("Dispatcharr HDHR", &format!("{h}/hdhr"))),
        )
        .await;
    seen.push(emulated.to_string());
    assert_eq!(emulated["max_streams"], 6);
    assert_eq!(emulated["device_id"], "DISPATCHARR1");
    run_jobs(&pool, &http).await;
    let emulated_detail = app
        .ok(
            Method::GET,
            &format!("/api/v1/admin/livetv/sources/{}", id_of(&emulated)),
            None,
        )
        .await;
    assert_eq!(
        names(&emulated_detail["streams"]),
        ["Harbour News", "Lighthouse Sports"]
    );
    assert_eq!(
        stub.hits("/hdhr/lineup.json"),
        1,
        "<base>lineup.json by default"
    );

    // --------------------------------------- 9. the Dispatcharr preset
    let now = Utc::now();
    let m3u = format!(
        "#EXTM3U\n\
         #EXTINF:-1 tvg-id=\"harbour.news\" tvg-chno=\"201\" group-title=\"News\",Harbour News\n\
         http://{h}/disp/stream/1?token={TOKEN}\n\
         #EXTINF:-1 tvg-id=\"meadow.kids\" tvg-chno=\"202\" group-title=\"Kids\",Meadow Kids\n\
         http://{h}/disp/stream/2?token={TOKEN}\n"
    );
    stub.serve("/disp/output/m3u", text_reply(200, &m3u, "audio/x-mpegurl"));
    let epg = format!(
        "<?xml version=\"1.0\"?>\n<tv>\n\
         <channel id=\"harbour.news\"><display-name>Harbour News</display-name></channel>\n\
         <channel id=\"meadow.kids\"><display-name>Meadow Kids</display-name></channel>\n\
         <channel id=\"khbr.ota\"><display-name>KHBR</display-name></channel>\n\
         <programme start=\"{a}\" stop=\"{b}\" channel=\"harbour.news\"><title>Evening Bulletin</title></programme>\n\
         <programme start=\"{a}\" stop=\"{b}\" channel=\"khbr.ota\"><title>Harbour Tonight</title></programme>\n\
         </tv>\n",
        a = xmltv_time(now - Duration::hours(1)),
        b = xmltv_time(now + Duration::hours(1)),
    );
    stub.serve("/disp/output/epg", text_reply(200, &epg, "application/xml"));
    let link = |path: &str| format!("http://{h}/disp/output/{path}?token={TOKEN}");
    let preset_path = format!("/api/v1/admin/livetv/libraries/{library}/dispatcharr");
    let counts = |pool: PgPool| async move {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM livetv_sources)
                  + (SELECT count(*) FROM livetv_guide_sources)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        n
    };
    let before = counts(pool.clone()).await;
    // Both links are needed, and neither is quoted back.
    let (status, err) = app
        .req(
            Method::POST,
            &preset_path,
            Some(json!({"m3u_address": link("m3u"), "selection_mode": "all"})),
        )
        .await;
    assert_eq!(status, 400, "{err}");
    assert_no_secrets("a refused preset", &err.to_string(), h);
    // A name either list holds is a 409, and nothing is made.
    let (status, err) = app
        .req(
            Method::POST,
            &preset_path,
            Some(
                json!({"name": "Harbour HDHomeRun", "m3u_address": link("m3u"),
                        "epg_address": link("epg"), "selection_mode": "all"}),
            ),
        )
        .await;
    assert_eq!(status, 409, "{err}");
    assert_eq!(counts(pool.clone()).await, before, "nothing made");
    let preset = app
        .ok(
            Method::POST,
            &preset_path,
            Some(
                json!({"m3u_address": link("m3u"), "epg_address": link("epg"),
                        "selection_mode": "all"}),
            ),
        )
        .await;
    seen.push(preset.to_string());
    assert_eq!(counts(pool.clone()).await, before + 2, "two sources");
    assert_eq!(preset["source"]["name"], "Dispatcharr");
    assert_eq!(preset["source"]["kind"], "m3u");
    assert_eq!(preset["source"]["selection_mode"], "all");
    assert_eq!(preset["source"]["credentials"], true);
    assert_eq!(preset["guide_source"]["name"], "Dispatcharr");
    assert_eq!(preset["guide_source"]["priority"], 0);
    assert_eq!(preset["guide_source"]["host"], h);
    assert!(preset["refresh_job_id"].is_string());
    assert!(preset["guide_refresh_job_id"].is_string());
    let jobs = run_jobs(&pool, &http).await;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0]["result"]["channels_added"], 2, "{jobs:?}");
    let guide_jobs = run_guide_jobs(&pool, &http).await;
    assert_eq!(guide_jobs.len(), 1);
    seen.extend(guide_jobs.iter().map(Value::to_string));
    let channels = app.ok(Method::GET, &channels_path, None).await;
    seen.push(channels.to_string());
    assert_eq!(find(&channels, "Harbour News")["guide_match"], "tvg_id");
    assert_eq!(find(&channels, "Meadow Kids")["guide_match"], "tvg_id");
    // The tuner's KHBR-HD finds the guide's KHBR by name (HD ignored).
    assert_eq!(find(&channels, "KHBR-HD")["guide_match"], "name");
    let guide = app
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/guide?library={library}"),
            None,
        )
        .await;
    seen.push(guide.to_string());
    assert!(
        guide.to_string().contains("Harbour Tonight"),
        "the tuner's channel has its programme: {guide}"
    );

    // ------------------------------------------------- 10. secrets
    for page in [&sources_path, &guides_path, &channels_path, &source_path] {
        let text = app.ok(Method::GET, page, None).await.to_string();
        assert_no_address("an admin page", &text);
    }
    for text in &seen {
        assert_no_address("a response", text);
    }
    let activity = app
        .ok(
            Method::GET,
            "/api/v1/admin/activity?category=livetv&limit=200",
            None,
        )
        .await;
    let entries = activity["entries"].as_array().unwrap();
    let summaries: Vec<&str> = entries
        .iter()
        .map(|e| e["summary"].as_str().unwrap())
        .collect();
    assert!(
        summaries.iter().any(|s| s.contains(
            "added Live TV tuner Harbour HDHomeRun (Live TV) (HDHomeRun 1040ABCD, 3 tuners)"
        )),
        "{summaries:?}"
    );
    assert!(
        summaries
            .iter()
            .any(|s| s.contains("3 tuners") && s.contains("refreshed")),
        "{summaries:?}"
    );
    let presets = entries
        .iter()
        .filter(|e| e["detail"]["preset"] == "dispatcharr")
        .count();
    assert_eq!(presets, 2, "one entry per source the preset made");
    let (jobs,): (Vec<String>,) = sqlx::query_as(
        "SELECT COALESCE(array_agg(row_to_json(j)::text), '{}') FROM jobs j
         WHERE kind IN ('refresh_livetv', 'refresh_livetv_guide')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (errors,): (Vec<String>,) = sqlx::query_as(
        "SELECT COALESCE(array_agg(last_error), '{}') FROM livetv_sources
         WHERE last_error IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for text in jobs
        .iter()
        .chain(errors.iter())
        .chain(std::iter::once(&activity.to_string()))
    {
        assert_no_secrets("a job, error or Activity entry", text, h);
    }
    // DeviceAuth is never kept.
    let (rows,): (String,) =
        sqlx::query_as("SELECT string_agg(row_to_json(s)::text, ',') FROM livetv_sources s")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!rows.contains("fixture-device-auth"));

    let _ = std::fs::remove_dir_all(&lab);
}

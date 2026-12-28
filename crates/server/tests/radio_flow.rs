//! End-to-end test of LTV10 (internet radio: FM stations as audio-only
//! live sources) against a real Postgres, the real ffmpeg, and a local
//! stub that plays every outside part: an Icecast-like MP3 stream with
//! ICY metadata, a plain MP3 with cover art, an AAC and an Opus stream
//! (all made by ffmpeg at the start, and streamed slowly as live ones
//! are), an M3U of stations, an HTML page, a PLS file, a TV channel's
//! MPEG-TS, and radio-browser.info's API:
//!
//! - the `radio` kind: no folders, the kind fixed; its station list is
//!   the only way stations are added, a tuner and the Dispatcharr preset
//!   are refused in it, and a Live TV library has no stations;
//! - adding by address: a web page, a playlist file, a dead host, a 404
//!   and a non-http address are each refused with a fixed sentence and
//!   make nothing; a stream is added, shown by its host; a second add of
//!   the same address is a 409;
//! - radio-browser: the search sends Parlour's User-Agent and the
//!   documented parameters, shows hosts only, marks what is added and
//!   what the web can play; a result is added by its uuid (its address
//!   read by the server), once; a click is counted when it plays;
//! - an M3U of stations refreshes as LTV3's playlists do; the station
//!   list is never refreshed, takes no upload and has no address;
//! - viewers: no grant sees nothing; the list is in channel order with
//!   logos; favourites are each profile's own; a TV channel isn't a
//!   station; stations never appear among TV channels or in the guide;
//! - playback: an ICY station plays as audio-only HLS with its
//!   `StreamTitle` as now playing (changing as the stream says), and no
//!   metadata left in the segments; a cover-art MP3 plays with no video;
//!   Opus and Vorbis stations are converted to AAC (D151); a TV stream is never
//!   asked for ICY metadata;
//! - removing a station takes its channel and its favourites;
//! - no answer, Activity entry or log line carries a station's address
//!   or the fixture credential.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg on the PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test radio_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use reqwest::Method;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

/// The fixture token every flow uses for a provider credential.
const TOKEN: &str = "fake-feed-token";
/// The fixture sign-in phrase.
const FIXTURE_PHRASE: &str = "admin-pass-123";
/// The stub streams its files this many times faster than real time.
const SPEED: u64 = 2;
/// How often the ICY stream puts in a metadata block.
const METAINT: usize = 8192;
/// The ICY stream's titles: the first until this many blocks, then the
/// second.
const FIRST_TITLE_BLOCKS: usize = 24;
const FIRST_TITLE: &str = "Harbour Band - First Light";
const SECOND_TITLE: &str = "Caf\u{e9} Trio - Second Song";

const HARBOUR_UUID: &str = "6f1c2d3e-0000-4000-8000-0000000000a1";
const VALLEY_UUID: &str = "6f1c2d3e-0000-4000-8000-0000000000a2";

#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

#[derive(serde::Serialize)]
struct Accept<'a> {
    token: &'a str,
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

// ------------------------------------------------------------ fixtures

fn ffmpeg(dir: &FsPath, args: &[&str]) {
    let status = std::process::Command::new("ffmpeg")
        .current_dir(dir)
        .args(["-y", "-v", "error"])
        .args(args)
        .status()
        .expect("ffmpeg");
    assert!(status.success(), "ffmpeg {args:?}");
}

fn make_fixtures(dir: &FsPath) {
    let tone = "sine=frequency=440:sample_rate=44100:duration=180";
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            tone,
            "-c:a",
            "libmp3lame",
            "-b:a",
            "64k",
            "harbour.mp3",
        ],
    );
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            tone,
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-f",
            "adts",
            "night.aac",
        ],
    );
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:sample_rate=48000:duration=180",
            "-c:a",
            "libopus",
            "-b:a",
            "48k",
            "valley.ogg",
        ],
    );
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=300:sample_rate=44100:duration=180",
            "-c:a",
            "libvorbis",
            "vorbis.ogg",
        ],
    );
    // A small picture: the cover art, and the station's icon.
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=64x64:rate=1",
            "-frames:v",
            "1",
            "icon.png",
        ],
    );
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            tone,
            "-i",
            "icon.png",
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "64k",
            "-c:v",
            "mjpeg",
            "-id3v2_version",
            "3",
            "-disposition:v",
            "attached_pic",
            "cover.mp3",
        ],
    );
    // A TV channel, to show TV streams are left alone.
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x90:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000",
            "-t",
            "120",
            "-g",
            "25",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-f",
            "mpegts",
            "tv.ts",
        ],
    );
}

/// `audio` with an ICY metadata block after every `METAINT` bytes.
fn icy_body(audio: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(audio.len() + audio.len() / METAINT * 64);
    for (n, chunk) in audio.chunks(METAINT).enumerate() {
        out.extend_from_slice(chunk);
        if chunk.len() < METAINT {
            break;
        }
        // A title in every fourth block; the others say "no change".
        if n % 4 != 0 {
            out.push(0);
            continue;
        }
        let title = if n < FIRST_TITLE_BLOCKS {
            FIRST_TITLE
        } else {
            SECOND_TITLE
        };
        let text = format!("StreamTitle='{title}';StreamUrl='';");
        let mut bytes = text.into_bytes();
        let blocks = bytes.len().div_ceil(16);
        bytes.resize(blocks * 16, 0);
        out.push(blocks as u8);
        out.extend_from_slice(&bytes);
    }
    out
}

// ------------------------------------------------------------ the stub

/// One search as radio-browser's stub saw it: its User-Agent and query.
type Search = (String, HashMap<String, String>);

#[derive(Clone, Default)]
struct Stub {
    dir: Arc<PathBuf>,
    /// `{path}` → how often it was asked for.
    hits: Arc<Mutex<HashMap<String, usize>>>,
    /// What radio-browser's search was sent: its User-Agent and query.
    searches: Arc<Mutex<Vec<Search>>>,
    /// The directory's stations, as JSON values.
    directory: Arc<Mutex<Vec<Value>>>,
}

impl Stub {
    fn hit(&self, path: &str) {
        *self
            .hits
            .lock()
            .unwrap()
            .entry(path.to_string())
            .or_default() += 1;
    }

    fn hits(&self, path: &str) -> usize {
        self.hits.lock().unwrap().get(path).copied().unwrap_or(0)
    }
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "mp3" => "audio/mpeg",
        "aac" => "audio/aac",
        "ogg" => "audio/ogg",
        "ts" => "video/mp2t",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

/// `bytes` at `SPEED` times the rate of a `secs`-long stream.
fn throttled(
    bytes: Vec<u8>,
    secs: u64,
    kind: &'static str,
    extra: Vec<(&'static str, String)>,
) -> Response {
    let per_tick = (bytes.len() as u64 * SPEED / secs / 10).max(188) as usize;
    let (mut tx, rx) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        for chunk in bytes.chunks(per_tick) {
            if tx.write_all(chunk).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let mut resp = (
        StatusCode::OK,
        [("content-type", kind)],
        axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(rx)),
    )
        .into_response();
    for (k, v) in extra {
        resp.headers_mut().insert(k, v.parse().unwrap());
    }
    resp
}

fn asked_for_icy(headers: &HeaderMap) -> bool {
    headers
        .get("icy-metadata")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim() == "1")
}

/// An Icecast-like stream: with ICY metadata when asked for it.
async fn stub_icy(
    State(stub): State<Stub>,
    Path((token, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    stub.hit(&format!("icy/{name}"));
    if token != TOKEN {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(bytes) = std::fs::read(stub.dir.join(&name)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if asked_for_icy(&headers) {
        stub.hit(&format!("icy-asked/{name}"));
        let body = icy_body(&bytes);
        return throttled(
            body,
            180,
            content_type(&name),
            vec![
                ("icy-metaint", METAINT.to_string()),
                ("icy-name", "Harbour FM".to_string()),
            ],
        );
    }
    throttled(bytes, 180, content_type(&name), vec![])
}

/// A plain stream; records whether ICY metadata was asked for.
async fn stub_plain(
    State(stub): State<Stub>,
    Path((token, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    stub.hit(&format!("plain/{name}"));
    if asked_for_icy(&headers) {
        stub.hit(&format!("icy-asked/{name}"));
    }
    if token != TOKEN {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(bytes) = std::fs::read(stub.dir.join(&name)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let secs = if name.ends_with(".ts") { 120 } else { 180 };
    throttled(bytes, secs, content_type(&name), vec![])
}

/// Fixed pages: playlists, a web page, a PLS, the icon.
async fn stub_file(State(stub): State<Stub>, Path(name): Path<String>) -> Response {
    stub.hit(&format!("files/{name}"));
    let host = stub.dir.join("host.txt");
    let host = std::fs::read_to_string(host).unwrap_or_default();
    match name.as_str() {
        "page.html" => (
            StatusCode::OK,
            [("content-type", "text/html; charset=utf-8")],
            "<!DOCTYPE html><html><body>Listen live!</body></html>".to_string(),
        )
            .into_response(),
        "listen.pls" => (
            StatusCode::OK,
            [("content-type", "audio/x-scpls")],
            format!("[playlist]\nNumberOfEntries=1\nFile1=http://{host}/icy/{TOKEN}/harbour.mp3\n"),
        )
            .into_response(),
        "stations.m3u" => (
            StatusCode::OK,
            [("content-type", "audio/x-mpegurl")],
            format!(
                "#EXTM3U\n#EXTINF:-1 tvg-id=\"night.example\" group-title=\"Jazz\",Night AAC\n\
                 http://{host}/plain/{TOKEN}/night.aac\n"
            ),
        )
            .into_response(),
        "tv.m3u" => (
            StatusCode::OK,
            [("content-type", "audio/x-mpegurl")],
            format!(
                "#EXTM3U\n#EXTINF:-1 tvg-chno=\"7\" group-title=\"News\",Harbour TV\n\
                 http://{host}/plain/{TOKEN}/tv.ts\n"
            ),
        )
            .into_response(),
        "icon.png" => match std::fs::read(stub.dir.join("icon.png")) {
            Ok(bytes) => ([("content-type", "image/png")], bytes).into_response(),
            Err(_) => StatusCode::NOT_FOUND.into_response(),
        },
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn user_agent(headers: &HeaderMap) -> String {
    headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

async fn rb_search(
    State(stub): State<Stub>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    stub.hit("json/stations/search");
    stub.searches
        .lock()
        .unwrap()
        .push((user_agent(&headers), q.clone()));
    let name = q.get("name").cloned().unwrap_or_default().to_lowercase();
    let list: Vec<Value> = stub
        .directory
        .lock()
        .unwrap()
        .iter()
        .filter(|s| {
            s["name"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains(&name)
        })
        .cloned()
        .collect();
    axum::Json(Value::Array(list)).into_response()
}

async fn rb_byuuid(
    State(stub): State<Stub>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> Response {
    stub.hit(&format!("json/stations/byuuid/{uuid}"));
    assert!(user_agent(&headers).starts_with("Parlour/"));
    let list: Vec<Value> = stub
        .directory
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s["stationuuid"] == uuid)
        .cloned()
        .collect();
    axum::Json(Value::Array(list)).into_response()
}

async fn rb_click(
    State(stub): State<Stub>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> Response {
    stub.hit(&format!("json/url/{uuid}"));
    assert!(user_agent(&headers).starts_with("Parlour/"));
    axum::Json(json!({"ok": "true", "message": "retrieved station url", "stationuuid": uuid}))
        .into_response()
}

// --------------------------------------------------------------- client

#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    base: String,
    cookie: Option<String>,
}

impl Client {
    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut b = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(c) = &self.cookie {
            b = b.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(body) = body {
            b = b.json(&body);
        }
        let resp = b.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json::<Value>().await.unwrap_or(Value::Null))
    }

    async fn ok(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (status, value) = self.req(method, path, body).await;
        assert!((200..300).contains(&status), "{path}: {status} {value}");
        value
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        self.req(Method::GET, path, None).await
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.req(Method::POST, path, Some(body)).await
    }

    async fn status(&self, method: Method, path: &str) -> u16 {
        self.req(method, path, None).await.0
    }

    /// The raw answer: status, content type, body.
    async fn raw(&self, path: &str) -> (u16, String, Vec<u8>) {
        let mut b = self.http.get(format!("{}{}", self.base, path));
        if let Some(c) = &self.cookie {
            b = b.header("Cookie", format!("parlour_session={c}"));
        }
        let resp = b.send().await.expect("request");
        let status = resp.status().as_u16();
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        (status, ct, resp.bytes().await.unwrap().to_vec())
    }
}

async fn login(http: &reqwest::Client, base: &str, user: &str) -> (Client, Value) {
    let res = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&SignIn {
            username: user,
            phrase: FIXTURE_PHRASE,
        })
        .send()
        .await
        .expect("login");
    assert_eq!(res.status(), 200);
    let cookie = res
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .and_then(|kv| kv.split_once('='))
        .map(|(_, v)| v.to_string())
        .expect("session cookie");
    let me: Value = res.json().await.unwrap();
    let client = Client {
        http: http.clone(),
        base: base.to_string(),
        cookie: Some(cookie),
    };
    let profile = me["profiles"][0]["id"].as_str().unwrap().to_string();
    let (s, v) = client
        .post(&format!("/api/v1/profiles/{profile}/select"), json!({}))
        .await;
    assert_eq!(s, 200, "{v}");
    (client, me)
}

async fn serve(state: parlour_server::http::AppState) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = parlour_server::http::router(state);
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    base
}

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("an id").to_string()
}

fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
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

/// Nothing a viewer, an admin or Activity sees may carry a station's
/// address or the provider's credential.
fn assert_no_address(what: &str, text: &str) {
    for secret in [
        TOKEN,
        "/icy/",
        "/plain/",
        "/files/",
        "harbour.mp3",
        "cover.mp3",
        "dead.example.test",
    ] {
        assert!(!text.contains(secret), "{what} leaks {secret}: {text}");
    }
}

/// The server's log lines, as written.
#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

async fn eventually<F, Fut>(what: &str, mut ok: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..200 {
        if ok().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for {what}");
}

fn info_path(station: &str) -> String {
    format!("/api/v1/livetv/channels/{station}/playback-info?client=web")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn radio_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let logs = LogBuffer::default();
    {
        let logs = logs.clone();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_writer(move || logs.clone())
            .init();
    }
    let lab = std::env::temp_dir().join(format!("parlour-ltv10-{}", Uuid::new_v4().simple()));
    let media = lab.join("media");
    let cache = lab.join("cache");
    let art = lab.join("artwork");
    std::fs::create_dir_all(&media).unwrap();
    make_fixtures(&media);

    // The stub, first: radio-browser is pinned to it.
    let stub = Stub {
        dir: Arc::new(media.clone()),
        ..Stub::default()
    };
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_host = stub_listener.local_addr().unwrap().to_string();
    std::fs::write(media.join("host.txt"), &stub_host).unwrap();
    {
        let app = Router::new()
            .route("/icy/{token}/{name}", get(stub_icy))
            .route("/plain/{token}/{name}", get(stub_plain))
            .route("/files/{name}", get(stub_file))
            .route("/rb/json/stations/search", get(rb_search))
            .route("/rb/json/stations/byuuid/{uuid}", get(rb_byuuid))
            .route("/rb/json/url/{uuid}", get(rb_click))
            .with_state(stub.clone());
        tokio::spawn(async move {
            axum::serve(stub_listener, app).await.unwrap();
        });
    }
    let at = |kind: &str, file: &str| format!("http://{stub_host}/{kind}/{TOKEN}/{file}");
    *stub.directory.lock().unwrap() = vec![
        json!({
            "stationuuid": HARBOUR_UUID, "name": "Lighthouse Radio",
            "url": format!("http://{stub_host}/files/listen.pls"),
            "url_resolved": at("plain", "cover.mp3"),
            "favicon": format!("http://{stub_host}/files/icon.png"),
            "tags": "oldies,pop", "countrycode": "CA", "language": "english",
            "codec": "MP3", "bitrate": 64, "hls": 0, "lastcheckok": 1,
            "votes": 12, "clickcount": 40,
        }),
        json!({
            "stationuuid": VALLEY_UUID, "name": "Valley Lighthouse Opus",
            "url_resolved": at("plain", "valley.ogg"),
            "tags": "ambient", "countrycode": "CA", "codec": "OGG", "bitrate": 48,
            "hls": 0, "lastcheckok": 1, "votes": 3, "clickcount": 5,
        }),
    ];

    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        FIXTURE_PHRASE.to_string(),
    );
    vars.insert(
        "PARLOUR_RADIO_BROWSER_BASE".to_string(),
        format!("http://{stub_host}/rb"),
    );
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    assert_eq!(
        cfg.radio_browser_base.as_deref(),
        Some(format!("http://{stub_host}/rb").as_str())
    );
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");

    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.radio_browser = parlour_catalog::radio::RadioBrowser::new(cfg.radio_browser_base.clone());
    {
        let playback = Arc::get_mut(&mut state.playback).expect("fresh playback state");
        playback.configure(cache.clone(), None);
        playback.live.set_idle(Duration::from_secs(8));
    }
    // The server, and one that takes a station from the directory at the
    // stub's private address.
    let mut lenient = state.clone();
    lenient.podcast_http = parlour_catalog::podcasts::http_client();
    let base = serve(state).await;
    let lenient = serve(lenient).await;
    let http = reqwest::Client::new();
    let (admin, _) = login(&http, &base, "jordan").await;
    let lenient = Client {
        base: lenient,
        ..admin.clone()
    };
    let feed_http = parlour_catalog::podcasts::http_client();
    let run_jobs = || async {
        while let Some(job) = parlour_jobs::claim_next(&pool, parlour_jobs::JobKind::RefreshLiveTv)
            .await
            .unwrap()
        {
            parlour_server::livetv::run_refresh_job_claimed(&pool, &feed_http, job, Some(&art))
                .await;
        }
    };
    let mut seen: Vec<String> = Vec::new();

    // A second person, with no grant yet.
    let (s, invite) = admin.post("/api/v1/admin/invites", json!({})).await;
    assert_eq!(s, 201, "{invite}");
    let invite_token = invite["token"].as_str().unwrap().to_string();
    let resp = http
        .post(format!("{base}/api/v1/invites/accept"))
        .json(&Accept {
            token: &invite_token,
            username: "sam",
            phrase: FIXTURE_PHRASE,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 201);
    let (sam, sam_me) = login(&http, &base, "sam").await;
    let sam_profile = sam_me["profiles"][0]["id"].as_str().unwrap().to_string();

    // ------------------------------------------------- 1. the radio kind
    let (s, v) = admin
        .post(
            "/api/v1/admin/libraries",
            json!({"name": "Radio", "kind": "radio", "paths": ["/media/radio"]}),
        )
        .await;
    assert_eq!(s, 400, "a radio library has no folders: {v}");
    let radio = id_of(
        &admin
            .ok(
                Method::POST,
                "/api/v1/admin/libraries",
                Some(json!({"name": "Radio", "kind": "radio", "paths": []})),
            )
            .await,
    );
    let (s, v) = admin
        .req(
            Method::PATCH,
            &format!("/api/v1/admin/libraries/{radio}"),
            Some(json!({"name": "Radio", "kind": "livetv", "paths": []})),
        )
        .await;
    assert_eq!(s, 400, "the kind is fixed: {v}");
    let tv = id_of(
        &admin
            .ok(
                Method::POST,
                "/api/v1/admin/libraries",
                Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
            )
            .await,
    );
    let stations_path = format!("/api/v1/admin/livetv/libraries/{radio}/stations");
    let sources_path = format!("/api/v1/admin/livetv/libraries/{radio}/sources");
    // A Live TV library has no stations; a radio library takes no tuner,
    // no Dispatcharr and no hand-made station list.
    let (s, v) = admin
        .post(
            &format!("/api/v1/admin/livetv/libraries/{tv}/stations"),
            json!({"name": "X", "url": at("icy", "harbour.mp3")}),
        )
        .await;
    assert_eq!(
        (s, v["error"]["message"].as_str()),
        (400, Some("Only a radio library has stations."))
    );
    let (s, v) = admin
        .post(
            &sources_path,
            json!({"name": "Tuner", "kind": "hdhomerun", "address": "127.0.0.1:9", "selection_mode": "all"}),
        )
        .await;
    assert_eq!(s, 400, "{v}");
    assert!(v.to_string().contains("M3U playlists of stations"), "{v}");
    for library in [&radio, &tv] {
        let (s, v) = admin
            .post(
                &format!("/api/v1/admin/livetv/libraries/{library}/sources"),
                json!({"name": "Mine", "kind": "stations", "address": "http://x.example.test/", "selection_mode": "all"}),
            )
            .await;
        assert_eq!(s, 400, "{v}");
    }
    let (s, v) = admin
        .post(
            &format!("/api/v1/admin/livetv/libraries/{radio}/dispatcharr"),
            json!({"m3u_address": "http://d.example.test/m3u", "epg_address": "http://d.example.test/epg", "selection_mode": "all"}),
        )
        .await;
    assert_eq!(s, 400, "{v}");
    // The guide's routes refuse a radio library.
    let (s, _) = admin
        .get(&format!(
            "/api/v1/admin/livetv/libraries/{radio}/guide-sources"
        ))
        .await;
    assert_eq!(s, 400);

    // ---------------------------------------------- 2. adding by address
    for (url, why) in [
        (format!("http://{stub_host}/files/page.html"), "web page"),
        (
            format!("http://{stub_host}/files/listen.pls"),
            "playlist file",
        ),
        (
            format!("http://dead.example.test/icy/{TOKEN}/x.mp3"),
            "didn't answer",
        ),
        (
            format!("http://{stub_host}/files/missing.mp3?token={TOKEN}"),
            "HTTP 404",
        ),
        (
            format!("rtsp://{stub_host}/live/{TOKEN}"),
            "full http or https",
        ),
    ] {
        let (s, v) = admin
            .post(&stations_path, json!({"name": "Bad", "url": url}))
            .await;
        assert_eq!(s, 400, "{url}: {v}");
        assert!(
            v["error"]["message"].as_str().unwrap().contains(why),
            "{why}: {v}"
        );
        seen.push(v.to_string());
    }
    let (s, v) = admin
        .post(&stations_path, json!({"url": at("icy", "harbour.mp3")}))
        .await;
    assert_eq!(s, 400, "a name is needed: {v}");
    assert_eq!(admin.ok(Method::GET, &stations_path, None).await, json!([]));
    assert_eq!(
        admin.ok(Method::GET, &sources_path, None).await,
        json!([]),
        "nothing made by a refused add"
    );
    let harbour = admin
        .ok(
            Method::POST,
            &stations_path,
            Some(json!({"name": "Harbour FM", "url": at("icy", "harbour.mp3"), "group": " News "})),
        )
        .await;
    seen.push(harbour.to_string());
    assert_eq!(harbour["host"], stub_host.as_str());
    assert_eq!(harbour["group"], "News");
    assert_eq!(harbour["stationuuid"], Value::Null);
    assert!(harbour["channel_id"].is_string());
    let harbour_stream = id_of(&harbour);
    let harbour_ch = harbour["channel_id"].as_str().unwrap().to_string();
    let station_list = harbour["source_id"].as_str().unwrap().to_string();
    let (s, v) = admin
        .post(
            &stations_path,
            json!({"name": "Harbour Again", "url": at("icy", "harbour.mp3")}),
        )
        .await;
    assert_eq!(s, 409, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Harbour FM"),
        "{v}"
    );
    // The station list: a source with no address, never refreshed.
    let sources = admin.ok(Method::GET, &sources_path, None).await;
    seen.push(sources.to_string());
    let list = named(&sources, "Stations");
    assert_eq!(list["kind"], "stations");
    assert_eq!(list["host"], Value::Null);
    assert_eq!(list["selection_mode"], "all");
    assert_eq!(list["next_refresh_at"], Value::Null);
    let list_path = format!("/api/v1/admin/livetv/sources/{station_list}");
    assert_eq!(
        admin
            .status(Method::POST, &format!("{list_path}/refresh"))
            .await,
        400
    );
    let resp = http
        .post(format!("{base}{list_path}/playlist"))
        .header(
            "Cookie",
            format!("parlour_session={}", admin.cookie.as_ref().unwrap()),
        )
        .body("#EXTM3U\n#EXTINF:-1,X\nhttp://x.example.test/x.mp3\n")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 400);
    for patch in [
        json!({"address": "http://x.example.test/"}),
        json!({"selection_mode": "chosen"}),
        json!({"refresh_schedule": "0 * * * *"}),
    ] {
        let (s, v) = admin.req(Method::PUT, &list_path, Some(patch)).await;
        assert_eq!(s, 400, "{v}");
    }
    admin
        .ok(
            Method::PUT,
            &list_path,
            Some(json!({"name": "My stations"})),
        )
        .await;
    let (_, nothing) = admin.get(&list_path).await;
    assert_eq!(nothing["source"]["name"], "My stations");

    // ------------------------------------------------ 3. radio-browser
    let search_path = format!("{stations_path}/search");
    let (s, v) = admin
        .post(
            &search_path,
            json!({"query": format!("http://x.example.test/?k={TOKEN}")}),
        )
        .await;
    assert_eq!(s, 400, "{v}");
    let (s, _) = admin
        .post(
            &search_path,
            json!({"query": "lighthouse", "country": "CAN"}),
        )
        .await;
    assert_eq!(s, 400);
    assert_eq!(
        stub.hits("json/stations/search"),
        0,
        "nothing sent for a refused query"
    );
    let results = admin
        .ok(
            Method::POST,
            &search_path,
            Some(json!({"query": "  Lighthouse ", "country": "ca", "tag": "Oldies"})),
        )
        .await;
    seen.push(results.to_string());
    {
        let searches = stub.searches.lock().unwrap();
        let (ua, q) = searches.last().unwrap();
        assert!(ua.starts_with("Parlour/"), "{ua}");
        assert_eq!(q.get("name").map(String::as_str), Some("Lighthouse"));
        assert_eq!(q.get("countrycode").map(String::as_str), Some("CA"));
        assert_eq!(q.get("tag").map(String::as_str), Some("oldies"));
        assert_eq!(q.get("hidebroken").map(String::as_str), Some("true"));
        assert_eq!(q.get("order").map(String::as_str), Some("clickcount"));
        assert_eq!(q.get("reverse").map(String::as_str), Some("true"));
        assert_eq!(q.get("limit").map(String::as_str), Some("25"));
    }
    assert_eq!(results.as_array().unwrap().len(), 2);
    let lighthouse = named(&results, "Lighthouse Radio");
    assert_eq!(lighthouse["host"], stub_host.as_str());
    assert_eq!(lighthouse["playable"], true);
    assert_eq!(lighthouse["added"], false);
    assert_eq!(lighthouse["tags"], json!(["oldies", "pop"]));
    assert_eq!(named(&results, "Valley Lighthouse Opus")["playable"], true);
    // Added by its uuid; the server reads its address.
    for bad in [
        json!({"stationuuid": "../json/servers"}),
        json!({"stationuuid": HARBOUR_UUID, "name": "X"}),
    ] {
        let (s, v) = admin.post(&stations_path, bad).await;
        assert_eq!(s, 400, "{v}");
    }
    let (s, v) = admin
        .post(
            &stations_path,
            json!({"stationuuid": "6f1c2d3e-0000-4000-8000-0000000000ff"}),
        )
        .await;
    assert_eq!(s, 404, "{v}");
    // Anyone can put a station there, so one at a private address isn't
    // even asked (R25-35). The one above was the admin's own to give.
    let (s, v) = admin
        .post(&stations_path, json!({"stationuuid": HARBOUR_UUID}))
        .await;
    assert_eq!(s, 400, "{v}");
    assert_eq!(stub.hits("plain/cover.mp3"), 0);
    let added = lenient
        .ok(
            Method::POST,
            &stations_path,
            Some(json!({"stationuuid": HARBOUR_UUID})),
        )
        .await;
    seen.push(added.to_string());
    assert_eq!(added["name"], "Lighthouse Radio");
    assert_eq!(added["group"], "oldies");
    assert_eq!(added["stationuuid"], HARBOUR_UUID);
    assert_eq!(added["has_logo"], true);
    assert_eq!(added["source_id"].as_str(), Some(station_list.as_str()));
    let lighthouse_ch = added["channel_id"].as_str().unwrap().to_string();
    let (s, _) = lenient
        .post(&stations_path, json!({"stationuuid": HARBOUR_UUID}))
        .await;
    assert_eq!(s, 409, "added once");
    let valley = lenient
        .ok(
            Method::POST,
            &stations_path,
            Some(json!({"stationuuid": VALLEY_UUID})),
        )
        .await;
    let valley_ch = valley["channel_id"].as_str().unwrap().to_string();
    let results = admin
        .ok(
            Method::POST,
            &search_path,
            Some(json!({"query": "lighthouse"})),
        )
        .await;
    assert_eq!(named(&results, "Lighthouse Radio")["added"], true);
    // The icon is cached by LTV4's logos pass.
    run_jobs().await;
    assert_eq!(stub.hits("files/icon.png"), 1);

    // --------------------------------------- 4. an M3U of stations; TV
    let night_src = admin
        .ok(
            Method::POST,
            &sources_path,
            Some(json!({"name": "Jazz list", "selection_mode": "all",
                        "address": format!("http://{stub_host}/files/stations.m3u?token={TOKEN}")})),
        )
        .await;
    seen.push(night_src.to_string());
    admin
        .ok(
            Method::POST,
            &format!("/api/v1/admin/livetv/libraries/{tv}/sources"),
            Some(json!({"name": "TV", "selection_mode": "all",
                        "address": format!("http://{stub_host}/files/tv.m3u")})),
        )
        .await;
    run_jobs().await;
    let radio_channels = admin
        .ok(
            Method::GET,
            &format!("/api/v1/admin/livetv/libraries/{radio}/channels"),
            None,
        )
        .await;
    let night_ch = id_of(named(&radio_channels, "Night AAC"));
    let tv_channels = admin
        .ok(
            Method::GET,
            &format!("/api/v1/admin/livetv/libraries/{tv}/channels"),
            None,
        )
        .await;
    let tv_ch = id_of(named(&tv_channels, "Harbour TV"));
    // The station list holds only what was added by hand.
    let listed = admin.ok(Method::GET, &stations_path, None).await;
    assert_eq!(
        names(&listed),
        vec!["Harbour FM", "Lighthouse Radio", "Valley Lighthouse Opus"]
    );
    seen.push(listed.to_string());

    // ------------------------------------------------------ 5. viewers
    assert_eq!(
        sam.ok(Method::GET, "/api/v1/radio/stations", None).await,
        json!([])
    );
    assert_eq!(
        sam.status(
            Method::PUT,
            &format!("/api/v1/radio/stations/{harbour_ch}/favourite")
        )
        .await,
        404
    );
    assert_eq!(sam.status(Method::GET, &info_path(&harbour_ch)).await, 404);
    for library in [&radio, &tv] {
        admin
            .ok(
                Method::POST,
                &format!("/api/v1/admin/libraries/{library}/access"),
                Some(json!({"profile_id": sam_profile})),
            )
            .await;
    }
    let stations = sam.ok(Method::GET, "/api/v1/radio/stations", None).await;
    seen.push(stations.to_string());
    assert_eq!(
        names(&stations),
        vec![
            "Harbour FM",
            "Lighthouse Radio",
            "Night AAC",
            "Valley Lighthouse Opus"
        ],
        "unnumbered, by name"
    );
    let lh = named(&stations, "Lighthouse Radio");
    let logo = lh["logo_url"].as_str().expect("a cached logo").to_string();
    let (s, ct, _) = sam.raw(&logo).await;
    assert_eq!((s, ct.as_str()), (200, "image/png"));
    assert_eq!(named(&stations, "Night AAC")["group"], "Jazz");
    assert_eq!(named(&stations, "Harbour FM")["now_playing"], Value::Null);
    // Stations never appear among TV's channels or in its guide.
    let tv_list = sam.ok(Method::GET, "/api/v1/livetv/channels", None).await;
    assert_eq!(names(&tv_list), vec!["Harbour TV"]);
    let guide = sam.ok(Method::GET, "/api/v1/livetv/guide", None).await;
    assert!(!guide.to_string().contains("Harbour FM"), "{guide}");
    let only_radio = sam
        .ok(
            Method::GET,
            &format!("/api/v1/radio/stations?library={tv}"),
            None,
        )
        .await;
    assert_eq!(only_radio, json!([]));
    // Favourites are each profile's own; a TV channel isn't a station.
    let fav = format!("/api/v1/radio/stations/{harbour_ch}/favourite");
    assert_eq!(sam.status(Method::PUT, &fav).await, 204);
    assert_eq!(sam.status(Method::PUT, &fav).await, 204, "twice is fine");
    let stations = sam.ok(Method::GET, "/api/v1/radio/stations", None).await;
    assert_eq!(named(&stations, "Harbour FM")["favourite"], true);
    assert_eq!(named(&stations, "Night AAC")["favourite"], false);
    let admins = admin.ok(Method::GET, "/api/v1/radio/stations", None).await;
    assert_eq!(
        named(&admins, "Harbour FM")["favourite"],
        false,
        "sam's, not the admin's"
    );
    assert_eq!(sam.status(Method::DELETE, &fav).await, 204);
    let stations = sam.ok(Method::GET, "/api/v1/radio/stations", None).await;
    assert_eq!(named(&stations, "Harbour FM")["favourite"], false);
    for path in [
        format!("/api/v1/radio/stations/{tv_ch}/favourite"),
        format!("/api/v1/radio/stations/{tv_ch}/now-playing"),
        "/api/v1/radio/stations/not-a-uuid/favourite".to_string(),
    ] {
        let method = if path.ends_with("favourite") {
            Method::PUT
        } else {
            Method::GET
        };
        assert_eq!(sam.status(method, &path).await, 404, "{path}");
    }
    // A hidden station: an admin's only.
    admin
        .ok(
            Method::PATCH,
            &format!("/api/v1/admin/livetv/channels/{valley_ch}"),
            Some(json!({"hidden": true})),
        )
        .await;
    let stations = sam.ok(Method::GET, "/api/v1/radio/stations", None).await;
    assert!(!names(&stations).contains(&"Valley Lighthouse Opus".to_string()));
    assert_eq!(
        sam.status(
            Method::PUT,
            &format!("/api/v1/radio/stations/{valley_ch}/favourite")
        )
        .await,
        404
    );
    let admins = admin.ok(Method::GET, "/api/v1/radio/stations", None).await;
    assert_eq!(named(&admins, "Valley Lighthouse Opus")["hidden"], true);

    // ----------------------------------------------------- 6. playback
    // The ICY station: audio-only HLS, its title as now playing.
    let info = sam.ok(Method::GET, &info_path(&harbour_ch), None).await;
    seen.push(info.to_string());
    assert_eq!(info["stream_kind"], "hls");
    assert_eq!(info["video"], Value::Null);
    assert_eq!(info["audio"]["codec"], "mp3");
    assert_eq!(stub.hits("icy-asked/harbour.mp3"), 1, "ICY asked for");
    let stream_url = info["stream_url"].as_str().unwrap().to_string();
    let (s, ct, body) = sam.raw(&stream_url).await;
    assert_eq!(s, 200);
    assert!(ct.contains("mpegurl"), "{ct}");
    let playlist = String::from_utf8(body).unwrap();
    let segment = playlist
        .lines()
        .find(|l| l.starts_with("seg-"))
        .expect("a segment")
        .to_string();
    let seg_path = stream_url.replace(
        "playlist.m3u8?token=",
        &format!("{}?token=", segment.split('?').next().unwrap()),
    );
    let (s, ct, bytes) = sam.raw(&seg_path).await;
    assert_eq!((s, ct.as_str()), (200, "video/mp2t"));
    assert!(bytes.len() > 1000);
    assert!(
        !bytes.windows(12).any(|w| w == b"StreamTitle="),
        "the metadata is taken out before ffmpeg"
    );
    sam.ok(
        Method::POST,
        "/api/v1/playback/start",
        Some(json!({"channel_id": harbour_ch})),
    )
    .await;
    let np = format!("/api/v1/radio/stations/{harbour_ch}/now-playing");
    eventually("the first title", || async {
        sam.get(&np).await.1["title"] == FIRST_TITLE
    })
    .await;
    let first = sam.get(&np).await.1;
    assert!(first["since"].is_string(), "{first}");
    let stations = sam.ok(Method::GET, "/api/v1/radio/stations", None).await;
    assert_eq!(
        named(&stations, "Harbour FM")["now_playing"]["title"],
        FIRST_TITLE
    );
    eventually("the second title", || async {
        // Keep the run watched while waiting.
        let _ = sam.raw(&stream_url).await;
        sam.get(&np).await.1["title"] == SECOND_TITLE
    })
    .await;
    // Now Playing shows the station as a live session.
    let sessions = admin.ok(Method::GET, "/api/v1/admin/sessions", None).await;
    seen.push(sessions.to_string());
    let station = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["channel_id"] == harbour_ch.as_str())
        .unwrap_or_else(|| panic!("{sessions}"));
    // LTV10 discrepancy 2 (review/fix loop): the session carries its
    // library's kind, so Now Playing says "Listening · radio".
    assert_eq!(station["item_kind"], "livetv_channel");
    assert_eq!(station["library_kind"], "radio", "{station}");

    // The cover-art MP3: no video; a click counted at radio-browser.
    let info = sam.ok(Method::GET, &info_path(&lighthouse_ch), None).await;
    assert_eq!(info["video"], Value::Null, "{info}");
    assert_eq!(info["audio"]["codec"], "mp3");
    assert_eq!(
        stub.hits("icy-asked/cover.mp3"),
        1,
        "a station is asked for ICY"
    );
    eventually("the click", || async {
        stub.hits(&format!("json/url/{HARBOUR_UUID}")) == 1
    })
    .await;
    let lh_np = sam
        .ok(
            Method::GET,
            &format!("/api/v1/radio/stations/{lighthouse_ch}/now-playing"),
            None,
        )
        .await;
    assert_eq!(
        lh_np,
        json!({"title": null, "since": null}),
        "no ICY: no title"
    );

    // The M3U's AAC station plays; the Opus one is converted (D151).
    let info = sam.ok(Method::GET, &info_path(&night_ch), None).await;
    assert_eq!(info["audio"]["codec"], "aac");
    assert_eq!(info["video"], Value::Null);
    assert_eq!(info["converted"], false);
    let info = admin.ok(Method::GET, &info_path(&valley_ch), None).await;
    assert_eq!(info["converted"], true);
    assert_eq!(info["audio"]["codec"], "aac");
    assert_eq!(info["video"], Value::Null);
    // Vorbis can't be copied into the HLS at all, so the run makes it AAC.
    let vorbis = json!({"name": "Vorbis FM", "url": at("plain", "vorbis.ogg")});
    let vorbis = admin.ok(Method::POST, &stations_path, Some(vorbis)).await;
    seen.push(vorbis.to_string());
    let vorbis_ch = vorbis["channel_id"].as_str().unwrap();
    let info = admin.ok(Method::GET, &info_path(vorbis_ch), None).await;
    assert_eq!(info["audio"]["codec"], "aac");
    // A TV channel's stream is never asked for ICY metadata.
    let info = sam.ok(Method::GET, &info_path(&tv_ch), None).await;
    assert_eq!(info["video"]["codec"], "h264");
    assert_eq!(stub.hits("plain/tv.ts"), 1);
    assert_eq!(stub.hits("icy-asked/tv.ts"), 0);

    // ------------------------------------------------- 7. removing
    assert_eq!(sam.status(Method::PUT, &fav).await, 204);
    let (s, _) = admin
        .req(
            Method::DELETE,
            &format!("/api/v1/admin/livetv/stations/{harbour_stream}"),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let (favs,): (i64,) = sqlx::query_as("SELECT count(*) FROM radio_favourites")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(favs, 0, "the favourite went with the station");
    let stations = sam.ok(Method::GET, "/api/v1/radio/stations", None).await;
    assert!(!names(&stations).contains(&"Harbour FM".to_string()));
    let night_stream = named(&radio_channels, "Night AAC")["streams"][0]["stream_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        admin
            .status(
                Method::DELETE,
                &format!("/api/v1/admin/livetv/stations/{night_stream}")
            )
            .await,
        404,
        "a playlist's station isn't removed by hand"
    );

    // -------------------------------------------------- 8. secrets
    let activity = admin
        .ok(
            Method::GET,
            "/api/v1/admin/activity?category=livetv&limit=200",
            None,
        )
        .await;
    seen.push(activity.to_string());
    let entries = activity["entries"].as_array().unwrap();
    let kinds: Vec<&str> = entries.iter().filter_map(|e| e["kind"].as_str()).collect();
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == "livetv.station_added")
            .count(),
        4
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == "livetv.station_removed")
            .count(),
        1
    );
    let added_entry = entries
        .iter()
        .find(|e| e["detail"]["stationuuid"] == HARBOUR_UUID)
        .expect("the directory add");
    assert!(
        added_entry["summary"]
            .as_str()
            .or_else(|| added_entry["message"].as_str())
            .unwrap_or_default()
            .contains("from radio-browser.info")
            || added_entry.to_string().contains("from radio-browser.info"),
        "{added_entry}"
    );
    let detail = admin.ok(Method::GET, &list_path, None).await;
    seen.push(detail.to_string());
    for (n, text) in seen.iter().enumerate() {
        assert_no_address(&format!("answer {n}"), text);
    }
    let log = String::from_utf8_lossy(&logs.0.lock().unwrap()).to_string();
    assert!(log.contains("live channel is live"), "the runner logged");
    assert!(
        !log.contains(FIRST_TITLE) && !log.contains("Second Song"),
        "titles aren't logged"
    );
    assert_no_address("the log", &log);
    let _ = std::fs::remove_dir_all(&lab);
}

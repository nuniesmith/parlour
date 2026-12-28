//! End-to-end test of LTV6 (live playback, D44: a proxied remux) against
//! a real Postgres, the real ffmpeg, and a local stub provider that
//! streams MPEG-TS made by ffmpeg at the start of the test, slowly, as a
//! live channel would:
//!
//! - access: a profile with no grant gets a 404, a hidden channel plays
//!   for admins only;
//! - failover: a channel's dead (`.example.test`) and 404 streams are
//!   passed over for the next in its order;
//! - playback-info answers HLS under a channel-scoped token; the
//!   playlist's segments carry the token; the token opens neither a
//!   file's route nor another channel's;
//! - sharing: a second viewer joins the running channel, and the
//!   provider is asked once;
//! - sessions: a live session is in Now Playing (with `channel_id`) and
//!   Activity, writes no `user_data`, and the admin stop cuts its token
//!   and answers its next progress report 409;
//! - codecs: an MPEG-2/AC-3 channel is refused for the web player with
//!   the reason (and its upstream closed at once) while the server can't
//!   convert video, and plays for a native client; once it can, the web
//!   player gets H.264 and AAC from the same single upstream, and a film's
//!   download waits for it (D151);
//! - a conversion that dies: a 404, and made again (R25-17); a card that
//!   fails while the CPU works is set aside after three, and a channel no
//!   encoder makes sets none aside (R25-51);
//! - limits: a source at its `max_streams`, and an HDHomeRun-style 503
//!   with error 805, both read "all tuners / connections in use";
//! - leaving a channel frees its connection for the next, also when the
//!   report comes late or it never played, and not while someone else, or
//!   another device of the profile, is watching (R25-52);
//! - idle: with nobody asking, every run stops, its upstream is closed
//!   and its scratch space removed, and the old token's playlist is a
//!   404; the freed source then plays;
//! - an HLS upstream is handed to ffmpeg by address and plays;
//! - no answer, session, Activity entry or log line carries a stream's
//!   address; the ffmpeg command is logged with it redacted.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg on the PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test livetv_playback_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use parlour_transcode::BackendKind;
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
/// The idle grace the test runs with.
const IDLE: Duration = Duration::from_secs(8);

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

/// A channel's worth of MPEG-TS: `secs` of a small test picture and a
/// tone, keyframes each second.
fn make_ts(dir: &FsPath, name: &str, secs: u32, video: &[&str], audio: &[&str]) {
    let t = secs.to_string();
    let mut args = vec![
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=160x90:rate=25",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000",
        "-t",
        &t,
        "-g",
        "25",
    ];
    args.extend_from_slice(video);
    args.extend_from_slice(audio);
    args.extend_from_slice(&["-f", "mpegts", name]);
    ffmpeg(dir, &args);
}

/// A live-style HLS playlist (no end) of three 4-second segments.
fn make_hls(dir: &FsPath) {
    make_ts(
        dir,
        "reel-src.ts",
        12,
        &[
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ],
        &["-c:a", "aac", "-b:a", "64k"],
    );
    ffmpeg(
        dir,
        &[
            "-i",
            "reel-src.ts",
            "-c",
            "copy",
            "-f",
            "hls",
            "-hls_time",
            "4",
            "-hls_list_size",
            "0",
            "-hls_segment_filename",
            "reel-%d.ts",
            "reel.m3u8",
        ],
    );
    let text = std::fs::read_to_string(dir.join("reel.m3u8")).unwrap();
    let live: String = text
        .lines()
        .filter(|l| !l.starts_with("#EXT-X-ENDLIST") && !l.starts_with("#EXT-X-PLAYLIST-TYPE"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(dir.join("reel.m3u8"), live).unwrap();
}

// ------------------------------------------------------------ the stub

#[derive(Clone, Default)]
struct Stub {
    dir: Arc<PathBuf>,
    /// `{path}` → how often it was asked for.
    hits: Arc<Mutex<HashMap<String, usize>>>,
    /// Bodies being streamed right now, by name.
    open: Arc<Mutex<HashMap<String, Arc<AtomicUsize>>>>,
    /// Stream lengths in seconds, by name, for the throttle.
    secs: Arc<HashMap<String, u64>>,
    playlists: Arc<Mutex<HashMap<String, String>>>,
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

    fn open(&self, name: &str) -> usize {
        self.counter(name).load(Ordering::SeqCst)
    }

    fn counter(&self, name: &str) -> Arc<AtomicUsize> {
        self.open
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .clone()
    }
}

async fn stub_playlist(State(stub): State<Stub>, Path(name): Path<String>) -> Response {
    stub.hit(&format!("files/{name}"));
    match stub.playlists.lock().unwrap().get(&name).cloned() {
        Some(body) => (StatusCode::OK, [("content-type", "audio/x-mpegurl")], body).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A live stream: the file's bytes at `SPEED` times their own rate, the
/// connection counted while it is open.
async fn stub_live(
    State(stub): State<Stub>,
    Path((token, name)): Path<(String, String)>,
) -> Response {
    stub.hit(&format!("live/{name}"));
    if token != TOKEN {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(bytes) = std::fs::read(stub.dir.join(&name)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if name.ends_with(".m3u8") {
        return (
            StatusCode::OK,
            [("content-type", "application/vnd.apple.mpegurl")],
            bytes,
        )
            .into_response();
    }
    let Some(secs) = stub.secs.get(&name).copied() else {
        // An HLS segment: a moment's wait, then all of it.
        tokio::time::sleep(Duration::from_millis(300)).await;
        return (StatusCode::OK, [("content-type", "video/mp2t")], bytes).into_response();
    };
    let per_tick = (bytes.len() as u64 * SPEED / secs / 10).max(188) as usize;
    let counter = stub.counter(&name);
    counter.fetch_add(1, Ordering::SeqCst);
    let (mut tx, rx) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        for chunk in bytes.chunks(per_tick) {
            if tx.write_all(chunk).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        counter.fetch_sub(1, Ordering::SeqCst);
    });
    (
        StatusCode::OK,
        [("content-type", "video/mp2t")],
        axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(rx)),
    )
        .into_response()
}

async fn stub_busy(State(stub): State<Stub>, Path((_t, name)): Path<(String, String)>) -> Response {
    stub.hit(&format!("busy/{name}"));
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [("x-hdhomerun-error", "805 All Tuners In Use")],
        "",
    )
        .into_response()
}

async fn stub_gone(State(stub): State<Stub>, Path((_t, name)): Path<(String, String)>) -> Response {
    stub.hit(&format!("gone/{name}"));
    StatusCode::NOT_FOUND.into_response()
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

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("an id").to_string()
}

fn channel<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {list}"))
}

/// Nothing a viewer, an admin or Activity sees may carry a stream's
/// address or the provider's credential.
fn assert_no_address(what: &str, text: &str) {
    for secret in [TOKEN, "/live/", "/gone/", "/busy/", "dead.example.test"] {
        assert!(!text.contains(secret), "{what} leaks {secret}: {text}");
    }
}

fn info_path(channel: &str, client: &str) -> String {
    format!("/api/v1/livetv/channels/{channel}/playback-info?client={client}")
}

/// A player on a channel: it has a session, and asks for its playlist
/// every second.
struct Player {
    viewer: Client,
    channel: String,
    url: String,
    session: String,
    asking: tokio::task::JoinHandle<()>,
}

impl Player {
    async fn open(viewer: &Client, channel: &str, client: &str) -> Self {
        let info = viewer
            .ok(Method::GET, &info_path(channel, client), None)
            .await;
        let url = info["stream_url"].as_str().unwrap().to_string();
        let asking = tokio::spawn({
            let (viewer, url) = (viewer.clone(), url.clone());
            async move {
                loop {
                    viewer.raw(&url).await;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        });
        let started = viewer
            .ok(
                Method::POST,
                "/api/v1/playback/start",
                Some(json!({"channel_id": channel})),
            )
            .await;
        Self {
            viewer: viewer.clone(),
            channel: channel.to_string(),
            url,
            session: started["session_id"].as_str().unwrap().to_string(),
            asking,
        }
    }

    async fn plays(&self) -> bool {
        self.viewer.raw(&self.url).await.0 == 200
    }

    async fn leave(self) {
        self.asking.abort();
        let _ = self.asking.await;
        let report = json!({"channel_id": self.channel, "session_id": self.session});
        self.viewer
            .ok(Method::POST, "/api/v1/playback/stopped", Some(report))
            .await;
    }
}

/// Kill the ffmpeg that converts a channel, and wait until its stream at
/// `url` is gone.
async fn kill_conversion(live: &FsPath, viewer: &Client, url: &str) {
    for process in std::fs::read_dir("/proc").unwrap().flatten() {
        let cwd = std::fs::read_link(process.path().join("cwd")).unwrap_or_default();
        if cwd.starts_with(live) && cwd.ends_with("converted") {
            let mut kill = std::process::Command::new("kill");
            kill.arg("-9").arg(process.file_name()).status().unwrap();
        }
    }
    for _ in 0..50 {
        if viewer.raw(url).await.0 == 404 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("a dead conversion is still served");
}

/// Files left under `dir`, at any depth.
fn files_under(dir: &FsPath) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| {
            let p = e.path();
            if p.is_dir() {
                files_under(&p)
            } else {
                1
            }
        })
        .sum()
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

async fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..150 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn livetv_playback_flow() {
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
    let lab = std::env::temp_dir().join(format!("parlour-ltv6-{}", Uuid::new_v4().simple()));
    let media = lab.join("media");
    let cache = lab.join("cache");
    std::fs::create_dir_all(&media).unwrap();
    let h264 = [
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
    ];
    let aac = ["-c:a", "aac", "-b:a", "64k"];
    make_ts(&media, "news.ts", 180, &h264, &aac);
    make_ts(&media, "sports.ts", 180, &h264, &aac);
    make_ts(
        &media,
        "ota.ts",
        180,
        &["-c:v", "mpeg2video", "-b:v", "200k"],
        &["-c:a", "ac3", "-b:a", "96k"],
    );
    make_hls(&media);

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

    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    {
        let playback = Arc::get_mut(&mut state.playback).expect("fresh playback state");
        playback.configure(cache.clone(), None);
        playback.live.set_idle(IDLE);
    }
    let app = state.clone();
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
    let http = reqwest::Client::new();
    let (admin, admin_me) = login(&http, &base, "jordan").await;
    let anon = Client {
        http: http.clone(),
        base: base.clone(),
        cookie: None,
    };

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

    // The stub provider.
    let stub = Stub {
        dir: Arc::new(media.clone()),
        secs: Arc::new(
            [("news.ts", 180), ("sports.ts", 180), ("ota.ts", 180)]
                .into_iter()
                .map(|(n, s)| (n.to_string(), s))
                .collect(),
        ),
        ..Stub::default()
    };
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_host = stub_listener.local_addr().unwrap().to_string();
    {
        let app = Router::new()
            .route("/files/{name}", get(stub_playlist))
            .route("/live/{token}/{name}", get(stub_live))
            .route("/busy/{token}/{name}", get(stub_busy))
            .route("/gone/{token}/{name}", get(stub_gone))
            .with_state(stub.clone());
        tokio::spawn(async move {
            axum::serve(stub_listener, app).await.unwrap();
        });
    }
    let entry =
        |attrs: &str, name: &str, url: String| format!("#EXTINF:-1 {attrs},{name}\n{url}\n");
    let at = |kind: &str, file: &str| format!("http://{stub_host}/{kind}/{TOKEN}/{file}");
    let harbour = format!(
        "#EXTM3U\n{}{}{}{}{}",
        entry(
            r#"tvg-id="harbournews.example" tvg-chno="101" group-title="News""#,
            "Harbour News",
            at("live", "news.ts")
        ),
        entry(
            r#"tvg-chno="901" group-title="Spare""#,
            "Harbour News Dead",
            format!("http://dead.example.test/live/{TOKEN}/news.ts")
        ),
        entry(
            r#"tvg-chno="902" group-title="Spare""#,
            "Harbour News Gone",
            at("gone", "news.ts")
        ),
        entry(
            r#"tvg-id="lighthouse.example" tvg-chno="102" group-title="Sports""#,
            "Lighthouse Sports",
            at("live", "sports.ts")
        ),
        entry(
            r#"tvg-chno="5.1" group-title="Local""#,
            "Meadow OTA",
            at("live", "ota.ts")
        ),
    );
    let tuner = format!(
        "#EXTM3U\n{}{}",
        entry(r#"tvg-chno="201""#, "Tuner Two", at("busy", "auto-v2")),
        entry(r#"tvg-chno="202""#, "Reel HLS", at("live", "reel.m3u8")),
    );
    stub.playlists
        .lock()
        .unwrap()
        .insert("harbour.m3u".into(), harbour);
    stub.playlists
        .lock()
        .unwrap()
        .insert("tuner.m3u".into(), tuner);

    // A Live TV library with two sources, each carrying everything.
    let lib = admin
        .ok(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
        )
        .await;
    let library = id_of(&lib);
    let sources_path = format!("/api/v1/admin/livetv/libraries/{library}/sources");
    let mut source_ids = Vec::new();
    for (name, file) in [("Harbour IPTV", "harbour.m3u"), ("Tuner Box", "tuner.m3u")] {
        let src = admin
            .ok(
                Method::POST,
                &sources_path,
                Some(json!({"name": name, "selection_mode": "all",
                            "address": format!("http://{stub_host}/files/{file}?token={TOKEN}")})),
            )
            .await;
        source_ids.push(id_of(&src));
    }
    let art = lab.join("artwork");
    let feed_http = parlour_catalog::podcasts::http_client();
    while let Some(job) = parlour_jobs::claim_next(&pool, parlour_jobs::JobKind::RefreshLiveTv)
        .await
        .unwrap()
    {
        parlour_server::livetv::run_refresh_job_claimed(&pool, &feed_http, job, Some(&art)).await;
    }
    let channels = admin
        .ok(
            Method::GET,
            &format!("/api/v1/admin/livetv/libraries/{library}/channels"),
            None,
        )
        .await;
    let ch = |name: &str| id_of(channel(&channels, name));
    let stream_of = |name: &str| {
        channel(&channels, name)["streams"][0]["stream_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (news, sports, ota, tuner_two, reel) = (
        ch("Harbour News"),
        ch("Lighthouse Sports"),
        ch("Meadow OTA"),
        ch("Tuner Two"),
        ch("Reel HLS"),
    );
    // News fails over: the dead host, then the 404, then the real one.
    admin
        .ok(
            Method::PUT,
            &format!("/api/v1/admin/livetv/channels/{news}/streams"),
            Some(json!({"stream_ids": [
                stream_of("Harbour News Dead"),
                stream_of("Harbour News Gone"),
                stream_of("Harbour News"),
            ]})),
        )
        .await;
    let mut seen = Vec::new();

    // ------------------------------------------------- 1. no grant, nothing
    let (s, v) = sam.get(&info_path(&news, "web")).await;
    assert_eq!(s, 404, "{v}");
    let (s, _) = sam
        .post("/api/v1/playback/start", json!({"channel_id": news}))
        .await;
    assert_eq!(s, 404, "no grant, no session");
    assert_eq!(stub.hits("live/news.ts"), 0, "nothing was started for it");
    let (s, v) = admin
        .post(
            &format!("/api/v1/admin/libraries/{library}/access"),
            json!({"profile_id": sam_profile}),
        )
        .await;
    assert_eq!(s, 204, "{v}");

    // ------------------------------------- 2. failover, HLS, a scoped token
    let info = admin.ok(Method::GET, &info_path(&news, "web"), None).await;
    seen.push(info.to_string());
    assert_eq!(info["stream_kind"], "hls");
    assert_eq!(info["live"], true);
    assert_eq!(info["name"], "Harbour News");
    assert_eq!(info["number"], "101");
    assert_eq!(info["window_secs"], 24);
    assert_eq!(info["video"]["codec"], "h264");
    assert_eq!(info["video"]["height"], 90);
    assert_eq!(info["audio"]["codec"], "aac");
    assert_eq!(stub.hits("gone/news.ts"), 1, "the 404 was tried");
    assert_eq!(stub.hits("live/news.ts"), 1, "then the real stream");
    let admin_url = info["stream_url"].as_str().unwrap().to_string();
    assert!(
        admin_url.starts_with(&format!(
            "/api/v1/livetv/channels/{news}/hls/playlist.m3u8?token="
        )),
        "{admin_url}"
    );
    let admin_token = admin_url.split("token=").nth(1).unwrap().to_string();
    // The token alone opens it: no cookie.
    let (s, ct, body) = anon.raw(&admin_url).await;
    assert_eq!(s, 200);
    assert_eq!(ct, "application/vnd.apple.mpegurl");
    let playlist = String::from_utf8(body).unwrap();
    assert!(playlist.starts_with("#EXTM3U"), "{playlist}");
    let segment = playlist
        .lines()
        .find(|l| l.starts_with("seg-"))
        .expect("a segment")
        .to_string();
    assert!(
        segment.ends_with(&format!("?token={admin_token}")),
        "{segment}"
    );
    let (s, ct, bytes) = anon
        .raw(&format!("/api/v1/livetv/channels/{news}/hls/{segment}"))
        .await;
    assert_eq!(s, 200);
    assert_eq!(ct, "video/mp2t");
    assert_eq!(bytes.first(), Some(&0x47), "an MPEG-TS segment");
    // Not without it; not for another channel; not as a file's token.
    let (s, _, _) = anon
        .raw(&format!("/api/v1/livetv/channels/{news}/hls/playlist.m3u8"))
        .await;
    assert_eq!(s, 401);
    let (s, _, _) = anon
        .raw(&format!(
            "/api/v1/livetv/channels/{sports}/hls/playlist.m3u8?token={admin_token}"
        ))
        .await;
    assert_eq!(s, 401);
    let (s, _, _) = anon
        .raw(&format!("/api/v1/stream/{news}?token={admin_token}"))
        .await;
    assert_eq!(s, 401);
    let (s, _, _) = anon
        .raw(&format!(
            "/api/v1/livetv/channels/{news}/hls/..%2F..%2Fsecret?token={admin_token}"
        ))
        .await;
    assert_eq!(s, 404);

    // ------------------------------------------------- 3. one upstream, shared
    let sam_info = sam.ok(Method::GET, &info_path(&news, "web"), None).await;
    let sam_url = sam_info["stream_url"].as_str().unwrap().to_string();
    assert_ne!(sam_url, admin_url, "a token of its own");
    let (s, _, _) = anon.raw(&sam_url).await;
    assert_eq!(s, 200);
    assert_eq!(stub.hits("live/news.ts"), 1, "the provider was asked once");
    assert_eq!(stub.open("news.ts"), 1, "one connection");

    // ---------------------------------------------- 4. sessions, no watch state
    let (s, started) = admin
        .post(
            "/api/v1/playback/start",
            json!({"channel_id": news, "client_name": "Parlour Web", "position_ms": 0}),
        )
        .await;
    assert_eq!(s, 200, "{started}");
    let admin_session = started["session_id"].as_str().unwrap().to_string();
    let (s, _) = admin
        .post(
            "/api/v1/playback/progress",
            json!({"channel_id": news, "session_id": admin_session, "position_ms": 65_000,
                   "duration_ms": 90_000}),
        )
        .await;
    assert_eq!(s, 204);
    let (s, v) = admin
        .post(
            "/api/v1/playback/start",
            json!({"channel_id": news, "item_id": Uuid::new_v4()}),
        )
        .await;
    assert_eq!(s, 400, "one target only: {v}");
    let (s, sam_started) = sam
        .post("/api/v1/playback/start", json!({"channel_id": news}))
        .await;
    assert_eq!(s, 200);
    let sam_session = sam_started["session_id"].as_str().unwrap().to_string();
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM user_data")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0, "a live session writes no user_data");
    let sessions = admin.ok(Method::GET, "/api/v1/admin/sessions", None).await;
    seen.push(sessions.to_string());
    let mine = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["session_id"] == admin_session.as_str())
        .expect("the admin's live session");
    assert_eq!(mine["item_kind"], "livetv_channel");
    assert_eq!(mine["channel_id"], news.as_str());
    assert_eq!(mine["item_id"], news.as_str());
    assert_eq!(mine["item_title"], "Harbour News");
    assert_eq!(mine["channel_number"], "101");
    // LTV10 discrepancy 2 (review/fix loop): the library's kind, so Now
    // Playing says "Watching · live TV" for TV.
    assert_eq!(mine["library_kind"], "livetv");
    assert_eq!(mine["position_ms"], 0, "no position");
    assert_eq!(mine["duration_ms"], Value::Null);
    assert_eq!(mine["plan"]["delivery"], "live");
    assert_eq!(mine["plan"]["reason"], "Live");
    assert_eq!(mine["plan"]["video"]["codec"], "h264");
    assert_eq!(mine["plan"]["video"]["mode"], "copy");
    assert_eq!(mine["plan"]["container"], "mpegts");
    assert_eq!(sessions.as_array().unwrap().len(), 2);

    // An app is never an admin (CL1), also on the admin's account: without
    // the library's grant, what it plays ends at once (R25-29).
    let admin_profile = admin_me["profiles"][0]["id"].as_str().unwrap();
    let access = format!("/api/v1/admin/libraries/{library}/access");
    let (s, _) = admin
        .post(&access, json!({"profile_id": admin_profile}))
        .await;
    assert_eq!(s, 204);
    let (s, phone) = anon
        .post(
            "/api/v1/auth/devices/sign-in",
            json!({"username": "jordan", "password": FIXTURE_PHRASE, "label": "Phone",
                   "profile_id": admin_profile}),
        )
        .await;
    assert_eq!(s, 201, "{phone}");
    let phone_info: Value = http
        .get(format!("{base}{}", info_path(&news, "android")))
        .bearer_auth(phone["token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let phone_url = phone_info["stream_url"].as_str().unwrap();
    assert_eq!(anon.raw(phone_url).await.0, 200);
    let (s, _) = admin
        .req(Method::DELETE, &format!("{access}/{admin_profile}"), None)
        .await;
    assert_eq!(s, 204);
    assert_eq!(anon.raw(phone_url).await.0, 401, "the phone's");
    assert_eq!(anon.raw(&admin_url).await.0, 200, "the web admin's");

    // The admin stop: Sam's token is cut, the admin's isn't.
    let (s, _) = admin
        .post(
            &format!("/api/v1/admin/sessions/{sam_session}/stop"),
            json!({}),
        )
        .await;
    assert_eq!(s, 204);
    let (s, _, _) = anon.raw(&sam_url).await;
    assert_eq!(s, 401, "a stopped viewer's token is refused");
    let (s, v) = sam
        .post(
            "/api/v1/playback/progress",
            json!({"channel_id": news, "session_id": sam_session}),
        )
        .await;
    assert_eq!(s, 409, "{v}");
    let (s, _, _) = anon.raw(&admin_url).await;
    assert_eq!(s, 200, "the channel plays on for the others");
    // A new playback-info is a new token that works.
    let again = sam.ok(Method::GET, &info_path(&news, "web"), None).await;
    let (s, _, _) = anon.raw(again["stream_url"].as_str().unwrap()).await;
    assert_eq!(s, 200);
    let (s, _) = admin
        .post(
            "/api/v1/playback/stopped",
            json!({"channel_id": news, "session_id": admin_session}),
        )
        .await;
    assert_eq!(s, 204);
    let sessions = admin.ok(Method::GET, "/api/v1/admin/sessions", None).await;
    assert_eq!(sessions, json!([]), "both ended");
    let activity = admin
        .ok(Method::GET, "/api/v1/admin/activity?limit=200", None)
        .await;
    seen.push(activity.to_string());
    let entries = activity["entries"]
        .as_array()
        .or_else(|| activity.as_array())
        .expect("activity entries")
        .clone();
    let of_kind = |kind: &str| -> Vec<Value> {
        entries
            .iter()
            .filter(|e| e["kind"] == kind && e["detail"]["channel_id"] == news.as_str())
            .cloned()
            .collect()
    };
    let starts = of_kind("playback.start");
    assert_eq!(starts.len(), 2, "{entries:?}");
    assert!(starts.iter().any(|e| e["summary"]
        .as_str()
        .unwrap()
        .contains("jordan started watching 101 Harbour News (live TV)")));
    let stopped = of_kind("playback.stopped_by_admin");
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0]["detail"]["session_id"], sam_session.as_str());
    assert!(stopped[0]["summary"]
        .as_str()
        .unwrap()
        .contains("stopped sam's playback of 101 Harbour News"));
    assert_eq!(of_kind("playback.stop").len(), 1, "the admin's own stop");

    // ------------------------------------------------------------ 5. codecs
    let (s, v) = admin.get(&info_path(&ota, "web")).await;
    assert_eq!(s, 422, "{v}");
    assert_eq!(v["error"]["code"], "unplayable");
    let why = v["error"]["message"].as_str().unwrap();
    assert!(why.contains("MPEG-2") && why.contains("AC-3"), "{why}");
    assert!(
        why.contains("web player") && why.contains("can't convert video"),
        "{why}"
    );
    seen.push(v.to_string());
    wait_until("the refused channel's upstream to close", || {
        stub.open("ota.ts") == 0
    })
    .await;
    // A native client decodes it.
    let ota_info = admin
        .ok(Method::GET, &info_path(&ota, "androidtv"), None)
        .await;
    assert_eq!(ota_info["video"]["codec"], "mpeg2video");
    assert_eq!(ota_info["audio"]["codec"], "ac3");
    assert_eq!(ota_info["converted"], false);
    let native = Player::open(&admin, &ota, "androidtv").await;

    // D151: with an encoder, the web player gets it converted.
    parlour_server::transcoding::probe_now(&app, "start").await;
    let hits = stub.hits("live/ota.ts");
    let (web, ios) = (info_path(&ota, "web"), info_path(&ota, "ios"));
    let (one, two) = tokio::join!(
        admin.ok(Method::GET, &web, None),
        sam.ok(Method::GET, &ios, None)
    );
    seen.push(one.to_string());
    for info in [&one, &two] {
        assert_eq!(info["converted"], true);
        assert_eq!(info["video"]["codec"], "h264");
        assert_eq!(info["video"]["height"], 90, "never larger");
        assert_eq!(info["audio"]["codec"], "aac");
    }
    assert_eq!(stub.hits("live/ota.ts"), hits, "no second tuner");
    assert_eq!(stub.open("ota.ts"), 1);
    assert!(!app.transcodes.is_empty(), "downloads give way to it");
    let mut url = one["stream_url"].as_str().unwrap().to_string();
    assert!(url.contains("/converted/playlist.m3u8?token="), "{url}");
    let (s, _, body) = anon.raw(&url).await;
    assert_eq!(s, 200);
    let list = String::from_utf8(body).unwrap();
    let segment = list.lines().find(|l| l.starts_with("seg-")).unwrap();
    let path = format!("/api/v1/livetv/channels/{ota}/converted/{segment}");
    let (s, _, bytes) = anon.raw(&path).await;
    assert_eq!(s, 200);
    let made = lab.join("made.ts");
    std::fs::write(&made, bytes).unwrap();
    let probe = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
        ])
        .arg(&made)
        .output()
        .unwrap();
    let probe = String::from_utf8_lossy(&probe.stdout).to_string();
    assert!(probe.contains("h264") && probe.contains("aac"), "{probe}");
    let (s, _, _) = anon.raw(path.split('?').next().unwrap()).await;
    assert_eq!(s, 401, "not without the token");
    // R25-17: one that dies isn't served any more, and is made again. This
    // host has no card, so the one it is said to have fails, and the CPU
    // makes each. After three the card is set aside (D78).
    let live = cache.join("live");
    app.transcoding.fake_works(BackendKind::Nvenc);
    for _ in 0..3 {
        kill_conversion(&live, &anon, &url).await;
        assert_eq!(app.transcoding.preferred(), Some(BackendKind::Nvenc));
        let again = admin.ok(Method::GET, &web, None).await;
        url = again["stream_url"].as_str().unwrap().to_string();
        assert_eq!(anon.raw(&url).await.0, 200);
    }
    assert_eq!(app.transcoding.preferred(), Some(BackendKind::Software));
    // R25-51: a channel that no encoder makes says nothing of them.
    kill_conversion(&live, &anon, &url).await;
    std::env::set_var("PARLOUR_FFMPEG", "false");
    for _ in 0..3 {
        let (s, v) = admin.get(&web).await;
        assert_eq!(s, 502, "{v}");
    }
    std::env::remove_var("PARLOUR_FFMPEG");
    assert_eq!(app.transcoding.preferred(), Some(BackendKind::Software));
    let again = admin.ok(Method::GET, &web, None).await;
    let url = again["stream_url"].as_str().unwrap();
    // An app whose device can't decode H.264 with AAC gets the reason.
    let (s, v) = admin
        .get(&format!("{}&convert=true", info_path(&news, "android")))
        .await;
    assert_eq!(s, 422, "{v}");
    // The converted stream stops by itself while the channel plays on.
    for _ in 0..60 {
        assert!(native.plays().await);
        if app.transcodes.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(app.transcodes.is_empty(), "nobody asked for it");
    assert_eq!(anon.raw(url).await.0, 404);
    assert!(native.plays().await);
    // With no room to convert, the viewer is told, and others play on.
    app.transcoding.fake_rate(BackendKind::Software, Some(1));
    let (s, v) = admin.get(&info_path(&ota, "web")).await;
    assert_eq!(s, 503, "{v}");
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("as many videos as it can"));
    assert!(native.plays().await);
    native.leave().await;

    // ------------------------------------------------------------ 6. limits
    // Harbour allows two connections. Sam watches Meadow OTA and the admin
    // News, so the admin's phone gets no third channel.
    let source = format!("/api/v1/admin/livetv/sources/{}", source_ids[0]);
    admin
        .ok(Method::PUT, &source, Some(json!({"max_streams": 2})))
        .await;
    let sams = Player::open(&sam, &ota, "androidtv").await;
    let mine = Player::open(&admin, &news, "web").await;
    let (s, v) = admin.get(&info_path(&sports, "ios")).await;
    assert_eq!(s, 503, "{v}");
    assert_eq!(v["error"]["code"], "all_tuners_in_use");
    let busy_message = v["error"]["message"].as_str().unwrap().to_string();
    assert!(
        busy_message.contains("All tuners / connections"),
        "{busy_message}"
    );
    assert_eq!(stub.hits("live/sports.ts"), 0, "a full source isn't asked");
    // A tuner's own 503 / 805 reads the same.
    let (s, v) = sam.get(&info_path(&tuner_two, "web")).await;
    assert_eq!(s, 503, "{v}");
    assert_eq!(v["error"]["code"], "all_tuners_in_use");
    assert_eq!(v["error"]["message"], busy_message.as_str());
    assert!(stub.hits("busy/auto-v2") >= 1);

    // --------------------------------------------------- 7. leaving (R25-52)
    // The next channel gets the connection of the one that was left.
    mine.leave().await;
    let mine = Player::open(&admin, &sports, "web").await;
    assert_eq!((stub.open("news.ts"), stub.open("ota.ts")), (0, 1));
    assert!(sams.plays().await);
    // Also when the report comes after the next channel is asked for.
    let to_news = info_path(&news, "web");
    tokio::join!(admin.ok(Method::GET, &to_news, None), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        mine.leave().await;
    });
    // And when the one before never played, so that nothing is reported.
    let mine = Player::open(&admin, &sports, "web").await;
    // One connection now, and both on its channel: it stays Sam's.
    sams.leave().await;
    admin
        .ok(Method::PUT, &source, Some(json!({"max_streams": 1})))
        .await;
    let sams = Player::open(&sam, &sports, "web").await;
    mine.leave().await;
    let (s, v) = admin.get(&to_news).await;
    assert_eq!(s, 503, "{v}");
    // Also when he stops on one of two devices.
    Player::open(&sam, &sports, "ios").await.leave().await;
    let (s, v) = admin.get(&to_news).await;
    assert_eq!(s, 503, "{v}");
    assert!(sams.plays().await);
    // With nobody left it closes by itself, long before the idle grace.
    sams.leave().await;
    let left = std::time::Instant::now();
    wait_until("the channel everyone left to close", || {
        stub.open("sports.ts") == 0
    })
    .await;
    assert!(left.elapsed() < IDLE / 2, "{:?}", left.elapsed());
    // An admin's stop leaves the channel too.
    let sams = Player::open(&sam, &sports, "web").await;
    let stop = format!("/api/v1/admin/sessions/{}/stop", sams.session);
    admin.ok(Method::POST, &stop, None).await;
    admin.ok(Method::GET, &to_news, None).await;
    sams.asking.abort();
    assert_eq!((stub.open("news.ts"), stub.open("sports.ts")), (1, 0));

    // --------------------------------------------------------------- 8. idle
    assert!(files_under(&cache.join("live")) > 0);
    tokio::time::sleep(IDLE + Duration::from_secs(3)).await;
    wait_until("every upstream to close", || {
        stub.open("news.ts") == 0 && stub.open("ota.ts") == 0
    })
    .await;
    assert_eq!(files_under(&cache.join("live")), 0, "scratch space removed");
    let (s, v) = anon.get(&admin_url).await;
    assert_eq!(s, 404, "{v}");
    // The source is free again.
    let sports_info = sam.ok(Method::GET, &info_path(&sports, "web"), None).await;
    assert_eq!(sports_info["video"]["codec"], "h264");

    // ------------------------------------------------------ 9. an HLS upstream
    let reel_info = admin.ok(Method::GET, &info_path(&reel, "web"), None).await;
    seen.push(reel_info.to_string());
    assert_eq!(reel_info["video"]["codec"], "h264");
    assert!(stub.hits("live/reel.m3u8") >= 1);
    assert!(stub.hits("live/reel-0.ts") + stub.hits("live/reel-1.ts") >= 1);

    // ------------------------------------------------------------ 10. hidden
    admin
        .ok(
            Method::PATCH,
            &format!("/api/v1/admin/livetv/channels/{sports}"),
            Some(json!({"hidden": true})),
        )
        .await;
    let (s, _) = sam.get(&info_path(&sports, "web")).await;
    assert_eq!(s, 404, "hidden from viewers");
    let (s, _) = admin.get(&info_path(&sports, "web")).await;
    assert_eq!(s, 200, "an admin still plays it");

    // ----------------------------------------------------------- 11. secrets
    let activity = admin
        .ok(Method::GET, "/api/v1/admin/activity?limit=200", None)
        .await;
    seen.push(activity.to_string());
    for text in &seen {
        assert_no_address("an answer", text);
    }
    let log = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert_no_address("the log", &log);
    let commands: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("live runner starting ffmpeg"))
        .collect();
    assert!(commands.len() >= 5, "{log}");
    assert!(commands.iter().any(|l| l.contains("-i pipe:0")), "{log}");
    assert!(
        commands.iter().any(|l| l.contains("-i <address>")),
        "the HLS upstream's command, redacted: {log}"
    );
    assert!(commands
        .iter()
        .all(|l| l.contains("-c copy") && l.contains("-f hls")));
    assert!(
        log.contains("live stream failed to start; trying the next"),
        "{log}"
    );
    assert!(log.contains("nobody watching for the idle grace"), "{log}");
    let _ = std::fs::remove_dir_all(&lab);
}

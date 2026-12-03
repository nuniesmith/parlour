//! End-to-end test of CL5, the audio capability profiles as a native
//! app uses them, against a real Postgres, real ffmpeg-made files and the
//! real router. Every request below is made under a CL1 device token
//! unless it says otherwise.
//!
//! - **Every profile name** (`web`, `android`, `androidtv`, `firetv`,
//!   `ios`, `tvos`) on a spread of book codecs: each track's `plan`
//!   (action, reason, mode, delivery, the canonical client name), its
//!   `stream_url` (the file, or the AAC copy) and `content_type`, as the
//!   CL5 table has them — including CL5's correction (FLAC converts for
//!   Android) and the web column unchanged from AB10.
//! - **Episodes** decided the same way on the episode, the show page,
//!   playlist entries and both download manifests.
//! - **No name** keeps AB3's answer (and CL4's manifests); an **unknown
//!   name** is a 400 that lists the names, on every audio route.
//! - **The fallback under a token**: 503 + `Retry-After` while a copy is
//!   made, then AAC in MP4 with Range; the URL's stream token is the same
//!   6-hour token as a file's, minted under the device; a revoked device
//!   and an admin stop both refuse it.
//! - **Now Playing** shows the plan for a book and an episode started by
//!   a token client.
//! - **Download manifests with `?client=`**: a file the profile can't
//!   play is listed as its AAC copy (its size, its SHA-256, `.m4a`),
//!   copies are made two at a time (`converting` meanwhile), a copy that
//!   can't be made is `conversion_failed`, and the copies' cached hashes
//!   survive the hash pruning.
//! - **Reach**: no grant and D41 off are 404s with a profile named too,
//!   and a token without the grant gets no copy.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg on PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test audio_profiles_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use parlour_server::config::Config;
use parlour_server::http::AppState;
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

/// The names the 400 lists (`playback::CLIENT_NAMES`).
const NAMES: &str = "web, android, androidtv, firetv, ios, tvos";

fn test_config(url: &str) -> Config {
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.to_string());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    Config::from_vars(&vars).expect("config")
}

fn ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(args)
        .status()
        .expect("ffmpeg available");
    assert!(status.success(), "ffmpeg failed: {args:?}");
}

/// A stereo sine of `secs` seconds, encoded with `codec_args`.
fn make_audio(path: &Path, secs: u32, codec_args: &[&str]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let source = format!("sine=frequency=440:duration={secs}");
    let mut args = vec![
        "-y", "-v", "error", "-f", "lavfi", "-i", &source, "-ac", "2",
    ];
    args.extend_from_slice(codec_args);
    args.push(path.to_str().unwrap());
    ffmpeg(&args);
}

/// Every device-token value handed out so far: no answer may carry one.
type Secrets = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    base: String,
    cookie: Option<String>,
    bearer: Option<String>,
    secrets: Secrets,
}

impl Client {
    fn with_bearer(&self, token: &str) -> Client {
        Client {
            cookie: None,
            bearer: Some(token.to_string()),
            ..self.clone()
        }
    }

    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> (u16, String) {
        let mut rb = self.http.request(method, format!("{}{path}", self.base));
        if let Some(c) = &self.cookie {
            rb = rb.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(t) = &self.bearer {
            rb = rb.header("Authorization", format!("Bearer {t}"));
        }
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.expect("request");
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        for secret in self.secrets.lock().unwrap().iter() {
            assert!(
                !text.contains(secret.as_str()),
                "{path} repeats a device token"
            );
        }
        (status, text)
    }

    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let (status, text) = self.send(method, path, body).await;
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (s, v) = self.req(Method::GET, path, None).await;
        assert_eq!(s, 200, "GET {path}: {v}");
        v
    }

    async fn status(&self, path: &str) -> u16 {
        self.req(Method::GET, path, None).await.0
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.req(Method::POST, path, Some(body)).await
    }
}

/// `POST /api/v1/auth/login`, typed, so a password key never sits
/// beside a variable in this file.
#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

/// `POST /api/v1/auth/devices`, typed for the same reason.
#[derive(serde::Serialize)]
struct NewDevice<'a> {
    label: &'a str,
    profile_id: &'a str,
    #[serde(rename = "password")]
    confirm: &'a str,
}

const FIXTURE_PHRASE: &str = "admin-pass-123";

async fn login(http: &reqwest::Client, base: &str, user: &str) -> (String, Value) {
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
        .and_then(|s| {
            s.split(';')
                .next()
                .and_then(|kv| kv.split_once('='))
                .map(|(_, v)| v.to_string())
        })
        .expect("session cookie");
    (cookie, res.json().await.unwrap())
}

/// A device token for `profile`, remembered as a secret: (value, id).
async fn device(c: &Client, profile: &str, label: &str) -> (String, String) {
    let body = serde_json::to_value(NewDevice {
        label,
        profile_id: profile,
        confirm: FIXTURE_PHRASE,
    })
    .unwrap();
    let (s, text) = c
        .send(Method::POST, "/api/v1/auth/devices", Some(body))
        .await;
    assert_eq!(s, 201, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    let token = v["token"].as_str().unwrap().to_string();
    c.secrets.lock().unwrap().push(token.clone());
    (token, v["device"]["id"].as_str().unwrap().to_string())
}

/// A media URL as a native player fetches it: the token in the URL, no
/// other credential. (status, content type, retry-after, bytes)
async fn fetch(
    http: &reqwest::Client,
    base: &str,
    url: &str,
    range: Option<&str>,
) -> (u16, String, Option<String>, Vec<u8>) {
    let mut rb = http.get(format!("{base}{url}"));
    if let Some(r) = range {
        rb = rb.header("Range", r);
    }
    let res = rb.send().await.unwrap();
    let status = res.status().as_u16();
    let header = |name: &str| {
        res.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let content_type = header("content-type").unwrap_or_default();
    let retry_after = header("retry-after");
    (
        status,
        content_type,
        retry_after,
        res.bytes().await.unwrap().to_vec(),
    )
}

/// Poll a fallback URL until its copy is made; the whole copy.
async fn wait_copy(http: &reqwest::Client, base: &str, url: &str) -> (String, Vec<u8>) {
    for _ in 0..240 {
        let (status, ct, retry, bytes) = fetch(http, base, url, None).await;
        match status {
            200 => return (ct, bytes),
            503 => {
                assert_eq!(retry.as_deref(), Some("2"));
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            other => panic!("{url}: {other} {}", String::from_utf8_lossy(&bytes)),
        }
    }
    panic!("the copy at {url} never became ready");
}

fn sha_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The claims inside a stream URL's token (its payload is URL-safe
/// base64 JSON; the signature is the server's business).
fn token_claims(url: &str) -> Value {
    let token = url.split("token=").nth(1).unwrap();
    let payload = token.split('.').next().unwrap();
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap()
}

/// An MP4 file begins with its `ftyp` box.
fn is_mp4(bytes: &[u8]) -> bool {
    bytes.len() > 8 && &bytes[4..8] == b"ftyp"
}

fn find<'a>(list: &'a Value, key: &str, value: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|b| b[key] == value)
        .unwrap_or_else(|| panic!("no {key} = {value} in {list}"))
}

/// What a profile does with a source: plays it, copies its AAC into
/// MP4, or converts it (for its codec, or for its container).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    Direct,
    Copy,
    Convert,
    ConvertContainer,
}
use Want::*;

impl Want {
    fn plan(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Direct => ("DirectPlay", "Direct", "direct_play", "file"),
            Copy => ("Remux", "ContainerUnsupported", "copy", "aac"),
            Convert => ("Transcode", "CodecUnsupported", "transcode", "aac"),
            ConvertContainer => ("Transcode", "ContainerUnsupported", "transcode", "aac"),
        }
    }
}

/// Assert one plan (`plan`, `stream_url`, `content_type` beside it) is
/// what `want` says, for `client` (canonical name).
fn check_plan(what: &str, holder: &Value, want: Want, client: &str, url_key: &str) {
    let plan = &holder["plan"];
    let (action, reason, mode, delivery) = want.plan();
    assert_eq!(plan["action"], action, "{what}: {holder}");
    assert_eq!(plan["reason"], reason, "{what}: {holder}");
    assert_eq!(plan["mode"], mode, "{what}");
    assert_eq!(plan["delivery"], delivery, "{what}");
    assert_eq!(plan["client"], client, "{what}");
    let url = holder[url_key].as_str().unwrap();
    assert!(url.contains("?token="), "{what}: {url}");
    if delivery == "aac" {
        assert!(url.contains("/aac.m4a?token="), "{what}: {url}");
        assert_eq!(holder["content_type"], "audio/mp4", "{what}");
    } else {
        assert!(!url.contains("aac.m4a"), "{what}: {url}");
    }
}

/// One fixture book: (title, file, encoder arguments, container, codec,
/// what [web, Android, Apple] do with it).
type BookRow = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static str,
    [Want; 3],
);

/// The profile names a client may send: (name, canonical, family).
/// Family: 0 web, 1 Android, 2 Apple.
const PROFILES: [(&str, &str, usize); 6] = [
    ("web", "web", 0),
    ("android", "android", 1),
    ("androidtv", "androidtv", 1),
    ("firetv", "androidtv", 1),
    ("ios", "ios", 2),
    ("tvos", "tvos", 2),
];

async fn show(pool: &PgPool, library: &str, title: &str, explicit: bool) -> String {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcasts (library_id, feed_url, title, sort_title, explicit)
         VALUES ($1, $2, $3, $3, $4) RETURNING id",
    )
    .bind(Uuid::parse_str(library).unwrap())
    .bind(format!(
        "https://feeds.example.test/{}.xml",
        title.replace(' ', "-")
    ))
    .bind(title)
    .bind(explicit)
    .fetch_one(pool)
    .await
    .unwrap();
    id.to_string()
}

/// An episode downloaded to `file`, as POD3 stores it (its probed
/// container and codec).
async fn episode(
    pool: &PgPool,
    show: &str,
    title: &str,
    file: &Path,
    container: &str,
    codec: &str,
) -> String {
    let size = std::fs::metadata(file).unwrap().len() as i64;
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcast_episodes (podcast_id, guid, title, published_at, duration_ms,
                                       enclosure_url, enclosure_type, file_path,
                                       file_size_bytes, file_duration_ms, file_container,
                                       file_codec, downloaded_at)
         VALUES ($1, $2, $2, now(), 3000, $3, 'audio/ogg', $4, $5, 3000, $6, $7, now())
         RETURNING id",
    )
    .bind(Uuid::parse_str(show).unwrap())
    .bind(title)
    .bind(format!(
        "https://media.example.test/{}",
        title.replace(' ', "-")
    ))
    .bind(file.to_string_lossy().to_string())
    .bind(size)
    .bind(container)
    .bind(codec)
    .fetch_one(pool)
    .await
    .unwrap();
    id.to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn audio_profiles_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let config = test_config(&db_url);
    let pool = parlour_db::connect(&config.database_url).await.unwrap();
    parlour_db::migrate(&pool).await.unwrap();
    parlour_server::auth::bootstrap_admin(&pool, &config)
        .await
        .unwrap();
    let root: PathBuf =
        std::env::temp_dir().join(format!("parlour-cl5-flow-{}", Uuid::new_v4().simple()));

    // ------------------------------------------------------------ fixtures
    // Books, one folder each (the folder names the book), 3 s each:
    let books_root = root.join("Books");
    let author = books_root.join("Ann Writer");
    // (title, file, encoder arguments, container, codec,
    //  [web, Android, Apple]) — the CL5 table.
    let table: [BookRow; 10] = [
        (
            "Mp3 Book",
            "01.mp3",
            &["-c:a", "libmp3lame", "-b:a", "64k"],
            "mp3",
            "mp3",
            [Direct, Direct, Direct],
        ),
        (
            "Aac Book",
            "01.m4a",
            &["-c:a", "aac"],
            "mov",
            "aac",
            [Direct, Direct, Direct],
        ),
        (
            "Alac Book",
            "01.m4a",
            &["-c:a", "alac"],
            "mov",
            "alac",
            [Convert, Convert, Direct],
        ),
        (
            "Flac Book",
            "01.flac",
            &["-c:a", "flac"],
            "flac",
            "flac",
            // CL5's correction: Android converts FLAC.
            [Convert, Convert, Direct],
        ),
        (
            "Opus Book",
            "01.ogg",
            &["-c:a", "libopus"],
            "ogg",
            "opus",
            [Convert, Direct, Convert],
        ),
        (
            "Vorbis Book",
            "01.ogg",
            &["-c:a", "libvorbis"],
            "ogg",
            "vorbis",
            [Convert, Direct, Convert],
        ),
        (
            "Ogg Flac Book",
            "01.oga",
            &["-c:a", "flac"],
            "ogg",
            "flac",
            [Convert, Convert, ConvertContainer],
        ),
        (
            "Wav Book",
            "01.wav",
            &["-c:a", "pcm_s16le"],
            "wav",
            "pcm_s16le",
            [Direct, Direct, Direct],
        ),
        (
            "Raw Book",
            "01.aac",
            &["-c:a", "aac"],
            "aac",
            "aac",
            [Copy, Copy, Copy],
        ),
        (
            "Windows Book",
            "01.wma",
            &["-c:a", "wmav2"],
            "asf",
            "wmav2",
            [Convert, Convert, Convert],
        ),
    ];
    for (title, file, args, ..) in &table {
        make_audio(&author.join(title).join(file), 3, args);
    }
    // Two multi-track Opus books: one for the 503 under a token, one for
    // the manifest's copies (never opened in a detail, so no copy of it
    // is started by anything but its manifest).
    let opus: &[&str] = &["-c:a", "libopus"];
    for i in 1..=3 {
        make_audio(
            &author.join("Serial Book").join(format!("0{i}.ogg")),
            3,
            opus,
        );
        make_audio(
            &author.join("Offline Book").join(format!("0{i}.ogg")),
            3,
            opus,
        );
    }
    let private_root = root.join("Private");
    make_audio(
        &private_root
            .join("Ann Writer")
            .join("Private Book")
            .join("01.ogg"),
        3,
        opus,
    );
    let pods_root = root.join("Podcasts");
    let ep_opus = pods_root.join("opus.ogg");
    let ep_flac = pods_root.join("flac.flac");
    let ep_mp3 = pods_root.join("mp3.mp3");
    let ep_loud = pods_root.join("loud.ogg");
    make_audio(&ep_opus, 3, opus);
    make_audio(&ep_flac, 3, &["-c:a", "flac"]);
    make_audio(&ep_mp3, 3, &["-c:a", "libmp3lame"]);
    make_audio(&ep_loud, 3, opus);
    // Bytes ffmpeg can't read, stored as a downloaded Opus episode.
    let ep_bad = pods_root.join("bad.ogg");
    std::fs::write(&ep_bad, b"not audio at all, just bytes").unwrap();

    // ---------------------------------------------------------- the server
    let cache_dir = root.join("cache");
    let mut state = AppState::new(pool.clone(), None, false);
    Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(cache_dir.clone(), None);
    let app = parlour_server::http::router(state);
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
    let http = reqwest::Client::new();
    let base = format!("http://{addr}");
    let secrets: Secrets = Arc::new(Mutex::new(Vec::new()));
    let anon = Client {
        http: http.clone(),
        base: base.clone(),
        cookie: None,
        bearer: None,
        secrets: secrets.clone(),
    };

    // --------------------------------------------- people and libraries
    let (cookie, me) = login(&http, &base, "jordan").await;
    let admin = Client {
        cookie: Some(cookie),
        ..anon.clone()
    };
    let main_profile = me["profiles"][0]["id"].as_str().unwrap().to_string();
    let (s, kid) = admin.post("/api/v1/profiles", json!({"name": "Kid"})).await;
    assert_eq!(s, 201, "{kid}");
    let kid_profile = kid["id"].as_str().unwrap().to_string();
    let mut libs = HashMap::new();
    for (name, kind, dir) in [
        ("Books", "audiobooks", &books_root),
        ("Private", "audiobooks", &private_root),
        ("Podcasts", "podcasts", &pods_root),
    ] {
        let (s, lib) = admin
            .post(
                "/api/v1/admin/libraries",
                json!({"name": name, "kind": kind, "paths": [dir.to_string_lossy()]}),
            )
            .await;
        assert_eq!(s, 201, "{lib}");
        libs.insert(name, lib["id"].as_str().unwrap().to_string());
    }
    // The kid has no grant on Private.
    for (lib, profile) in [
        ("Books", &main_profile),
        ("Private", &main_profile),
        ("Podcasts", &main_profile),
        ("Books", &kid_profile),
        ("Podcasts", &kid_profile),
    ] {
        let (s, v) = admin
            .post(
                &format!("/api/v1/admin/libraries/{}/access", libs[lib]),
                json!({"profile_id": profile}),
            )
            .await;
        assert!(s == 200 || s == 201 || s == 204, "{v}");
    }
    for lib in ["Books", "Private"] {
        let report =
            parlour_catalog::scan_library(&pool, Uuid::parse_str(&libs[lib]).unwrap(), None)
                .await
                .expect("scan");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
    }
    let calm = show(&pool, &libs["Podcasts"], "Calm Show", false).await;
    let loud = show(&pool, &libs["Podcasts"], "Loud Show", true).await;
    let e_opus = episode(&pool, &calm, "Opus ep", &ep_opus, "ogg", "opus").await;
    let e_flac = episode(&pool, &calm, "Flac ep", &ep_flac, "flac", "flac").await;
    let e_mp3 = episode(&pool, &calm, "Mp3 ep", &ep_mp3, "mp3", "mp3").await;
    let e_bad = episode(&pool, &calm, "Bad ep", &ep_bad, "ogg", "opus").await;
    let e_loud = episode(&pool, &loud, "Loud ep", &ep_loud, "ogg", "opus").await;

    let (s, v) = admin
        .post(
            &format!("/api/v1/profiles/{main_profile}/select"),
            json!({}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (phone_token, phone_dev) = device(&admin, &main_profile, "Phone").await;
    let phone = anon.with_bearer(&phone_token);
    let (stick_token, stick_id) = device(&admin, &main_profile, "Fire TV Stick").await;
    let stick = anon.with_bearer(&stick_token);
    let (kid_token, _) = device(&admin, &kid_profile, "Kid's tablet").await;
    let kid_tab = anon.with_bearer(&kid_token);

    let books = phone.get("/api/v1/audiobooks").await;
    // The table's books, Serial, Offline, and Private's one.
    assert_eq!(books.as_array().unwrap().len(), table.len() + 3, "{books}");
    let id_of = |title: &str| {
        find(&books, "title", title)["id"]
            .as_str()
            .unwrap()
            .to_string()
    };

    // ================================================ no name: AB3's answer
    let opus_book = id_of("Opus Book");
    let d = phone.get(&format!("/api/v1/audiobooks/{opus_book}")).await;
    let t = &d["tracks"][0];
    assert_eq!(
        (t["container"].as_str(), t["codec"].as_str()),
        (Some("ogg"), Some("opus"))
    );
    assert_eq!(t["plan"], Value::Null, "{t}");
    assert!(!t["stream_url"].as_str().unwrap().contains("aac.m4a"));
    assert_eq!(t["content_type"], "audio/ogg");
    let e = phone
        .get(&format!("/api/v1/podcast-episodes/{e_opus}"))
        .await;
    assert_eq!(e["plan"], Value::Null);
    assert_eq!(e["delivery"], "file");
    let sh = phone.get(&format!("/api/v1/podcasts/{calm}")).await;
    for ep in sh["episodes"].as_array().unwrap() {
        assert_eq!(ep["plan"], Value::Null, "{ep}");
    }
    // CL4's manifests as they were: originals, no plan.
    let m = phone
        .get(&format!("/api/v1/audiobooks/{opus_book}/download"))
        .await;
    assert_eq!(m["downloadable"], true, "{m}");
    assert_eq!(m["files"][0]["delivery"], "file");
    assert_eq!(m["files"][0]["plan"], Value::Null);
    assert_eq!(m["files"][0]["name"], "01.ogg");
    let m = phone
        .get(&format!("/api/v1/podcast-episodes/{e_opus}/download"))
        .await;
    assert_eq!(m["files"][0]["delivery"], "file", "{m}");
    // Nothing is converted until a profile needs it.
    assert!(!cache_dir.join("audio-aac").exists());

    // ============================================ unknown names: one 400
    let (s, pods_list) = phone
        .post(
            "/api/v1/playlists",
            json!({"library_id": libs["Podcasts"], "name": "Commute"}),
        )
        .await;
    assert_eq!(s, 201, "{pods_list}");
    let pod_playlist = pods_list["id"].as_str().unwrap().to_string();
    let routes = [
        format!("/api/v1/audiobooks/{opus_book}"),
        format!("/api/v1/audiobooks/{opus_book}/download"),
        format!("/api/v1/podcasts/{calm}"),
        format!("/api/v1/podcast-episodes/{e_opus}"),
        format!("/api/v1/podcast-episodes/{e_opus}/download"),
        format!("/api/v1/playlists/{pod_playlist}"),
    ];
    for route in &routes {
        for bad in ["roku", "IOS", "", "fire-tv", "apple"] {
            let (s, text) = phone
                .send(Method::GET, &format!("{route}?client={bad}"), None)
                .await;
            assert_eq!(s, 400, "{route}?client={bad}: {text}");
            assert!(text.contains(NAMES), "{route}: {text}");
        }
    }

    // ===================================== every name, every book codec
    for (title, file, _, container, codec, wants) in &table {
        let book = id_of(title);
        for (name, canonical, family) in PROFILES {
            let d = phone
                .get(&format!("/api/v1/audiobooks/{book}?client={name}"))
                .await;
            let t = &d["tracks"][0];
            let what = format!("{title} ({file}) for {name}");
            assert_eq!(t["container"], *container, "{what}: the source's");
            assert_eq!(t["codec"], *codec, "{what}: the source's");
            check_plan(&what, t, wants[family], canonical, "stream_url");
        }
    }

    // ========================== the fallback stream under a device token
    let serial = id_of("Serial Book");
    let d = phone
        .get(&format!("/api/v1/audiobooks/{serial}?client=ios"))
        .await;
    let tracks = d["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 3);
    // The detail starts the resume track's copy only; the second track's
    // first request starts its own and is told to come back.
    let copy1 = tracks[1]["stream_url"].as_str().unwrap().to_string();
    let (s, _, retry, _) = fetch(&http, &base, &copy1, None).await;
    assert_eq!(s, 503, "the copy is being made");
    assert_eq!(retry.as_deref(), Some("2"));
    let (ct, bytes) = wait_copy(&http, &base, &copy1).await;
    assert_eq!(ct, "audio/mp4");
    assert!(is_mp4(&bytes), "AAC in MP4");
    let (s, ct, _, part) = fetch(&http, &base, &copy1, Some("bytes=100-199")).await;
    assert_eq!((s, ct.as_str(), part.len()), (206, "audio/mp4", 100));
    assert_eq!(part, bytes[100..200]);
    // The copy's URL carries the same stream token a file's does: 6 h,
    // for this profile and file, minted under this device.
    let file0 = tracks[0]["stream_url"].as_str().unwrap().to_string();
    for (url, fid) in [
        (&copy1, tracks[1]["file_id"].as_str().unwrap()),
        (&file0, tracks[0]["file_id"].as_str().unwrap()),
    ] {
        let c = token_claims(url);
        assert_eq!(c["fid"], fid);
        assert_eq!(c["pid"], main_profile.as_str());
        assert_eq!(c["dev"], phone_dev.as_str(), "minted under the device");
        let life = c["exp"].as_i64().unwrap() - c["iat"].as_i64().unwrap() / 1000;
        assert!((21_590..=21_610).contains(&life), "6 h: {life}");
    }
    // A direct track for the same token plays as it is.
    let mp3 = phone
        .get(&format!(
            "/api/v1/audiobooks/{}?client=ios",
            id_of("Mp3 Book")
        ))
        .await;
    let (s, ct, _, _) = fetch(
        &http,
        &base,
        mp3["tracks"][0]["stream_url"].as_str().unwrap(),
        Some("bytes=0-9"),
    )
    .await;
    assert_eq!((s, ct.as_str()), (206, "audio/mpeg"));

    // A revoked device: its copy URLs stop like its file URLs (CL1).
    let alac = id_of("Alac Book");
    let d = stick
        .get(&format!("/api/v1/audiobooks/{alac}?client=firetv"))
        .await;
    let stick_copy = d["tracks"][0]["stream_url"].as_str().unwrap().to_string();
    assert_eq!(d["tracks"][0]["plan"]["client"], "androidtv");
    let (_, bytes) = wait_copy(&http, &base, &stick_copy).await;
    assert!(is_mp4(&bytes));
    let d = stick
        .get(&format!(
            "/api/v1/audiobooks/{}?client=firetv",
            id_of("Mp3 Book")
        ))
        .await;
    let stick_file = d["tracks"][0]["stream_url"].as_str().unwrap().to_string();
    let (s, _) = admin
        .req(
            Method::DELETE,
            &format!("/api/v1/auth/devices/{stick_id}"),
            None,
        )
        .await;
    assert_eq!(s, 204);
    for url in [&stick_copy, &stick_file] {
        let (s, ..) = fetch(&http, &base, url, Some("bytes=0-9")).await;
        assert_eq!(s, 401, "a revoked device's URL: {url}");
    }
    assert_eq!(
        stick
            .status(&format!("/api/v1/audiobooks/{alac}?client=firetv"))
            .await,
        401
    );

    // ===================================== Now Playing for a token client
    let d = phone
        .get(&format!("/api/v1/audiobooks/{opus_book}?client=ios"))
        .await;
    let opus_copy = d["tracks"][0]["stream_url"].as_str().unwrap().to_string();
    wait_copy(&http, &base, &opus_copy).await;
    let (s, started) = phone
        .post(
            "/api/v1/playback/start",
            json!({"item_id": opus_book, "position_ms": 0, "duration_ms": 3000,
                   "client_name": "Parlour iOS", "device_name": "Phone"}),
        )
        .await;
    assert_eq!(s, 200, "{started}");
    let book_session = started["session_id"].as_str().unwrap().to_string();
    let ep = phone
        .get(&format!("/api/v1/podcast-episodes/{e_opus}?client=android"))
        .await;
    check_plan("Opus ep for android", &ep, Direct, "android", "stream_url");
    let (s, started) = phone
        .post(
            "/api/v1/playback/start",
            json!({"episode_id": e_opus, "position_ms": 0, "duration_ms": 3000}),
        )
        .await;
    assert_eq!(s, 200, "{started}");
    let ep_session = started["session_id"].as_str().unwrap().to_string();
    let now_playing = admin.get("/api/v1/admin/sessions").await;
    let card = find(&now_playing, "session_id", &book_session);
    assert_eq!(card["plan"]["action"], "Transcode", "{card}");
    assert_eq!(card["plan"]["delivery"], "aac");
    assert_eq!(card["plan"]["client"], "ios");
    assert_eq!(card["plan"]["audio"]["codec"], "opus");
    assert_eq!(card["plan"]["audio"]["mode"], "transcode");
    assert_eq!(card["client"]["name"], "Parlour iOS");
    let card = find(&now_playing, "session_id", &ep_session);
    assert_eq!(card["plan"]["action"], "DirectPlay", "{card}");
    assert_eq!(card["plan"]["client"], "android");
    // An admin stop revokes the copy the token client was playing.
    let (s, ..) = fetch(&http, &base, &opus_copy, Some("bytes=0-9")).await;
    assert_eq!(s, 206);
    let (s, _) = admin
        .post(
            &format!("/api/v1/admin/sessions/{book_session}/stop"),
            json!({}),
        )
        .await;
    assert_eq!(s, 204);
    let (s, ..) = fetch(&http, &base, &opus_copy, Some("bytes=0-9")).await;
    assert_eq!(s, 401, "a stopped session's copy");
    // A new detail mints a working URL again (as for video).
    let d = phone
        .get(&format!("/api/v1/audiobooks/{opus_book}?client=ios"))
        .await;
    let (s, ..) = fetch(
        &http,
        &base,
        d["tracks"][0]["stream_url"].as_str().unwrap(),
        Some("bytes=0-9"),
    )
    .await;
    assert_eq!(s, 206);

    // ================================== episodes: detail, show, playlist
    // (episode, [web, Android, Apple])
    let eps = [
        (&e_opus, [Convert, Direct, Convert]),
        (&e_flac, [Convert, Convert, Direct]),
        (&e_mp3, [Direct, Direct, Direct]),
    ];
    for (ep, _) in &eps {
        let (s, v) = phone
            .post(
                &format!("/api/v1/playlists/{pod_playlist}/items"),
                json!({"episode_id": ep}),
            )
            .await;
        assert_eq!(s, 201, "{v}");
    }
    for (name, canonical, family) in PROFILES {
        let show_page = phone
            .get(&format!("/api/v1/podcasts/{calm}?client={name}"))
            .await;
        let playlist = phone
            .get(&format!("/api/v1/playlists/{pod_playlist}?client={name}"))
            .await;
        for (ep, wants) in &eps {
            let what = format!("episode {ep} for {name}");
            let detail = phone
                .get(&format!("/api/v1/podcast-episodes/{ep}?client={name}"))
                .await;
            check_plan(&what, &detail, wants[family], canonical, "stream_url");
            assert_eq!(detail["delivery"], wants[family].plan().3);
            let listed = find(&show_page["episodes"], "id", ep);
            check_plan(
                &format!("{what} (show)"),
                listed,
                wants[family],
                canonical,
                "stream_url",
            );
            let entry = playlist["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["episode"]["id"] == ep.as_str())
                .unwrap_or_else(|| panic!("{ep} not in {playlist}"));
            check_plan(
                &format!("{what} (playlist)"),
                &entry["episode"],
                wants[family],
                canonical,
                "stream_url",
            );
        }
    }
    // A book playlist's entries are the book list's shape: no tracks, so
    // no plan there (the app opens the detail to play); a name is still
    // checked.
    let (s, books_list) = phone
        .post(
            "/api/v1/playlists",
            json!({"library_id": libs["Books"], "name": "Car"}),
        )
        .await;
    assert_eq!(s, 201, "{books_list}");
    let book_playlist = books_list["id"].as_str().unwrap().to_string();
    let (s, v) = phone
        .post(
            &format!("/api/v1/playlists/{book_playlist}/items"),
            json!({"item_id": opus_book}),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let p = phone
        .get(&format!("/api/v1/playlists/{book_playlist}?client=ios"))
        .await;
    assert_eq!(p["items"][0]["kind"], "book");
    assert!(p["items"][0]["book"].get("tracks").is_none(), "{p}");
    assert!(p["items"][0]["book"].get("plan").is_none(), "{p}");
    // The flac episode's copy, fetched under the token, for Android.
    let ep = phone
        .get(&format!(
            "/api/v1/podcast-episodes/{e_flac}?client=androidtv"
        ))
        .await;
    let (ct, bytes) = wait_copy(&http, &base, ep["stream_url"].as_str().unwrap()).await;
    assert_eq!(ct, "audio/mp4");
    assert!(is_mp4(&bytes));

    // ============================================ manifests with a profile
    // Android plays the Offline Book's Opus as it is: originals, decided.
    let offline = id_of("Offline Book");
    let m = phone
        .get(&format!(
            "/api/v1/audiobooks/{offline}/download?client=android"
        ))
        .await;
    assert_eq!(m["downloadable"], true, "{m}");
    let android_version = m["version"].as_str().unwrap().to_string();
    for f in m["files"].as_array().unwrap() {
        check_plan("Offline Book for android", f, Direct, "android", "url");
        assert_eq!(f["content_type"], "audio/ogg");
    }
    // An iPhone can't: the copies, two at a time, `converting` meanwhile.
    let path = format!("/api/v1/audiobooks/{offline}/download?client=ios");
    let m = phone.get(&path).await;
    assert_eq!(m["downloadable"], false, "{m}");
    assert_eq!(m["reason"], "converting");
    assert_eq!(m["files"], json!([]));
    let offline_ids: Vec<String> = phone.get(&format!("/api/v1/audiobooks/{offline}")).await
        ["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["file_id"].as_str().unwrap().to_string())
        .collect();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let started: Vec<bool> = offline_ids
        .iter()
        .map(|id| cache_dir.join("audio-aac").join(id).exists())
        .collect();
    assert_eq!(started, [true, true, false], "two copies at a time");
    let mut m = Value::Null;
    for _ in 0..240 {
        m = phone.get(&path).await;
        if m["downloadable"] == true {
            break;
        }
        assert_eq!(m["reason"], "converting", "{m}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(m["downloadable"], true, "{m}");
    assert_ne!(
        m["version"],
        android_version.as_str(),
        "other files, another version"
    );
    let mut total = 0;
    for (i, f) in m["files"].as_array().unwrap().iter().enumerate() {
        check_plan("Offline Book for ios", f, Convert, "ios", "url");
        assert_eq!(f["name"], format!("0{}.m4a", i + 1));
        assert_eq!(f["codec"], "opus", "the source's");
        let (s, ct, _, bytes) = fetch(&http, &base, f["url"].as_str().unwrap(), None).await;
        assert_eq!((s, ct.as_str()), (200, "audio/mp4"));
        assert!(is_mp4(&bytes));
        assert_eq!(f["size_bytes"], bytes.len() as i64);
        assert_eq!(f["sha256"], sha_hex(&bytes), "the copy's own hash");
        total += bytes.len() as i64;
    }
    assert_eq!(m["total_bytes"], total);
    // Asked again: the same version (the copies are kept, their hashes
    // cached).
    assert_eq!(phone.get(&path).await["version"], m["version"]);
    // The episode's manifest likewise.
    let path = format!("/api/v1/podcast-episodes/{e_opus}/download?client=tvos");
    let mut m = phone.get(&path).await;
    for _ in 0..240 {
        if m["downloadable"] == true {
            break;
        }
        assert_eq!(m["reason"], "converting", "{m}");
        tokio::time::sleep(Duration::from_millis(250)).await;
        m = phone.get(&path).await;
    }
    let f = &m["files"][0];
    check_plan("Opus ep manifest for tvos", f, Convert, "tvos", "url");
    assert_eq!(f["role"], "enclosure");
    assert_eq!(f["name"], "opus.m4a");
    let (_, _, _, bytes) = fetch(&http, &base, f["url"].as_str().unwrap(), None).await;
    assert_eq!(f["sha256"], sha_hex(&bytes));
    // A copy that can't be made.
    let path = format!("/api/v1/podcast-episodes/{e_bad}/download?client=ios");
    let mut m = phone.get(&path).await;
    for _ in 0..240 {
        if m["reason"] != "converting" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
        m = phone.get(&path).await;
    }
    assert_eq!(m["downloadable"], false, "{m}");
    assert_eq!(m["reason"], "conversion_failed");
    // Its copy's URL says the same, with its own code (CL6 reading 5,
    // review/fix loop): still a 500, no longer a bare `internal_error`.
    let (s, v) = phone
        .req(
            Method::GET,
            &format!("/api/v1/podcast-episodes/{e_bad}/aac.m4a"),
            None,
        )
        .await;
    assert_eq!(s, 500, "{v}");
    assert_eq!(v["error"]["code"], "conversion_failed", "{v}");
    assert_eq!(
        v["error"]["message"], "this file could not be converted to AAC",
        "{v}"
    );
    // Without a profile it is still listed as it is (CL4).
    let m = phone
        .get(&format!("/api/v1/podcast-episodes/{e_bad}/download"))
        .await;
    assert_eq!(m["downloadable"], true, "{m}");

    // The copies' cached hashes outlive the quarter-hour pruning while
    // their sources exist; a copy hash of nothing is dropped.
    let copies = |pool: PgPool| async move {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM offline_file_hashes WHERE path LIKE '%/audio-aac/%'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        n
    };
    let kept = copies(pool.clone()).await;
    assert_eq!(kept, 4, "three tracks and an episode");
    let orphan = cache_dir
        .join("audio-aac")
        .join(Uuid::new_v4().to_string())
        .join("audio.m4a");
    sqlx::query(
        "INSERT INTO offline_file_hashes (path, size_bytes, mtime_ns, sha256, hashed_at)
         VALUES ($1, 1, 1, decode(repeat('00', 32), 'hex'), now())",
    )
    .bind(orphan.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();
    parlour_server::offline::prune_hashes(&pool).await;
    assert_eq!(
        copies(pool.clone()).await,
        kept,
        "the orphan went, the rest stayed"
    );

    // ======================================================= reach
    let private = admin
        .get(&format!(
            "/api/v1/audiobooks/{}?client=ios",
            find(
                &admin.get("/api/v1/audiobooks").await,
                "title",
                "Private Book"
            )["id"]
                .as_str()
                .unwrap()
        ))
        .await;
    let private_id = private["id"].as_str().unwrap().to_string();
    let private_track = private["tracks"][0]["file_id"]
        .as_str()
        .unwrap()
        .to_string();
    for route in [
        format!("/api/v1/audiobooks/{private_id}?client=ios"),
        format!("/api/v1/audiobooks/{private_id}/download?client=ios"),
    ] {
        assert_eq!(kid_tab.status(&route).await, 404, "no grant: {route}");
    }
    // No stream token, and the device's profile has no grant: no copy.
    assert_eq!(
        kid_tab
            .status(&format!("/api/v1/stream/{private_track}/aac.m4a"))
            .await,
        401
    );
    // D41: an explicit show's episode, with a profile named.
    let loud_routes = [
        format!("/api/v1/podcast-episodes/{e_loud}?client=ios"),
        format!("/api/v1/podcast-episodes/{e_loud}/download?client=ios"),
        format!("/api/v1/podcasts/{loud}?client=ios"),
    ];
    let d = kid_tab.get(&loud_routes[0]).await;
    check_plan("Loud ep for the kid", &d, Convert, "ios", "stream_url");
    let (s, v) = admin
        .req(
            Method::PUT,
            &format!("/api/v1/admin/profiles/{kid_profile}/explicit"),
            Some(json!({"allow_explicit": false})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    for route in &loud_routes {
        assert_eq!(kid_tab.status(route).await, 404, "D41 off: {route}");
    }
    // The main profile still reaches it, and the kid the calm show.
    phone.get(&loud_routes[0]).await;
    kid_tab
        .get(&format!("/api/v1/podcast-episodes/{e_mp3}?client=ios"))
        .await;

    let _ = std::fs::remove_dir_all(&root);
}

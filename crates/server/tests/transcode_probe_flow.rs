//! T1 (D67): the test of what can encode here, through the admin API.
//!
//! Checked, against the real server and a fresh database:
//! - the routes are an admin's: 401 signed out, 404 for a member (A7);
//! - nothing is known until a test has run (this flow doesn't start
//!   the test at start, `transcoding::spawn`);
//! - with the real FFmpeg, the software test encode passes: libx264 and
//!   AAC, FFmpeg's version, a time; the GET then answers the same;
//! - an FFmpeg without libx264 makes software `missing`, and its test
//!   encode isn't run;
//! - a test encode that fails makes software `failed`, with FFmpeg's
//!   own words (the real FFmpeg, given a profile it doesn't have);
//! - an FFmpeg that isn't there fails it, with the reason;
//! - while a test runs, the GET says so.
//!
//! The FFmpeg run is `PARLOUR_FFMPEG`, read at each test, so the fakes
//! are scripts it names. Ignored by default; needs
//! PARLOUR_TEST_DATABASE_URL (a fresh database) and ffmpeg with libx264
//! on the PATH.

use std::net::SocketAddr;
use std::path::Path;

use parlour_server::config::Config;
use parlour_server::http::AppState;
use reqwest::Method;
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};

const STATUS: &str = "/api/v1/admin/transcoding";
const PROBE: &str = "/api/v1/admin/transcoding/probe";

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

#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    async fn req(&self, method: Method, path: &str, cookie: Option<&str>) -> (u16, Value) {
        self.send(method, path, cookie, None).await.0
    }

    async fn send(
        &self,
        method: Method,
        path: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> ((u16, Value), Option<String>) {
        let mut rb = self.http.request(method, format!("{}{path}", self.base));
        if let Some(c) = cookie {
            rb = rb.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.expect("request");
        let status = res.status().as_u16();
        let cookie = res
            .headers()
            .get("set-cookie")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').next())
            .and_then(|kv| kv.split_once('='))
            .map(|(_, v)| v.to_string());
        let text = res.text().await.unwrap_or_default();
        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
        ((status, value), cookie)
    }

    async fn login(&self, username: &str, password: &str) -> String {
        let ((status, body), cookie) = self
            .send(
                Method::POST,
                "/api/v1/auth/login",
                None,
                Some(json!({"username": username, "password": password})),
            )
            .await;
        assert_eq!(status, 200, "{body}");
        cookie.expect("session cookie")
    }

    /// Test now, as an admin; the test's result.
    async fn probe(&self, cookie: &str) -> Value {
        let (status, body) = self.req(Method::POST, PROBE, Some(cookie)).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["probing"], false, "{body}");
        body["last"].clone()
    }
}

/// A stand-in FFmpeg: `-version`, `-encoders` and `-hwaccels` answer as
/// given, each call's second argument is logged, and anything else (a
/// test encode) runs `encode`.
fn fake(path: &Path, log: &Path, encoders: &str, encode: &str) {
    let script = format!(
        "#!/bin/sh\necho \"$2\" >> '{log}'\ncase \"$2\" in\n\
         -version) echo 'ffmpeg version 7.1.6-0+deb13u1 Copyright (c) 2000-2026 the FFmpeg developers' ;;\n\
         -encoders) printf 'Encoders:\\n ------\\n{encoders}' ;;\n\
         -hwaccels) printf 'Hardware acceleration methods:\\nvaapi\\n\\n' ;;\n\
         *) {encode} ;;\nesac\n",
        log = log.display(),
    );
    std::fs::write(path, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The software row. T26: NVENC is tested first, then Quick Sync, then
/// VA-API, then software.
fn software(last: &Value) -> &Value {
    let backends = last["backends"].as_array().expect("backends");
    let kinds: Vec<&Value> = backends.iter().map(|b| &b["kind"]).collect();
    assert_eq!(
        kinds,
        [
            &json!("nvenc"),
            &json!("qsv"),
            &json!("vaapi"),
            &json!("software")
        ],
        "{last}"
    );
    assert_eq!(backends[0]["encoders"], json!(["h264_nvenc", "aac"]));
    assert_eq!(backends[1]["encoders"], json!(["h264_qsv", "aac"]));
    assert_eq!(backends[2]["encoders"], json!(["h264_vaapi", "aac"]));
    assert_eq!(backends[3]["encoders"], json!(["libx264", "aac"]));
    assert_eq!(backends[3]["device"], Value::Null, "no card for the CPU");
    &backends[3]
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg with libx264"]
async fn transcode_probe_flow() {
    let dir = std::env::temp_dir().join(format!("parlour-t1-flow-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    // The real FFmpeg from the PATH, until a fake is named.
    std::env::remove_var("PARLOUR_FFMPEG");

    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let cfg = test_config(&url);
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let state = AppState::new(pool.clone(), None, false);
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
    let client = Client {
        http: reqwest::Client::new(),
        base: format!("http://{addr}"),
    };

    // --- An admin's routes.
    for (method, path) in [(Method::GET, STATUS), (Method::POST, PROBE)] {
        let (status, _) = client.req(method, path, None).await;
        assert_eq!(status, 401, "{path} signed out");
    }
    let jordan = client.login("jordan", "admin-pass-123").await;
    let ((status, body), _) = client
        .send(Method::POST, "/api/v1/admin/invites", Some(&jordan), None)
        .await;
    assert_eq!(status, 201, "{body}");
    let ((status, body), _) = client
        .send(
            Method::POST,
            "/api/v1/invites/accept",
            None,
            Some(json!({
                "token": body["token"],
                "username": "kayla",
                "password": "kayla-pass-12345"
            })),
        )
        .await;
    assert_eq!(status, 201, "{body}");
    let kayla = client.login("kayla", "kayla-pass-12345").await;
    for (method, path) in [(Method::GET, STATUS), (Method::POST, PROBE)] {
        let (status, _) = client.req(method, path, Some(&kayla)).await;
        assert_eq!(status, 404, "{path} for a member");
    }

    // --- Nothing tested yet.
    let (status, body) = client.req(Method::GET, STATUS, Some(&jordan)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body, json!({"probing": false, "last": null}));

    // --- The real FFmpeg: software works.
    let last = client.probe(&jordan).await;
    eprintln!("the real FFmpeg's test: {last:#}");
    assert_eq!(last["reason"], "admin");
    assert!(last["at"].is_string(), "{last}");
    assert_eq!(last["ffmpeg"]["command"], "ffmpeg");
    let version = last["ffmpeg"]["version"].as_str().expect("a version");
    assert!(!version.is_empty());
    assert_eq!(last["ffmpeg"]["error"], Value::Null, "{last}");
    assert!(last["ffmpeg"]["hw_encoders"].is_array());
    assert!(last["ffmpeg"]["hwaccels"].is_array());
    let sw = software(&last);
    assert_eq!(sw["status"], "works", "{last}");
    assert_eq!(sw["error"], Value::Null);
    // T26: NVENC passes only on a host with a card; elsewhere it fails
    // with FFmpeg's reason, or is missing from a build without it.
    // Quick Sync and VA-API likewise, without a GPU.
    for card in &last["backends"].as_array().unwrap()[..3] {
        match card["status"].as_str() {
            Some("works") => assert!(card["device"].is_string(), "{card}"),
            Some("failed" | "missing") => assert!(card["error"].is_string(), "{card}"),
            other => panic!("{other:?}"),
        }
    }
    let ms = sw["elapsed_ms"].as_u64().expect("a time");
    assert!(ms > 0 && ms < 30_000, "{ms} ms");
    // The GET answers the same test.
    let (_, body) = client.req(Method::GET, STATUS, Some(&jordan)).await;
    assert_eq!(body["probing"], false);
    assert_eq!(body["last"], last);

    // --- No libx264 in the build: missing, and not tried. VA-API's
    // encoder is listed, so its test runs, on its device, and fails.
    let log = dir.join("calls.log");
    let no_x264 = dir.join("ffmpeg-no-x264");
    fake(
        &no_x264,
        &log,
        " V....D h264_vaapi  H.264/AVC (VAAPI) (codec h264)\\n A....D aac  AAC (Advanced Audio Coding)\\n",
        "exit 1",
    );
    std::env::set_var("PARLOUR_FFMPEG", &no_x264);
    let last = client.probe(&jordan).await;
    assert_eq!(last["ffmpeg"]["command"], no_x264.to_str().unwrap());
    assert_eq!(last["ffmpeg"]["version"], "7.1.6-0+deb13u1");
    assert_eq!(last["ffmpeg"]["hw_encoders"], json!(["h264_vaapi"]));
    assert_eq!(last["ffmpeg"]["hwaccels"], json!(["vaapi"]));
    let sw = software(&last);
    assert_eq!(sw["status"], "missing", "{last}");
    assert_eq!(sw["error"], "This FFmpeg build has no libx264 encoder");
    assert_eq!(last["backends"][0]["status"], "missing");
    assert_eq!(
        last["backends"][0]["error"],
        "This FFmpeg build has no h264_nvenc encoder"
    );
    assert_eq!(sw["elapsed_ms"], Value::Null);
    assert_eq!(last["backends"][1]["status"], "missing", "{last}");
    assert_eq!(last["backends"][2]["status"], "failed", "{last}");
    let calls = std::fs::read_to_string(&log).unwrap();
    assert_eq!(
        calls.lines().collect::<Vec<_>>(),
        [
            "-version",
            "-encoders",
            "-hwaccels",
            "vaapi=va:/dev/dri/renderD128",
            "-nostdin",
            "-nostdin"
        ],
        "VA-API and both tone mapper tests"
    );

    // --- A test encode that fails: the real FFmpeg, asked for a profile
    // libx264 doesn't have, and its own words come back.
    let broken = dir.join("ffmpeg-broken");
    let script = "#!/bin/sh\ncase \"$2\" in\n\
                  -version|-encoders|-hwaccels) exec ffmpeg \"$@\" ;;\n\
                  *) exec ffmpeg -hide_banner -nostdin -v error -f lavfi \
                  -i testsrc2=size=320x240:rate=24:duration=1 -c:v libx264 \
                  -profile:v nonsense -f null - ;;\nesac\n";
    std::fs::write(&broken, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&broken, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("PARLOUR_FFMPEG", &broken);
    let last = client.probe(&jordan).await;
    assert_eq!(last["ffmpeg"]["version"], version, "the real FFmpeg's");
    let sw = software(&last);
    assert_eq!(sw["status"], "failed", "{last}");
    let error = sw["error"].as_str().expect("a reason");
    assert!(
        error.starts_with("The test encode failed: ") && error.contains("nonsense"),
        "{error}"
    );
    assert_eq!(sw["elapsed_ms"], Value::Null);

    // --- No FFmpeg there at all.
    let gone = dir.join("no-such-ffmpeg");
    std::env::set_var("PARLOUR_FFMPEG", &gone);
    let last = client.probe(&jordan).await;
    let reason = last["ffmpeg"]["error"].as_str().expect("an error");
    assert!(
        reason.starts_with(&format!("{} could not be started: ", gone.display())),
        "{reason}"
    );
    assert_eq!(last["ffmpeg"]["version"], Value::Null);
    let sw = software(&last);
    assert_eq!(sw["status"], "failed");
    assert_eq!(sw["error"], reason);

    // --- While a test runs, the GET says so.
    let slow = dir.join("ffmpeg-slow");
    let slow_log = dir.join("slow.log");
    fake(
        &slow,
        &slow_log,
        " V....D libx264  libx264 H.264\\n A....D aac  AAC (Advanced Audio Coding)\\n",
        "sleep 2",
    );
    std::env::set_var("PARLOUR_FFMPEG", &slow);
    let started = Instant::now();
    let running = tokio::spawn({
        let client = client.clone();
        let jordan = jordan.clone();
        async move { client.probe(&jordan).await }
    });
    let mut seen = false;
    while started.elapsed() < Duration::from_millis(1500) {
        let (_, body) = client.req(Method::GET, STATUS, Some(&jordan)).await;
        if body["probing"] == true {
            // The last finished test is still the one shown.
            assert_eq!(body["last"]["ffmpeg"]["command"], gone.to_str().unwrap());
            seen = true;
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    assert!(seen, "the GET showed the test running");
    let last = running.await.unwrap();
    let sw = software(&last);
    assert_eq!(sw["status"], "works", "{last}");
    assert!(sw["elapsed_ms"].as_u64().unwrap() >= 2000);
    let (_, body) = client.req(Method::GET, STATUS, Some(&jordan)).await;
    assert_eq!(body["probing"], false);
    assert_eq!(body["last"], last);

    std::env::remove_var("PARLOUR_FFMPEG");
    let _ = std::fs::remove_dir_all(&dir);
}

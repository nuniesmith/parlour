//! T4 (D88): an HDR picture mapped to SDR for a player that can't show
//! HDR.
//!
//! A 13 s HEVC clip, 10-bit, in PQ (HDR10): `testsrc2`'s SDR picture
//! carried into PQ at 203 nits (BT.2408's reference white), its colour
//! marked on the frames with `setparams`, as AGENTS.md says. The player
//! reports that it decodes H.264 at 8 bits only and shows no HDR.
//!
//! - With no tone mapper passing its test, the video is refused, and
//!   the sentence says why.
//! - With zscale's, it converts. The first segment served is tagged
//!   BT.709, and a frame's mean luma is close to the SDR picture's (not
//!   washed out, as PQ read as BT.709 is, nor crushed dark).
//! - What the off-peak window made (T14) is served without FFmpeg: H.264
//!   from the CPU, and HEVC from a card (D191, a script stands in for
//!   one) to a device whose chip plays it.
//!
//! Ignored by default: needs PARLOUR_TEST_DATABASE_URL (a throwaway
//! database) and ffmpeg/ffprobe on PATH.

use std::net::SocketAddr;

use parlour_transcode::BackendKind;
use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";

/// Mean of 8-bit grey samples.
fn mean(frame: &[u8]) -> f64 {
    frame.iter().map(|&p| f64::from(p)).sum::<f64>() / frame.len() as f64
}

/// A frame at 3 s of `path` as 640x360 grey, read the way a player
/// would: by its tags.
async fn grey(path: &str) -> Vec<u8> {
    let frame = ffmpeg(&[
        "-v",
        "error",
        "-ss",
        "3",
        "-i",
        path,
        "-frames:v",
        "1",
        "-vf",
        "scale=640:360,format=gray",
        "-f",
        "rawvideo",
        "-",
    ])
    .await;
    assert_eq!(frame.len(), 640 * 360);
    frame
}

async fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let run = parlour_transcode::ffmpeg::run("ffmpeg", &args, Duration::from_secs(60))
        .await
        .expect("ffmpeg available");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    run.stdout
}

struct App {
    base: String,
    http: reqwest::Client,
    cookie: String,
}

impl App {
    async fn json(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header(COOKIE, &self.cookie);
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    /// `path`'s body once it is ready: a transcode answers 503 while it
    /// writes what is asked for.
    async fn ready(&self, path: &str) -> Vec<u8> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let resp = self
                .http
                .get(format!("{}{path}", self.base))
                .header(COOKIE, &self.cookie)
                .send()
                .await
                .expect("request");
            let status = resp.status().as_u16();
            let body = resp.bytes().await.unwrap().to_vec();
            if status == 200 {
                return body;
            }
            assert!(
                status == 503 && Instant::now() < deadline,
                "{path}: {status} {}",
                String::from_utf8_lossy(&body)
            );
            sleep(Duration::from_millis(200)).await;
        }
    }
}

/// The non-comment lines of a playlist.
fn uris(playlist: &str) -> Vec<&str> {
    playlist.lines().filter(|l| !l.starts_with('#')).collect()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn tonemap_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t4-{}", uuid::Uuid::new_v4()));
    let film = fixtures.join("media").join("Bright Film (2020)");
    let cache = fixtures.join("cache");
    std::fs::create_dir_all(&film).unwrap();
    let mkv = film.join("Bright Film (2020).mkv");
    ffmpeg(&[
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=1280x720:r=24:d=13",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=13:sample_rate=48000",
        "-vf",
        "zscale=tin=bt709:min=bt709:pin=bt709:rin=tv:t=smpte2084:m=bt2020nc:p=bt2020:r=tv:\
         npl=203,format=yuv420p10le,\
         setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc",
        "-c:v",
        "libx265",
        // About 4 Mb/s, so that every size is worth making.
        "-crf",
        "12",
        "-x265-params",
        "log-level=error",
        "-pix_fmt",
        "yuv420p10le",
        "-c:a",
        "aac",
        mkv.to_str().unwrap(),
    ])
    .await;
    // The SDR picture the clip was made from, for comparison.
    let sdr = fixtures.join("sdr.mkv");
    ffmpeg(&[
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=s=1280x720:r=24:d=5",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        sdr.to_str().unwrap(),
    ])
    .await;
    let sdr_mean = mean(&grey(sdr.to_str().unwrap()).await);
    // As a player that ignores the tags would show it: washed out.
    let raw_mean = mean(&grey(mkv.to_str().unwrap()).await);

    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let pool = parlour_db::connect(&db_url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), db_url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), ADMIN.to_string());
    vars.insert("PARLOUR_ADMIN_PASSWORD".to_string(), PASSWORD.to_string());
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    // D191: a card of which one viewer gets three encoders.
    std::env::set_var("PARLOUR_NVENC_SESSIONS", "8");
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    std::sync::Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(cache.clone(), None);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = state.clone();
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let http = reqwest::Client::new();
    let resp = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": ADMIN, "password": PASSWORD}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let cookie = resp
        .headers()
        .get(SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .expect("session cookie")
        .to_string();
    let app = App { base, http, cookie };
    use reqwest::Method;

    let (_, profiles) = app.json(Method::GET, "/api/v1/profiles", None).await;
    let profile_id = profiles[0]["id"].as_str().unwrap().to_string();
    let select = format!("/api/v1/profiles/{profile_id}/select");
    assert_eq!(
        app.json(Method::POST, &select, Some(json!({}))).await.0,
        200
    );
    let paths = json!([fixtures.join("media").to_str().unwrap()]);
    let (status, lib) = app
        .json(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": paths})),
        )
        .await;
    assert_eq!(status, 201, "{lib}");
    let library_id = lib["id"].as_str().unwrap().to_string();
    let access = format!("/api/v1/admin/libraries/{library_id}/access");
    let grant = json!({"profile_id": profile_id});
    assert_eq!(app.json(Method::POST, &access, Some(grant)).await.0, 204);
    let scan = format!("/api/v1/admin/libraries/{library_id}/scan");
    let (status, job) = app.json(Method::POST, &scan, None).await;
    assert_eq!(status, 202);
    parlour_server::catalog::spawn_background(
        pool.clone(),
        parlour_server::metadata::MetadataSettings::default(),
        parlour_catalog::EmbySettings::default(),
        None,
    );
    let job_path = format!("/api/v1/admin/jobs/{}", job["id"].as_str().unwrap());
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (_, job) = app.json(Method::GET, &job_path, None).await;
        match job["status"].as_str() {
            Some("succeeded") => break,
            Some("failed") => panic!("scan failed: {job}"),
            _ => assert!(Instant::now() < deadline, "the scan never finished"),
        }
        sleep(Duration::from_millis(300)).await;
    }
    let (_, items) = app
        .json(
            Method::GET,
            &format!("/api/v1/libraries/{library_id}/items"),
            None,
        )
        .await;
    let item = items[0]["id"].as_str().expect("the film").to_string();
    parlour_server::transcoding::probe_now(&server, "admin").await;
    assert!(server.transcoding.software_works());
    server.transcoding.fake_rate(BackendKind::Software, None);
    let caps = json!({
        "direct": [{"container": "mp4", "video": ["h264"], "audio": ["aac"]}],
        "hls": {"video": ["h264"], "audio": ["aac"]},
        "ten_bit": [],
        "hdr": []
    });
    let info_path = format!("/api/v1/items/{item}/playback-info?client=web");
    let ask = || app.json(Method::POST, &info_path, Some(json!({ "caps": caps })));

    // --- No tone mapper: refused, and why.
    server.transcoding.fake_tonemappers(&[]);
    let (status, refused) = ask().await;
    assert_eq!(status, 422, "{refused}");
    assert_eq!(
        refused["error"]["message"],
        "This file's video is HEVC (H.265) in HDR10, which the web player can't decode. \
         Converting it means mapping its HDR to SDR, and no tone mapper here passed its test \
         (Server → Streaming says why)."
    );

    // --- zscale: converted and mapped.
    server
        .transcoding
        .fake_tonemappers(&[parlour_transcode::Mapper::Zscale]);
    // T14: prepare the same ladder before the first viewer arrives.
    server
        .transcoding
        .fake_rate(BackendKind::Software, Some(500_000_000));
    let now = chrono::Utc::now();
    for _ in 0..2 {
        parlour_server::transcode::prewarm::tick(
            &server,
            now - chrono::Duration::minutes(1),
            now + chrono::Duration::minutes(2),
        )
        .await
        .unwrap();
    }
    let jobs: Vec<(String, Value)> =
        sqlx::query_as("SELECT status,result FROM jobs WHERE kind='pretranscode'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        jobs,
        vec![("succeeded".into(), json!({"completed":1,"failed":0}))]
    );
    assert!(server.transcodes.is_empty());
    // Playback must serve the prepared fragments even without FFmpeg.
    std::env::set_var("PARLOUR_FFMPEG", fixtures.join("missing-encoder"));
    let (status, mapped) = ask().await;
    assert_eq!(status, 200, "{mapped}");
    assert_eq!(mapped["action"], "Transcode");
    assert_eq!(
        mapped["video_sentence"],
        "This file's video is HEVC (H.265) in HDR10, which the web player can't decode. \
         Parlour is converting it to H.264 and mapping its HDR to SDR."
    );
    let master_url = mapped["stream_url"].as_str().unwrap();
    let dir = master_url.rsplit_once('/').unwrap().0;
    let master = String::from_utf8(app.ready(master_url).await).unwrap();
    let variant = uris(&master)[0].to_string();
    let rendition = variant.split('/').next().unwrap();
    let playlist = String::from_utf8(app.ready(&format!("{dir}/{variant}")).await).unwrap();
    let init = playlist
        .split("URI=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("an init segment");
    let first = uris(&playlist)[0];
    let mut bytes = app.ready(&format!("{dir}/{rendition}/{init}")).await;
    bytes.extend(app.ready(&format!("{dir}/{rendition}/{first}")).await);
    let served = fixtures.join("served.mp4");
    std::fs::write(&served, &bytes).unwrap();

    let probe = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=pix_fmt,color_transfer,color_primaries,color_space",
            "-of",
            "json",
        ])
        .arg(&served)
        .output()
        .expect("ffprobe available");
    let found: Value = serde_json::from_slice(&probe.stdout).unwrap();
    let stream = &found["streams"][0];
    assert_eq!(stream["pix_fmt"], "yuv420p", "{found}");
    assert_eq!(stream["color_transfer"], "bt709", "{found}");
    assert_eq!(stream["color_primaries"], "bt709", "{found}");
    assert_eq!(stream["color_space"], "bt709", "{found}");

    let mapped_mean = mean(&grey(served.to_str().unwrap()).await);
    assert!(
        (mapped_mean - sdr_mean).abs() < 15.0,
        "mapped {mapped_mean:.1}, SDR {sdr_mean:.1}"
    );
    // The unmapped reading is far off, so the check above means something.
    assert!(
        (raw_mean - sdr_mean).abs() > 15.0,
        "unmapped {raw_mean:.1}, SDR {sdr_mean:.1}"
    );

    // --- D191: a card makes the next window's copy in HEVC, at the sizes
    // a device whose chip plays it gets.
    let stopped = json!({
        "item_id": item, "file_id": mapped["file_id"],
        "transcode_id": mapped["transcode_id"], "position_ms": 0
    });
    let (status, _) = app
        .json(Method::POST, "/api/v1/playback/stopped", Some(stopped))
        .await;
    assert_eq!(status, 204);
    let card = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/card-ffmpeg.sh");
    std::env::set_var("PARLOUR_FFMPEG", card);
    server.transcoding.fake_works(BackendKind::Nvenc);
    server.transcoding.fake_hevc(BackendKind::Nvenc, true);
    let now = chrono::Utc::now();
    parlour_server::transcode::prewarm::tick(&server, now, now + chrono::Duration::minutes(2))
        .await
        .unwrap();
    std::env::set_var("PARLOUR_FFMPEG", fixtures.join("missing-encoder"));
    let mut caps = caps.clone();
    caps["hardware_hevc"] = json!(true);
    let (status, hevc) = app
        .json(Method::POST, &info_path, Some(json!({ "caps": caps })))
        .await;
    assert_eq!(status, 200, "{hevc}");
    let master_url = hevc["stream_url"].as_str().unwrap();
    let dir = master_url.rsplit_once('/').unwrap().0;
    let master = String::from_utf8(app.ready(master_url).await).unwrap();
    let sizes: Vec<_> = uris(&master)
        .into_iter()
        .filter_map(|variant| variant.split('/').next())
        .collect();
    assert_eq!(sizes, ["hevc-540p", "hevc-480p", "hevc-720p"], "{master}");
    for variant in uris(&master) {
        let rendition = variant.split('/').next().unwrap();
        let playlist = String::from_utf8(app.ready(&format!("{dir}/{variant}")).await).unwrap();
        for segment in uris(&playlist) {
            app.ready(&format!("{dir}/{rendition}/{segment}")).await;
        }
    }
    let _ = std::fs::remove_dir_all(&fixtures);
}

//! T23 (D60): devices report what they play.
//!
//! Checked, with real files made by ffmpeg and reports sent the way the
//! web player sends its own (`POST …/playback-info` with `{"caps": …}`):
//! - without a report, the plan is the table's, as before;
//! - the measured Chromium report (`web/src/lib/caps.ts` in HeadlessChrome
//!   158) converts AC-3, E-AC-3 and MP3 that the table would have sent as
//!   they are, and the converted copy really is AAC;
//! - a report that plays them gets the file, or a plain copy;
//! - a WebM plays as it is where WebM opens, served as `video/webm`;
//! - HDR10 HEVC is refused, naming HDR10, for a report with no 10-bit
//!   HEVC, and copied for one with it; the session says whether the HDR
//!   is shown as HDR;
//! - a report that doesn't read is a 400 and nothing is planned; one
//!   with no video codec, or none at all, gets the table; nothing of a
//!   report is kept for the next request.
//!
//! The ffmpeg the server runs is a script (`PARLOUR_FFMPEG`) that writes
//! down the arguments of every remux and runs the real ffmpeg.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg/ffprobe on PATH with libx264, libx265, libvpx,
//! libopus, libvorbis and libmp3lame.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use reqwest::header::{CONTENT_TYPE, COOKIE, RANGE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";

/// H.264 as the tests' films have it: a keyframe every second.
const X264: [&str; 8] = [
    "-c:v",
    "libx264",
    "-preset",
    "ultrafast",
    "-g",
    "25",
    "-pix_fmt",
    "yuv420p",
];

/// HEVC Main 10 marked as HDR10 (PQ, BT.2020), as ffprobe reads it.
/// `setparams` marks the frames themselves. FFmpeg 7.1 (the image's
/// since T25) takes the encoder's colour from the frames and ignores
/// `-color_trc` and `-color_primaries` given as output options, so the
/// file came out without them and wasn't HDR10 at all.
const X265_HDR10: [&str; 10] = [
    "-c:v",
    "libx265",
    "-preset",
    "ultrafast",
    "-pix_fmt",
    "yuv420p10le",
    "-x265-params",
    "log-level=error:keyint=25",
    "-vf",
    "setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc",
];

/// A 320×240 film of `secs` seconds, its container chosen by `name`'s
/// extension: `video` and `sound` are its ffmpeg codec arguments. The
/// sound is a mono 48 kHz tone.
fn make_film(dir: &Path, name: &str, secs: u32, video: &[&str], sound: &[&str]) {
    std::fs::create_dir_all(dir).unwrap();
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=s=320x240:r=25:d={secs}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency=440:duration={secs}:sample_rate=48000"
        ))
        .args(["-map", "0:v", "-map", "1:a"])
        .args(video)
        .args(sound)
        .arg("-shortest")
        .arg(dir.join(name))
        .status()
        .expect("ffmpeg available");
    assert!(status.success(), "ffmpeg failed for {name}");
}

/// The test's ffmpeg: see the module comment.
fn write_ffmpeg_script(path: &Path, log: &Path) {
    let script = format!(
        r#"#!/bin/sh
case "$*" in
  *playlist.m3u8*) printf '%s\n' "$*" >> '{log}' ;;
esac
exec ffmpeg "$@"
"#,
        log = log.display()
    );
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The remux runs written down for the film called `title`.
fn runs(log: &Path, title: &str) -> Vec<String> {
    std::fs::read_to_string(log)
        .map(|s| {
            s.lines()
                .filter(|l| l.contains(title))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The web player's report in HeadlessChrome 158 on Linux with no GPU,
/// as T23 measured it: no HEVC, and in MP4 under Media Source
/// Extensions no AC-3, E-AC-3, MP3 or Vorbis.
fn chromium() -> Value {
    json!({
        "direct": [
            {"container": "mp4", "video": ["h264", "vp9", "av1"],
             "audio": ["aac", "mp3", "opus", "flac"]},
            {"container": "webm", "video": ["vp8", "vp9", "av1"], "audio": ["opus", "vorbis"]}
        ],
        "hls": {"video": ["h264", "vp9", "av1"], "audio": ["aac", "opus", "flac"]},
        "ten_bit": ["h264", "vp9", "av1"],
        "hdr": []
    })
}

/// A report shaped like Safari's on a Mac with an HDR screen: HEVC at 10
/// bits, AC-3 and E-AC-3, no WebM. An example, not a measurement.
fn safari() -> Value {
    let sound = json!(["aac", "mp3", "alac", "flac", "opus", "ac3", "eac3"]);
    json!({
        "direct": [{"container": "mp4", "video": ["h264", "hevc"], "audio": sound}],
        "hls": {"video": ["h264", "hevc"], "audio": sound},
        "ten_bit": ["hevc"],
        "hdr": ["hdr10", "hlg"]
    })
}

/// `safari()` with one field replaced.
fn safari_with(field: &str, value: Value) -> Value {
    let mut report = safari();
    report[field] = value;
    report
}

struct App {
    base: String,
    http: reqwest::Client,
    cookie: String,
}

impl App {
    async fn get(&self, path: &str) -> reqwest::Response {
        self.http
            .get(format!("{}{path}", self.base))
            .header(COOKIE, &self.cookie)
            .send()
            .await
            .expect("request")
    }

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

    /// Playback-info with no report: `GET`.
    async fn info(&self, item: &str) -> (u16, Value) {
        self.json(
            reqwest::Method::GET,
            &format!("/api/v1/items/{item}/playback-info?client=web"),
            None,
        )
        .await
    }

    /// Playback-info with `caps` as the browser's report.
    async fn reported(&self, item: &str, caps: Value) -> (u16, Value) {
        self.posted(item, json!({ "caps": caps })).await
    }

    /// Playback-info's `POST` with `body` as it is.
    async fn posted(&self, item: &str, body: Value) -> (u16, Value) {
        self.json(
            reqwest::Method::POST,
            &format!("/api/v1/items/{item}/playback-info?client=web"),
            Some(body),
        )
        .await
    }

    /// Poll a remux's playlist until it is whole (`#EXT-X-ENDLIST`),
    /// within `secs`: its text. The 503s of a remux waiting for a slot or
    /// writing its first segment are waited out; any other answer fails.
    async fn until_ended(&self, url: &str, secs: u64) -> String {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let resp = self.get(url).await;
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            let code = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"]["code"].as_str().map(str::to_string));
            match (status, code.as_deref()) {
                (200, _) if text.contains("#EXT-X-ENDLIST") => return text,
                (200, _) | (503, Some("remux_queued" | "remux_running")) => {}
                _ => panic!("{url}: {status} {text}"),
            }
            assert!(
                Instant::now() < deadline,
                "the remux never ended: {status} {text}"
            );
            sleep(Duration::from_millis(250)).await;
        }
    }

    /// The streams ffprobe reads in a remux's init segment and first
    /// media segment, as served (written to `out` to be read).
    async fn probe_served(&self, url: &str, out: &Path) -> Vec<Value> {
        let mut bytes = Vec::new();
        for asset in ["init.mp4", "seg-00000.m4s"] {
            let resp = self.get(&url.replace("playlist.m3u8", asset)).await;
            assert_eq!(resp.status(), 200, "{asset}");
            bytes.extend_from_slice(&resp.bytes().await.unwrap());
        }
        std::fs::write(out, &bytes).unwrap();
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,codec_name,channels",
                "-of",
                "json",
            ])
            .arg(out)
            .output()
            .expect("ffprobe available");
        assert!(
            probe.status.success(),
            "{}",
            String::from_utf8_lossy(&probe.stderr)
        );
        let found: Value = serde_json::from_slice(&probe.stdout).unwrap();
        found["streams"].as_array().cloned().unwrap_or_default()
    }

    /// Start a session on `item`'s `file` and read it back from Now
    /// Playing: its plan is the one playback-info just made.
    async fn session_plan(&self, item: &str, file: &str) -> Value {
        let (status, started) = self
            .json(
                reqwest::Method::POST,
                "/api/v1/playback/start",
                Some(json!({"item_id": item, "file_id": file, "position_ms": 0})),
            )
            .await;
        assert_eq!(status, 200, "{started}");
        let (_, sessions) = self
            .json(reqwest::Method::GET, "/api/v1/admin/sessions", None)
            .await;
        sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["session_id"] == started["session_id"])
            .unwrap_or_else(|| panic!("the session in {sessions}"))["plan"]
            .clone()
    }
}

/// The stream of `kind` (`video`, `audio`) in what ffprobe read.
fn stream<'a>(streams: &'a [Value], kind: &str) -> &'a Value {
    streams
        .iter()
        .find(|s| s["codec_type"] == kind)
        .unwrap_or_else(|| panic!("no {kind} stream in {streams:?}"))
}

/// `(action, reason)` of a playback-info answer.
fn plan(info: &Value) -> (&str, &str) {
    (
        info["action"].as_str().unwrap_or("?"),
        info["reason"].as_str().unwrap_or("?"),
    )
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn device_report_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t23-{}", uuid::Uuid::new_v4()));
    let media = fixtures.join("media");
    let cache = fixtures.join("cache");
    let log = fixtures.join("remux-runs.log");
    let script = fixtures.join("ffmpeg.sh");
    std::fs::create_dir_all(&fixtures).unwrap();
    write_ffmpeg_script(&script, &log);
    // Set before anything else runs: the server reads it at every job.
    std::env::set_var("PARLOUR_FFMPEG", &script);

    let vp9 = [
        "-c:v",
        "libvpx-vp9",
        "-b:v",
        "300k",
        "-deadline",
        "realtime",
        "-cpu-used",
        "8",
    ];
    let vp8 = [
        "-c:v",
        "libvpx",
        "-b:v",
        "300k",
        "-deadline",
        "realtime",
        "-cpu-used",
        "8",
    ];
    for (title, ext, secs, video, sound) in [
        (
            "Theatre Sound Film",
            "mp4",
            3,
            &X264[..],
            &["-c:a", "ac3"][..],
        ),
        (
            "Silk Road Film",
            "webm",
            2,
            &vp9[..],
            &["-c:a", "libopus"][..],
        ),
        (
            "Old Silk Film",
            "webm",
            2,
            &vp8[..],
            &["-c:a", "libvorbis"][..],
        ),
        (
            "Bright Film",
            "mkv",
            2,
            &X265_HDR10[..],
            &["-c:a", "aac"][..],
        ),
        (
            "Plus Sound Film",
            "mkv",
            2,
            &X264[..],
            &["-c:a", "eac3"][..],
        ),
        (
            "Layer Three Film",
            "mkv",
            2,
            &X264[..],
            &["-c:a", "libmp3lame"][..],
        ),
    ] {
        let name = format!("{title} (2020)");
        make_film(
            &media.join(&name),
            &format!("{name}.{ext}"),
            secs,
            video,
            sound,
        );
    }

    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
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

    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    std::sync::Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(cache.clone(), None);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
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
    let app = App {
        base: base.clone(),
        http,
        cookie,
    };

    // A library of the six films, granted to the admin's profile.
    let (_, profiles) = app
        .json(reqwest::Method::GET, "/api/v1/profiles", None)
        .await;
    let profile_id = profiles[0]["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .json(
            reqwest::Method::POST,
            &format!("/api/v1/profiles/{profile_id}/select"),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 200);
    let paths = json!([media.to_str().unwrap()]);
    let (status, lib) = app
        .json(
            reqwest::Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": paths})),
        )
        .await;
    assert_eq!(status, 201, "{lib}");
    let library_id = lib["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .json(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{library_id}/access"),
            Some(json!({"profile_id": profile_id})),
        )
        .await;
    assert_eq!(status, 204);
    let (status, job) = app
        .json(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{library_id}/scan"),
            None,
        )
        .await;
    assert_eq!(status, 202);
    parlour_server::catalog::spawn_background(
        pool.clone(),
        parlour_server::metadata::MetadataSettings::default(),
        parlour_catalog::EmbySettings::default(),
        None,
    );
    let job_path = format!("/api/v1/admin/jobs/{}", job["id"].as_str().unwrap());
    let mut scanned = false;
    for _ in 0..120 {
        let (_, job) = app.json(reqwest::Method::GET, &job_path, None).await;
        match job["status"].as_str() {
            Some("succeeded") => {
                scanned = true;
                break;
            }
            Some("failed") => panic!("scan failed: {job}"),
            _ => sleep(Duration::from_millis(500)).await,
        }
    }
    assert!(scanned, "the scan finished");
    let (_, items) = app
        .json(
            reqwest::Method::GET,
            &format!("/api/v1/libraries/{library_id}/items"),
            None,
        )
        .await;
    let item = |title: &str| -> String {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == title)
            .and_then(|i| i["id"].as_str())
            .unwrap_or_else(|| panic!("{title} in {items}"))
            .to_string()
    };

    // --- AC-3 in MP4. Without a report, the table says browsers play
    // AC-3, so the file goes as it is, as before T23.
    let theatre = item("Theatre Sound Film");
    let (status, info) = app.info(&theatre).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["decided_from"], "table", "{info}");
    assert_eq!(plan(&info), ("DirectPlay", "Direct"), "{info}");
    let theatre_file = info["file_id"].as_str().unwrap().to_string();

    // Chromium's report says it doesn't decode AC-3: the video is copied
    // and the sound converted, and the copy really is AAC.
    let (status, info) = app.reported(&theatre, chromium()).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["decided_from"], "report", "{info}");
    assert_eq!(
        plan(&info),
        ("Transcode", "AudioCodecUnsupported"),
        "{info}"
    );
    let url = info["stream_url"].as_str().unwrap().to_string();
    assert!(
        url.starts_with(&format!(
            "/api/v1/stream/{theatre_file}/hls-aac/playlist.m3u8?token="
        )),
        "{url}"
    );
    app.until_ended(&url, 60).await;
    let streams = app.probe_served(&url, &fixtures.join("theatre.mp4")).await;
    assert_eq!(stream(&streams, "video")["codec_name"], "h264");
    let sound = stream(&streams, "audio");
    assert_eq!(sound["codec_name"], "aac", "{sound}");
    assert_eq!(sound["channels"], 2, "{sound}");
    let theatre_runs = runs(&log, "Theatre Sound Film");
    assert_eq!(theatre_runs.len(), 1, "{theatre_runs:?}");
    assert!(
        theatre_runs[0].contains("-c:v copy -c:a aac -ac 2"),
        "{}",
        theatre_runs[0]
    );
    let theatre_plan = app.session_plan(&theatre, &theatre_file).await;
    assert_eq!(theatre_plan["decided_from"], "report", "{theatre_plan}");
    assert_eq!(theatre_plan["audio"]["mode"], "transcode", "{theatre_plan}");

    // A report that plays AC-3 in MP4 gets the file itself.
    let (status, info) = app.reported(&theatre, safari()).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(plan(&info), ("DirectPlay", "Direct"), "{info}");
    assert!(
        info["stream_url"]
            .as_str()
            .unwrap()
            .starts_with(&format!("/api/v1/stream/{theatre_file}?token=")),
        "{info}"
    );

    // --- E-AC-3 in MKV: converted for Chromium, copied for a report that
    // decodes it.
    let plus = item("Plus Sound Film");
    let (status, info) = app.reported(&plus, chromium()).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(
        plan(&info),
        ("Transcode", "AudioCodecUnsupported"),
        "{info}"
    );
    let plus_converted = info["stream_url"].as_str().unwrap().to_string();
    assert!(plus_converted.contains("/hls-aac/"), "{plus_converted}");
    app.until_ended(&plus_converted, 60).await;
    let (status, info) = app.reported(&plus, safari()).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(plan(&info), ("Remux", "ContainerUnsupported"), "{info}");
    let plus_copied = info["stream_url"].as_str().unwrap().to_string();
    assert!(plus_copied.contains("/hls/"), "{plus_copied}");
    app.until_ended(&plus_copied, 60).await;
    let streams = app
        .probe_served(&plus_copied, &fixtures.join("plus.mp4"))
        .await;
    assert_eq!(
        stream(&streams, "audio")["codec_name"],
        "eac3",
        "the sound copied"
    );

    // --- MP3 in MKV: Chromium's MSE takes no MP3 in MP4, so the remux
    // can't copy it there, though MP3 plays from an MP4 file. A report
    // whose HLS takes MP3 gets a plain copy.
    let layer = item("Layer Three Film");
    let (status, info) = app.reported(&layer, chromium()).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(
        plan(&info),
        ("Transcode", "AudioCodecUnsupported"),
        "{info}"
    );
    app.until_ended(info["stream_url"].as_str().unwrap(), 60)
        .await;
    let mut takes_mp3 = chromium();
    takes_mp3["hls"]["audio"] = json!(["aac", "mp3"]);
    let (status, info) = app.reported(&layer, takes_mp3).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(plan(&info), ("Remux", "ContainerUnsupported"), "{info}");
    app.until_ended(info["stream_url"].as_str().unwrap(), 60)
        .await;
    let layer_runs = runs(&log, "Layer Three Film");
    assert_eq!(layer_runs.len(), 2, "{layer_runs:?}");
    assert!(layer_runs[0].contains("-c:a aac"), "{}", layer_runs[0]);
    assert!(layer_runs[1].contains("-c copy"), "{}", layer_runs[1]);

    // --- WebM plays as it is where WebM opens: VP9 with Opus, VP8 with
    // Vorbis. The file goes as `video/webm`.
    for title in ["Silk Road Film", "Old Silk Film"] {
        let (status, info) = app.reported(&item(title), chromium()).await;
        assert_eq!(status, 200, "{title}: {info}");
        assert_eq!(plan(&info), ("DirectPlay", "Direct"), "{title}: {info}");
        let url = info["stream_url"].as_str().unwrap();
        let resp = reqwest::Client::new()
            .get(format!("{base}{url}"))
            .header(RANGE, "bytes=0-1")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 206, "{title}");
        assert_eq!(
            resp.headers()[CONTENT_TYPE].to_str().unwrap(),
            "video/webm",
            "{title}"
        );
        assert!(runs(&log, title).is_empty(), "{title}: nothing remuxed");
    }
    let silk = item("Silk Road Film");
    let (_, info) = app.reported(&silk, chromium()).await;
    let silk_plan = app
        .session_plan(&silk, info["file_id"].as_str().unwrap())
        .await;
    assert_eq!(silk_plan["container"], "webm", "{silk_plan}");
    assert_eq!(silk_plan["delivery"], "file", "{silk_plan}");
    // The table's browsers open WebM too, now that it is told from MKV.
    let (_, info) = app.info(&silk).await;
    assert_eq!(info["decided_from"], "table", "{info}");
    assert_eq!(plan(&info), ("DirectPlay", "Direct"), "{info}");
    // A report with no VP8 refuses it, by name.
    let (status, refused) = app.reported(&item("Old Silk Film"), safari()).await;
    assert_eq!(status, 422, "{refused}");
    assert_eq!(refused["error"]["code"], "unplayable", "{refused}");
    let why = refused["error"]["message"].as_str().unwrap();
    assert!(
        why.starts_with("This file's video is VP8, which the web player"),
        "{why}"
    );

    // --- HDR10 HEVC. Chromium decodes no HEVC: refused, naming HDR10,
    // and nothing started.
    let bright = item("Bright Film");
    let hdr10_refusal = "This file's video is HEVC (H.265) in HDR10, which the web player \
                         can't decode. Converting it means mapping its HDR to SDR, and no \
                         tone mapper here passed its test (Server → Streaming says why).";
    let (status, refused) = app.reported(&bright, chromium()).await;
    assert_eq!(status, 422, "{refused}");
    assert_eq!(refused["error"]["code"], "unplayable", "{refused}");
    assert_eq!(refused["error"]["message"], hdr10_refusal, "{refused}");
    // A report that decodes HEVC only at 8 bits: refused too, as HDR10 is
    // 10-bit. Since T29 the message names the depth.
    let (status, refused) = app
        .reported(&bright, safari_with("ten_bit", json!([])))
        .await;
    assert_eq!(status, 422, "{refused}");
    assert_eq!(
        refused["error"]["message"],
        "This file's video is 10-bit HEVC (H.265) in HDR10, which the web player decodes \
         only at 8 bits. Converting it means mapping its HDR to SDR, and no tone mapper \
         here passed its test (Server → Streaming says why).",
        "{refused}"
    );
    assert!(runs(&log, "Bright Film").is_empty(), "nothing started");
    // One with 10-bit HEVC gets a plain copy, tagged `hvc1`, and the
    // session says the HDR is shown as HDR.
    let (status, info) = app.reported(&bright, safari()).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(plan(&info), ("Remux", "ContainerUnsupported"), "{info}");
    let bright_file = info["file_id"].as_str().unwrap().to_string();
    let bright_url = info["stream_url"].as_str().unwrap().to_string();
    assert!(bright_url.contains("/hls/"), "{bright_url}");
    app.until_ended(&bright_url, 60).await;
    let bright_runs = runs(&log, "Bright Film");
    assert_eq!(bright_runs.len(), 1, "{bright_runs:?}");
    assert!(bright_runs[0].contains("-tag:v hvc1"), "{}", bright_runs[0]);
    let shown = app.session_plan(&bright, &bright_file).await;
    assert_eq!(shown["video"]["hdr_format"], "HDR10", "{shown}");
    assert_eq!(shown["video"]["hdr_shown"], true, "{shown}");
    assert_eq!(shown["decided_from"], "report", "{shown}");
    // The same browser on an SDR screen: shown as SDR.
    let (status, _) = app.reported(&bright, safari_with("hdr", json!([]))).await;
    assert_eq!(status, 200);
    let sdr = app.session_plan(&bright, &bright_file).await;
    assert_eq!(sdr["video"]["hdr_shown"], false, "{sdr}");
    // Without a report, the table decodes everything at 10 bits, as
    // before, and says nothing about the screen.
    let (status, info) = app.info(&bright).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(plan(&info), ("Remux", "ContainerUnsupported"), "{info}");
    let table = app.session_plan(&bright, &bright_file).await;
    assert_eq!(table["decided_from"], "table", "{table}");
    assert_eq!(table["video"]["hdr_shown"], Value::Null, "{table}");

    // --- Reports that don't read are refused, and nothing is planned.
    let before = std::fs::read_to_string(&log).unwrap_or_default();
    let (status, bad) = app
        .reported(
            &plus,
            safari_with("hls", json!({"video": ["h264\"; x"], "audio": []})),
        )
        .await;
    assert_eq!(status, 400, "{bad}");
    assert!(
        bad["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("capability report: "),
        "{bad}"
    );
    let path = format!("{base}/api/v1/items/{plus}/playback-info?client=web");
    let resp = app
        .http
        .post(&path)
        .header(COOKIE, &app.cookie)
        .header(CONTENT_TYPE, "application/json")
        .body("{\"caps\": ")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400, "not JSON");
    let (status, _) = app.posted(&plus, json!({"caps": {"hls": ["h264"]}})).await;
    assert_eq!(status, 422, "JSON of the wrong shape");
    let huge = json!({"caps": {"hdr": vec!["x".repeat(30); 600]}});
    let resp = app
        .http
        .post(&path)
        .header(COOKIE, &app.cookie)
        .json(&huge)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 413, "a report larger than any real one");
    let resp = reqwest::Client::new()
        .post(&path)
        .json(&json!({"caps": chromium()}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401, "no session");
    assert_eq!(
        std::fs::read_to_string(&log).unwrap_or_default(),
        before,
        "nothing started"
    );

    // A report that names no video codec, or no report, gets the table.
    for body in [
        json!({"caps": {}}),
        json!({"caps": {"hls": {"audio": ["aac"]}}}),
        json!({}),
    ] {
        let (status, info) = app.posted(&theatre, body.clone()).await;
        assert_eq!(status, 200, "{body}: {info}");
        assert_eq!(info["decided_from"], "table", "{body}: {info}");
        assert_eq!(plan(&info), ("DirectPlay", "Direct"), "{body}: {info}");
    }

    // Nothing of a report is kept: a GET after it is the table's again.
    let (_, info) = app.reported(&theatre, chromium()).await;
    assert_eq!(info["decided_from"], "report", "{info}");
    let (_, info) = app.info(&theatre).await;
    assert_eq!(info["decided_from"], "table", "{info}");
    assert_eq!(plan(&info), ("DirectPlay", "Direct"), "{info}");

    let _ = std::fs::remove_dir_all(&fixtures);
}

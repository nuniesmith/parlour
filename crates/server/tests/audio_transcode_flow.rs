//! T22: the audio-only transcode (STREAMING.md S-2).
//!
//! Checked, with real files made by ffmpeg:
//! - a video whose sound the browser can't decode (DTS 5.1, TrueHD 5.1)
//!   is planned as a Transcode for `AudioCodecUnsupported` and served at
//!   `…/hls-aac/`: the video copied, the sound converted to stereo AAC
//!   at 48 kHz, as ffprobe reads it back out of the served segments;
//! - the session records each stream's mode: the video copied, the
//!   sound transcoded;
//! - a client that decodes the sound (`?client=androidtv`) gets the file
//!   as it is;
//! - T3: MPEG-2 plays at two aligned rungs after the encoder passes;
//!   stopped ends the session, and a third run waits for a slot;
//! - T13: the converted ladder stays in the cache: played again, it is
//!   served from there, FFmpeg starts only at the first missing segment,
//!   two viewers of one segment share one run, and a segment answers a
//!   `Range` request with 206;
//! - T12: a run stops once past the window ahead of what its viewer
//!   asked for, and starts again at the first missing segment once the
//!   viewer comes within the window's few (both shortened here);
//! - R25-15: a film whose picture and sound end on different sides of a
//!   segment's edge has its last segment for both, also from a run that
//!   starts there;
//! - T27: with NVENC counted as passing (this host has no card, so its
//!   FFmpeg fails at once), the session moves to the CPU's ladder at the
//!   same segment, under the same address, and Now Playing says why;
//! - D191: a card that works (the script stands in for one) makes five
//!   sizes, all in HEVC for a device whose chip plays it, and three for
//!   a second viewer meanwhile. A third run waits for the card's encoders
//!   as one does for the CPU's slots;
//! - T11: over the CPU's measured budget a session gets only the rungs
//!   that fit, and says so; with none left it is refused with 503;
//! - T6: with an upload total of 12 Mb/s, one remote viewer gets both
//!   rungs; a second (whose forwarded chain can't be read, R4) halves
//!   the share, and both masters list only 540p; a LAN viewer isn't
//!   charged and gets both; when the second stops, the first gets both
//!   again;
//! - a file that only its container keeps out is still a plain copy at
//!   `…/hls/`, its sound untouched;
//! - one file's two remuxes are kept apart, each in its own folder and
//!   indexed under its own key, and making one doesn't remake the other;
//! - `…/hls-aac/` asks for the same access as `…/hls/`;
//! - T2 (review M1): a film whose dub comes first plays the file's
//!   default track until the profile names a language, then the track in
//!   that language: the remux maps it, its address and stamp name it,
//!   and a place the file doesn't have is a 404;
//! - D121: a track the viewer asks for (`?audio=`) wins over that, and
//!   each track's remux is kept apart, so making one leaves the other.
//!
//! The ffmpeg the server runs is a script (`PARLOUR_FFMPEG`) that writes
//! down the arguments of every remux and runs the real ffmpeg.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg/ffprobe on PATH, with ffmpeg's own DTS and
//! TrueHD encoders (default builds include them; both are marked
//! experimental, hence `-strict -2`).

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";
const CARD: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/card-ffmpeg.sh");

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

/// A 320×240 MKV of `secs` seconds: `video` and `sound` are its ffmpeg
/// codec arguments. The sound is a 48 kHz tone, in 5.1 when `surround`
/// (otherwise mono).
fn make_mkv(dir: &Path, name: &str, secs: u32, video: &[&str], sound: &[&str], surround: bool) {
    std::fs::create_dir_all(dir).unwrap();
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=s=320x240:r=25:d={secs}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency=440:duration={secs}:sample_rate=48000"
        ));
    if surround {
        cmd.args([
            "-filter_complex",
            "[1:a]pan=5.1|FL=c0|FR=c0|FC=c0|LFE=c0|BL=c0|BR=c0[a]",
            "-map",
            "0:v",
            "-map",
            "[a]",
        ]);
    } else {
        cmd.args(["-map", "0:v", "-map", "1:a"]);
    }
    let status = cmd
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
  *ffmpeg.m3u8*)
    printf '%s\n' "$*" >> '{log}'
    if [ -f '{log}.slow' ]; then
      # Publish one complete set every seven seconds, then keep
      # reporting progress without publishing anything on the last rung.
      case "$*" in
        *'-start_number 0 '*) n=0; folders='540p 1080p audio' ;;
        *'-start_number 4 '*) n=4; folders='540p audio' ;;
        *) exec sleep 20 ;;
      esac
      for f in $folders; do touch "$f/init.mp4"; done
      i=0
      while [ "$i" -lt 45 ]; do
        printf 'out_time_us=%s000000\nspeed=0.9x\nprogress=continue\n' "$i"
        if [ "$i" -le 21 ] && [ $((i % 7)) -eq 0 ]; then
          for f in $folders; do touch "$f/$(printf 'seg-%05d.m4s' "$n")"; done
          n=$((n+1))
        fi
        sleep 1
        i=$((i+1))
      done
      exit 1
    fi
    if [ -f '{log}.hold' ]; then exec sleep 45; fi
    if [ -f '{log}.card' ]; then exec '{CARD}' "$@"; fi ;;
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

    async fn info(&self, item: &str, client: &str) -> (u16, Value) {
        self.json(
            reqwest::Method::GET,
            &format!("/api/v1/items/{item}/playback-info?client={client}"),
            None,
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
                "stream=codec_type,codec_name,channels,sample_rate",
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
}

/// The stream of `kind` (`video`, `audio`) in what ffprobe read.
fn stream<'a>(streams: &'a [Value], kind: &str) -> &'a Value {
    streams
        .iter()
        .find(|s| s["codec_type"] == kind)
        .unwrap_or_else(|| panic!("no {kind} stream in {streams:?}"))
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn audio_transcode_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t22-{}", uuid::Uuid::new_v4()));
    let media = fixtures.join("media");
    let cache = fixtures.join("cache");
    let log = fixtures.join("remux-runs.log");
    let script = fixtures.join("ffmpeg.sh");
    std::fs::create_dir_all(&fixtures).unwrap();
    write_ffmpeg_script(&script, &log);
    // Set before anything else runs: the server reads it at every job.
    std::env::set_var("PARLOUR_FFMPEG", &script);

    let dts = ["-c:a", "dca", "-strict", "-2"];
    let truehd = ["-c:a", "truehd", "-strict", "-2"];
    let aac = ["-c:a", "aac"];
    let movie = media.join("Mpeg Two Movie (2020)");
    std::fs::create_dir_all(&movie).unwrap();
    let mut args: Vec<String> = "-v error -f lavfi -i testsrc2=s=1920x1080:r=30:d=60 \
        -f lavfi -i sine=frequency=440:duration=60:sample_rate=48000 \
        -c:v mpeg2video -q:v 4 -g 15 -c:a pcm_s16le"
        .split_whitespace()
        .map(String::from)
        .collect();
    args.push(
        movie
            .join("Mpeg Two Movie (2020).mkv")
            .display()
            .to_string(),
    );
    let made = parlour_transcode::ffmpeg::run("ffmpeg", &args, Duration::from_secs(90))
        .await
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    for (title, secs, video, sound, surround) in [
        ("Surround Film", 8, &X264[..], &dts[..], true),
        ("Lossless Film", 4, &X264[..], &truehd[..], true),
        ("Plain Movie", 3, &X264[..], &aac[..], false),
    ] {
        let name = format!("{title} (2020)");
        make_mkv(
            &media.join(&name),
            &format!("{name}.mkv"),
            secs,
            video,
            sound,
            surround,
        );
    }
    // R25-15: the picture and the sound end around the edge at 12 s.
    for (title, picture, sound) in [
        ("Short Sound", "12.4", "11.8"),
        ("Short Picture", "11.8", "12.4"),
    ] {
        let dir = media.join(format!("{title} (2020)"));
        std::fs::create_dir_all(&dir).unwrap();
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=s=640x360:r=25:d={picture}"))
            .args(["-f", "lavfi", "-i"])
            .arg(format!("sine=duration={sound}:sample_rate=48000"))
            .args(["-c:v", "mpeg2video", "-c:a", "pcm_s16le"])
            .arg(dir.join(format!("{title} (2020).mkv")))
            .status()
            .expect("ffmpeg available");
        assert!(made.success(), "ffmpeg failed for {title}");
    }
    // T2: a German dub first (mono, the file's default), then the
    // English original (stereo), so the served sound tells them apart.
    let dub = media.join("Dub Film (2020)");
    std::fs::create_dir_all(&dub).unwrap();
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x240:r=25:d=3")
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3:sample_rate=48000",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:duration=3:sample_rate=48000",
        ])
        .args(["-map", "0:v", "-map", "1:a", "-map", "2:a"])
        .args(X264)
        .args(["-c:a", "aac", "-ac:a:0", "1", "-ac:a:1", "2"])
        .args([
            "-metadata:s:a:0",
            "language=deu",
            "-metadata:s:a:1",
            "language=eng",
        ])
        .args([
            "-disposition:a:0",
            "default",
            "-disposition:a:1",
            "0",
            "-shortest",
        ])
        .arg(dub.join("Dub Film (2020).mkv"))
        .status()
        .expect("ffmpeg available");
    assert!(status.success(), "ffmpeg failed for the dub film");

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
    // T6: this host is the proxy, so a test can say where a viewer is
    // with X-Forwarded-For; without it, a request is from the LAN.
    state.trusted_proxies = std::sync::Arc::new(
        parlour_server::client_addr::TrustedProxies::parse("127.0.0.1").unwrap(),
    );
    std::sync::Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(cache.clone(), None);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let probe_state = state.clone();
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

    // A library of the films, granted to the admin's profile.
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

    // --- DTS 5.1 in MKV, for the browser: the video copied and the
    // sound converted to stereo AAC, at its own address.
    let dts_item = item("Surround Film");
    let (status, info) = app.info(&dts_item, "web").await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["action"], "Transcode", "{info}");
    assert_eq!(info["reason"], "AudioCodecUnsupported", "{info}");
    assert_eq!(info["stream_kind"], "hls", "{info}");
    assert_eq!(info["warnings"], json!([]), "{info}");
    let dts_file = info["file_id"].as_str().unwrap().to_string();
    let dts_url = info["stream_url"].as_str().unwrap().to_string();
    assert!(
        dts_url.starts_with(&format!(
            "/api/v1/stream/{dts_file}/hls-aac/playlist.m3u8?token="
        )),
        "{dts_url}"
    );
    let whole = app.until_ended(&dts_url, 60).await;
    assert!(whole.contains("#EXT-X-START:TIME-OFFSET=0"), "{whole}");
    assert!(whole.matches("#EXTINF:").count() >= 2, "{whole}");
    let dts_runs = runs(&log, "Surround Film");
    assert_eq!(dts_runs.len(), 1, "{dts_runs:?}");
    assert!(
        dts_runs[0].contains("-map 0:v:0 -map 0:a:0? -c:v copy -c:a aac -ac 2 -ar 48000 -b:a 192k"),
        "{}",
        dts_runs[0]
    );
    assert!(!dts_runs[0].contains("-c copy"), "{}", dts_runs[0]);
    assert!(
        cache.join("remux-aac").join(&dts_file).is_dir(),
        "its own folder"
    );
    assert!(
        !cache.join("remux").join(&dts_file).exists(),
        "no plain copy was made"
    );
    let streams = app
        .probe_served(&dts_url, &fixtures.join("dts-served.mp4"))
        .await;
    assert_eq!(stream(&streams, "video")["codec_name"], "h264");
    let sound = stream(&streams, "audio");
    assert_eq!(sound["codec_name"], "aac", "{sound}");
    assert_eq!(sound["channels"], 2, "the 5.1 mixed down: {sound}");
    assert_eq!(sound["sample_rate"], "48000", "{sound}");

    // The session it starts records each stream's mode.
    let (status, started) = app
        .json(
            reqwest::Method::POST,
            "/api/v1/playback/start",
            Some(json!({"item_id": dts_item, "file_id": dts_file, "position_ms": 0})),
        )
        .await;
    assert_eq!(status, 200, "{started}");
    let (_, sessions) = app
        .json(reqwest::Method::GET, "/api/v1/admin/sessions", None)
        .await;
    let s = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["session_id"] == started["session_id"])
        .unwrap_or_else(|| panic!("the session in {sessions}"));
    assert_eq!(s["plan"]["action"], "Transcode", "{s}");
    assert_eq!(s["plan"]["reason"], "AudioCodecUnsupported", "{s}");
    assert_eq!(s["plan"]["delivery"], "hls", "{s}");
    assert_eq!(s["plan"]["video"]["codec"], "h264", "{s}");
    assert_eq!(s["plan"]["video"]["mode"], "copy", "{s}");
    assert_eq!(s["plan"]["audio"]["codec"], "dts", "{s}");
    assert_eq!(s["plan"]["audio"]["channels"], 6, "{s}");
    assert_eq!(s["plan"]["audio"]["mode"], "transcode", "{s}");

    // An app that decodes DTS and opens MKV gets the file as it is.
    let (status, tv) = app.info(&dts_item, "androidtv").await;
    assert_eq!(status, 200, "{tv}");
    assert_eq!(tv["action"], "DirectPlay", "{tv}");
    assert!(
        tv["stream_url"]
            .as_str()
            .unwrap()
            .starts_with(&format!("/api/v1/stream/{dts_file}?token=")),
        "{tv}"
    );

    // --- TrueHD 5.1: the same conversion.
    let (status, info) = app.info(&item("Lossless Film"), "web").await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(
        (info["action"].as_str(), info["reason"].as_str()),
        (Some("Transcode"), Some("AudioCodecUnsupported")),
        "{info}"
    );
    let truehd_url = info["stream_url"].as_str().unwrap().to_string();
    assert!(
        truehd_url.contains("/hls-aac/playlist.m3u8?token="),
        "{info}"
    );
    app.until_ended(&truehd_url, 60).await;
    let streams = app
        .probe_served(&truehd_url, &fixtures.join("truehd-served.mp4"))
        .await;
    assert_eq!(stream(&streams, "video")["codec_name"], "h264");
    let sound = stream(&streams, "audio");
    assert_eq!(
        (
            &sound["codec_name"],
            &sound["channels"],
            &sound["sample_rate"]
        ),
        (&json!("aac"), &json!(2), &json!("48000")),
        "{sound}"
    );

    // Before T1's test encode has passed, the refusal says so.
    let mpeg_item = item("Mpeg Two Movie");
    let (status, body) = app.info(&mpeg_item, "web").await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(
        body["error"]["message"],
        "This file's video is MPEG-2, which the web player can't decode. Parlour can't \
         convert it: the server's test encode hasn't passed (Server → Streaming says why).",
    );
    let test = parlour_server::transcoding::probe_now(&probe_state, "admin").await;
    assert!(probe_state.transcoding.software_works(), "{test:?}");
    // T11's budget is this runner's CPU speed: unlimited until the T11
    // case below sets one, so a slow runner can't cut these ladders.
    probe_state
        .transcoding
        .fake_rate(parlour_transcode::BackendKind::Software, None);
    for title in ["Short Sound", "Short Picture"] {
        to_the_end(&app, &item(title), &cache).await;
    }
    let (status, body) = app.info(&mpeg_item, "web").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["video_sentence"],
        "This file's video is MPEG-2, which the web player can't decode. \
         Parlour is converting it to H.264.",
    );
    video_sessions(&app, &body, &cache, &log, &pool).await;
    assert!(probe_state.transcodes.is_empty());
    // A full disk refuses the job before the stand-in can start. A
    // fresh plan retries, this time hitting the stall watchdog.
    probe_state
        .playback
        .cache
        .fake_disk(Some((0, 100_000_000_000)));
    let (_, full) = app.info(&mpeg_item, "web").await;
    wait_failure(&app, &full, 507).await;
    probe_state.playback.cache.fake_disk(None);
    probe_state
        .transcodes
        .set_timings(Duration::from_secs(60), Duration::from_millis(300));
    let (_, stalled) = app.info(&mpeg_item, "web").await;
    wait_failure(&app, &stalled, 500).await;
    probe_state
        .transcodes
        .set_timings(Duration::ZERO, Duration::from_secs(60));
    assert_eq!(
        app.get(stalled["stream_url"].as_str().unwrap())
            .await
            .status(),
        404
    );
    assert!(probe_state.transcodes.is_empty());
    // T12: a window of 2 ahead, restarted within 2, on an empty ladder.
    let (mpeg_id,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM media_files WHERE path LIKE '%Mpeg Two Movie%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let _ = std::fs::remove_dir_all(cache.join("hls").join(mpeg_id.to_string()));
    let _ = std::fs::remove_file(log.with_extension("log.hold"));
    probe_state.transcodes.set_timings(
        parlour_server::transcode::IDLE,
        parlour_server::transcode::STALL,
    );
    let slow = log.with_extension("log.slow");
    std::fs::write(&slow, b"").unwrap();
    slow_run(&app, &mpeg_item, &log).await;
    std::fs::remove_file(slow).unwrap();
    std::fs::remove_dir_all(cache.join("hls").join(mpeg_id.to_string())).unwrap();
    probe_state.transcodes.set_window(2, 2);
    let before = runs(&log, "Mpeg Two Movie").len();
    let (_, windowed) = app.info(&mpeg_item, "web").await;
    let url = windowed["stream_url"].as_str().unwrap();
    let root = url.rsplit_once('/').unwrap().0;
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.get(url).await.status() != 200 {
        assert!(Instant::now() < deadline);
        sleep(Duration::from_millis(100)).await;
    }
    let get = |n: u32| {
        let url = format!("{root}/540p/seg-{n:05}.m4s");
        let app = &app;
        async move { app.get(&url).await }
    };
    assert_eq!(get(0).await.status(), 200);
    let ladder = std::fs::read_dir(cache.join("hls").join(mpeg_id.to_string()))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let made = || {
        (0..10)
            .filter(|n| ladder.join("540p").join(format!("seg-{n:05}.m4s")).exists())
            .count()
    };
    // Stopped at the window's edge, not run to the end: 3 made (0, 1, 2),
    // and maybe the one it was writing.
    sleep(Duration::from_secs(5)).await;
    let first = made();
    assert!((3..=4).contains(&first), "{first} segments made");
    sleep(Duration::from_secs(2)).await;
    assert_eq!(made(), first, "the run stopped");
    assert_eq!(runs(&log, "Mpeg Two Movie").len(), before + 1);
    // Asked for the last made: with it, fewer than 2 made from there,
    // so a run starts at the first missing, before the player needs it.
    assert_eq!(get(first as u32 - 1).await.status(), 200);
    wait_runs(&log, before + 2).await;
    let restarted = runs(&log, "Mpeg Two Movie");
    assert!(
        restarted[before + 1].contains(&format!("-start_number {first} ")),
        "{restarted:#?}"
    );
    probe_state.transcodes.set_window(
        parlour_server::transcode::AHEAD_WINDOW,
        parlour_server::transcode::RESUME_WITHIN,
    );
    // T27: NVENC counted as passing on this host, which has no card. Its
    // FFmpeg fails before a segment, and the session goes on from the
    // CPU's ladder under the same address; Now Playing says why. D191:
    // that ladder is the CPU's own, not the card's five sizes in HEVC.
    use parlour_transcode::BackendKind;
    probe_state.transcoding.fake_works(BackendKind::Nvenc);
    probe_state.transcoding.fake_hevc(BackendKind::Nvenc, true);
    assert_eq!(
        probe_state.transcoding.preferred(),
        Some(BackendKind::Nvenc)
    );
    let nvenc_runs = || {
        runs(&log, "Mpeg Two Movie")
            .iter()
            .filter(|r| r.contains("hevc_nvenc") && r.contains("name:hevc-1080p"))
            .count()
    };
    let carded = info_with_chip(&app, &mpeg_item, true).await;
    let url = carded["stream_url"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let r = app.get(url).await;
        if r.status() == 200 {
            break;
        }
        assert!(
            r.status() == 503 && Instant::now() < deadline,
            "{}",
            r.text().await.unwrap()
        );
        sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(nvenc_runs(), 1, "the card was tried first");
    assert_eq!(listed(&app, url).await, ["540p", "1080p"]);
    let root = url.rsplit_once('/').unwrap().0;
    assert_eq!(
        app.get(&format!("{root}/540p/init.mp4")).await.status(),
        200
    );
    assert_eq!(
        app.get(&format!("{root}/540p/seg-00000.m4s"))
            .await
            .status(),
        200
    );
    let (status, started) = app
        .json(
            reqwest::Method::POST,
            "/api/v1/playback/start",
            Some(json!({
                "item_id": carded["item_id"], "file_id": carded["file_id"],
                "transcode_id": carded["transcode_id"], "position_ms": 0
            })),
        )
        .await;
    assert_eq!(status, 200, "{started}");
    let (_, sessions) = app
        .json(reqwest::Method::GET, "/api/v1/admin/sessions", None)
        .await;
    let s = sessions
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["session_id"] == started["session_id"])
        .unwrap_or_else(|| panic!("the session in {sessions}"));
    assert_eq!(s["transcode"]["backend"], "software", "{s}");
    let why = s["transcode"]["fallback"].as_str().unwrap_or_default();
    assert!(
        why.starts_with("nvenc failed before its first segment: "),
        "{s}"
    );
    // One failed session is not three: the card is still tried.
    assert_eq!(
        probe_state.transcoding.preferred(),
        Some(BackendKind::Nvenc)
    );
    every_size(&app, &probe_state, &mpeg_item, &log, &pool).await;
    parlour_server::transcoding::probe_now(&probe_state, "admin").await;
    assert_eq!(
        probe_state.transcoding.preferred(),
        Some(BackendKind::Software)
    );
    // T11: the test timed the CPU. Measured at 20 Mpx/s, 80% of it holds
    // the 540p rung (about 13 Mpx/s) but not the 1080p one too.
    assert!(
        probe_state
            .transcoding
            .budget(BackendKind::Software)
            .is_some(),
        "the timed encode measured the CPU"
    );
    probe_state
        .transcoding
        .fake_rate(BackendKind::Software, Some(20_000_000));
    let (status, fewer) = app.info(&mpeg_item, "web").await;
    assert_eq!(status, 200, "{fewer}");
    assert!(
        fewer["video_sentence"]
            .as_str()
            .unwrap()
            .ends_with("so this one is sent at fewer sizes than usual."),
        "{fewer}"
    );
    let url = fewer["stream_url"].as_str().unwrap();
    assert_eq!(listed(&app, url).await, ["540p"]);
    // Nothing fits: told plainly, and nothing is started.
    probe_state
        .transcoding
        .fake_rate(BackendKind::Software, Some(1));
    let (status, full) = app.info(&mpeg_item, "web").await;
    assert_eq!(status, 503, "{full}");
    assert_eq!(full["error"]["code"], "unavailable", "{full}");
    probe_state
        .transcoding
        .fake_rate(BackendKind::Software, None);
    uplink_shares(&app, &mpeg_item).await;
    let (_, done) = app.info(&mpeg_item, "web").await;
    stop(&app, &done).await;
    let (mpeg_file,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM media_files WHERE path LIKE '%Mpeg Two Movie%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    sleep(Duration::from_millis(500)).await;
    for folder in ["remux", "remux-aac"] {
        assert!(
            !cache.join(folder).join(mpeg_file.to_string()).exists(),
            "{folder}: a remux was started for a video the browser can't decode"
        );
    }
    // An app that decodes MPEG-2 plays it.
    let (status, tv) = app.info(&mpeg_item, "androidtv").await;
    assert_eq!(status, 200, "{tv}");
    assert_eq!(tv["action"], "DirectPlay", "{tv}");

    // --- H.264 and AAC in MKV: only the container is in the way, so it
    // is T20's plain copy, its mono sound untouched.
    let (status, info) = app.info(&item("Plain Movie"), "web").await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(
        (info["action"].as_str(), info["reason"].as_str()),
        (Some("Remux"), Some("ContainerUnsupported")),
        "{info}"
    );
    let plain_file = info["file_id"].as_str().unwrap().to_string();
    let plain_url = info["stream_url"].as_str().unwrap().to_string();
    assert!(
        plain_url.starts_with(&format!(
            "/api/v1/stream/{plain_file}/hls/playlist.m3u8?token="
        )),
        "{plain_url}"
    );
    app.until_ended(&plain_url, 60).await;
    let plain_runs = runs(&log, "Plain Movie");
    assert_eq!(plain_runs.len(), 1, "{plain_runs:?}");
    assert!(
        plain_runs[0].contains("-map 0:v:0 -map 0:a:0? -c copy"),
        "{}",
        plain_runs[0]
    );
    assert!(!plain_runs[0].contains("-c:a aac"), "{}", plain_runs[0]);
    let streams = app
        .probe_served(&plain_url, &fixtures.join("plain-served.mp4"))
        .await;
    let sound = stream(&streams, "audio");
    assert_eq!(
        (&sound["codec_name"], &sound["channels"]),
        (&json!("aac"), &json!(1)),
        "{sound}"
    );

    // --- One file, both remuxes: a plain copy of the DTS film (asked
    // for at its address, as a client might) goes in its own folder, and
    // the converted one is kept, served, and not made again.
    let copy_url = dts_url.replace("/hls-aac/", "/hls/");
    app.until_ended(&copy_url, 60).await;
    let dts_runs = runs(&log, "Surround Film");
    assert_eq!(dts_runs.len(), 2, "{dts_runs:?}");
    assert!(dts_runs[1].contains("-c copy"), "{}", dts_runs[1]);
    for folder in ["remux", "remux-aac"] {
        assert!(
            cache
                .join(folder)
                .join(&dts_file)
                .join("playlist.m3u8")
                .is_file(),
            "{folder}"
        );
    }
    let again = app.until_ended(&dts_url, 10).await;
    assert_eq!(again, whole, "the converted copy is the one made first");
    assert_eq!(runs(&log, "Surround Film").len(), 2, "not made again");
    // Each is indexed under its own key, as a remux (T21).
    let dts_uuid: uuid::Uuid = dts_file.parse().unwrap();
    let mut want = vec![
        (format!("remux/{dts_file}"), "remux".to_string()),
        (format!("remux-aac/{dts_file}"), "remux".to_string()),
    ];
    want.sort();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut rows: Vec<(String, String)> =
            sqlx::query_as("SELECT path, kind FROM cache_entries WHERE owner_id = $1")
                .bind(dts_uuid)
                .fetch_all(&pool)
                .await
                .unwrap();
        rows.sort();
        if rows == want {
            break;
        }
        assert!(Instant::now() < deadline, "{rows:?}");
        sleep(Duration::from_millis(200)).await;
    }

    // --- `…/hls-aac/` asks for the same access as `…/hls/`: no cookie
    // and no token, or another file's token, is turned away.
    let anon = reqwest::Client::new();
    let bare = format!("{base}/api/v1/stream/{dts_file}/hls-aac/playlist.m3u8");
    let resp = anon.get(&bare).send().await.unwrap();
    assert_eq!(resp.status(), 401);
    let other_token = plain_url.split("token=").nth(1).unwrap();
    let resp = anon
        .get(format!("{bare}?token={other_token}"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401, "another file's token");
    let resp = anon
        .get(format!(
            "{base}{}",
            dts_url.replace("playlist.m3u8", "seg-00000.m4s")
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200, "its own token, with no cookie");

    // --- T2 (review M1): the dub film. With no language set, the
    // file's default (the German dub, first) plays, and the address names
    // no track.
    let dub_item = item("Dub Film");
    let (status, info) = app.info(&dub_item, "web").await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["action"], "Remux", "{info}");
    assert_eq!(info["audio_stream_index"], 1, "{info}");
    let first_url = info["stream_url"].as_str().unwrap().to_string();
    assert!(!first_url.contains("audio="), "{first_url}");
    app.until_ended(&first_url, 60).await;
    let streams = app
        .probe_served(&first_url, &fixtures.join("dub-first.mp4"))
        .await;
    assert_eq!(stream(&streams, "audio")["channels"], 1, "{streams:?}");
    // The profile asks for English: the second track, by name.
    let (status, body) = app
        .json(
            reqwest::Method::PATCH,
            &format!("/api/v1/profiles/{profile_id}"),
            Some(json!({"audio_lang": "eng"})),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let (status, info) = app.info(&dub_item, "web").await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["audio_stream_index"], 2, "{info}");
    let eng_url = info["stream_url"].as_str().unwrap().to_string();
    assert!(eng_url.ends_with("&audio=1"), "{eng_url}");
    app.until_ended(&eng_url, 60).await;
    let dub_runs = runs(&log, "Dub Film");
    assert_eq!(dub_runs.len(), 2, "{dub_runs:?}");
    assert!(dub_runs[0].contains("-map 0:a:0?"), "{}", dub_runs[0]);
    assert!(dub_runs[1].contains("-map 0:a:1 "), "{}", dub_runs[1]);
    let streams = app
        .probe_served(&eng_url, &fixtures.join("dub-eng.mp4"))
        .await;
    assert_eq!(stream(&streams, "audio")["channels"], 2, "{streams:?}");
    let dub_file = info["file_id"].as_str().unwrap();
    let folder = |name: String| cache.join("remux").join(name).join(".ready");
    let ready = std::fs::read_to_string(folder(format!("{dub_file}-a1"))).unwrap();
    assert!(ready.ends_with(":a1"), "{ready}");
    // D121: each track has its own copy, so the first is still served
    // whole, and its own segments carry it.
    assert!(folder(dub_file.to_string()).is_file());
    app.until_ended(&first_url, 10).await;
    let streams = app
        .probe_served(&first_url, &fixtures.join("dub-first-again.mp4"))
        .await;
    assert_eq!(stream(&streams, "audio")["channels"], 1, "{streams:?}");
    // The playlist passes the track on: a player adds nothing itself.
    let text = app.until_ended(&eng_url, 10).await;
    let addresses: Vec<_> = text.lines().filter(|l| l.contains(".m4s")).collect();
    assert!(!addresses.is_empty(), "{text}");
    for address in addresses {
        assert!(address.contains("audio=1&token="), "{text}");
    }
    assert!(text.contains("URI=\"init.mp4?audio=1&token="), "{text}");
    // The viewer's choice wins over the profile's language, and says so.
    let asked =
        |audio: &str| format!("/api/v1/items/{dub_item}/playback-info?client=web&audio={audio}");
    let (status, info) = app.json(reqwest::Method::GET, &asked("1"), None).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["audio_stream_index"], 1, "{info}");
    assert!(
        !info["stream_url"].as_str().unwrap().contains("audio="),
        "{info}"
    );
    // A track the file doesn't have (0 is the video) leaves the usual one.
    for missing in ["0", "9"] {
        let (status, info) = app.json(reqwest::Method::GET, &asked(missing), None).await;
        assert_eq!(status, 200, "{info}");
        assert_eq!(info["audio_stream_index"], 2, "{info}");
    }
    // A place the file doesn't have starts nothing.
    let resp = app.get(&eng_url.replace("&audio=1", "&audio=2")).await;
    assert_eq!(resp.status(), 404);
    assert_eq!(runs(&log, "Dub Film").len(), 2);

    let _ = std::fs::remove_dir_all(&fixtures);
}

async fn video_sessions(app: &App, info: &Value, cache: &Path, log: &Path, pool: &sqlx::PgPool) {
    let item = info["item_id"].as_str().unwrap();
    let master = info["stream_url"].as_str().unwrap();
    let base = master.rsplit_once('/').unwrap().0;
    let deadline = Instant::now() + Duration::from_secs(60);
    let text = loop {
        let r = app.get(master).await;
        if r.status() == 200 {
            break r.text().await.unwrap();
        }
        assert!(
            r.status() == 503 && Instant::now() < deadline,
            "{}",
            r.text().await.unwrap()
        );
        sleep(Duration::from_millis(100)).await;
    };
    // Every address carries the stream token, for a player with no cookie.
    let token = master.split_once('?').unwrap().1;
    let variants: Vec<_> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.strip_suffix(&format!("?{token}")).expect(l))
        .collect();
    assert_eq!(variants, ["540p/playlist.m3u8", "1080p/playlist.m3u8"]);
    assert!(text.contains(&format!("\"audio/playlist.m3u8?{token}\"")));
    assert_eq!(
        app.http
            .get(format!("{}{base}/540p/playlist.m3u8", app.base))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let mut inits = Vec::new();
    for v in variants.into_iter().chain(["audio/playlist.m3u8"]) {
        let playlist = app.get(&format!("{base}/{v}")).await.text().await.unwrap();
        assert_eq!(playlist.matches("#EXTINF:").count(), 10);
        assert!(playlist.contains("#EXT-X-ENDLIST"));
        let init = playlist
            .split("URI=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        let folder = v.split('/').next().unwrap();
        inits.push((
            folder,
            app.get(&format!("{base}/{folder}/{init}"))
                .await
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap(),
        ));
    }
    // Compare both continuous renditions and a cold restart, using the
    // original init segments, as a player which already has them does.
    let probe = cache.join("fragment.mp4");
    let mut session = info.clone();
    let hold = log.with_extension("log.hold");
    let file = info["file_id"].as_str().unwrap();
    let ladders: Vec<_> = std::fs::read_dir(cache.join("hls").join(file))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(ladders.len(), 1, "{ladders:?}");
    let ladder = ladders[0].clone();
    for cold in [false, true] {
        if cold {
            // T13: the ladder is all made. Lose its end, as a run cut
            // short would, and play it again: FFmpeg starts at the
            // first segment missing, never at 0.
            for n in 7..10 {
                for folder in ["540p", "1080p", "audio"] {
                    std::fs::remove_file(ladder.join(folder).join(format!("seg-{n:05}.m4s")))
                        .unwrap();
                }
            }
            // The first run may still be writing its marker; it is
            // stopped by the new session either way.
            let _ = std::fs::remove_file(ladder.join(".complete"));
            session = app.info(item, "web").await.1;
            assert_eq!(app.get(master).await.status(), 404);
        }
        let root = session["stream_url"]
            .as_str()
            .unwrap()
            .rsplit_once('/')
            .unwrap()
            .0;
        for n in if cold { 7..10 } else { 0..10 } {
            for (folder, init) in &inits {
                let r = app.get(&format!("{root}/{folder}/seg-{n:05}.m4s")).await;
                assert_eq!(r.status(), 200, "{folder} {n}");
                let mut fragment = init.to_vec();
                fragment.extend_from_slice(&r.bytes().await.unwrap());
                std::fs::write(&probe, fragment).unwrap();
                let args = [
                    "-v",
                    "error",
                    "-read_intervals",
                    "%+#1",
                    "-show_entries",
                    "packet=pts_time,flags",
                    "-of",
                    "csv=p=0",
                    probe.to_str().unwrap(),
                ]
                .map(String::from);
                let packet =
                    parlour_transcode::ffmpeg::run("ffprobe", &args, Duration::from_secs(10))
                        .await
                        .unwrap();
                let line = String::from_utf8(packet.stdout).unwrap();
                if *folder == "audio" {
                    // AAC priming and whole frames can move the cut.
                    let pts: f64 = line.split(',').next().unwrap().parse().unwrap();
                    assert!((pts - f64::from(6 * n)).abs() < 0.05, "audio {n}: {line}");
                } else {
                    assert!(
                        line.starts_with(&format!("{}.000000,K", 6 * n)),
                        "{folder} {n}: {line}"
                    );
                }
            }
        }
    }
    let video_runs = runs(log, "Mpeg Two Movie");
    assert_eq!(video_runs.len(), 2, "{video_runs:#?}");
    assert!(video_runs[0].contains("-start_number 0 "));
    assert!(video_runs[1].contains("-ss 42 -i") && video_runs[1].contains("-start_number 7 "));
    // A segment streams from disk with `Range`, and the browser may keep it.
    let root = session["stream_url"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .0;
    let part = app
        .http
        .get(format!("{}{root}/540p/seg-00008.m4s", app.base))
        .header(COOKIE, &app.cookie)
        .header(reqwest::header::RANGE, "bytes=0-99")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), 206);
    assert_eq!(part.headers()["content-length"], "100");
    assert!(part.headers()["cache-control"]
        .to_str()
        .unwrap()
        .contains("immutable"));
    // Finished again: the run at 7 marks the ladder whole as it ends.
    for _ in 0..200 {
        if ladder.join(".complete").exists() {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    stop(app, &session).await;
    // The ladder outlives the session.
    assert!(ladder.join("1080p").join("seg-00009.m4s").exists());
    assert!(ladder.join(".complete").exists());
    let (kind,): (String,) = sqlx::query_as("SELECT kind FROM cache_entries WHERE path = $1")
        .bind(format!(
            "hls/{file}/{}",
            ladder.file_name().unwrap().to_str().unwrap()
        ))
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(kind, "segments");

    std::fs::remove_dir_all(&ladder).unwrap();
    std::fs::write(&hold, "").unwrap();
    taking_turns(app, item, log, pool).await;
}

/// Room for two runs: the CPU's slots (T3), or a card's encoders at five
/// sizes a run (D191). An empty ladder, and a stand-in that never ends.
/// Logins for the same profile and file, resuming at 0 s, 0 s, 30 s and
/// 48 s: the first two share one run, the third takes the other slot, and
/// the fourth waits until one ends.
async fn taking_turns(app: &App, item: &str, log: &Path, pool: &sqlx::PgPool) {
    let count = runs(log, "Mpeg Two Movie").len();
    let mut viewers = Vec::new();
    for at_ms in [0, 0, 30_000, 48_000] {
        sqlx::query(
            "UPDATE user_data SET position_ms = $1, played = false WHERE item_id = $2::uuid",
        )
        .bind(at_ms)
        .bind(item)
        .execute(pool)
        .await
        .unwrap();
        let viewer = login(app).await;
        let (status, play) = viewer.info(item, "web").await;
        assert_eq!(status, 200);
        assert_eq!(play["resume_position_ms"], at_ms, "{play}");
        viewers.push((viewer, play));
        match viewers.len() {
            1 => wait_runs(log, count + 1).await,
            3 => wait_runs(log, count + 2).await,
            _ => {}
        }
    }
    // The second viewer joined the first's run.
    sleep(Duration::from_millis(300)).await;
    let held = runs(log, "Mpeg Two Movie");
    assert_eq!(held.len(), count + 2, "{held:#?}");
    assert!(held[count + 1].contains("-start_number 5 "));
    let (third, play) = &viewers[3];
    let url = play["stream_url"].as_str().unwrap();
    let queued = third.get(url).await;
    assert_eq!(queued.status(), 503);
    assert_eq!(
        queued.json::<Value>().await.unwrap()["error"]["code"],
        "transcode_queued"
    );
    // The run at 0 s still has a viewer; the one at 30 s ends.
    stop(&viewers[0].0, &viewers[0].1).await;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(runs(log, "Mpeg Two Movie").len(), count + 2);
    stop(&viewers[2].0, &viewers[2].1).await;
    wait_runs(log, count + 3).await;
    assert!(runs(log, "Mpeg Two Movie")[count + 2].contains("-start_number 8 "));
    assert_eq!(
        third.get(url).await.json::<Value>().await.unwrap()["error"]["code"],
        "transcode_running"
    );
    for i in [1, 3] {
        stop(&viewers[i].0, &viewers[i].1).await;
    }
    sqlx::query("UPDATE user_data SET position_ms = 0 WHERE item_id = $1::uuid")
        .bind(item)
        .execute(pool)
        .await
        .unwrap();
}

/// R25-15: every segment of a 12.4 s film plays, from a run from the start
/// and then from one that starts at the last segment.
async fn to_the_end(app: &App, item: &str, cache: &Path) {
    for lose_the_end in [true, false] {
        let (status, play) = app.info(item, "web").await;
        assert_eq!(status, 200, "{play}");
        let master = play["stream_url"].as_str().unwrap();
        let root = master.rsplit_once('/').unwrap().0;
        let mut folders = listed(app, master).await;
        folders.push("audio".into());
        for folder in &folders {
            let text = app
                .get(&format!("{root}/{folder}/playlist.m3u8"))
                .await
                .text()
                .await
                .unwrap();
            assert!(text.contains("#EXTINF:0.4"), "{text}");
            for n in 0..3 {
                let r = app.get(&format!("{root}/{folder}/seg-{n:05}.m4s")).await;
                let status = r.status();
                assert_eq!(status, 200, "{folder} {n}: {}", r.text().await.unwrap());
            }
        }
        stop(app, &play).await;
        if lose_the_end {
            let ladders = cache.join("hls").join(play["file_id"].as_str().unwrap());
            for ladder in std::fs::read_dir(ladders).unwrap() {
                let ladder = ladder.unwrap().path();
                for folder in &folders {
                    std::fs::remove_file(ladder.join(folder).join("seg-00002.m4s")).unwrap();
                }
            }
        }
    }
}

/// T27: actual progress blocks and file publication, on separate clocks.
async fn slow_run(app: &App, item: &str, log: &Path) {
    let count = || runs(log, "Mpeg Two Movie");
    let before = count().len();
    let (_, play) = app.info(item, "web").await;
    let url = play["stream_url"].as_str().unwrap();
    assert_eq!(listed(app, url).await, ["540p", "1080p"]);
    let (status, started) = app.json(reqwest::Method::POST, "/api/v1/playback/start", Some(json!({
        "item_id":item, "file_id":play["file_id"], "transcode_id":play["transcode_id"], "position_ms":0
    }))).await;
    assert_eq!(status, 200);
    let deadline = Instant::now() + Duration::from_secs(75);
    while count().len() < before + 2 {
        assert!(Instant::now() < deadline, "no reduced run");
        sleep(Duration::from_millis(250)).await;
    }
    let reduced = &count()[before + 1];
    assert!(reduced.contains("-start_number 4 ") && !reduced.contains("name:1080p"));
    assert_eq!(listed(app, url).await, ["540p"]);
    let root = url.rsplit_once('/').unwrap().0;
    assert_eq!(
        app.get(&format!("{root}/1080p/playlist.m3u8"))
            .await
            .status(),
        410
    );
    loop {
        let (_, sessions) = app
            .json(reqwest::Method::GET, "/api/v1/admin/sessions", None)
            .await;
        let session = sessions
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["session_id"] == started["session_id"])
            .unwrap();
        if session["transcode"]["behind"] == true {
            // T8: what the run is doing now, as the admin sees it.
            let t = &session["transcode"];
            assert_eq!(t["rungs"], json!(["540p"]), "{t}");
            assert_eq!(t["speed"], 0.9, "{t}");
            let command = t["command"].as_str().expect("a run's command");
            assert!(
                command.starts_with("cd ")
                    && command.contains("-progress pipe:1")
                    && command.contains("-start_number 4 "),
                "{command}"
            );
            break;
        }
        assert!(Instant::now() < deadline, "one rung never fell behind");
        sleep(Duration::from_millis(500)).await;
    }
    while count().len() < before + 3 {
        assert!(
            Instant::now() < deadline,
            "no restart after missing segment"
        );
        sleep(Duration::from_millis(250)).await;
    }
    assert!(count()[before + 2].contains("-start_number 8 "));
    stop(app, &play).await;
}

/// Another login of the admin, on its first profile: another device.
async fn login(app: &App) -> App {
    let resp = app
        .http
        .post(format!("{}/api/v1/auth/login", app.base))
        .json(&json!({"username": ADMIN, "password": PASSWORD}))
        .send()
        .await
        .unwrap();
    let cookie = resp.headers()[SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let viewer = App {
        base: app.base.clone(),
        http: app.http.clone(),
        cookie,
    };
    let profiles = viewer
        .json(reqwest::Method::GET, "/api/v1/profiles", None)
        .await
        .1;
    let profile = profiles[0]["id"].as_str().unwrap();
    viewer
        .json(
            reqwest::Method::POST,
            &format!("/api/v1/profiles/{profile}/select"),
            Some(json!({})),
        )
        .await;
    viewer
}

/// GET `path` as a viewer the proxy says is at `from`.
async fn get_from(app: &App, path: &str, from: Option<&str>) -> reqwest::Response {
    let mut req = app
        .http
        .get(format!("{}{path}", app.base))
        .header(COOKIE, &app.cookie);
    if let Some(from) = from {
        req = req.header("x-forwarded-for", from);
    }
    req.send().await.expect("request")
}

/// The rungs a master playlist lists, once it is ready.
async fn listed(app: &App, master: &str) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let r = get_from(app, master, None).await;
        if r.status() == 200 {
            let text = r.text().await.unwrap();
            return text
                .lines()
                .filter(|l| !l.starts_with('#'))
                .map(|l| {
                    l.split_once("/playlist.m3u8?token=")
                        .expect(l)
                        .0
                        .to_string()
                })
                .collect();
        }
        assert!(
            r.status() == 503 && Instant::now() < deadline,
            "{} {}",
            r.status(),
            r.text().await.unwrap()
        );
        sleep(Duration::from_millis(100)).await;
    }
}

/// `item`'s plan for a web player whose chip plays HEVC, or doesn't. That
/// says nothing about HEVC films: `hls` leaves it out.
async fn info_with_chip(app: &App, item: &str, chip: bool) -> Value {
    let caps = json!({"hls": {"video": ["h264"], "audio": ["aac"]}, "hardware_hevc": chip});
    let path = format!("/api/v1/items/{item}/playback-info?client=web");
    let (status, info) = app
        .json(reqwest::Method::POST, &path, Some(json!({"caps": caps})))
        .await;
    assert_eq!(status, 200, "{info}");
    info
}

/// D191: a card makes every size, all in HEVC for a device whose chip
/// plays it. A second viewer meanwhile gets fewer: the one to start on
/// and the biggest.
async fn every_size(
    app: &App,
    server: &parlour_server::http::AppState,
    item: &str,
    log: &Path,
    pool: &sqlx::PgPool,
) {
    use parlour_transcode::BackendKind::Nvenc;
    let (card, hold) = (
        log.with_extension("log.card"),
        log.with_extension("log.hold"),
    );
    std::fs::write(&card, "").unwrap();
    std::fs::write(&hold, "").unwrap();
    taking_turns(app, item, log, pool).await;
    // The first viewer's run goes on while the second one asks.
    let before = runs(log, "Mpeg Two Movie").len();
    let first = info_with_chip(app, item, true).await;
    wait_runs(log, before + 1).await;
    sleep(Duration::from_millis(300)).await;
    std::fs::remove_file(&hold).unwrap();
    let guest = login(app).await;
    let second = info_with_chip(&guest, item, false).await;
    let said = second["video_sentence"].as_str().unwrap();
    assert!(said.ends_with("fewer sizes than usual."), "{said}");
    assert_eq!(
        listed(&guest, second["stream_url"].as_str().unwrap()).await,
        ["540p", "720p", "1080p"]
    );
    stop(app, &first).await;
    stop(&guest, &second).await;
    let sizes = ["540p", "360p", "480p", "720p", "1080p"];
    for (chip, tested, hevc) in [
        (true, false, false),
        (false, true, false),
        (true, true, true),
    ] {
        server.transcoding.fake_hevc(Nvenc, tested);
        let info = info_with_chip(app, item, chip).await;
        let url = info["stream_url"].as_str().unwrap();
        let prefix = if hevc { "hevc-" } else { "" };
        assert_eq!(
            listed(app, url).await,
            sizes.map(|s| format!("{prefix}{s}"))
        );
        let codec = if hevc { "HEVC (H.265)" } else { "H.264" };
        let said = info["video_sentence"].as_str().unwrap();
        assert!(
            said.ends_with(&format!("converting it to {codec}.")),
            "{said}"
        );
        let master = app.get(url).await.text().await.unwrap();
        let first = master
            .lines()
            .find(|l| l.starts_with("#EXT-X-STREAM-INF"))
            .unwrap();
        let (kbps, tag) = if hevc { (1328, "hvc1") } else { (2128, "avc1") };
        assert!(first.contains(&format!("BANDWIDTH={kbps}000,")), "{first}");
        assert!(first.contains(&format!("CODECS=\"{tag}.")), "{first}");
        let root = url.rsplit_once('/').unwrap().0;
        let init = app.get(&format!("{root}/{prefix}540p/init.mp4")).await;
        let init = init.bytes().await.unwrap();
        assert!(init.windows(4).any(|b| b == tag.as_bytes()));
        stop(app, &info).await;
    }
    std::fs::remove_file(&card).unwrap();
}

/// T6 (D82): the uplink budget, shared by the remote transcodes.
async fn uplink_shares(admin: &App, item: &str) {
    let put = |total: Option<i64>| {
        admin.json(
            reqwest::Method::PUT,
            "/api/v1/admin/uplink",
            Some(json!({"total_kbps": total, "tailnet_home": false})),
        )
    };
    let (status, body) = put(Some(100)).await;
    assert_eq!(status, 400, "{body}");
    let (status, body) = put(Some(12_000)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total_kbps"], 12_000, "{body}");
    let info_from = |app: &App, from: Option<&'static str>| {
        let path = format!("/api/v1/items/{item}/playback-info?client=web");
        let app = App {
            base: app.base.clone(),
            http: app.http.clone(),
            cookie: app.cookie.clone(),
        };
        async move {
            let r = get_from(&app, &path, from).await;
            assert_eq!(r.status(), 200);
            r.json::<Value>().await.unwrap()
        }
    };
    let (a, b) = (login(admin).await, login(admin).await);
    // Alone: 12 Mb/s holds both rungs (peaks 2.1 and 8.1 Mb/s).
    let a_play = info_from(&a, Some("203.0.113.7")).await;
    let a_url = a_play["stream_url"].as_str().unwrap();
    assert_eq!(listed(&a, a_url).await, ["1080p", "540p"]);
    // R4: a hop the proxy chain can't read is remote too. Two share
    // 6 Mb/s each: only 540p fits, for both.
    let b_play = info_from(&b, Some("203.0.113.9, not-an-address")).await;
    assert_eq!(
        listed(&b, b_play["stream_url"].as_str().unwrap()).await,
        ["540p"]
    );
    assert_eq!(listed(&a, a_url).await, ["540p"]);
    // The LAN isn't charged.
    let lan_play = info_from(admin, None).await;
    assert_eq!(
        listed(admin, lan_play["stream_url"].as_str().unwrap()).await,
        ["540p", "1080p"]
    );
    assert_eq!(listed(&a, a_url).await, ["540p"]);
    // One remote again: the whole total.
    stop(&b, &b_play).await;
    assert_eq!(listed(&a, a_url).await, ["1080p", "540p"]);
    stop(&a, &a_play).await;
    stop(admin, &lan_play).await;
    let (status, body) = put(None).await;
    assert_eq!((status, &body["total_kbps"]), (200, &Value::Null), "{body}");
}

async fn wait_failure(app: &App, info: &Value, status: u16) {
    for _ in 0..100 {
        let r = app.get(info["stream_url"].as_str().unwrap()).await;
        if r.status() != 503 {
            assert_eq!(r.status(), status);
            return;
        }
        sleep(Duration::from_millis(50)).await;
    }
    panic!("expected transcode failure {status}");
}

async fn wait_runs(log: &Path, count: usize) {
    for _ in 0..100 {
        if runs(log, "Mpeg Two Movie").len() == count {
            return;
        }
        sleep(Duration::from_millis(50)).await;
    }
    panic!("expected {count} video runs");
}

async fn stop(app: &App, play: &Value) {
    let body = json!({
        "item_id":play["item_id"], "file_id":play["file_id"],
        "transcode_id":play["transcode_id"], "position_ms":0
    });
    let (status, _) = app
        .json(
            reqwest::Method::POST,
            "/api/v1/playback/stopped",
            Some(body),
        )
        .await;
    assert_eq!(status, 204);
    assert_eq!(
        app.get(play["stream_url"].as_str().unwrap()).await.status(),
        404
    );
}

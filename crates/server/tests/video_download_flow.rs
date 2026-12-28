//! D141: the manifest a phone downloads a film from.
//!
//! Checked, with the real ffmpeg:
//! - a file the phone plays is handed over as it is; HEVC in Matroska
//!   becomes an MP4 copy a phone opens, with the sound asked for and
//!   nothing else in it; Opus is converted to AAC;
//! - what is over the limit, or has a picture the phone can't show, is
//!   converted (D146): by the CPU when the card fails, never while a
//!   viewer's video is being converted, and not at all for HDR without a
//!   tone mapper; a copy that fails says so;
//! - the bytes served match the manifest's size and SHA-256, with Range,
//!   under a token alone, and stop when the device is signed out;
//! - the text subtitles come along, picture ones are counted;
//! - captions inside a film that takes minutes to read (D175): one run for
//!   all its tracks, which goes on when a phone gives up; an answer that is
//!   never silent for 8 seconds; a manifest that waits for them, but not for
//!   those that can't be read;
//! - a place reached offline wins only when it is newer than the stored
//!   position, whatever else changed since (D142);
//! - nothing is counted as played, and no grant is a 404.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg/ffprobe on PATH.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";

/// Four seconds of picture with two sounds, a caption, two chapters and a
/// caption that isn't UTF-8; `args` says what goes in and how.
fn film(media: &Path, title: &str, ext: &str, args: &[&str]) {
    let dir = media.join(format!("{title} (2020)"));
    std::fs::create_dir_all(&dir).unwrap();
    let extras = media.parent().unwrap();
    std::fs::write(
        extras.join("c.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nHello\n\n",
    )
    .unwrap();
    std::fs::write(
        extras.join("ch.txt"),
        ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=2000\ntitle=A\n\
         [CHAPTER]\nTIMEBASE=1/1000\nSTART=2000\nEND=4000\ntitle=B\n",
    )
    .unwrap();
    let latin: &[u8] = b"1\n00:00:01,000 --> 00:00:02,000\nOl\xe9\n\n";
    std::fs::write(extras.join("l.srt"), latin).unwrap();
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x240:r=25:d=4,noise=alls=60:allf=t,format=yuv420p")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=4"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=4"])
        .arg("-i")
        .arg(extras.join("c.srt"))
        .arg("-i")
        .arg(extras.join("ch.txt"))
        .arg("-i")
        .arg(extras.join("l.srt"))
        .args(["-map", "0:v", "-map", "1:a", "-g", "25"])
        .args(args)
        .arg(dir.join(format!("{title} (2020).{ext}")))
        .status()
        .expect("ffmpeg available");
    assert!(status.success(), "ffmpeg failed for {title}");
}

struct App {
    base: String,
    http: reqwest::Client,
    cookie: Option<String>,
    bearer: Option<String>,
}

impl App {
    async fn json(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut req = self.http.request(method, format!("{}{path}", self.base));
        if let Some(cookie) = &self.cookie {
            req = req.header("Cookie", cookie);
        }
        if let Some(token) = &self.bearer {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    /// What an iPhone asks, once.
    async fn ask(&self, item: &str, more: &str) -> (u16, Value) {
        let formats = json!({"container": "mp4", "video": ["h264", "hevc"], "audio": ["aac"]});
        self.json(
            Method::POST,
            &format!("/api/v1/items/{item}/download?client=ios{more}"),
            Some(json!({"caps": {
                "direct": [formats],
                "hls": {"video": ["h264", "hevc"], "audio": ["aac"]},
            }})),
        )
        .await
    }

    /// One place reached offline, and what became of it.
    async fn replay(&self, record: Value) -> Value {
        let body = Some(json!({ "progress": [record] }));
        let (s, v) = self.json(Method::POST, "/api/v1/sync/progress", body).await;
        assert_eq!(s, 200, "{v}");
        v["results"][0].clone()
    }

    /// The manifest, once nothing is being made for it.
    async fn manifest(&self, item: &str, more: &str) -> Value {
        for _ in 0..120 {
            let (status, m) = self.ask(item, more).await;
            assert_eq!(status, 200, "{m}");
            if m["reason"] != "converting" {
                return m;
            }
            assert_eq!(m["files"], json!([]));
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        panic!("still converting");
    }

    /// The file, by its address alone, checked against the manifest.
    async fn fetch(&self, m: &Value) -> Vec<u8> {
        let f = &m["files"][0];
        let url = format!("{}{}", self.base, f["url"].as_str().unwrap());
        let resp = self.http.get(&url).send().await.unwrap();
        assert_eq!(resp.status(), 200);
        let bytes = resp.bytes().await.unwrap().to_vec();
        assert_eq!(f["size_bytes"], bytes.len());
        assert_eq!(m["total_bytes"], bytes.len());
        assert_eq!(f["sha256"], format!("{:x}", Sha256::digest(&bytes)));
        let part = self.http.get(&url).header("Range", "bytes=100-199");
        let part = part.send().await.unwrap();
        assert_eq!(part.status(), 206);
        assert_eq!(part.bytes().await.unwrap(), bytes[100..200]);
        bytes
    }
}

fn at(result: &Value) -> i64 {
    result["progress"]["position_ms"].as_i64().unwrap()
}

/// The kinds, codecs and tags of a file's streams.
fn streams(dir: &Path, bytes: &[u8]) -> Vec<String> {
    let path = dir.join("probe.mp4");
    std::fs::write(&path, bytes).unwrap();
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_streams", "-of", "json"])
        .arg(&path)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let of = |s: &Value, k: &str| s[k].as_str().unwrap_or("").to_string();
    v["streams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            format!(
                "{} {} {}",
                of(s, "codec_type"),
                of(s, "codec_name"),
                of(s, "codec_tag_string")
            )
        })
        .collect()
}

/// How often the loudest tone in the file's sound crosses zero a second:
/// about twice its frequency.
fn crossings(dir: &Path) -> usize {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(dir.join("probe.mp4"))
        .args(["-t", "1", "-ac", "1", "-f", "s16le", "-"])
        .output()
        .unwrap();
    let samples: Vec<i16> = out
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    samples
        .windows(2)
        .filter(|w| (w[0] < 0) != (w[1] < 0))
        .count()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn video_download_flow() {
    let root = std::env::temp_dir().join(format!("parlour-d141-{}", uuid::Uuid::new_v4()));
    let media = root.join("media");
    std::fs::create_dir_all(&media).unwrap();
    // Set before anything else runs: the server reads it at every job.
    let script = root.join("ffmpeg.sh");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n*Broken*video.part.mp4*) exit 1 ;;\n\
             *video.part.mp4*) echo \"$*\" >> {0}/runs\n\
             while [ -e {0}/hold ]; do sleep 0.1; done ;;\n\
             *webvtt*) echo \"$*\" >> {0}/captions\n\
             while [ -e {0}/silent ]; do sleep 0.1; done\n\
             case \"$*\" in *Old*) exit 1 ;; esac ;;\nesac\nexec ffmpeg \"$@\"\n",
            root.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("PARLOUR_FFMPEG", &script);

    let h264 = ["-c:v", "libx264", "-preset", "ultrafast", "-b:v", "1M"];
    let with = |more: &[&'static str]| [&h264[..], more].concat();
    film(&media, "Plain", "mp4", &with(&["-c:a", "aac"]));
    film(
        &media,
        "Boxed",
        "mkv",
        &[
            "-map",
            "2:a",
            "-map",
            "3:s",
            "-map",
            "3:s",
            "-map",
            "5:s",
            "-map_chapters",
            "4",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-b:v",
            "1M",
            "-c:a",
            "aac",
            "-c:s",
            "copy",
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:1",
            "language=deu",
            "-metadata:s:s:0",
            "language=eng",
        ],
    );
    film(&media, "Opus", "mkv", &with(&["-c:a", "libopus"]));
    film(&media, "Broken", "mkv", &with(&["-c:a", "aac"]));
    let spoken = ["-map", "3:s", "-c:a", "aac", "-c:s", "mov_text"];
    film(&media, "Spoken", "mp4", &with(&spoken));
    film(
        &media,
        "Large",
        "mp4",
        &[
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-qp",
            "4",
            "-vf",
            "scale=1920:1080",
            "-c:a",
            "aac",
        ],
    );
    film(
        &media,
        "Old",
        "mkv",
        &[
            "-map",
            "3:s",
            "-c:v",
            "mpeg2video",
            "-b:v",
            "1M",
            "-c:a",
            "aac",
            "-c:s",
            "srt",
        ],
    );
    film(
        &media,
        "Bright",
        "mkv",
        &[
            "-pix_fmt",
            "yuv420p10le",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-qp",
            "4",
            "-x265-params",
            "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:log-level=error",
            "-c:a",
            "aac",
        ],
    );
    // The plain film's other edition, twice as long (D158).
    let cut = media.join("Plain (2020)/Plain (2020) - Final Cut.mp4");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-stream_loop", "1", "-i"])
        .arg(media.join("Plain (2020)/Plain (2020).mp4"))
        .args(["-c", "copy"])
        .arg(&cut)
        .status()
        .unwrap();
    assert!(status.success());
    film(&media, "Missing", "mp4", &with(&["-c:a", "aac"]));

    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&db_url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let vars = [
        ("PARLOUR_DATABASE_URL", db_url.as_str()),
        ("PARLOUR_ADMIN_USER", ADMIN),
        ("PARLOUR_ADMIN_PASSWORD", PASSWORD),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .into_iter()
    .collect();
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    std::sync::Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(root.join("cache"), None);
    let server = state.clone();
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
    let cookie = resp.headers()["set-cookie"].to_str().unwrap();
    let cookie = cookie.split(';').next().map(str::to_string);
    let web = App {
        base: base.clone(),
        http: http.clone(),
        cookie,
        bearer: None,
    };
    let (_, profiles) = web.json(Method::GET, "/api/v1/profiles", None).await;
    let profile = profiles[0]["id"].as_str().unwrap().to_string();
    let (s, _) = web
        .json(
            Method::POST,
            &format!("/api/v1/profiles/{profile}/select"),
            Some(json!({})),
        )
        .await;
    assert_eq!(s, 200);
    let (s, lib) = web
        .json(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": [media.to_str().unwrap()]})),
        )
        .await;
    assert_eq!(s, 201, "{lib}");
    let library = lib["id"].as_str().unwrap().to_string();
    let access = format!("/api/v1/admin/libraries/{library}/access");
    let grant = Some(json!({"profile_id": profile}));
    let (s, _) = web.json(Method::POST, &access, grant.clone()).await;
    assert_eq!(s, 204);
    parlour_server::catalog::spawn_background(
        pool.clone(),
        parlour_server::metadata::MetadataSettings::default(),
        parlour_catalog::EmbySettings::default(),
        None,
    );
    let (s, job) = web
        .json(
            Method::POST,
            &format!("/api/v1/admin/libraries/{library}/scan"),
            None,
        )
        .await;
    assert_eq!(s, 202);
    let job = format!("/api/v1/admin/jobs/{}", job["id"].as_str().unwrap());
    let mut done = false;
    for _ in 0..120 {
        let (_, j) = web.json(Method::GET, &job, None).await;
        assert_ne!(j["status"], "failed", "{j}");
        if j["status"] == "succeeded" {
            done = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(done, "the scan finished");
    let (_, items) = web
        .json(
            Method::GET,
            &format!("/api/v1/libraries/{library}/items"),
            None,
        )
        .await;
    let id = |title: &str| {
        items["items"]
            .as_array()
            .unwrap_or_else(|| items.as_array().unwrap())
            .iter()
            .find(|i| i["title"] == title)
            .unwrap_or_else(|| panic!("no {title}: {items}"))["id"]
            .as_str()
            .unwrap()
            .to_string()
    };

    // A phone, signed in as the app does it.
    let (s, signed) = web
        .json(
            Method::POST,
            "/api/v1/auth/devices/sign-in",
            Some(
                json!({"username": ADMIN, "password": PASSWORD, "label": "Phone",
                        "profile_id": profile}),
            ),
        )
        .await;
    assert!(s < 300, "{signed}");
    let phone = App {
        base,
        http,
        cookie: None,
        bearer: Some(signed["token"].as_str().unwrap().to_string()),
    };

    // ------------------------------------------------ captions (D175)
    let silent = root.join("silent");
    std::fs::write(&silent, "").unwrap();
    let taken = |title: &str| {
        let all = std::fs::read_to_string(root.join("captions")).unwrap_or_default();
        all.lines().filter(|l| l.contains(title)).count()
    };
    let watching = format!("/api/v1/items/{}/playback-info?client=android", id("Boxed"));
    let (s, info) = web.json(Method::GET, &watching, None).await;
    assert_eq!(s, 200, "{info}");
    let track = |i: usize| {
        let url = info["subtitles"][i]["url"].as_str().unwrap();
        web.http.get(format!("{}{url}", web.base)).send()
    };
    let within = |answer| tokio::time::timeout(Duration::from_secs(8), answer);
    // A phone gives up once it hears nothing for 8 seconds.
    let mut first = within(track(0)).await.expect("silence").unwrap();
    assert_eq!(first.status(), 200);
    assert_eq!(first.chunk().await.unwrap().unwrap(), "WEBVTT\n\n");
    let next = tokio::time::timeout(Duration::from_secs(8), first.chunk()).await;
    assert_eq!(next.expect("silence").unwrap().unwrap(), "\n");
    // It asks again, or for another track: the film isn't read again.
    drop(first);
    let again = [track(0), track(1), track(2)].map(tokio::spawn);
    tokio::time::sleep(Duration::from_secs(4)).await;
    let spoken = phone.ask(&id("Spoken"), "").await.1;
    assert_eq!(spoken["reason"], "converting", "{spoken}");
    std::fs::remove_file(&silent).unwrap();
    // One track that can't be read doesn't cost the others.
    for (answer, readable) in again.into_iter().zip([true, true, false]) {
        let text = answer.await.unwrap().unwrap().text().await.unwrap();
        assert!(text.starts_with("WEBVTT\n\n"), "{text}");
        assert_eq!(text.contains("Hello"), readable, "{text}");
    }
    assert_eq!(taken("Boxed"), 1);
    // A download's go on while the phone is away, and are ready with it.
    let spoken = phone.manifest(&id("Spoken"), "").await;
    let url = spoken["video"]["subtitles"][0]["url"].as_str().unwrap();
    let text = phone.http.get(format!("{}{url}", phone.base)).send().await;
    assert!(text.unwrap().text().await.unwrap().contains("Hello"));
    assert_eq!(taken("Spoken"), 1);

    // ------------------------------------------------ the original
    let plain = phone.manifest(&id("Plain"), "").await;
    assert_eq!(plain["kind"], "video");
    assert_eq!(plain["downloadable"], true, "{plain}");
    assert_eq!(plain["files"][0]["delivery"], "file");
    let on_disk = std::fs::read(media.join("Plain (2020)/Plain (2020).mp4")).unwrap();
    assert_eq!(phone.fetch(&plain).await, on_disk);

    // ------------------------------------------------ a copy
    let boxed = phone.manifest(&id("Boxed"), "").await;
    let f = &boxed["files"][0];
    assert_eq!(
        (&f["delivery"], &f["name"], &f["content_type"]),
        (
            &json!("mp4"),
            &json!("Boxed (2020).mp4"),
            &json!("video/mp4")
        )
    );
    let bytes = phone.fetch(&boxed).await;
    assert_eq!(
        streams(&root, &bytes),
        ["video hevc hvc1", "audio aac mp4a"],
        "one picture, one sound, no caption or chapter track"
    );
    let first = crossings(&root);
    assert!((800..960).contains(&first), "the 440 Hz sound: {first}");
    let video = &boxed["video"];
    let subtitles = video["subtitles"].as_array().unwrap();
    assert_eq!(subtitles.len(), 3, "{video}");
    let url = format!("{}{}", phone.base, subtitles[0]["url"].as_str().unwrap());
    let text = phone.http.get(url).send().await.unwrap();
    assert!(text.text().await.unwrap().contains("Hello"));
    assert_eq!(video["picture_subtitles_left_out"], 0);

    // The other sound is another file, and doesn't replace the first.
    let other = phone.manifest(&id("Boxed"), "&audio=2").await;
    assert_eq!(other["video"]["audio_stream_index"], 2);
    let sounds = other["video"]["audio_streams"].as_array().unwrap();
    assert_eq!(sounds.len(), 1, "a copy holds one: {sounds:?}");
    assert_eq!(sounds[0]["stream_index"], 2);
    assert_ne!(other["version"], boxed["version"]);
    let bytes = phone.fetch(&other).await;
    assert_eq!(streams(&root, &bytes).len(), 2);
    let second = crossings(&root);
    assert!((1680..1840).contains(&second), "the 880 Hz one: {second}");
    phone.fetch(&boxed).await;

    let opus = phone.manifest(&id("Opus"), "").await;
    let bytes = phone.fetch(&opus).await;
    assert_eq!(
        streams(&root, &bytes),
        ["video h264 avc1", "audio aac mp4a"]
    );

    // ------------------------------------------------ converted (D146)
    use parlour_transcode::{BackendKind, Mapper};
    let (_, m) = phone.ask(&id("Large"), "").await;
    assert_eq!(m["reason"], "converting", "the encoders aren't tested yet");
    parlour_server::transcoding::probe_now(&server, "admin").await;
    assert!(server.transcoding.software_works());
    let runs = |title: &str| {
        let all = std::fs::read_to_string(root.join("runs")).unwrap_or_default();
        let mine = all.lines().filter(|l| l.contains(title));
        mine.map(str::to_string).collect::<Vec<_>>()
    };

    // It stops for a viewer who needs the encoder, and starts again after.
    std::fs::write(root.join("hold"), "").unwrap();
    let (_, m) = phone.ask(&id("Large"), "").await;
    assert_eq!(m["reason"], "converting");
    for _ in 0..100 {
        if runs("Large").len() == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(runs("Large").len(), 1);
    let watching = format!("/api/v1/items/{}/playback-info?client=web", id("Old"));
    let (s, viewer) = web.json(Method::GET, &watching, None).await;
    assert_eq!(s, 200, "{viewer}");
    assert!(!server.transcodes.is_empty(), "a viewer is converting");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    std::fs::remove_file(root.join("hold")).unwrap();
    // A plain copy needs no encoder, so it doesn't wait with it.
    let third = phone.manifest(&id("Opus"), "").await;
    assert_eq!(third["downloadable"], true);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let (_, m) = phone.ask(&id("Large"), "").await;
    assert_eq!(m["reason"], "converting", "it waits: {m}");
    assert_eq!(runs("Large").len(), 1);
    // The viewer goes: a session nobody asks about ends at the next request.
    let long = Duration::from_secs(60);
    server.transcodes.set_timings(Duration::ZERO, long);
    let stream = format!("{}{}", web.base, viewer["stream_url"].as_str().unwrap());
    web.http.get(stream).send().await.unwrap();
    assert!(server.transcodes.is_empty());
    server.transcodes.set_timings(long, long);
    let large = phone.manifest(&id("Large"), "&audio=1").await;
    assert_eq!(runs("Large").len(), 2);
    let bytes = phone.fetch(&large).await;
    let sizes = || {
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v"])
            .args(["-show_entries", "stream=width,height", "-of", "csv=p=0"])
            .arg(root.join("probe.mp4"))
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    assert_eq!(
        streams(&root, &bytes),
        ["video h264 avc1", "audio aac mp4a"],
        "one picture, one sound"
    );
    assert_eq!(sizes(), "1280,720");
    assert!(runs("Large")[1].contains("-maxrate:v:0 4500k"));
    assert_eq!(large["files"][0]["codec"], "h264");
    assert_eq!(large["files"][0]["name"], "Large (2020).mp4");
    let sound = crossings(&root);
    assert!((800..960).contains(&sound), "the 440 Hz sound: {sound}");

    // A card that fails is followed by the CPU.
    server.transcoding.fake_works(BackendKind::Nvenc);
    let old = phone.manifest(&id("Old"), "").await;
    let bytes = phone.fetch(&old).await;
    assert_eq!(streams(&root, &bytes)[0], "video h264 avc1");
    assert_eq!(sizes(), "320,240", "never made larger");
    // Its captions can't be read. The film comes without them, and isn't
    // read for them again.
    let url = old["video"]["subtitles"][0]["url"].as_str().unwrap();
    let text = phone.http.get(format!("{}{url}", phone.base)).send().await;
    assert_eq!(text.unwrap().status(), 500);
    phone.manifest(&id("Old"), "").await;
    assert_eq!(taken("Old"), 1);
    let tried = runs("Old");
    assert_eq!(tried.len(), 2, "{tried:?}");
    assert!(tried[0].contains("h264_nvenc") && tried[1].contains("libx264"));

    // HDR only with a tone mapper.
    server.transcoding.fake_tonemappers(&[]);
    let m = phone.manifest(&id("Bright"), "").await;
    assert_eq!(m["reason"], "needs_conversion", "{m}");
    server.transcoding.fake_tonemappers(&[Mapper::Zscale]);
    let bright = phone.manifest(&id("Bright"), "").await;
    let bytes = phone.fetch(&bright).await;
    assert_eq!(streams(&root, &bytes)[0], "video h264 avc1");
    let mapped = runs("Bright");
    assert!(mapped.last().unwrap().contains("tonemap="), "{mapped:?}");

    // ------------------------------------------------ not possible
    {
        let (title, why) = ("Broken", "conversion_failed");
        let m = phone.manifest(&id(title), "").await;
        assert_eq!(
            (&m["downloadable"], &m["reason"], &m["files"], &m["version"]),
            (&json!(false), &json!(why), &json!([]), &Value::Null),
            "{title}"
        );
    }
    sqlx::query(
        "UPDATE media_files SET available = false
         WHERE item_id = (SELECT id FROM media_items WHERE title = 'Missing')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let m = phone.manifest(&id("Missing"), "").await;
    assert_eq!(m["reason"], "unavailable");

    // Only a manifest starts a copy: the address alone finds none.
    let (file,): (uuid::Uuid,) = sqlx::query_as(
        "SELECT f.id FROM media_files f JOIN media_items i ON i.id = f.item_id
         WHERE i.title = 'Plain'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (s, _) = web
        .json(
            Method::GET,
            &format!("/api/v1/stream/{file}/download.mp4"),
            None,
        )
        .await;
    assert_eq!(s, 404);

    // ------------------------------------------------ nothing was watched
    let (seen,): (i64,) = sqlx::query_as("SELECT count(*) FROM user_data")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(seen, 0);
    let (_, sessions) = web.json(Method::GET, "/api/v1/admin/sessions", None).await;
    assert_eq!(sessions, json!([]));

    // ------------------------------------------------ places reached offline
    let now = chrono::Utc::now();
    let ago = |minutes: i64| (now - chrono::Duration::minutes(minutes)).to_rfc3339();
    let place = |title: &str, minutes: i64, position: i64| json!({"item_id": id(title), "position_ms": position, "client_updated_at": ago(minutes)});
    let like = json!({"favorite": true});
    let marks = format!("/api/v1/items/{}/mark", id("Plain"));
    let r = phone.replay(place("Plain", 60, 1000)).await;
    assert_eq!((&r["status"], at(&r)), (&json!("applied"), 1000));
    let r = phone.replay(place("Plain", 60, 1000)).await;
    assert_eq!(r["status"], "unchanged", "sent again");
    // A favourite set since is no newer place.
    let (s, _) = web.json(Method::POST, &marks, Some(like.clone())).await;
    assert_eq!(s, 200);
    let r = phone.replay(place("Plain", 30, 2000)).await;
    assert_eq!((&r["status"], at(&r)), (&json!("applied"), 2000));
    let r = phone.replay(place("Plain", 45, 500)).await;
    assert_eq!((&r["status"], at(&r)), (&json!("stale"), 2000));
    // Near the end is watched, and going back in doesn't undo that.
    let r = phone.replay(place("Plain", 20, 3800)).await;
    assert_eq!(r["progress"]["finished"], true, "{r}");
    let mut back = place("Plain", 10, 700);
    back["finished"] = json!(false);
    let r = phone.replay(back).await;
    assert_eq!((at(&r), &r["progress"]["finished"]), (700, &json!(true)));
    // A place in another edition is measured by that one's length.
    let (_, detail) = web
        .json(Method::GET, &format!("/api/v1/items/{}", id("Plain")), None)
        .await;
    let cut = detail["editions"][1]["file_id"].as_str().unwrap();
    assert_eq!(detail["editions"][1]["selected"], false, "{detail}");
    let mut other = place("Plain", 8, 6000);
    other["file_id"] = json!(cut);
    assert_eq!(at(&phone.replay(other).await), 6000);
    let (_, info) = web
        .json(
            Method::GET,
            &format!("/api/v1/items/{}/playback-info?client=web", id("Plain")),
            None,
        )
        .await;
    assert_eq!(info["file_id"], cut, "Play returns to it: {info}");
    // Marked unwatched on the web since: that is newer.
    let unwatch = Some(json!({"played": false}));
    let (s, state) = web.json(Method::POST, &marks, unwatch).await;
    assert_eq!((s, &state["play_count"]), (200, &json!(0)), "{state}");
    assert_eq!(state["is_favorite"], true);
    let r = phone.replay(place("Plain", 5, 900)).await;
    assert_eq!((&r["status"], at(&r)), (&json!("stale"), 0));
    // A favourite alone never had a place.
    let marks = format!("/api/v1/items/{}/mark", id("Opus"));
    let (s, _) = web.json(Method::POST, &marks, Some(like)).await;
    assert_eq!(s, 200);
    let r = phone.replay(place("Opus", 60, 1500)).await;
    assert_eq!((&r["status"], at(&r)), (&json!("applied"), 1500));

    // ------------------------------------------------ access
    let url = format!("{}{}", phone.base, f["url"].as_str().unwrap());
    let (s, _) = web
        .json(Method::DELETE, &format!("{access}/{profile}"), None)
        .await;
    assert_eq!(s, 204);
    let (s, _) = phone.ask(&id("Boxed"), "").await;
    assert_eq!(s, 404, "no grant");
    let r = phone.replay(place("Boxed", 5, 900)).await;
    assert_eq!(
        (&r["status"], &r["reason"]),
        (&json!("rejected"), &json!("not_found"))
    );
    let (s, _) = web.json(Method::POST, &access, grant).await;
    assert_eq!(s, 204);
    assert_eq!(phone.http.get(&url).send().await.unwrap().status(), 200);
    let (_, devices) = web.json(Method::GET, "/api/v1/auth/devices", None).await;
    let device = devices[0]["id"].as_str().unwrap();
    let (s, _) = web
        .json(
            Method::DELETE,
            &format!("/api/v1/auth/devices/{device}"),
            None,
        )
        .await;
    assert_eq!(s, 204);
    let after = phone.http.get(&url).send().await.unwrap().status();
    assert_eq!(after, 401, "the address stops with the device");

    let _ = std::fs::remove_dir_all(&root);
}

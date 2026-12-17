//! T5 (D87): a picture subtitle drawn into the video for the web player.
//!
//! A 12 s clip carries a PGS track: one white box, 400×60 at (120, 280)
//! of a 640×360 black picture, shown from 1 s to 9 s. FFmpeg can't
//! encode PGS, so the track is written here by hand.
//!
//! - Without a choice, the browser gets a remux, and the player says the
//!   picture subtitle can be drawn in; the track is listed as burnable.
//! - Choosing it (`?subtitle=<id>`) converts the video with reason
//!   `SubtitleBurnIn`, and a frame at 3 s of the first segment served
//!   carries the box's pixels where the subtitle draws them, and nothing
//!   else.
//! - Choosing it again on the same device ends the first session.
//!
//! Ignored by default: needs PARLOUR_TEST_DATABASE_URL (a throwaway
//! database) and ffmpeg/ffprobe on PATH.

use std::net::SocketAddr;

use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";
/// The box the subtitle draws: x, y, width, height.
const BOX: (usize, usize, usize, usize) = (120, 280, 400, 60);

/// A PGS stream (`.sup`) of one display set showing a white box at `BOX`
/// on a 640×360 canvas from `from_s`, and one clearing it at `to_s`.
fn pgs(from_s: u32, to_s: u32) -> Vec<u8> {
    fn seg(out: &mut Vec<u8>, pts: u32, kind: u8, data: &[u8]) {
        out.extend_from_slice(b"PG");
        out.extend_from_slice(&pts.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.push(kind);
        out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        out.extend_from_slice(data);
    }
    let (x, y, w, h) = (BOX.0 as u16, BOX.1 as u16, BOX.2 as u16, BOX.3 as u16);
    let be = |v: u16| v.to_be_bytes();
    let mut out = Vec::new();
    for (n, pts, show) in [(0u16, from_s * 90_000, true), (1, to_s * 90_000, false)] {
        // Presentation composition: the canvas, then one object or none.
        let mut pcs = [be(640), be(360)].concat();
        pcs.push(0x10);
        pcs.extend_from_slice(&be(n));
        pcs.extend_from_slice(&[if show { 0x80 } else { 0 }, 0, 0, u8::from(show)]);
        if show {
            pcs.extend_from_slice(&be(0));
            pcs.extend_from_slice(&[0, 0]);
            pcs.extend_from_slice(&be(x));
            pcs.extend_from_slice(&be(y));
        }
        seg(&mut out, pts, 0x16, &pcs);
        // The window.
        let wds = [&[1u8, 0][..], &be(x), &be(y), &be(w), &be(h)].concat();
        seg(&mut out, pts, 0x17, &wds);
        if show {
            // Palette: entry 1 is opaque white (Y 235).
            seg(
                &mut out,
                pts,
                0x14,
                &[0, 0, 0, 16, 128, 128, 0, 1, 235, 128, 128, 255],
            );
            // Object: each line is one run of colour 1, then end of line.
            let line = [0, 0xC0 | (w >> 8) as u8, w as u8, 1, 0, 0];
            let rle: Vec<u8> = line.iter().copied().cycle().take(6 * h as usize).collect();
            let len = (rle.len() + 4) as u32;
            let mut ods = vec![0, 0, 0, 0xC0];
            ods.extend_from_slice(&len.to_be_bytes()[1..]);
            ods.extend_from_slice(&be(w));
            ods.extend_from_slice(&be(h));
            ods.extend_from_slice(&rle);
            seg(&mut out, pts, 0x15, &ods);
        }
        seg(&mut out, pts, 0x80, &[]);
    }
    out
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
async fn burn_in_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t5-{}", uuid::Uuid::new_v4()));
    let film = fixtures.join("media").join("Boxed Film (2020)");
    let cache = fixtures.join("cache");
    std::fs::create_dir_all(&film).unwrap();
    let sup = fixtures.join("box.sup");
    std::fs::write(&sup, pgs(1, 9)).unwrap();
    let mkv = film.join("Boxed Film (2020).mkv");
    ffmpeg(&[
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=black:s=640x360:r=24:d=12",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=12:sample_rate=48000",
        "-i",
        sup.to_str().unwrap(),
        "-map",
        "0",
        "-map",
        "1",
        "-map",
        "2",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-c:s",
        "copy",
        "-metadata:s:s:0",
        "language=eng",
        mkv.to_str().unwrap(),
    ])
    .await;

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
    server
        .transcoding
        .fake_rate(parlour_transcode::BackendKind::Software, None);
    let info_path = format!("/api/v1/items/{item}/playback-info?client=web");

    // --- No choice: a remux, which can't carry the picture subtitle.
    let (status, plain) = app.json(Method::GET, &info_path, None).await;
    assert_eq!(status, 200, "{plain}");
    assert_eq!(plain["action"], "Remux", "{plain}");
    assert_eq!(plain["burned_subtitle_id"], Value::Null);
    let subs = plain["subtitles"].as_array().unwrap();
    assert_eq!(subs.len(), 1, "{plain}");
    assert_eq!(subs[0]["text"], false);
    assert_eq!(subs[0]["burnable"], true);
    assert!(
        plain["warnings"][0]
            .as_str()
            .unwrap()
            .contains("picture subtitles (PGS)"),
        "{plain}"
    );
    let sub_id = subs[0]["id"].as_str().unwrap().to_string();

    // --- Chosen: drawn in.
    let chosen = format!("{info_path}&subtitle={sub_id}");
    let (status, burned) = app.json(Method::GET, &chosen, None).await;
    assert_eq!(status, 200, "{burned}");
    assert_eq!(burned["action"], "Transcode");
    assert_eq!(burned["reason"], "SubtitleBurnIn");
    assert_eq!(burned["burned_subtitle_id"], sub_id.as_str());
    assert_eq!(
        burned["video_sentence"],
        "This file's video has to carry the picture subtitle you chose, which the web player \
         can't show on its own. Parlour is converting it to H.264."
    );
    assert_eq!(burned["warnings"], json!([]));
    let master_url = burned["stream_url"].as_str().unwrap();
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

    // A frame at 3 s, grey, at the source's size: the box is white, and
    // the rest of the picture is still black.
    let frame = ffmpeg(&[
        "-v",
        "error",
        "-ss",
        "3",
        "-i",
        served.to_str().unwrap(),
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
    let (bx, by, bw, bh) = BOX;
    let (mut inside, mut outside) = (0, 0);
    for (i, &px) in frame.iter().enumerate() {
        let (x, y) = (i % 640, i / 640);
        // A margin of 4 pixels around the box's edge, where scaling blurs.
        let near = |v: usize, lo: usize, len: usize| v + 4 >= lo && v < lo + len + 4;
        let well_in = x >= bx + 4 && x + 4 < bx + bw && y >= by + 4 && y + 4 < by + bh;
        if well_in && px > 180 {
            inside += 1;
        } else if !(near(x, bx, bw) && near(y, by, bh)) && px > 60 {
            outside += 1;
        }
    }
    let box_px = (bw - 8) * (bh - 8);
    assert!(inside * 100 >= box_px * 95, "{inside} of {box_px} lit");
    assert_eq!(outside, 0, "pixels lit outside the box");

    // Without the burn, the same frame of the source is black there.
    let source = ffmpeg(&[
        "-v",
        "error",
        "-ss",
        "3",
        "-i",
        mkv.to_str().unwrap(),
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-vf",
        "format=gray",
        "-f",
        "rawvideo",
        "-",
    ])
    .await;
    assert!(source.iter().all(|&px| px < 60), "the source has no box");

    // --- Asked again (a viewer switching subtitles): the session is
    // replaced, not added to.
    let (status, again) = app.json(Method::GET, &chosen, None).await;
    assert_eq!(status, 200, "{again}");
    assert_ne!(again["transcode_id"], burned["transcode_id"]);
    assert_eq!(
        app.json(Method::GET, &info_path, None).await.1["action"],
        "Remux",
        "a plan without the choice goes back to the remux"
    );
    let gone = app
        .http
        .get(format!("{}{master_url}", app.base))
        .header(COOKIE, &app.cookie)
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(gone, 404, "the first session ended");
    // T17: codec support alone is not a hardware report.
    server
        .transcoding
        .fake_rate(parlour_transcode::BackendKind::Software, Some(500_000_000));
    for hardware in [false, true] {
        let caps =
            json!({"hls":{"video":["h264","hevc"],"audio":["aac"]},"hardware_hevc":hardware});
        let (status, info) = app
            .json(Method::POST, &chosen, Some(json!({"caps":caps})))
            .await;
        assert_eq!(status, 200, "{info}");
        let url = info["stream_url"].as_str().unwrap();
        let list = String::from_utf8(app.ready(url).await).unwrap();
        assert!(list.contains("avc1."));
        assert_eq!(list.contains("hvc1."), hardware, "{list}");
        if hardware {
            let base = url.rsplit_once('/').unwrap().0;
            let variant = uris(&list)
                .into_iter()
                .find(|s| s.starts_with("hevc-"))
                .unwrap();
            let folder = variant.split('/').next().unwrap();
            let media = String::from_utf8(app.ready(&format!("{base}/{variant}")).await).unwrap();
            let init = media
                .split("URI=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap();
            let mut bytes = app.ready(&format!("{base}/{folder}/{init}")).await;
            assert!(bytes.windows(4).any(|b| b == b"hvc1"));
            bytes.extend(
                app.ready(&format!("{base}/{folder}/{}", uris(&media)[0]))
                    .await,
            );
            std::fs::write(&served, bytes).unwrap();
            ffmpeg(&[
                "-v",
                "error",
                "-c:v",
                "hevc",
                "-i",
                served.to_str().unwrap(),
                "-frames:v",
                "1",
                "-f",
                "null",
                "-",
            ])
            .await;
        }
    }
    let _ = std::fs::remove_dir_all(&fixtures);
}

//! T21 (D58): the streaming cache's budget.
//!
//! Checked, against the real server and a fresh database:
//! - the size setting: 50 GB until saved, strict and checked when saved,
//!   audited, and applied at once by a sweep;
//! - a sweep deletes copies whose row is gone, then the least recently
//!   used, until the cache fits; it leaves alone what isn't a copy;
//! - serving a copy (playlist, segment, subtitle) marks it used: it is
//!   in use for 15 minutes and kept over the size;
//! - a partly watched title's copy is kept over the size, and goes once
//!   the title is watched;
//! - under the free-space floor, pinned copies go too, Activity says so,
//!   and a notice stays up while the floor can't be met (D62);
//! - a remux that can't fit on the disk isn't started: the playlist
//!   answers 507 `cache_full`, its polls don't start it again, and
//!   starting the video again does;
//! - a copy that is gone from the disk is made again (R25-14);
//! - before a remux, room is made for its file's size.
//!
//! Copies are made by hand as sparse files, so hundreds of MB cost no
//! disk, and the disk the floor sees is set by the test
//! (`CacheState::fake_disk`). Remuxes run the real ffmpeg on 2 s films.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg/ffprobe on PATH.

use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use parlour_server::cache::GB;
use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};
use uuid::Uuid;

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";
const MB: u64 = 1_000_000;

/// An H.264/AAC MKV of `secs` seconds.
fn make_mkv(dir: &Path, name: &str, secs: u32) {
    std::fs::create_dir_all(dir).unwrap();
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=s=320x240:r=25:d={secs}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:duration={secs}"))
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "25",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(dir.join(name))
        .status()
        .expect("ffmpeg available");
    assert!(status.success(), "ffmpeg failed for {name}");
}

fn hours_ago(hours: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(hours * 3600)
}

fn set_mtime(path: &Path, when: SystemTime) {
    std::fs::File::open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

/// A ready remux of `file` by hand: its `.ready` stamp, a finished
/// playlist, a small init and segment, and a sparse segment of `bytes`,
/// all written `age` ago (the folder last).
fn seed_remux(cache: &Path, file: &FileRow, bytes: u64, age: SystemTime) {
    let dir = cache.join("remux").join(file.id.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let stamp = parlour_server::playback::remux_stamp(
        parlour_server::playback::RemuxSound::Copy,
        file.size_bytes,
        file.mtime,
        0,
    );
    std::fs::write(dir.join(".ready"), stamp).unwrap();
    std::fs::write(
        dir.join("playlist.m3u8"),
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:6\n#EXT-X-PLAYLIST-TYPE:EVENT\n\
         #EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:6.0,\nseg-00000.m4s\n#EXTINF:1.0,\nseg-00001.m4s\n\
         #EXT-X-ENDLIST\n",
    )
    .unwrap();
    std::fs::write(dir.join("init.mp4"), [0u8; 64]).unwrap();
    std::fs::write(dir.join("seg-00001.m4s"), [0u8; 64]).unwrap();
    let big = std::fs::File::create(dir.join("seg-00000.m4s")).unwrap();
    big.set_len(bytes).unwrap();
    drop(big);
    for name in [
        ".ready",
        "playlist.m3u8",
        "init.mp4",
        "seg-00001.m4s",
        "seg-00000.m4s",
    ] {
        set_mtime(&dir.join(name), age);
    }
    set_mtime(&dir, age);
}

/// A file of `bytes` (sparse) at `path`, and its folders, written `age` ago.
fn seed_file(path: &Path, bytes: u64, age: SystemTime) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let f = std::fs::File::create(path).unwrap();
    f.set_len(bytes).unwrap();
    drop(f);
    set_mtime(path, age);
    set_mtime(path.parent().unwrap(), age);
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FileRow {
    item_id: Uuid,
    id: Uuid,
    size_bytes: i64,
    mtime: DateTime<Utc>,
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

    async fn sweep(&self) -> Value {
        let (status, view) = self
            .json(reqwest::Method::POST, "/api/v1/admin/cache/sweep", None)
            .await;
        assert_eq!(status, 200, "{view}");
        view["last_sweep"].clone()
    }

    /// Status, error code and text of a GET.
    async fn fetch(&self, path: &str) -> (u16, Option<String>, String) {
        let resp = self
            .http
            .get(format!("{}{path}", self.base))
            .header(COOKIE, &self.cookie)
            .send()
            .await
            .expect("request");
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        let code = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"]["code"].as_str().map(str::to_string));
        (status, code, text)
    }

    /// playback-info for a remux: its playlist's URL.
    async fn stream_url(&self, item: Uuid) -> String {
        let (status, info) = self
            .json(
                reqwest::Method::GET,
                &format!("/api/v1/items/{item}/playback-info?client=web"),
                None,
            )
            .await;
        assert_eq!(status, 200, "{info}");
        assert_eq!(info["action"], "Remux", "{info}");
        info["stream_url"].as_str().unwrap().to_string()
    }

    /// Poll `url` until it answers `status` (and `code`, if given).
    async fn until(&self, url: &str, status: u16, code: Option<&str>, secs: u64) -> String {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let (s, c, text) = self.fetch(url).await;
            if s == status && (code.is_none() || c.as_deref() == code) {
                return text;
            }
            assert!(
                Instant::now() < deadline,
                "waited {secs}s for {status} {code:?}; last {s} {text}"
            );
            sleep(Duration::from_millis(200)).await;
        }
    }

    async fn notices(&self) -> Vec<Value> {
        let (status, notices) = self
            .json(reqwest::Method::GET, "/api/v1/admin/notices", None)
            .await;
        assert_eq!(status, 200);
        notices.as_array().cloned().unwrap_or_default()
    }

    async fn activity_kinds(&self) -> Vec<(String, String)> {
        let (status, page) = self
            .json(
                reqwest::Method::GET,
                "/api/v1/admin/activity?limit=100",
                None,
            )
            .await;
        assert_eq!(status, 200, "{page}");
        page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["kind"].as_str().unwrap().to_string(),
                    e["summary"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }
}

async fn index_rows(pool: &parlour_db::PgPool) -> Vec<(String, String, i64)> {
    sqlx::query_as("SELECT path, kind, bytes FROM cache_entries ORDER BY path")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn cache_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t21-{}", Uuid::new_v4()));
    let media = fixtures.join("media");
    let cache = fixtures.join("cache");
    for name in ["Alpha", "Bravo", "Charlie", "Delta"] {
        let folder = format!("{name} (2020)");
        make_mkv(&media.join(&folder), &format!("{folder}.mkv"), 2);
    }
    std::fs::write(
        media.join("Alpha (2020)").join("Alpha (2020).en.srt"),
        "1\n00:00:00,000 --> 00:00:01,500\nHello from the cache flow\n",
    )
    .unwrap();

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
    let playback = state.playback.clone();
    // Plenty of room: the floor stays out of it until it is the point.
    playback.cache.fake_disk(Some((900 * GB, 1000 * GB)));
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
    let app = App { base, http, cookie };

    // A library of the four films, granted to the admin's profile.
    let (_, profiles) = app
        .json(reqwest::Method::GET, "/api/v1/profiles", None)
        .await;
    let profile_id: Uuid = profiles[0]["id"].as_str().unwrap().parse().unwrap();
    let (status, _) = app
        .json(
            reqwest::Method::POST,
            &format!("/api/v1/profiles/{profile_id}/select"),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 200);
    let (status, lib) = app
        .json(
            reqwest::Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": [media.to_str().unwrap()]})),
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
    let file = |title: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_as::<_, FileRow>(
                "SELECT f.item_id, f.id, f.size_bytes, f.mtime
                 FROM media_files f JOIN media_items i ON i.id = f.item_id
                 WHERE i.title = $1",
            )
            .bind(title)
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|e| panic!("{title}: {e}"))
        }
    };
    let (alpha, bravo, charlie, delta) = (
        file("Alpha").await,
        file("Bravo").await,
        file("Charlie").await,
        file("Delta").await,
    );
    let remux_dir = |f: &FileRow| cache.join("remux").join(f.id.to_string());
    let watching = |item: Uuid, played: bool, position: i64| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, played)
                 VALUES ($1, $2, $4, 120000, $3)
                 ON CONFLICT (profile_id, item_id) DO UPDATE
                 SET played = EXCLUDED.played, position_ms = EXCLUDED.position_ms",
            )
            .bind(profile_id)
            .bind(item)
            .bind(played)
            .bind(position)
            .execute(&pool)
            .await
            .unwrap();
        }
    };

    // --- The setting: 50 GB until saved; strict when saved.
    let (status, view) = app
        .json(reqwest::Method::GET, "/api/v1/admin/cache", None)
        .await;
    assert_eq!(status, 200, "{view}");
    assert_eq!(
        (view["max_gb"].as_i64(), view["source"].as_str()),
        (Some(50), Some("default")),
        "{view}"
    );
    assert_eq!(view["last_sweep"], Value::Null, "{view}");
    assert_eq!(view["disk"]["free_bytes"].as_u64(), Some(900 * GB));
    assert_eq!(view["disk"]["floor_bytes"].as_u64(), Some(100 * GB));
    for bad in [json!({"max_gb": 0}), json!({"max_gb": 100_001})] {
        let (status, body) = app
            .json(reqwest::Method::PUT, "/api/v1/admin/cache", Some(bad))
            .await;
        assert_eq!(status, 400, "{body}");
    }
    let (status, body) = app
        .json(
            reqwest::Method::PUT,
            "/api/v1/admin/cache",
            Some(json!({"max_gb": 5, "folder": "/elsewhere"})),
        )
        .await;
    assert_eq!(status, 422, "unknown fields are refused: {body}");

    // --- A sweep: rows gone first, then the least recently used, until
    // it fits; the partly watched and what isn't a copy stay.
    seed_remux(&cache, &alpha, 400 * MB, hours_ago(3));
    seed_remux(&cache, &bravo, 400 * MB, hours_ago(2));
    seed_remux(&cache, &charlie, 400 * MB, hours_ago(4));
    watching(charlie.item_id, false, 30_000).await;
    let orphan_remux = cache.join("remux").join(Uuid::new_v4().to_string());
    seed_file(&orphan_remux.join("seg-00000.m4s"), MB, hours_ago(5));
    set_mtime(&orphan_remux, hours_ago(5));
    let orphan_audio = cache.join("audio-aac").join(Uuid::new_v4().to_string());
    seed_file(&orphan_audio.join("audio.m4a"), 1_000, hours_ago(5));
    let orphan_sub = cache
        .join("subtitles")
        .join(format!("{}.vtt", Uuid::new_v4()));
    seed_file(&orphan_sub, 1_000, hours_ago(5));
    let strays = [
        cache.join("remux").join("not-a-copy").join("file"),
        cache
            .join("live")
            .join(Uuid::new_v4().to_string())
            .join("seg.ts"),
        cache.join("exports").join("bundle.zip"),
    ];
    for stray in &strays {
        seed_file(stray, 1_000, hours_ago(9));
    }

    let (status, view) = app
        .json(
            reqwest::Method::PUT,
            "/api/v1/admin/cache",
            Some(json!({"max_gb": 1})),
        )
        .await;
    assert_eq!(status, 200, "{view}");
    assert_eq!(
        (view["max_gb"].as_i64(), view["source"].as_str()),
        (Some(1), Some("saved"))
    );
    assert_eq!(view["updated_by"], ADMIN);
    let s = &view["last_sweep"];
    assert_eq!(s["reason"], "settings", "{s}");
    assert_eq!(s["evicted_entries"], 4, "three orphans and Alpha: {s}");
    assert_eq!(s["evicted_orphans"], 3, "{s}");
    assert_eq!(s["evicted_pinned"], 0, "{s}");
    assert_eq!(s["entries"], 2, "{s}");
    assert_eq!(s["pinned_entries"], 1, "{s}");
    assert_eq!(s["size_met"], true, "{s}");
    assert_eq!(s["floor_met"], true, "{s}");
    assert!(!remux_dir(&alpha).exists(), "the least recently used went");
    assert!(remux_dir(&bravo).exists());
    assert!(
        remux_dir(&charlie).exists(),
        "the oldest, but partly watched"
    );
    assert!(!orphan_remux.exists() && !orphan_audio.exists() && !orphan_sub.exists());
    for stray in &strays {
        assert!(
            stray.exists(),
            "not a copy, left alone: {}",
            stray.display()
        );
    }
    let rows = index_rows(&pool).await;
    assert_eq!(
        rows.iter()
            .map(|(p, k, _)| (p.clone(), k.clone()))
            .collect::<Vec<_>>(),
        {
            let mut want = vec![
                (format!("remux/{}", bravo.id), "remux".to_string()),
                (format!("remux/{}", charlie.id), "remux".to_string()),
            ];
            want.sort();
            want
        },
        "the index follows the disk"
    );
    assert!(
        rows.iter().all(|(_, _, b)| *b > 400 * MB as i64),
        "{rows:?}"
    );
    assert!(
        app.activity_kinds().await.contains(&(
            "playback.cache_settings".to_string(),
            "Streaming cache size set to 1 GB".to_string()
        )),
        "the setting is audited"
    );

    // --- Serving a copy marks it used: in use, it stays over the size.
    let bravo_url = app.stream_url(bravo.item_id).await;
    let text = app.until(&bravo_url, 200, None, 10).await;
    assert!(text.contains("#EXT-X-ENDLIST"), "{text}");
    let seg_url = bravo_url.replace("playlist.m3u8", "seg-00001.m4s");
    let (status, _, _) = app.fetch(&seg_url).await;
    assert_eq!(status, 200);
    let bravo_key = format!("remux/{}", bravo.id);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let (used,): (DateTime<Utc>,) =
            sqlx::query_as("SELECT last_used_at FROM cache_entries WHERE path = $1")
                .bind(&bravo_key)
                .fetch_one(&pool)
                .await
                .unwrap();
        if Utc::now() - used < chrono::Duration::seconds(60) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the use was never written: {used}"
        );
        sleep(Duration::from_millis(100)).await;
    }
    std::fs::File::options()
        .write(true)
        .open(remux_dir(&bravo).join("seg-00000.m4s"))
        .unwrap()
        .set_len(700 * MB)
        .unwrap();
    let s = app.sweep().await;
    assert_eq!(s["evicted_entries"], 0, "in use and partly watched: {s}");
    assert_eq!(s["size_met"], false, "{s}");
    assert_eq!(s["in_use_entries"], 1, "{s}");
    assert_eq!(s["pinned_entries"], 1, "{s}");

    // --- Watched to the end, the title's copy is no longer pinned. Partly
    // watched a second time, it still is (D183).
    for (position, evicted) in [(30_000, 0), (120_000, 1)] {
        watching(charlie.item_id, true, position).await;
        let s = app.sweep().await;
        assert_eq!(s["evicted_entries"], evicted, "{s}");
        assert_eq!(s["size_met"], evicted == 1, "{s}");
    }
    assert!(!remux_dir(&charlie).exists());
    assert!(remux_dir(&bravo).exists(), "in use");

    // --- D141: a copy made for a phone to keep stays for a day.
    let [kept, old] =
        ["download", "download-aac"].map(|f| cache.join(f).join(alpha.id.to_string()));
    for (dir, hours) in [(&kept, 23), (&old, 25)] {
        seed_file(&dir.join("video.mp4"), 400 * MB, hours_ago(hours));
        set_mtime(dir, hours_ago(hours));
    }
    let s = app.sweep().await;
    assert_eq!(s["evicted_entries"], 1, "{s}");
    assert!(kept.exists() && !old.exists());
    std::fs::remove_dir_all(&kept).unwrap();

    // --- An extracted subtitle is a copy too.
    let (track_id,): (Uuid,) = sqlx::query_as("SELECT id FROM subtitle_tracks WHERE file_id = $1")
        .bind(alpha.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, _, vtt) = app.fetch(&format!("/api/v1/subtitles/{track_id}")).await;
    assert_eq!(status, 200, "{vtt}");
    assert!(vtt.starts_with("WEBVTT"), "{vtt}");
    let s = app.sweep().await;
    assert_eq!(s["evicted_entries"], 0, "{s}");
    let sub_key = format!("subtitles/{track_id}.vtt");
    assert!(
        index_rows(&pool)
            .await
            .iter()
            .any(|(p, k, b)| *p == sub_key && k == "subtitle" && *b > 0),
        "{:?}",
        index_rows(&pool).await
    );

    // --- Under the floor, pinned copies go too (D62), Activity says so,
    // and a notice stays up while the floor can't be met.
    seed_remux(&cache, &delta, 400 * MB, hours_ago(1));
    watching(delta.item_id, false, 30_000).await;
    playback.cache.fake_disk(Some((50 * GB, 1000 * GB)));
    let s = app.sweep().await;
    assert_eq!(s["evicted_pinned"], 1, "{s}");
    assert_eq!(s["floor_met"], false, "{s}");
    assert!(
        !remux_dir(&delta).exists(),
        "pinned, but the floor comes first"
    );
    assert!(remux_dir(&bravo).exists(), "in use, whatever the floor");
    let floor_notice = |notices: &[Value]| notices.iter().any(|n| n["kind"] == "cache_floor");
    let notices = app.notices().await;
    assert!(floor_notice(&notices), "{notices:?}");
    assert!(
        app.activity_kinds()
            .await
            .iter()
            .any(|(k, s)| k == "playback.cache_cleared" && s.contains("1 partly watched")),
        "pinned copies deleted are audited"
    );
    playback.cache.fake_disk(Some((500 * GB, 1000 * GB)));
    let s = app.sweep().await;
    assert_eq!(s["floor_met"], true, "{s}");
    assert!(!floor_notice(&app.notices().await), "the notice clears");

    // --- No room on the disk for a remux: not started, and said so,
    // until the video is started again.
    playback.cache.fake_disk(Some((500 * MB, 1000 * GB)));
    let delta_url = app.stream_url(delta.item_id).await;
    let body = app.until(&delta_url, 507, Some("cache_full"), 10).await;
    assert!(body.contains("free space"), "{body}");
    playback.cache.fake_disk(Some((900 * GB, 1000 * GB)));
    for _ in 0..3 {
        let (status, code, _) = app.fetch(&delta_url).await;
        assert_eq!(
            (status, code.as_deref()),
            (507, Some("cache_full")),
            "a poll doesn't start it again"
        );
        sleep(Duration::from_millis(200)).await;
    }
    assert!(!remux_dir(&delta).exists(), "nothing was written");
    let delta_url = app.stream_url(delta.item_id).await;
    let text = app.until(&delta_url, 200, None, 30).await;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut text = text;
    while !text.contains("#EXT-X-ENDLIST") {
        assert!(Instant::now() < deadline, "the remux never ended: {text}");
        sleep(Duration::from_millis(250)).await;
        text = app.until(&delta_url, 200, None, 10).await;
    }

    // --- R25-14: a copy this server made is gone, by a sweep or by hand.
    // It is made again.
    std::fs::remove_dir_all(remux_dir(&delta)).unwrap();
    let delta_url = app.stream_url(delta.item_id).await;
    let text = app.until(&delta_url, 200, None, 30).await;
    assert!(text.contains("#EXTINF"), "{text}");

    // --- Before a remux, room for its file's size.
    seed_remux(&cache, &alpha, 500 * MB, hours_ago(5));
    sqlx::query("UPDATE media_files SET size_bytes = $1 WHERE id = $2")
        .bind((600 * MB) as i64)
        .bind(charlie.id)
        .execute(&pool)
        .await
        .unwrap();
    let charlie_url = app.stream_url(charlie.item_id).await;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let text = app.until(&charlie_url, 200, None, 30).await;
        if text.contains("#EXT-X-ENDLIST") {
            break;
        }
        assert!(Instant::now() < deadline, "the remux never ended: {text}");
        sleep(Duration::from_millis(250)).await;
    }
    assert!(
        !remux_dir(&alpha).exists(),
        "the least recently used made room"
    );
    let (_, view) = app
        .json(reqwest::Method::GET, "/api/v1/admin/cache", None)
        .await;
    let s = &view["last_sweep"];
    assert_eq!(s["reason"], "remux", "{s}");
    assert_eq!(s["evicted_entries"], 1, "{s}");

    let _ = std::fs::remove_dir_all(&fixtures);
}

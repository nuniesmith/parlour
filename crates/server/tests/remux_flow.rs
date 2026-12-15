//! T20: the remux path (review H1, M4; STREAMING.md S-1).
//!
//! Checked:
//! - a remux's playlist is served while ffmpeg is still writing it, as a
//!   growing event playlist that starts at the beginning, and it ends
//!   with `#EXT-X-ENDLIST`; playback-info carries the file's length;
//! - a file changed in place is never served its old copy, not even to
//!   the first request after the change;
//! - a segment request never starts a remux;
//! - a remux that failed answers `conversion_failed`, isn't run again on
//!   every poll, and runs again once its file changes; HEVC is tagged
//!   `hvc1`;
//! - at most `MAX_REMUXES` run at once: the next one waits, and says so;
//! - T30: a remux whose ffmpeg stops making progress is stopped within
//!   the stall limit (shortened here), fails saying why, and the remux
//!   queued behind it starts;
//! - T12: running remuxes nobody asks about give their slots to a queued
//!   one once unasked for the limit (shortened here); their folders go,
//!   and asked again, they start afresh. Asked about, a remux keeps its
//!   slot.
//!
//! The ffmpeg the server runs is a script (`PARLOUR_FFMPEG`, set once
//! before the server starts) that picks by the file's name: the real
//! ffmpeg, slowed to real time, for "Grow"; a failure that writes down
//! its arguments for "Broken"; a slow failure that reports progress for
//! "Queue"; one progress block and then a sleep, for "Stall"; progress
//! twice a second for ever, for "Idle". Anything
//! that isn't a remux goes to the real ffmpeg.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg/ffprobe on PATH.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use reqwest::header::{CACHE_CONTROL, COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";
/// The stall limit here, for the 120 s the server has.
const STALL: Duration = Duration::from_secs(3);

/// An H.264/AAC MKV of `secs` seconds, a keyframe every second.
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

/// The test's ffmpeg: see the module comment.
fn write_ffmpeg_script(path: &Path, log: &Path) {
    let script = format!(
        r#"#!/bin/sh
case "$*" in
  *playlist.m3u8*)
    case "$*" in
      *Broken*) printf '%s\n' "$*" >> '{log}'; exit 1 ;;
      *Queue*)
        for t in 1 2 3 4 5 6 7 8; do
          printf 'out_time_us=%s\nprogress=continue\n' "$t"; sleep 0.5
        done
        exit 1 ;;
      *Stall*)
        printf 'out_time_us=1000\nprogress=continue\n'
        echo 'stand-in: the source stopped answering' >&2
        echo $$ >> '{pids}'
        exec sleep 600 ;;
      *Idle*)
        echo $$ >> '{idle}'
        t=0; while :; do t=$((t+500000)); printf 'out_time_us=%s\nprogress=continue\n' $t; sleep 0.5; done ;;
      *Grow*) exec ffmpeg -re "$@" ;;
    esac ;;
esac
exec ffmpeg "$@"
"#,
        log = log.display(),
        pids = log.with_extension("pids").display(),
        idle = log.with_extension("idle").display()
    );
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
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

    /// One look at a playlist: status, the JSON error code (503 and
    /// errors), the text (200), and its Cache-Control.
    async fn playlist(&self, url: &str) -> (u16, Option<String>, String, Option<String>) {
        let resp = self.get(url).await;
        let status = resp.status().as_u16();
        let cache = resp
            .headers()
            .get(CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let text = resp.text().await.unwrap_or_default();
        let code = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"]["code"].as_str().map(str::to_string));
        (status, code, text, cache)
    }

    async fn stream_url(&self, item: &str) -> (String, Value) {
        let (status, info) = self
            .json(
                reqwest::Method::GET,
                &format!("/api/v1/items/{item}/playback-info?client=web"),
                None,
            )
            .await;
        assert_eq!(status, 200, "{info}");
        assert_eq!(info["action"], "Remux", "{info}");
        (info["stream_url"].as_str().unwrap().to_string(), info)
    }

    /// Poll a growing playlist until it ends, within `secs`; its last text.
    async fn until_ended(&self, url: &str, secs: u64) -> String {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let (status, _, text, _) = self.playlist(url).await;
            assert_eq!(status, 200, "{text}");
            if text.contains("#EXT-X-ENDLIST") {
                return text;
            }
            assert!(Instant::now() < deadline, "the remux never ended: {text}");
            sleep(Duration::from_millis(500)).await;
        }
    }

    /// Poll a playlist until it answers `code` (an error code) or 200 (no
    /// code), within `secs`; the codes seen on the way.
    async fn until(&self, url: &str, want: Option<&str>, secs: u64) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        let mut seen = Vec::new();
        loop {
            let (status, code, text, _) = self.playlist(url).await;
            let label = code.clone().unwrap_or_else(|| status.to_string());
            if seen.last() != Some(&label) {
                seen.push(label);
            }
            if code.as_deref() == want && (want.is_some() || status == 200) {
                return seen;
            }
            assert!(
                Instant::now() < deadline,
                "waited {secs}s for {want:?}; saw {seen:?}, last {status} {text}"
            );
            sleep(Duration::from_millis(250)).await;
        }
    }
}

/// The cache folder beside the log.
fn fixtures_cache(log: &Path) -> std::path::PathBuf {
    log.parent().unwrap().join("cache")
}

fn runs(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn remux_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t20-{}", uuid::Uuid::new_v4()));
    let media = fixtures.join("media");
    let log = fixtures.join("broken-runs.log");
    let script = fixtures.join("ffmpeg.sh");
    std::fs::create_dir_all(&fixtures).unwrap();
    write_ffmpeg_script(&script, &log);
    // Set before anything else runs: the server reads it at every job.
    std::env::set_var("PARLOUR_FFMPEG", &script);

    make_mkv(
        &media.join("Grow Movie (2020)"),
        "Grow Movie (2020).mkv",
        14,
    );
    make_mkv(
        &media.join("Broken Movie (2020)"),
        "Broken Movie (2020).mkv",
        2,
    );
    for n in ["One", "Two", "Three", "Four"] {
        let name = format!("Queue {n} (2020)");
        make_mkv(&media.join(&name), &format!("{name}.mkv"), 2);
    }
    for n in ["One", "Two", "Three"] {
        let name = format!("Stall {n} (2020)");
        make_mkv(&media.join(&name), &format!("{name}.mkv"), 2);
    }
    for n in ["One", "Two", "Three"] {
        let name = format!("Idle {n} (2020)");
        make_mkv(&media.join(&name), &format!("{name}.mkv"), 2);
    }
    make_mkv(
        &media.join("Later Movie (2020)"),
        "Later Movie (2020).mkv",
        2,
    );
    make_mkv(
        &media.join("After Movie (2020)"),
        "After Movie (2020).mkv",
        2,
    );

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
    let playback = std::sync::Arc::get_mut(&mut state.playback).expect("fresh playback state");
    playback.configure(fixtures.join("cache"), None);
    // T30: every remux here reports progress at least once a second, but
    // a "Stall" one.
    playback.set_remux_stall(STALL);
    let state_ref = state.clone();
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

    // --- A growing playlist: served from its first segment, from the
    // start, never cached, until it ends.
    let (grow_url, grow_info) = app.stream_url(&item("Grow Movie")).await;
    let length = grow_info["duration_ms"]
        .as_i64()
        .expect("the file's length");
    assert!((13_000..=15_500).contains(&length), "{grow_info}");
    let seen = app.until(&grow_url, None, 30).await;
    assert_eq!(
        seen.first().map(String::as_str),
        Some("remux_running"),
        "{seen:?}"
    );
    let (status, _, growing, cache) = app.playlist(&grow_url).await;
    assert_eq!(status, 200);
    assert_eq!(cache.as_deref(), Some("no-cache"));
    let lines: Vec<&str> = growing.lines().collect();
    assert_eq!(
        lines[..2],
        ["#EXTM3U", "#EXT-X-START:TIME-OFFSET=0"],
        "{growing}"
    );
    assert!(growing.contains("#EXT-X-PLAYLIST-TYPE:EVENT"), "{growing}");
    assert!(growing.contains("#EXTINF:"), "{growing}");
    assert!(
        !growing.contains("#EXT-X-ENDLIST"),
        "the playlist was served only once the remux had finished: {growing}"
    );
    for asset in ["init.mp4", "seg-00000.m4s"] {
        let resp = app.get(&grow_url.replace("playlist.m3u8", asset)).await;
        assert_eq!(resp.status(), 200, "{asset}");
        assert!(!resp.bytes().await.unwrap().is_empty(), "{asset}");
    }
    let finished = app.until_ended(&grow_url, 60).await;
    assert!(finished.matches("#EXTINF:").count() >= 3, "{finished}");
    assert!(
        finished.contains("#EXT-X-START:TIME-OFFSET=0"),
        "{finished}"
    );

    // --- The file changes in place (a rescan records its new mtime). The
    // finished copy of the file as it was is never served for it, not
    // even to the first request, which starts the new run while the old
    // files are still on disk. (The same holds for every copy made before
    // T20, whose stamp no longer matches.) The new run grows as before.
    let (grow_file,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM media_files WHERE path LIKE '%Grow Movie%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("UPDATE media_files SET mtime = mtime + interval '1 second' WHERE id = $1")
        .bind(grow_file)
        .execute(&pool)
        .await
        .unwrap();
    let (status, code, text, _) = app.playlist(&grow_url).await;
    assert_eq!(
        (status, code.as_deref()),
        (503, Some("remux_running")),
        "the copy of the file as it was is served: {text}"
    );
    app.until(&grow_url, None, 30).await;
    let (status, _, regrowing, _) = app.playlist(&grow_url).await;
    assert_eq!(status, 200);
    assert!(
        !regrowing.contains("#EXT-X-ENDLIST"),
        "not the new run's playlist: {regrowing}"
    );
    app.until_ended(&grow_url, 60).await;

    // --- A broken file: one ffmpeg run per change of the file, and the
    // player is told. Its video stream is recorded as HEVC, so the run
    // asks for the `hvc1` tag.
    let (broken_file,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM media_files WHERE path LIKE '%Broken Movie%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("UPDATE media_streams SET codec = 'hevc' WHERE file_id = $1 AND kind = 'video'")
        .bind(broken_file)
        .execute(&pool)
        .await
        .unwrap();
    // A segment request reads; it starts nothing.
    let resp = app
        .get(&format!("/api/v1/stream/{broken_file}/hls/seg-00000.m4s"))
        .await;
    assert_eq!(resp.status(), 404);
    sleep(Duration::from_millis(300)).await;
    assert!(runs(&log).is_empty(), "{:?}", runs(&log));

    let broken = item("Broken Movie");
    let (broken_url, _) = app.stream_url(&broken).await;
    app.until(&broken_url, Some("conversion_failed"), 15).await;
    let resp = app.get(&broken_url).await;
    assert_eq!(resp.status(), 500);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(
        body["error"]["message"],
        "this video could not be prepared for the browser"
    );
    // Asked again, and played again: still failed, and not run again.
    for _ in 0..5 {
        let (status, code, _, _) = app.playlist(&broken_url).await;
        assert_eq!((status, code.as_deref()), (500, Some("conversion_failed")));
    }
    app.stream_url(&broken).await;
    sleep(Duration::from_millis(500)).await;
    let first = runs(&log);
    assert_eq!(first.len(), 1, "one run, not one per poll: {first:?}");
    assert!(first[0].contains("-tag:v hvc1"), "{}", first[0]);
    assert!(
        first[0].contains("-hls_playlist_type event"),
        "{}",
        first[0]
    );
    // The file changes (as a rescan records it): one more try.
    sqlx::query("UPDATE media_files SET mtime = mtime + interval '1 second' WHERE id = $1")
        .bind(broken_file)
        .execute(&pool)
        .await
        .unwrap();
    app.until(&broken_url, Some("conversion_failed"), 15).await;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(runs(&log).len(), 2, "{:?}", runs(&log));

    // --- The cap: three run, the fourth waits for a slot, then runs.
    let mut queue_urls = Vec::new();
    for n in ["One", "Two", "Three", "Four"] {
        queue_urls.push(app.stream_url(&item(&format!("Queue {n}"))).await.0);
    }
    assert_eq!(parlour_server::playback::MAX_REMUXES, 3);
    for url in &queue_urls[..3] {
        let (status, code, _, _) = app.playlist(url).await;
        assert_eq!((status, code.as_deref()), (503, Some("remux_running")));
    }
    let (status, code, text, _) = app.playlist(&queue_urls[3]).await;
    assert_eq!(
        (status, code.as_deref()),
        (503, Some("remux_queued")),
        "{text}"
    );
    let seen = app
        .until(&queue_urls[3], Some("conversion_failed"), 30)
        .await;
    assert_eq!(
        seen,
        ["remux_queued", "remux_running", "conversion_failed"],
        "queued, then run once a slot was free"
    );

    // --- T30: three remuxes stall, holding every slot; a fourth waits
    // behind them. Each stalled one is stopped within the limit and fails
    // saying why, its ffmpeg is gone, and the one behind starts and ends.
    let mut stall_urls = Vec::new();
    for n in ["One", "Two", "Three"] {
        stall_urls.push(app.stream_url(&item(&format!("Stall {n}"))).await.0);
    }
    let (after_url, _) = app.stream_url(&item("After Movie")).await;
    let started = Instant::now();
    let (status, code, text, _) = app.playlist(&after_url).await;
    assert_eq!(
        (status, code.as_deref()),
        (503, Some("remux_queued")),
        "{text}"
    );
    for url in &stall_urls {
        let (status, code, _, _) = app.playlist(url).await;
        assert_eq!((status, code.as_deref()), (503, Some("remux_running")));
    }
    for url in &stall_urls {
        app.until(url, Some("conversion_failed"), 15).await;
    }
    let took = started.elapsed();
    assert!(
        took >= STALL - Duration::from_millis(500) && took < STALL * 3,
        "stopped after {took:?}, for a limit of {STALL:?}"
    );
    // A 2 s copy: it may be done already.
    app.until(&after_url, None, 15).await;
    assert!(app
        .until_ended(&after_url, 15)
        .await
        .contains("#EXT-X-ENDLIST"));

    // Why, in the log's and `.failed`'s words: the limit, then the
    // stand-in's last line on stderr.
    let (stall_file,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM media_files WHERE path LIKE '%Stall One%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let failed = std::fs::read_to_string(
        fixtures
            .join("cache/remux")
            .join(stall_file.to_string())
            .join(".failed"),
    )
    .expect(".failed written");
    assert_eq!(
        failed,
        "no progress for 3 s: stand-in: the source stopped answering"
    );
    // The stalled ffmpegs were killed, not left reading.
    let pids = std::fs::read_to_string(log.with_extension("pids")).unwrap();
    assert_eq!(pids.lines().count(), 3, "{pids}");
    for pid in pids.lines() {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = stat.rsplit(") ").next().and_then(|s| s.chars().next());
        assert!(
            matches!(state, None | Some('Z')),
            "the stalled ffmpeg {pid} still runs: {stat}"
        );
    }
    // A failure sticks for its stamp: asked again, it isn't run again.
    app.stream_url(&item("Stall One")).await;
    let (status, code, _, _) = app.playlist(&stall_urls[0]).await;
    assert_eq!((status, code.as_deref()), (500, Some("conversion_failed")));
    sleep(Duration::from_millis(300)).await;
    let pids = std::fs::read_to_string(log.with_extension("pids")).unwrap();
    assert_eq!(pids.lines().count(), 3, "run again: {pids}");

    // --- T12: three remuxes run on with nobody asking about them,
    // holding every slot. With a fourth queued, they give way once
    // unasked for the limit; one still asked about keeps its slot.
    state_ref
        .playback
        .set_remux_abandoned(Duration::from_secs(3));
    let mut idle_urls = Vec::new();
    for n in ["One", "Two", "Three"] {
        let (url, _) = app.stream_url(&item(&format!("Idle {n}"))).await;
        let (status, code, _, _) = app.playlist(&url).await;
        assert_eq!((status, code.as_deref()), (503, Some("remux_running")));
        idle_urls.push(url);
    }
    let (later_url, _) = app.stream_url(&item("Later Movie")).await;
    let (status, code, _, _) = app.playlist(&later_url).await;
    assert_eq!((status, code.as_deref()), (503, Some("remux_queued")));
    // "Idle One" is watched: asked about every half second.
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        let (status, code, _, _) = app.playlist(&idle_urls[0]).await;
        assert_eq!((status, code.as_deref()), (503, Some("remux_running")));
        sleep(Duration::from_millis(500)).await;
    }
    // One unwatched remux gave way, and the queued one ran. Only one:
    // once nothing waits, the other runs on.
    app.until(&later_url, None, 15).await;
    let cache = fixtures_cache(&log);
    let folder = |title: String| {
        let (pool, cache) = (pool.clone(), cache.clone());
        async move {
            let (id,): (uuid::Uuid,) =
                sqlx::query_as("SELECT id FROM media_files WHERE path LIKE '%' || $1 || '%'")
                    .bind(title)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            cache.join("remux").join(id.to_string())
        }
    };
    assert!(folder("Idle One".into()).await.exists());
    let mut gone = Vec::new();
    for (i, n) in [(1, "Two"), (2, "Three")] {
        if !folder(format!("Idle {n}")).await.exists() {
            gone.push(i);
        }
    }
    assert_eq!(gone.len(), 1, "{gone:?}");
    // Its FFmpeg is gone.
    sleep(Duration::from_millis(500)).await;
    let idle_pids = std::fs::read_to_string(log.with_extension("idle")).unwrap();
    let alive: Vec<&str> = idle_pids
        .lines()
        .filter(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            !matches!(
                stat.rsplit(") ").next().and_then(|s| s.chars().next()),
                None | Some('Z')
            )
        })
        .collect();
    assert_eq!(alive.len(), 2, "{idle_pids}");
    // Asked again, the abandoned one starts afresh (once a slot frees:
    // the unwatched one left gives way to it if need be).
    let (status, code, _, _) = app.playlist(&idle_urls[gone[0]]).await;
    assert_eq!(status, 503, "{code:?}");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let started = std::fs::read_to_string(log.with_extension("idle"))
            .unwrap()
            .lines()
            .count();
        if started == 4 {
            break;
        }
        assert!(Instant::now() < deadline, "{started} idle runs started");
        sleep(Duration::from_millis(200)).await;
    }

    let _ = std::fs::remove_dir_all(&fixtures);
}

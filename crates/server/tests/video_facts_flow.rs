//! T29: the scan records each video's bit depth, Dolby Vision record,
//! frame rate and rotation; it probes again, once, what an older probe
//! read; and a probe that hangs is stopped (R8). Playback plans from what
//! it recorded.
//!
//! The ffprobe the scan runs is a script (`PARLOUR_FFPROBE`) that prints
//! the real ffprobe output kept in `crates/catalog/tests/fixtures/ffprobe`,
//! chosen by the film's name, and writes down every file it is asked
//! about. The films are a few bytes each: nothing but the script reads
//! them, and no plan here starts a job. Checked:
//! - the first scan stores the facts each fixture holds, and the probe's
//!   version; a second scan probes nothing;
//! - after the facts and versions are wiped, as the rows of a catalog
//!   from before T29 are, playback plans as before T29; the next scan
//!   probes every file again, once, keeping their subtitle tracks' ids,
//!   segment detection and fingerprint;
//! - a file whose probe fails then keeps its streams and old version, and
//!   is probed again at the following scan;
//! - a probe that hangs is stopped at the limit, and is a probe error
//!   that isn't tried again while the file is unchanged; such a file,
//!   once an older probe's, gets its streams when it reads;
//! - playback-info refuses 10-bit H.264 to a report without H.264 in
//!   `ten_bit`, and Dolby Vision profile 5 to a client that doesn't
//!   report Dolby Vision, sent or not, saying why; it plays both where
//!   the report says it can, and profile 8 where HDR10 plays.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database). Runs no ffmpeg or ffprobe.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";

/// Each scan's limit on one probe. The script answers in milliseconds.
const LIMIT: Duration = Duration::from_secs(3);

/// The films, and the fixture the script prints for each.
const FILMS: [(&str, &str); 8] = [
    ("Plain Film (2020).mkv", "h264-8bit-23.976"),
    ("Anime Film (2020).mkv", "h264-10bit"),
    ("Bright Film (2020).mkv", "hevc-hdr10"),
    ("Broadcast Film (2020).mkv", "hevc-hlg"),
    ("Vision Five Film (2020).mp4", "dv-profile5"),
    ("Vision Seven Film (2020).mp4", "dv-profile7"),
    ("Vision Eight Film (2020).mp4", "dv-profile8.1"),
    ("Phone Film (2020).mp4", "phone-rotated-59.94"),
];

/// What the first video stream's row holds: HDR format, bit depth, Dolby
/// Vision profile and base layer, frame rate, rotation.
type Facts = (
    Option<String>,
    Option<i32>,
    Option<i32>,
    Option<i32>,
    Option<f64>,
    Option<i32>,
);

/// The facts each film's fixture holds, as the scan stores them.
fn expected(file: &str) -> Facts {
    let dv = Some("Dolby Vision".to_string());
    match file {
        "Plain Film (2020).mkv" => (None, Some(8), None, None, Some(23.976), Some(0)),
        "Anime Film (2020).mkv" => (None, Some(10), None, None, Some(23.976), Some(0)),
        "Bright Film (2020).mkv" => (
            Some("HDR10".into()),
            Some(10),
            None,
            None,
            Some(23.976),
            Some(0),
        ),
        "Broadcast Film (2020).mkv" => (
            Some("HLG".into()),
            Some(10),
            None,
            None,
            Some(50.0),
            Some(0),
        ),
        "Vision Five Film (2020).mp4" => (dv, Some(10), Some(5), Some(0), Some(23.976), Some(0)),
        "Vision Seven Film (2020).mp4" => (dv, Some(10), Some(7), Some(6), Some(23.976), Some(0)),
        "Vision Eight Film (2020).mp4" => (dv, Some(10), Some(8), Some(1), Some(23.976), Some(0)),
        "Phone Film (2020).mp4" => (None, Some(8), None, None, Some(59.94), Some(90)),
        other => panic!("no facts for {other}"),
    }
}

/// The test's ffprobe: see the module comment. `fail-plain` beside it
/// makes the Plain Film's probe fail; the Stuck Film's hangs, writing its
/// process id to `stuck.pid`, until `unstuck` is beside it.
fn write_ffprobe_script(dir: &Path, fixtures: &Path) -> PathBuf {
    let mut cases = String::new();
    for (file, fixture) in FILMS {
        cases.push_str(&format!("  '{file}') fixture='{fixture}' ;;\n"));
    }
    let script = format!(
        r#"#!/bin/sh
for arg; do file=$arg; done
name=$(basename "$file")
printf '%s\n' "$name" >> '{dir}/probes.log'
case "$name" in
{cases}  'Stuck Film (2020).mkv')
    if [ -e '{dir}/unstuck' ]; then
      fixture='h264-8bit-23.976'
    else
      echo $$ > '{dir}/stuck.pid'
      exec sleep 20
    fi ;;
  *) echo "no fixture for $name" >&2; exit 1 ;;
esac
if [ "$name" = 'Plain Film (2020).mkv' ] && [ -e '{dir}/fail-plain' ]; then
  echo 'the disk stopped answering' >&2
  exit 1
fi
exec cat '{fixtures}/'"$fixture"'.json'
"#,
        dir = dir.display(),
        fixtures = fixtures.display(),
    );
    let path = dir.join("ffprobe.sh");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The files the script has been asked about so far.
fn probed(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("probes.log"))
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// A film of a few bytes, in a folder of its own.
fn place_film(media: &Path, file: &str) {
    let folder = media.join(file.rsplit_once('.').unwrap().0);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(file), b"not a real film").unwrap();
}

/// Whether process `pid` is still running: not gone, and not a zombie
/// waiting to be reaped.
fn running(pid: &str) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat
            .rsplit_once(") ")
            .map(|(_, rest)| !rest.starts_with('Z'))
            .unwrap_or(true),
        Err(_) => false,
    }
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

    /// Playback-info with no report: the table plans.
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
        self.json(
            reqwest::Method::POST,
            &format!("/api/v1/items/{item}/playback-info?client=web"),
            Some(json!({ "caps": caps })),
        )
        .await
    }

    /// Start playing `file` of `item` and return the session's plan, as
    /// Now Playing reads it.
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

/// A report that plays H.264 and HEVC with AAC from MP4 and Matroska
/// files, decodes the codecs in `ten_bit` at 10 bits, and shows `hdr`.
fn device(ten_bit: &[&str], hdr: &[&str]) -> Value {
    let format = |container: &str| json!({"container": container, "video": ["h264", "hevc"], "audio": ["aac"]});
    json!({
        "direct": [format("mp4"), format("matroska")],
        "hls": {"video": ["h264", "hevc"], "audio": ["aac"]},
        "ten_bit": ten_bit,
        "hdr": hdr
    })
}

/// `(action, reason)` of a playback-info answer.
fn plan(info: &Value) -> (&str, &str) {
    (
        info["action"].as_str().unwrap_or("?"),
        info["reason"].as_str().unwrap_or("?"),
    )
}

/// The refusal's message, after checking it is one.
fn refusal(status: u16, answer: &Value) -> String {
    assert_eq!(status, 422, "{answer}");
    assert_eq!(answer["error"]["code"], "unplayable", "{answer}");
    answer["error"]["message"].as_str().unwrap().to_string()
}

/// Each film's first video stream, by file name.
async fn video_facts(pool: &parlour_db::PgPool) -> Vec<(String, Facts)> {
    let rows: Vec<(String, Facts)> = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            Option<i32>,
            Option<i32>,
            Option<i32>,
            Option<f64>,
            Option<i32>,
        ),
    >(
        "SELECT DISTINCT ON (f.id) f.relative_path, s.hdr_format, s.bit_depth, s.dv_profile,
                s.dv_compat, s.frame_rate, s.rotation
         FROM media_files f JOIN media_streams s ON s.file_id = f.id AND s.kind = 'video'
         ORDER BY f.id, s.stream_index",
    )
    .fetch_all(pool)
    .await
    .unwrap()
    .into_iter()
    .map(|(path, hdr, depth, profile, compat, rate, turn)| {
        let file = path.rsplit('/').next().unwrap().to_string();
        (file, (hdr, depth, profile, compat, rate, turn))
    })
    .collect();
    let mut rows = rows;
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

/// Each file's probe version and error, by file name.
async fn versions(pool: &parlour_db::PgPool) -> Vec<(String, i32, Option<String>)> {
    let mut rows: Vec<(String, i32, Option<String>)> =
        sqlx::query_as("SELECT relative_path, probe_version, probe_error FROM media_files")
            .fetch_all(pool)
            .await
            .unwrap();
    for row in &mut rows {
        row.0 = row.0.rsplit('/').next().unwrap().to_string();
    }
    rows.sort();
    rows
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn video_facts_flow() {
    let dir = std::env::temp_dir().join(format!("parlour-t29-{}", uuid::Uuid::new_v4()));
    let media = dir.join("media");
    std::fs::create_dir_all(&media).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../catalog/tests/fixtures/ffprobe");
    assert!(fixtures.join("dv-profile5.json").is_file(), "{fixtures:?}");
    let script = write_ffprobe_script(&dir, &fixtures);
    // Set before anything else runs: the scan reads it at every probe.
    std::env::set_var("PARLOUR_FFPROBE", &script);
    for (file, _) in FILMS {
        place_film(&media, file);
    }
    // A subtitle beside the Plain Film, whose id must outlive a re-probe.
    std::fs::write(
        media.join("Plain Film (2020)/Plain Film (2020).en.srt"),
        b"1\n00:00:00,000 --> 00:00:01,000\nHello\n",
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
        .configure(dir.join("cache"), None);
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
    let (status, lib) = app
        .json(
            reqwest::Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": [media.to_str().unwrap()]})),
        )
        .await;
    assert_eq!(status, 201, "{lib}");
    let library = lib["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .json(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{library}/access"),
            Some(json!({"profile_id": profile_id})),
        )
        .await;
    assert_eq!(status, 204);
    let library_id: uuid::Uuid = library.parse().unwrap();
    let options = parlour_catalog::ScanOptions {
        probe_limit: Some(LIMIT),
        ..Default::default()
    };
    let scan = || parlour_catalog::scan_library_with(&pool, library_id, None, &options);
    let current = parlour_catalog::PROBE_VERSION;
    assert!(current >= 1);

    // --- The first scan probes every film and stores what it read.
    let report = scan().await.expect("scan");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (8, 0, 0)
    );
    assert_eq!(probed(&dir).len(), 8);
    let facts = video_facts(&pool).await;
    assert_eq!(facts.len(), 8, "{facts:?}");
    for (file, found) in &facts {
        assert_eq!(found, &expected(file), "{file}");
    }
    for (file, version, error) in versions(&pool).await {
        assert_eq!((version, error), (current, None), "{file}");
    }
    // A sound stream has none of them.
    let (sound,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM media_streams WHERE kind = 'audio' AND (bit_depth IS NOT NULL
             OR dv_profile IS NOT NULL OR dv_compat IS NOT NULL OR frame_rate IS NOT NULL
             OR rotation IS NOT NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sound, 0);

    // --- A second scan probes nothing.
    let report = scan().await.expect("scan");
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (0, 0, 8)
    );
    assert_eq!(probed(&dir).len(), 8);

    let (_, items) = app
        .json(
            reqwest::Method::GET,
            &format!("/api/v1/libraries/{library}/items"),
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
    let anime = item("Anime Film");
    let plain = item("Plain Film");
    let five = item("Vision Five Film");
    let eight = item("Vision Eight Film");

    // --- Playback. 10-bit H.264 needs H.264 in `ten_bit`; 8-bit doesn't.
    // No test encode runs here (T1), so nothing can convert it (T2).
    let ten_bit = "This file's video is 10-bit H.264, which the web player decodes only at \
                   8 bits. Parlour can't convert it: the server's test encode hasn't passed \
                   (Server → Streaming says why).";
    let (status, answer) = app.reported(&anime, device(&[], &[])).await;
    assert_eq!(refusal(status, &answer), ten_bit);
    let (status, answer) = app.reported(&anime, device(&["h264"], &[])).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(plan(&answer), ("DirectPlay", "Direct"), "{answer}");
    let (status, answer) = app.reported(&plain, device(&[], &[])).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(plan(&answer), ("DirectPlay", "Direct"), "{answer}");

    // Dolby Vision profile 5 needs a client that reports Dolby Vision; a
    // client that sends no report is refused it too.
    let five_refusal = "This file's video is Dolby Vision profile 5, which only a Dolby Vision \
                        screen shows in its true colours, and the web player didn't report \
                        one. Its colours can't be mapped to SDR: it has no HDR10 or HLG \
                        picture to map from.";
    let (status, answer) = app.reported(&five, device(&["hevc"], &["hdr10"])).await;
    assert_eq!(refusal(status, &answer), five_refusal);
    let (status, answer) = app.info(&five).await;
    assert_eq!(refusal(status, &answer), five_refusal);
    let (status, answer) = app
        .reported(&five, device(&["hevc"], &["hdr10", "dolby_vision"]))
        .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(plan(&answer), ("DirectPlay", "Direct"), "{answer}");
    // Profile 8.1's base layer is HDR10: it plays where HDR10 does, and
    // Now Playing says that is what the screen shows.
    let (status, answer) = app.reported(&eight, device(&["hevc"], &["hdr10"])).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(plan(&answer), ("DirectPlay", "Direct"), "{answer}");
    let eight_file = answer["file_id"].as_str().unwrap().to_string();
    let shown = app.session_plan(&eight, &eight_file).await;
    assert_eq!(shown["video"]["hdr_format"], "Dolby Vision", "{shown}");
    assert_eq!(shown["video"]["hdr_shown"], false, "{shown}");
    assert_eq!(shown["video"]["hdr_shown_as"], "HDR10", "{shown}");
    // On a screen with no HDR, SDR; on a Dolby Vision screen, nothing to
    // add.
    let (status, _) = app.reported(&eight, device(&["hevc"], &[])).await;
    assert_eq!(status, 200);
    let shown = app.session_plan(&eight, &eight_file).await;
    assert_eq!(shown["video"]["hdr_shown_as"], "SDR", "{shown}");
    let (status, _) = app
        .reported(&eight, device(&["hevc"], &["hdr10", "dolby_vision"]))
        .await;
    assert_eq!(status, 200);
    let shown = app.session_plan(&eight, &eight_file).await;
    assert_eq!(shown["video"]["hdr_shown"], true, "{shown}");
    assert_eq!(shown["video"]["hdr_shown_as"], Value::Null, "{shown}");

    // --- A catalog from before T29: no facts, version 0. Playback plans
    // as it did then.
    sqlx::query(
        "UPDATE media_streams SET bit_depth = NULL, dv_profile = NULL, dv_compat = NULL,
             frame_rate = NULL, rotation = NULL",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE media_files SET probe_version = 0")
        .execute(&pool)
        .await
        .unwrap();
    let (status, answer) = app.reported(&anime, device(&[], &[])).await;
    assert_eq!(status, 200, "before the re-probe: {answer}");
    let (status, answer) = app.reported(&five, device(&["hevc"], &["hdr10"])).await;
    assert_eq!(status, 200, "before the re-probe: {answer}");
    // The Plain Film has had segment detection and a fingerprint, and a
    // subtitle track the cache knows it by.
    sqlx::query(
        "UPDATE media_files SET segments_detected_at = now(),
             file_hash = decode(repeat('ab', 32), 'hex')
         WHERE relative_path LIKE '%Plain Film (2020).mkv'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let plain_kept = || async {
        sqlx::query_as::<_, (uuid::Uuid, bool, bool)>(
            "SELECT t.id, f.segments_detected_at IS NOT NULL, f.file_hash IS NOT NULL
             FROM media_files f JOIN subtitle_tracks t ON t.file_id = f.id
             WHERE f.relative_path LIKE '%Plain Film (2020).mkv'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let (subtitle, _, _) = plain_kept().await;

    // The next scan probes every film again. The Plain Film's probe fails
    // this time: it keeps its streams and its old version.
    std::fs::write(dir.join("fail-plain"), b"").unwrap();
    let report = scan().await.expect("scan");
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (0, 8, 8)
    );
    assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
    assert!(
        report.errors[0].contains("Plain Film (2020).mkv")
            && report.errors[0].contains("the disk stopped answering"),
        "{:?}",
        report.errors
    );
    assert_eq!(probed(&dir).len(), 16);
    for (file, found) in video_facts(&pool).await {
        if file == "Plain Film (2020).mkv" {
            assert_eq!(found, (None, None, None, None, None, None), "{file}");
        } else {
            assert_eq!(found, expected(&file), "{file}");
        }
    }
    for (file, version, error) in versions(&pool).await {
        let version_now = if file == "Plain Film (2020).mkv" {
            0
        } else {
            current
        };
        assert_eq!((version, error), (version_now, None), "{file}");
    }
    assert_eq!(plain_kept().await, (subtitle, true, true));
    // The catalog knows again.
    let (status, answer) = app.reported(&anime, device(&[], &[])).await;
    assert_eq!(refusal(status, &answer), ten_bit);
    let (status, answer) = app.reported(&five, device(&["hevc"], &["hdr10"])).await;
    assert_eq!(refusal(status, &answer), five_refusal);

    // The disk answers again: the Plain Film is probed at the next scan,
    // and keeps what it had.
    std::fs::remove_file(dir.join("fail-plain")).unwrap();
    let report = scan().await.expect("scan");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (0, 1, 8)
    );
    assert_eq!(probed(&dir).len(), 17);
    for (file, found) in video_facts(&pool).await {
        assert_eq!(found, expected(&file), "{file}");
    }
    for (file, version, error) in versions(&pool).await {
        assert_eq!((version, error), (current, None), "{file}");
    }
    assert_eq!(plain_kept().await, (subtitle, true, true));
    // Once.
    let report = scan().await.expect("scan");
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (0, 0, 8)
    );
    assert_eq!(probed(&dir).len(), 17);

    // --- A probe that hangs is stopped at the limit: a probe error.
    place_film(&media, "Stuck Film (2020).mkv");
    let started = Instant::now();
    let report = scan().await.expect("scan");
    let took = started.elapsed();
    assert!(
        took < Duration::from_secs(15),
        "the scan waited out the probe: {took:?}"
    );
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (1, 0, 8)
    );
    assert_eq!(
        report.errors,
        ["Stuck Film (2020)/Stuck Film (2020).mkv: ffprobe took more than 3 s and was stopped"]
    );
    let pid = std::fs::read_to_string(dir.join("stuck.pid")).unwrap();
    let pid = pid.trim();
    let mut waited = 0;
    while running(pid) && waited < 50 {
        sleep(Duration::from_millis(100)).await;
        waited += 1;
    }
    assert!(!running(pid), "the hung probe ({pid}) was killed");
    let stuck: (i32, Option<String>, i64) = sqlx::query_as(
        "SELECT f.probe_version, f.probe_error,
                (SELECT count(*) FROM media_streams s WHERE s.file_id = f.id)
         FROM media_files f WHERE f.relative_path LIKE '%Stuck Film (2020).mkv'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stuck,
        (
            current,
            Some("ffprobe took more than 3 s and was stopped".to_string()),
            0
        )
    );
    // Unchanged, it isn't tried again.
    let started = Instant::now();
    let report = scan().await.expect("scan");
    assert!(started.elapsed() < LIMIT);
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (0, 0, 9)
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);

    // An older probe's failure is tried again, and a file that reads now
    // gets its streams.
    std::fs::write(dir.join("unstuck"), b"").unwrap();
    sqlx::query(
        "UPDATE media_files SET probe_version = 0
         WHERE relative_path LIKE '%Stuck Film (2020).mkv'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let report = scan().await.expect("scan");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        (
            report.probed_files,
            report.reprobed_files,
            report.unchanged_files
        ),
        (0, 1, 9)
    );
    let stuck: (i32, Option<String>, Option<i32>) = sqlx::query_as(
        "SELECT f.probe_version, f.probe_error, s.bit_depth
         FROM media_files f JOIN media_streams s ON s.file_id = f.id AND s.kind = 'video'
         WHERE f.relative_path LIKE '%Stuck Film (2020).mkv'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stuck, (current, None, Some(8)));

    // M6: a changed file's writes are one transaction. When one fails,
    // the file keeps its old size and streams, and the next scan probes
    // it again instead of taking it for unchanged and empty.
    let stuck_file = media.join("Stuck Film (2020)/Stuck Film (2020).mkv");
    std::fs::write(&stuck_file, b"a longer, changed film").unwrap();
    let stuck_state = || async {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT f.size_bytes, (SELECT count(*) FROM media_streams s WHERE s.file_id = f.id)
             FROM media_files f WHERE f.relative_path LIKE '%Stuck Film (2020).mkv'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let (old_size, streams) = stuck_state().await;
    assert!(streams > 0);
    sqlx::query(
        "CREATE FUNCTION m6_refuse() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'm6: refused'; END $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER m6_refuse BEFORE INSERT ON media_streams
         FOR EACH ROW EXECUTE FUNCTION m6_refuse()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let failed = scan().await;
    sqlx::query("DROP TRIGGER m6_refuse ON media_streams")
        .execute(&pool)
        .await
        .unwrap();
    assert!(failed.is_err(), "the refused insert fails the scan");
    assert_eq!(
        stuck_state().await,
        (old_size, streams),
        "nothing half-written"
    );
    let report = scan().await.expect("scan");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.probed_files, 1, "the changed file is probed again");
    let (new_size, streams_now) = stuck_state().await;
    assert_eq!(new_size, b"a longer, changed film".len() as i64);
    assert!(streams_now > 0);

    let _ = std::fs::remove_dir_all(&dir);
}

//! End-to-end catalog flow against a real Postgres (C1–C8).
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL to a
//! throwaway database and run `cargo test -- --ignored`.
//! Fixture media is generated with the host's ffmpeg (the same
//! tool the scanner probes with), in a temp folder.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use parlour_server::config::Config;
use parlour_server::http::AppState;
use serde_json::{json, Value};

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

struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    async fn req(
        &self,
        method: reqwest::Method,
        path: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> (reqwest::StatusCode, Value) {
        let mut rb = self.http.request(method, format!("{}{path}", self.base));
        if let Some(c) = cookie {
            rb = rb.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.expect("request");
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        (status, value)
    }

    async fn login_full(&self, username: &str, password: &str) -> (String, Value) {
        let mut rb = self
            .http
            .request(
                reqwest::Method::POST,
                format!("{}/api/v1/auth/login", self.base),
            )
            .json(&json!({"username": username, "password": password}));
        let _ = &mut rb;
        let res = rb.send().await.expect("login");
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
        let body: Value = res.json().await.unwrap();
        (cookie, body)
    }
}

/// Generate a tiny real media file (optionally with an embedded
/// English subtitle) with ffmpeg.
fn make_media(path: &Path, with_subs: bool, srt: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    if with_subs {
        std::fs::write(
            srt,
            "1\n00:00:00,000 --> 00:00:01,500\nHello from the fixture.\n",
        )
        .unwrap();
    }
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc=duration=2:size=320x240:rate=10",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=2",
    ]);
    if with_subs {
        cmd.arg("-i").arg(srt);
    }
    cmd.args(["-map", "0:v", "-map", "1:a"]);
    if with_subs {
        cmd.args([
            "-map",
            "2:s",
            "-c:s",
            "srt",
            "-metadata:s:s:0",
            "language=eng",
        ]);
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
    ])
    .arg(path);
    let out = cmd.output().expect("ffmpeg runs");
    assert!(
        out.status.success(),
        "ffmpeg failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

async fn scan_and_wait(client: &Client, admin: &str, library_id: &str) -> Value {
    let (status, job) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{library_id}/scan"),
            Some(admin),
            None,
        )
        .await;
    assert_eq!(status, 202, "{job}");
    let job_id = job["id"].as_str().unwrap().to_string();
    for _ in 0..60 {
        let (status, job) = client
            .req(
                reqwest::Method::GET,
                &format!("/api/v1/admin/jobs/{job_id}"),
                Some(admin),
                None,
            )
            .await;
        assert_eq!(status, 200);
        if job["status"] == "succeeded" {
            return job;
        }
        assert_ne!(job["status"], "failed", "{job}");
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    panic!("scan job did not finish");
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn full_catalog_flow() {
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
    use reqwest::Method;

    // Fixture media tree.
    let root: PathBuf =
        std::env::temp_dir().join(format!("parlour-catalog-{}", std::process::id()));
    let movies = root.join("movies");
    let shows = root.join("shows");
    let srt = root.join("fixture.srt");
    let movie_file = movies
        .join("Test Movie (2021)")
        .join("Test Movie (2021).mkv");
    make_media(&movie_file, true, &srt);
    // Sidecar subtitle for the same movie.
    std::fs::write(
        movies
            .join("Test Movie (2021)")
            .join("Test Movie (2021).en.srt"),
        "1\n00:00:00,000 --> 00:00:01,500\nSidecar line.\n",
    )
    .unwrap();
    // A sample that must be skipped.
    let sample = movies
        .join("Test Movie (2021)")
        .join("Sample")
        .join("sample.mkv");
    make_media(&sample, false, &srt);
    // One episode.
    let episode = shows
        .join("Test Show (2022)")
        .join("Season 01")
        .join("Test Show - S01E01 - Pilot.mkv");
    make_media(&episode, false, &srt);

    // Admin + profile selection.
    let (admin, login) = client.login_full("jordan", "admin-pass-123").await;
    let profile_id = login["profiles"][0]["id"].as_str().unwrap().to_string();
    let (status, _) = client
        .req(
            Method::POST,
            &format!("/api/v1/profiles/{profile_id}/select"),
            Some(&admin),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 200);

    // C2: libraries with root paths. The movies root is given with a
    // trailing slash, as an admin may type it: its sidecar subtitle
    // and its missing-file marking (below) must still find the files.
    let (status, movies_lib) = client
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(&admin),
            Some(json!({"name": "Movies", "kind": "movies", "paths": [format!("{}/", movies.display())] })),
        )
        .await;
    assert_eq!(status, 201, "{movies_lib}");
    let movies_id = movies_lib["id"].as_str().unwrap().to_string();
    assert_eq!(movies_lib["paths"].as_array().unwrap().len(), 1);
    let url = format!("/api/v1/admin/libraries/{movies_id}");
    let (status, _) = client
        .req(
            Method::PATCH,
            &url,
            Some(&admin),
            Some(json!({"name":"Renamed", "paths":["/different", "/different"]})),
        )
        .await;
    assert_eq!(status, 400);
    let (status, unchanged) = client.req(Method::GET, &url, Some(&admin), None).await;
    assert_eq!(status, 200);
    assert_eq!(unchanged["name"], movies_lib["name"]);
    assert_eq!(unchanged["paths"], movies_lib["paths"]);
    let (status, shows_lib) = client
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(&admin),
            Some(json!({"name": "Shows", "kind": "shows", "paths": [shows.to_string_lossy()] })),
        )
        .await;
    assert_eq!(status, 201, "{shows_lib}");
    let shows_id = shows_lib["id"].as_str().unwrap().to_string();
    for lib in [&movies_id, &shows_id] {
        let (status, _) = client
            .req(
                Method::POST,
                &format!("/api/v1/admin/libraries/{lib}/access"),
                Some(&admin),
                Some(json!({"profile_id": profile_id})),
            )
            .await;
        assert_eq!(status, 204);
    }

    // C6: scan both libraries.
    let job = scan_and_wait(&client, &admin, &movies_id).await;
    assert_eq!(job["progress_total"], 1, "sample skipped: {job}");
    scan_and_wait(&client, &admin, &shows_id).await;

    // Movies: one movie item, parsed title/year, probed streams,
    // embedded + sidecar subtitles.
    let (status, items) = client
        .req(
            Method::GET,
            &format!("/api/v1/libraries/{movies_id}/items"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200, "{items}");
    let items = items.as_array().unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["title"], "Test Movie");
    assert_eq!(items[0]["year"], 2021);
    assert_eq!(items[0]["kind"], "movie");
    let movie_id = items[0]["id"].as_str().unwrap().to_string();

    let (status, detail) = client
        .req(
            Method::GET,
            &format!("/api/v1/items/{movie_id}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200, "{detail}");
    let files = detail["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["container"], "matroska");
    assert!(files[0]["duration_ms"].as_i64().unwrap() > 1000);
    let streams = files[0]["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 2, "{streams:?}");
    assert!(streams
        .iter()
        .any(|s| s["kind"] == "video" && s["codec"] == "h264"));
    let subs = files[0]["subtitles"].as_array().unwrap();
    assert_eq!(subs.len(), 2, "{subs:?}");
    assert!(subs.iter().any(|s| s["source"] == "embedded"));
    assert!(subs
        .iter()
        .any(|s| s["source"] == "sidecar" && s["language"] == "en"));

    // A subtitle dropped beside the unchanged movie is picked up by the
    // next scan, and one taken away is dropped, though the video itself
    // is unchanged (so not re-probed).
    let movie_dir = movies.join("Test Movie (2021)");
    std::fs::write(
        movie_dir.join("Test Movie (2021).fr.srt"),
        "1\n00:00:00,000 --> 00:00:01,500\nLigne.\n",
    )
    .unwrap();
    std::fs::remove_file(movie_dir.join("Test Movie (2021).en.srt")).unwrap();
    scan_and_wait(&client, &admin, &movies_id).await;
    let (_, detail) = client
        .req(
            Method::GET,
            &format!("/api/v1/items/{movie_id}"),
            Some(&admin),
            None,
        )
        .await;
    let subs = detail["files"][0]["subtitles"].as_array().unwrap();
    let mut sidecar_langs: Vec<&str> = subs
        .iter()
        .filter(|s| s["source"] == "sidecar")
        .map(|s| s["language"].as_str().unwrap())
        .collect();
    sidecar_langs.sort();
    assert_eq!(sidecar_langs, ["fr"], "{subs:?}");
    assert_eq!(subs.len(), 2, "the embedded track stays: {subs:?}");

    // Review L5: `.sub` is told by what it holds. MicroDVD text plays; a
    // VobSub pair is one picture track, read through its `.idx`; `.sbv`,
    // which FFmpeg can't read, isn't listed. A `.sub` listed before L5
    // (stored as `sub`) takes its real format on the next scan.
    std::fs::write(
        movie_dir.join("Test Movie (2021).de.sub"),
        "{0}{36}Zeile eins.\n",
    )
    .unwrap();
    std::fs::write(
        movie_dir.join("Test Movie (2021).es.idx"),
        "# VobSub index file, v7\n",
    )
    .unwrap();
    std::fs::write(
        movie_dir.join("Test Movie (2021).es.sub"),
        b"\x00\x00\x01\xBA",
    )
    .unwrap();
    std::fs::write(
        movie_dir.join("Test Movie (2021).it.sub"),
        b"\x00\x00\x01\xBA",
    )
    .unwrap();
    std::fs::write(
        movie_dir.join("Test Movie (2021).ko.sbv"),
        "0:00:00.000,0:00:01.000\nHi\n",
    )
    .unwrap();
    scan_and_wait(&client, &admin, &movies_id).await;
    sqlx::query("UPDATE subtitle_tracks SET format = 'sub' WHERE path LIKE '%.it.sub'")
        .execute(&pool)
        .await
        .unwrap();
    scan_and_wait(&client, &admin, &movies_id).await;
    let (_, detail) = client
        .req(
            Method::GET,
            &format!("/api/v1/items/{movie_id}"),
            Some(&admin),
            None,
        )
        .await;
    let mut sidecars: Vec<(String, String)> = detail["files"][0]["subtitles"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["source"] == "sidecar")
        .map(|s| {
            let path = s["path"].as_str().unwrap();
            let name = path.rsplit('/').next().unwrap().to_string();
            (name, s["format"].as_str().unwrap().to_string())
        })
        .collect();
    sidecars.sort();
    let expect = |n: &str, f: &str| (format!("Test Movie (2021).{n}"), f.to_string());
    assert_eq!(
        sidecars,
        [
            expect("de.sub", "microdvd"),
            expect("es.idx", "vobsub"),
            expect("fr.srt", "srt"),
            expect("it.sub", "vobsub"),
        ]
    );
    // Only text gets a WebVTT address, and the MicroDVD one serves; picture
    // sidecars can't be drawn in, so there's no note offering it.
    let (status, info) = client
        .req(
            Method::GET,
            &format!("/api/v1/items/{movie_id}/playback-info?client=web&network=lan"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200, "{info}");
    let offered = |lang: &str| {
        info["subtitles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["source"] == "sidecar" && s["language"] == lang)
            .cloned()
            .unwrap_or_else(|| panic!("{lang}: {info}"))
    };
    for lang in ["es", "it"] {
        let sub = offered(lang);
        assert_eq!(sub["text"], false, "{sub}");
        assert!(sub["url"].is_null(), "{sub}");
        assert_eq!(sub["burnable"], false, "{sub}");
    }
    assert!(
        !info["warnings"].to_string().contains("VobSub"),
        "{}",
        info["warnings"]
    );
    let german = offered("de");
    assert_eq!(german["text"], true, "{german}");
    let res = client
        .http
        .get(format!(
            "{}{}",
            client.base,
            german["url"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let vtt = res.text().await.unwrap();
    assert!(
        vtt.starts_with("WEBVTT") && vtt.contains("Zeile eins."),
        "{vtt}"
    );

    // Shows: series -> season -> episode (C5).
    let (status, items) = client
        .req(
            Method::GET,
            &format!("/api/v1/libraries/{shows_id}/items"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200);
    let items = items.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], "series");
    assert_eq!(items[0]["title"], "Test Show");
    let series_id = items[0]["id"].as_str().unwrap().to_string();
    let (status, detail) = client
        .req(
            Method::GET,
            &format!("/api/v1/items/{series_id}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(detail["series_id"], Value::Null, "a show is in no show");
    let seasons = detail["children"].as_array().unwrap();
    assert_eq!(seasons.len(), 1);
    assert_eq!(seasons[0]["season_number"], 1);
    let season_id = seasons[0]["id"].as_str().unwrap().to_string();
    let (status, detail) = client
        .req(
            Method::GET,
            &format!("/api/v1/items/{season_id}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(detail["series_id"], series_id);
    assert_eq!(detail["series_title"], "Test Show");
    let episodes = detail["children"].as_array().unwrap();
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0]["episode_number"], 1);
    assert_eq!(episodes[0]["title"], "Pilot");
    let path = format!("/api/v1/items/{}", episodes[0]["id"].as_str().unwrap());
    let (_, detail) = client.req(Method::GET, &path, Some(&admin), None).await;
    assert_eq!(detail["series_id"], series_id);
    assert_eq!(detail["series_title"], "Test Show");

    // D117: files an older parser took for films become episodes, with
    // their history. The old state is put back by hand: one film holding
    // two episodes, as a folder with a year made, and one whose episode
    // is already there from another file, with history of its own.
    let old_show = shows.join("Old Show (2019)");
    for name in [
        "Season 2023/Old Show - S2023E05 - Five.mkv",
        "Season 2023/Old Show - S2023E05 - Five again.mkv",
        "Season 2024/Old Show - S2024E01 - One.mkv",
        "Season 2024/Old Show - S2024E02 - Two.mkv",
    ] {
        let to = old_show.join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&episode, &to).unwrap();
    }
    scan_and_wait(&client, &admin, &shows_id).await;
    sqlx::raw_sql(
        "UPDATE media_items SET created_at = '2026-06-01' WHERE title = 'Old Show';
         INSERT INTO media_items (library_id, kind, stable_key, title, sort_title, created_at)
         SELECT id, 'movie', k, k, k, '2026-02-01' FROM libraries, unnest(ARRAY['pair', 'five']) k
         WHERE kind = 'shows';
         UPDATE media_files SET parse_version = 0;
         UPDATE media_files SET item_id = (SELECT id FROM media_items WHERE stable_key = 'pair')
         WHERE path LIKE '%S2024E0%';
         UPDATE media_files SET item_id = (SELECT id FROM media_items WHERE stable_key = 'five'),
                size_bytes = 1
         WHERE path LIKE '%- Five.mkv';
         DELETE FROM media_items WHERE kind = 'season' AND season_number = 2024;
         UPDATE media_items SET title = 'Matched Title' WHERE title = 'Test Movie';
         INSERT INTO media_segments (item_id, kind, start_ms, end_ms, source)
         SELECT id, 'intro', 100, 900, 'manual' FROM media_items WHERE stable_key = 'pair';
         INSERT INTO activity (kind, item_id, summary)
         SELECT 'playback.started', id, 'old play' FROM media_items WHERE stable_key = 'pair';",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, played,
                                is_favorite, play_count, last_played_at)
         SELECT $1, i.id, v.position, 2000, v.played, v.favourite, v.plays, v.at::timestamptz
         FROM (VALUES ('pair', 1234, false, true, 3, '2026-03-01'),
                      ('five', 900, true, false, 1, '2026-03-03'),
                      ('episode', 500, false, true, 2, '2026-03-02'))
              v(what, position, played, favourite, plays, at)
         JOIN media_items i ON i.stable_key = v.what
              OR (v.what = 'episode' AND i.kind = 'episode' AND i.season_number = 2023)",
    )
    .bind(uuid::Uuid::parse_str(&profile_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();

    let job = scan_and_wait(&client, &admin, &shows_id).await;
    let (moved,): (i32,) = sqlx::query_as(
        "SELECT (detail->>'moved_files')::int FROM activity
         WHERE kind = 'scan.completed' AND detail->>'job_id' = $1",
    )
    .bind(job["id"].as_str().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(moved, 3);
    type Moved = (
        i32,
        i32,
        i64,
        Option<i64>,
        Option<bool>,
        Option<bool>,
        Option<i32>,
        String,
    );
    let episodes = "SELECT i.season_number, i.episode_number,
                (SELECT count(*) FROM media_files f WHERE f.item_id = i.id AND f.available),
                u.position_ms, u.played, u.is_favorite, u.play_count,
                to_char(i.created_at AT TIME ZONE 'UTC', 'YYYY-MM')
         FROM media_items i LEFT JOIN user_data u ON u.item_id = i.id
         WHERE i.kind = 'episode' AND i.season_number > 2000 ORDER BY 1, 2";
    let expected: Vec<Moved> = vec![
        // The later position; watched, favourite and plays from both.
        (
            2023,
            5,
            2,
            Some(900),
            Some(true),
            Some(true),
            Some(3),
            "2026-02".into(),
        ),
        // The film's first file is the one that played.
        (
            2024,
            1,
            1,
            Some(1234),
            Some(false),
            Some(true),
            Some(3),
            "2026-02".into(),
        ),
        (2024, 2, 1, None, None, None, None, "2026-02".into()),
    ];
    let found: Vec<Moved> = sqlx::query_as(episodes).fetch_all(&pool).await.unwrap();
    assert_eq!(found, expected);
    let (films, kept): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM media_items WHERE stable_key IN ('pair', 'five')),
                (SELECT count(*) FROM media_items i
                 JOIN activity a ON a.item_id = i.id AND a.summary = 'old play'
                 JOIN media_segments s ON s.item_id = i.id AND s.source = 'manual'
                 WHERE i.season_number = 2024 AND i.episode_number = 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((films, kept), (0, 1));

    // Another scan changes nothing, and a real film whose name is read
    // again keeps the title a provider gave it.
    scan_and_wait(&client, &admin, &shows_id).await;
    let found: Vec<Moved> = sqlx::query_as(episodes).fetch_all(&pool).await.unwrap();
    assert_eq!(found, expected);
    scan_and_wait(&client, &admin, &movies_id).await;
    let (title, version): (String, i32) = sqlx::query_as(
        "SELECT i.title, f.parse_version FROM media_items i
         JOIN media_files f ON f.item_id = i.id WHERE i.kind = 'movie'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (title.as_str(), version),
        ("Matched Title", parlour_catalog::PARSE_VERSION)
    );

    // Idempotent re-scan (C6): same items, no duplicates.
    scan_and_wait(&client, &admin, &movies_id).await;
    let (status, items) = client
        .req(
            Method::GET,
            &format!("/api/v1/libraries/{movies_id}/items"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(items.as_array().unwrap().len(), 1);

    // C8: delete the file; the item/file rows survive, unavailable.
    std::fs::remove_file(&movie_file).unwrap();
    scan_and_wait(&client, &admin, &movies_id).await;
    let (status, detail) = client
        .req(
            Method::GET,
            &format!("/api/v1/items/{movie_id}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(status, 200, "{detail}");
    assert_eq!(detail["available"], false);
    assert_eq!(detail["files"][0]["available"], false);

    // D134: titles that start with a number, and several episodes in one
    // file. The state an older parser left is put back by hand.
    for name in [
        "24 (2001)/Season 01/24 - S01E01.mkv",
        "24 (2001)/Season 01/24 - S01E02.mkv",
        "100 Days (2014)/Season 01/S01E02.mkv",
        "9-1-1 (2018)/Season 01/S01E02.mkv",
        "Old Show (2019)/Season 2023/Old Show - S2023E06-E07.mkv",
        "1917 (2019)/1917.mkv",
    ] {
        let to = shows.join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&episode, &to).unwrap();
    }
    scan_and_wait(&client, &admin, &shows_id).await;
    sqlx::raw_sql(
        "UPDATE media_items SET stable_key = replace(stable_key, 'series:24:2001', 'series:24:0'),
                year = NULL, metadata_status = 'matched', last_metadata_at = '2026-06-01'
         WHERE stable_key LIKE 'series:24:%';
         UPDATE media_items SET stable_key = 'movie:1917-2019:1917:0', year = NULL,
                last_metadata_at = '2026-06-01'
         WHERE title = '1917';
         UPDATE media_items SET episode_number_end = NULL, title = 'E07'
         WHERE episode_number = 6;
         INSERT INTO media_items (library_id, kind, stable_key, title, sort_title)
         SELECT id, 'series', 'series::0', '', '' FROM libraries WHERE kind = 'shows';
         INSERT INTO media_items (library_id, parent_id, kind, stable_key, title, sort_title,
                                  season_number)
         SELECT library_id, id, 'season', 'series::0:s01', 'Season 1', 'season 1', 1
         FROM media_items WHERE stable_key = 'series::0';
         INSERT INTO media_items (library_id, parent_id, kind, stable_key, title, sort_title,
                                  season_number, episode_number)
         SELECT library_id, id, 'episode', 'series::0:s01:e002', 'Episode 2', 'episode 2', 1, 2
         FROM media_items WHERE stable_key = 'series::0:s01';
         UPDATE media_files SET parse_version = 1;
         UPDATE media_files SET item_id =
                (SELECT id FROM media_items WHERE stable_key = 'series::0:s01:e002')
         WHERE relative_path LIKE '100 Days%' OR relative_path LIKE '9-1-1%';
         DELETE FROM media_items WHERE title IN ('100 Days', '9-1-1');",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_data (profile_id, item_id, position_ms, played)
         SELECT $1, id, 700, false FROM media_items
         WHERE stable_key IN ('series::0:s01:e002', 'series:24:0:s01:e002',
                              'movie:1917-2019:1917:0')
            OR episode_number = 6",
    )
    .bind(uuid::Uuid::parse_str(&profile_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let show_24 = "SELECT id FROM media_items WHERE title = '24' AND kind = 'series'";
    let before: Vec<uuid::Uuid> = sqlx::query_scalar(show_24).fetch_all(&pool).await.unwrap();

    scan_and_wait(&client, &admin, &shows_id).await;
    // The show with a match is the same item, now with its year.
    let after: Vec<uuid::Uuid> = sqlx::query_scalar(show_24).fetch_all(&pool).await.unwrap();
    assert_eq!((before.len(), &after), (1, &before));
    type Named = (String, String, Option<i32>, Option<i32>, bool, Option<i64>);
    let named = "SELECT i.stable_key, i.title, i.year, i.episode_number_end,
                        i.last_metadata_at IS NULL, u.position_ms
                 FROM media_items i LEFT JOIN user_data u ON u.item_id = i.id
                 WHERE i.stable_key ~ '^(series:(24|100-days|9-1-1|):|movie:1917)'
                       AND i.kind <> 'season'
                    OR i.episode_number = 6 ORDER BY 1";
    let row =
        |key: &str, title: &str, year: i32, end: Option<i32>, untried: bool, at: Option<i64>| {
            (
                key.to_string(),
                title.to_string(),
                Some(year),
                end,
                untried,
                at,
            )
        };
    let expected: Vec<Named> = vec![
        // An unmatched film is looked up again under its new year.
        row(
            "movie:1917-2019:1917:2019",
            "1917",
            2019,
            None,
            true,
            Some(700),
        ),
        // The untitled show splits up. Its history follows the first file.
        row("series:100-days:2014", "100 Days", 2014, None, true, None),
        row(
            "series:100-days:2014:s01:e002",
            "Episode 2",
            2014,
            None,
            true,
            Some(700),
        ),
        row("series:24:2001", "24", 2001, None, false, None),
        row(
            "series:24:2001:s01:e001",
            "Episode 1",
            2001,
            None,
            false,
            None,
        ),
        row(
            "series:24:2001:s01:e002",
            "Episode 2",
            2001,
            None,
            false,
            Some(700),
        ),
        row("series:9-1-1:2018", "9-1-1", 2018, None, true, None),
        row(
            "series:9-1-1:2018:s01:e002",
            "Episode 2",
            2018,
            None,
            true,
            None,
        ),
        row(
            "series:old-show:2019:s2023:e006",
            "Episodes 6–7",
            2019,
            Some(7),
            true,
            Some(700),
        ),
    ];
    let mut found: Vec<Named> = sqlx::query_as(named).fetch_all(&pool).await.unwrap();
    found.sort();
    assert_eq!(found, expected);

    // A second scan touches no item.
    let rows = "SELECT id, stable_key, updated_at::text FROM media_items ORDER BY id";
    type Row = (uuid::Uuid, String, String);
    let before: Vec<Row> = sqlx::query_as(rows).fetch_all(&pool).await.unwrap();
    scan_and_wait(&client, &admin, &shows_id).await;
    let after: Vec<Row> = sqlx::query_as(rows).fetch_all(&pool).await.unwrap();
    assert_eq!(after, before);

    // D157: a date names an episode. The parser before that made one film of
    // the three, of which only the first could play.
    for name in [
        "Daily (1996)/Season 2024/Daily - 2024-03-05 - Ann.mkv",
        "Daily (1996)/Season 2024/Daily - 2024-03-06.mkv",
        "Daily (1996)/Season 2024/Daily - 2024-12-01 - Cy.mkv",
    ] {
        let to = shows.join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&episode, &to).unwrap();
    }
    scan_and_wait(&client, &admin, &shows_id).await;
    sqlx::raw_sql(
        "INSERT INTO media_items (library_id, kind, stable_key, title, sort_title)
         SELECT id, 'movie', 'movie:daily-1996-season-2024:daily:1996', 'Daily', 'daily'
         FROM libraries WHERE kind = 'shows';
         UPDATE media_files SET parse_version = 2, item_id =
                (SELECT id FROM media_items WHERE stable_key LIKE 'movie:daily%')
         WHERE relative_path LIKE 'Daily%';
         DELETE FROM media_items WHERE stable_key LIKE 'series:daily:%';",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, played,
                                play_count, last_played_at)
         SELECT $1, id, 0, 1000, true, 1, now() FROM media_items WHERE title = 'Daily'",
    )
    .bind(uuid::Uuid::parse_str(&profile_id).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    scan_and_wait(&client, &admin, &shows_id).await;
    type Dated = (String, i32, i32, String, i64, bool);
    let found: Vec<Dated> = sqlx::query_as(
        "SELECT i.title, i.season_number, i.episode_number, i.aired_on::text,
                (SELECT count(*) FROM media_files f WHERE f.item_id = i.id),
                COALESCE(bool_or(u.played), false)
         FROM media_items i LEFT JOIN user_data u ON u.item_id = i.id
         WHERE i.aired_on IS NOT NULL GROUP BY i.id ORDER BY i.aired_on",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let day = |title: &str, episode: i32, date: &str, played: bool| {
        (
            title.to_string(),
            2024,
            episode,
            date.to_string(),
            1,
            played,
        )
    };
    assert_eq!(
        found,
        [
            day("Ann", 305, "2024-03-05", true),
            day("6 Mar 2024", 306, "2024-03-06", false),
            day("Cy", 1201, "2024-12-01", false),
        ]
    );
    let (_, home) = client
        .req(Method::GET, "/api/v1/home", Some(&admin), None)
        .await;
    let next = home["next_up"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["series_title"] == "Daily")
        .unwrap_or_else(|| panic!("{home}"));
    assert_eq!(next["aired_on"], "2024-03-06");

    std::fs::remove_dir_all(&root).ok();
}

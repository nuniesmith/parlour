//! D36(a), decided 2026-12-07: export bundle format version 3 carries
//! each profile's audiobook and podcast-episode progress
//! (`book_progress`), end to end against a real Postgres.
//!
//! 1. **Export on v3.** A source server with a book's progress (hidden
//!    from Continue Listening, with a client clock) and two episodes'
//!    progress: the bundle says `format_version: 6` (D82,
//!    D147 and D54 keep version 3's lists), and Jordan's group
//!    in `user_data.json` names the book by (library, `stable_key`) and
//!    each episode by its show's (library, feed URL) and its `guid`.
//! 2. **Import into a fresh install** (a database the test creates
//!    beside the source). The target already has the podcasts library
//!    and one of the two episodes (an admin added the show again), a
//!    second podcasts library with the same feed and the *other*
//!    episode's guid (a decoy: never matched across libraries), and a
//!    library that clashes with the source's second books library. The
//!    dry run reports the progress it would write and writes nothing;
//!    the apply writes exactly that, to the right book and episode, and
//!    reports what it couldn't resolve instead of attaching it
//!    elsewhere.
//! 3. **Newer wins, both ways; again is a no-op.** A second import
//!    changes nothing. A newer row on the target is kept; an older one
//!    is replaced by the bundle's.
//! 4. **Older bundles.** The v1 fixtures still import (no progress, a
//!    note says so); the same export turned into a v2 bundle still
//!    imports; a v2 bundle carrying the progress lists is refused as
//!    inconsistent; a version-7 bundle is refused, naming 1 to 6.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database whose role may create databases) and ffmpeg on the PATH.
//! The target database is created and dropped by the test.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test format_v3_flow -- --ignored

use std::io::{Cursor, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use chrono::{DateTime, Utc};
use parlour_server::bundle::{Bundle, BundleReader, ShowRef};
use parlour_server::config::Config;
use parlour_server::http::AppState;
use reqwest::Method;
use serde_json::{json, Value};
use uuid::Uuid;

/// The fixture sign-in phrase (the same throwaway the other flows use).
const FIXTURE_PHRASE: &str = "admin-pass-123";
const TARGET: &str = "parlour_format_v3_flow_target";
const FEED: &str = "https://podcasts.example.org/night-signals/feed.xml";

fn test_config(url: &str) -> Config {
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.to_string());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        FIXTURE_PHRASE.to_string(),
    );
    Config::from_vars(&vars).expect("config")
}

fn with_database(url: &str, name: &str) -> String {
    let (base, query) = match url.split_once('?') {
        Some((base, query)) => (base, Some(query)),
        None => (url, None),
    };
    let (server, _) = base.rsplit_once('/').expect("a database url");
    match query {
        Some(query) => format!("{server}/{name}?{query}"),
        None => format!("{server}/{name}"),
    }
}

async fn fresh_target(admin: &sqlx::PgPool, source_url: &str) -> sqlx::PgPool {
    sqlx::query("DROP DATABASE IF EXISTS parlour_format_v3_flow_target WITH (FORCE)")
        .execute(admin)
        .await
        .unwrap();
    sqlx::query("CREATE DATABASE parlour_format_v3_flow_target")
        .execute(admin)
        .await
        .expect("create the target database (the test role needs CREATEDB)");
    let url = with_database(source_url, TARGET);
    let pool = parlour_db::connect(&url).await.expect("connect target");
    parlour_db::migrate(&pool).await.expect("migrate target");
    parlour_server::auth::bootstrap_admin(&pool, &test_config(&url))
        .await
        .expect("bootstrap target");
    pool
}

const V1: [(&str, &str); 6] = [
    (
        "manifest.json",
        include_str!("fixtures/bundle-v1/manifest.json"),
    ),
    ("users.json", include_str!("fixtures/bundle-v1/users.json")),
    (
        "profiles.json",
        include_str!("fixtures/bundle-v1/profiles.json"),
    ),
    (
        "libraries.json",
        include_str!("fixtures/bundle-v1/libraries.json"),
    ),
    (
        "catalog.json",
        include_str!("fixtures/bundle-v1/catalog.json"),
    ),
    (
        "user_data.json",
        include_str!("fixtures/bundle-v1/user_data.json"),
    ),
];

fn zip_of(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn v1_zip() -> Vec<u8> {
    let entries: Vec<(&str, Vec<u8>)> = V1
        .iter()
        .map(|(name, text)| (*name, text.as_bytes().to_vec()))
        .collect();
    zip_of(&entries)
}

/// A bundle's six documents zipped as they are, unchecked — the way an
/// older or hand-edited bundle reaches the reader.
fn raw_zip(bundle: &Bundle) -> Vec<u8> {
    zip_of(&[
        (
            "manifest.json",
            serde_json::to_vec(&bundle.manifest).unwrap(),
        ),
        ("users.json", serde_json::to_vec(&bundle.users).unwrap()),
        (
            "profiles.json",
            serde_json::to_vec(&bundle.profiles).unwrap(),
        ),
        (
            "libraries.json",
            serde_json::to_vec(&bundle.libraries).unwrap(),
        ),
        ("catalog.json", serde_json::to_vec(&bundle.catalog).unwrap()),
        (
            "user_data.json",
            serde_json::to_vec(&bundle.user_data).unwrap(),
        ),
    ])
}

fn make_mp3(out: &Path) {
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    let ok = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "64k",
        ])
        .arg(out)
        .status()
        .expect("ffmpeg on the PATH")
        .success();
    assert!(ok);
}

struct Server {
    http: reqwest::Client,
    base: String,
    cookie: String,
}

async fn serve(pool: &sqlx::PgPool, root: &Path) -> Server {
    let mut state = AppState::new(pool.clone(), None, false);
    state.export_dir = parlour_server::export::export_dir(&root.join("cache"));
    state.import_dir = parlour_server::import::import_dir(&root.join("cache"));
    state.metadata.artwork_dir = root.join("artwork");
    std::fs::create_dir_all(&state.metadata.artwork_dir).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let base = format!("http://{addr}");
    let http = reqwest::Client::new();
    let res = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": "jordan", "password": FIXTURE_PHRASE}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let cookie = res
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap()
        .to_string();
    Server { http, base, cookie }
}

impl Server {
    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> reqwest::Response {
        let mut rb = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("cookie", &self.cookie);
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        rb.send().await.expect("request")
    }

    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let res = self.send(method, path, body).await;
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn wait(&self, job: &Value) -> Value {
        let id = job["id"].as_str().unwrap();
        for _ in 0..400 {
            let (_, job) = self
                .req(Method::GET, &format!("/api/v1/admin/jobs/{id}"), None)
                .await;
            if job["status"] == "succeeded" || job["status"] == "failed" {
                return job;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("job {id} did not finish");
    }

    async fn export(&self) -> Vec<u8> {
        let (s, job) = self
            .req(
                Method::POST,
                "/api/v1/admin/export",
                Some(json!({"include_hashes": true})),
            )
            .await;
        assert_eq!(s, 202, "{job}");
        let job = self.wait(&job).await;
        assert_eq!(job["status"], "succeeded", "{job}");
        assert_eq!(job["result"]["book_progress"], 2, "{job}");
        assert_eq!(job["result"]["episode_progress"], 2, "{job}");
        let id = job["id"].as_str().unwrap();
        let res = self
            .send(
                Method::GET,
                &format!("/api/v1/admin/export/{id}/download"),
                None,
            )
            .await;
        assert_eq!(res.status(), 200);
        res.bytes().await.unwrap().to_vec()
    }

    /// Upload: the status and the answer (the dry run's report on 201).
    async fn upload(&self, bytes: Vec<u8>) -> (u16, Value) {
        let res = self
            .http
            .post(format!("{}/api/v1/admin/import", self.base))
            .header("cookie", &self.cookie)
            .header("Content-Type", "application/zip")
            .body(bytes)
            .send()
            .await
            .expect("upload");
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        (status, serde_json::from_str(&text).unwrap_or(json!(text)))
    }

    async fn apply(&self, uploaded: &Value) -> Value {
        let id = uploaded["id"].as_str().unwrap();
        let (s, job) = self
            .req(
                Method::POST,
                &format!("/api/v1/admin/import/{id}/apply"),
                Some(json!({})),
            )
            .await;
        assert_eq!(s, 202, "{job}");
        let job = self.wait(&job).await;
        assert_eq!(job["status"], "succeeded", "{job}");
        job["result"].clone()
    }

    /// Upload and apply; returns (the dry run's report, the job's).
    async fn import(&self, bytes: Vec<u8>) -> (Value, Value) {
        let (s, uploaded) = self.upload(bytes).await;
        assert_eq!(s, 201, "{uploaded}");
        let report = self.apply(&uploaded).await;
        (uploaded["report"].clone(), report)
    }
}

fn tally(report: &Value, what: &str) -> (u64, u64, u64, u64) {
    let t = &report[what];
    (
        t["created"].as_u64().unwrap(),
        t["updated"].as_u64().unwrap(),
        t["existing"].as_u64().unwrap(),
        t["skipped"].as_u64().unwrap(),
    )
}

fn notes(report: &Value) -> String {
    report["notes"].to_string()
}

async fn jordan(pool: &sqlx::PgPool) -> Uuid {
    sqlx::query_as::<_, (Uuid,)>(
        "SELECT p.id FROM profiles p JOIN users u ON u.id = p.user_id
         WHERE u.username = 'jordan' ORDER BY p.created_at LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .unwrap()
    .0
}

async fn library(pool: &sqlx::PgPool, name: &str, kind: &str) -> Uuid {
    sqlx::query_as::<_, (Uuid,)>("INSERT INTO libraries (name, kind) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
        .0
}

/// A show and its episodes, as a feed check would leave them.
async fn show(pool: &sqlx::PgPool, library_id: Uuid, guids: &[&str]) -> Vec<Uuid> {
    let (podcast,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcasts (library_id, feed_url, title, sort_title)
         VALUES ($1, $2, 'Night Signals', 'night signals') RETURNING id",
    )
    .bind(library_id)
    .bind(FEED)
    .fetch_one(pool)
    .await
    .unwrap();
    let mut ids = Vec::new();
    for guid in guids {
        let (id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO podcast_episodes (podcast_id, guid, title, enclosure_url)
             VALUES ($1, $2, $2, 'https://podcasts.example.org/night-signals/' || $2 || '.mp3')
             RETURNING id",
        )
        .bind(podcast)
        .bind(guid)
        .fetch_one(pool)
        .await
        .unwrap();
        ids.push(id);
    }
    ids
}

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

/// One progress row as the target holds it, found by name.
#[derive(Debug, PartialEq, sqlx::FromRow)]
struct Held {
    position_ms: i64,
    duration_ms: Option<i64>,
    finished: bool,
    finished_at: Option<DateTime<Utc>>,
    last_listened_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    hidden: bool,
    client_updated_at: Option<DateTime<Utc>>,
}

async fn book_held(pool: &sqlx::PgPool, library: &str) -> Vec<Held> {
    sqlx::query_as(
        "SELECT bp.position_ms, bp.duration_ms, bp.finished, bp.finished_at,
                bp.last_listened_at, bp.created_at, bp.updated_at, bp.hidden,
                bp.client_updated_at
         FROM book_progress bp JOIN media_items i ON i.id = bp.item_id
         JOIN libraries l ON l.id = i.library_id WHERE l.name = $1",
    )
    .bind(library)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn episode_held(pool: &sqlx::PgPool, library: &str, guid: &str) -> Vec<Held> {
    sqlx::query_as(
        "SELECT bp.position_ms, bp.duration_ms, bp.finished, bp.finished_at,
                bp.last_listened_at, bp.created_at, bp.updated_at, bp.hidden,
                bp.client_updated_at
         FROM book_progress bp JOIN podcast_episodes e ON e.id = bp.episode_id
         JOIN podcasts p ON p.id = e.podcast_id JOIN libraries l ON l.id = p.library_id
         WHERE l.name = $1 AND e.guid = $2",
    )
    .bind(library)
    .bind(guid)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn progress_rows(pool: &sqlx::PgPool) -> i64 {
    sqlx::query_as::<_, (i64,)>("SELECT count(*) FROM book_progress")
        .fetch_one(pool)
        .await
        .unwrap()
        .0
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL (CREATEDB) and ffmpeg"]
async fn format_v3_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    parlour_server::auth::bootstrap_admin(&pool, &test_config(&url))
        .await
        .expect("bootstrap");
    let root = std::env::temp_dir().join(format!("parlour-format-v3-{}", Uuid::new_v4()));
    let source = serve(&pool, &root.join("source")).await;

    // ------------------------------------------------ the source's state
    let books_dir = root.join("books");
    make_mp3(&books_dir.join("Ann Author/A Book/01.mp3"));
    let spoken_dir = root.join("spoken");
    make_mp3(&spoken_dir.join("Bea Author/Other Book/01.mp3"));
    for (name, dir) in [("Books", &books_dir), ("Spoken", &spoken_dir)] {
        let (s, lib) = source
            .req(
                Method::POST,
                "/api/v1/admin/libraries",
                Some(json!({"name": name, "kind": "audiobooks",
                            "paths": [dir.to_str().unwrap()]})),
            )
            .await;
        assert_eq!(s, 201, "{lib}");
        let id = Uuid::parse_str(lib["id"].as_str().unwrap()).unwrap();
        parlour_catalog::scan_library(&pool, id, None)
            .await
            .unwrap();
    }
    let pods = library(&pool, "Pods", "podcasts").await;
    show(&pool, pods, &["ep-41", "ep-42"]).await;
    let me = jordan(&pool).await;
    let book_row = |library: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO book_progress
                     (profile_id, item_id, position_ms, duration_ms, finished, finished_at,
                      last_listened_at, created_at, updated_at, hidden, client_updated_at)
                 SELECT $1, i.id, 5423100, 41870000, false, NULL,
                        '2026-11-23T21:14:02.551870Z', '2026-11-23T20:02:41.119036Z',
                        '2026-11-23T21:14:02.551870Z', true, '2026-11-23T21:14:01.903127Z'
                 FROM media_items i JOIN libraries l ON l.id = i.library_id
                 WHERE l.name = $2 AND i.kind = 'audiobook'",
            )
            .bind(me)
            .bind(library)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    book_row("Books").await;
    book_row("Spoken").await;
    for (guid, finished, client) in [
        ("ep-42", true, Some(at("2026-11-27T07:48:18.517342Z"))),
        ("ep-41", false, None),
    ] {
        sqlx::query(
            "INSERT INTO book_progress
                 (profile_id, episode_id, position_ms, duration_ms, finished, finished_at,
                  last_listened_at, created_at, updated_at, hidden, client_updated_at)
             SELECT $1, e.id, 1802000, 1802000, $3,
                    CASE WHEN $3 THEN '2026-11-27T07:48:19.204411Z'::timestamptz END,
                    '2026-11-27T07:48:19.204411Z', '2026-11-27T07:18:03.661029Z',
                    '2026-11-27T07:48:19.204411Z', false, $4
             FROM podcast_episodes e WHERE e.guid = $2",
        )
        .bind(me)
        .bind(guid)
        .bind(finished)
        .bind(client)
        .execute(&pool)
        .await
        .unwrap();
    }

    // D54: a payment to an episode the target has, one to an episode it
    // lacks, and one whose show is gone from the source.
    for (sats, show, guid) in [(100, true, "ep-42"), (200, true, "ep-41"), (300, false, "")] {
        sqlx::query(
            "INSERT INTO value_payments
                 (id, profile_id, podcast_id, episode_id, show_title, episode_title, action,
                  sats, paid, failed, unconfirmed, message, sent_at)
             VALUES (gen_random_uuid(), $1,
                     (SELECT id FROM podcasts WHERE $3 LIMIT 1),
                     (SELECT id FROM podcast_episodes WHERE guid = $4),
                     'Night Signals', NULLIF($4, ''), 'boost', $2, 1, 0, 0, 'hello',
                     '2026-12-01T10:00:00Z')",
        )
        .bind(me)
        .bind(sats as i64)
        .bind(show)
        .bind(guid)
        .execute(&pool)
        .await
        .unwrap();
    }

    // ------------------------------------------------ 1. export on v3
    let bytes = source.export().await;
    let (_, bundle) = BundleReader::open(Cursor::new(bytes.clone())).expect("reads back");
    assert_eq!(bundle.manifest.format_version, 6);
    let group = bundle
        .user_data
        .profiles
        .iter()
        .find(|g| g.username == "jordan")
        .expect("jordan's group");
    let books = group.books.as_ref().expect("books");
    assert_eq!(books.len(), 2);
    let book = books.iter().find(|b| b.item.library == "Books").unwrap();
    assert!(book.item.stable_key.starts_with("audiobook:"));
    assert_eq!(
        (book.position_ms, book.duration_ms, book.hidden),
        (5423100, Some(41870000), true)
    );
    assert_eq!(
        book.client_updated_at,
        Some(at("2026-11-23T21:14:01.903127Z"))
    );
    let episodes = group.episodes.as_ref().expect("episodes");
    assert_eq!(
        episodes.iter().map(|e| e.guid.as_str()).collect::<Vec<_>>(),
        ["ep-41", "ep-42"]
    );
    for e in episodes {
        assert_eq!(
            e.show,
            ShowRef {
                library: "Pods".into(),
                feed_url: FEED.into()
            }
        );
    }
    assert!(episodes[1].finished && episodes[0].client_updated_at.is_none());

    // ------------------------------------------------ 2. a fresh install
    let target_pool = fresh_target(&pool, &url).await;
    let target = serve(&target_pool, &root.join("target")).await;
    // The admin added the show again (only ep-42 listed so far); a second
    // podcasts library holds the same feed with ep-41; a movies library
    // holds the name of the source's second books library.
    let t_pods = library(&target_pool, "Pods", "podcasts").await;
    let ep42 = show(&target_pool, t_pods, &["ep-42"]).await[0];
    let decoy = library(&target_pool, "Pods Elsewhere", "podcasts").await;
    show(&target_pool, decoy, &["ep-41"]).await;
    library(&target_pool, "Spoken", "movies").await;

    let before = std::time::SystemTime::now();
    let (s, uploaded) = target.upload(bytes.clone()).await;
    assert_eq!(s, 201, "{uploaded}");
    let dry = uploaded["report"].clone();
    assert_eq!(dry["dry_run"], true);
    assert_eq!(tally(&dry, "book_progress"), (1, 0, 0, 1));
    assert_eq!(tally(&dry, "episode_progress"), (1, 0, 0, 1));
    assert_eq!(
        progress_rows(&target_pool).await,
        0,
        "the dry run wrote nothing"
    );
    let report = target.apply(&uploaded).await;
    let mut applied = report.clone();
    applied["dry_run"] = json!(true);
    assert_eq!(applied, dry, "the apply did what the dry run said");
    for needle in [
        "1 audiobook progress row(s) name a book that isn't imported here",
        "1 podcast-episode progress row(s) name an episode this server doesn't have",
    ] {
        assert!(
            notes(&report).contains(needle),
            "{needle}: {}",
            notes(&report)
        );
    }
    assert!(!notes(&report).contains("carries no audiobook"));

    let held = book_held(&target_pool, "Books").await;
    assert_eq!(held.len(), 1, "{held:?}");
    let imported = &held[0];
    assert_eq!(
        (
            imported.position_ms,
            imported.duration_ms,
            imported.finished,
            imported.finished_at,
            imported.hidden
        ),
        (5423100, Some(41870000), false, None, true)
    );
    assert_eq!(
        imported.last_listened_at,
        Some(at("2026-11-23T21:14:02.551870Z"))
    );
    assert_eq!(imported.created_at, at("2026-11-23T20:02:41.119036Z"));
    assert_eq!(
        imported.client_updated_at,
        Some(at("2026-11-23T21:14:01.903127Z"))
    );
    // updated_at is this server's (the sync cursor), not the source's.
    assert!(imported.updated_at >= DateTime::<Utc>::from(before));
    let (owner, item_key): (Uuid, String) = sqlx::query_as(
        "SELECT bp.profile_id, i.stable_key FROM book_progress bp
         JOIN media_items i ON i.id = bp.item_id",
    )
    .fetch_one(&target_pool)
    .await
    .unwrap();
    assert_eq!(owner, jordan(&target_pool).await);
    assert_eq!(item_key, book.item.stable_key);
    // The episode: on ep-42 in Pods, and nothing on the decoy's ep-41.
    let held = episode_held(&target_pool, "Pods", "ep-42").await;
    assert_eq!(held.len(), 1);
    assert!(held[0].finished);
    assert_eq!(
        held[0].client_updated_at,
        Some(at("2026-11-27T07:48:18.517342Z"))
    );
    let (episode_id,): (Uuid,) =
        sqlx::query_as("SELECT episode_id FROM book_progress WHERE episode_id IS NOT NULL")
            .fetch_one(&target_pool)
            .await
            .unwrap();
    assert_eq!(episode_id, ep42);
    assert!(episode_held(&target_pool, "Pods Elsewhere", "ep-41")
        .await
        .is_empty());
    assert_eq!(progress_rows(&target_pool).await, 2);

    // Every payment arrives, linked to what is here (never the decoy).
    assert_eq!(tally(&report, "payments"), (3, 0, 0, 0));
    let held: Vec<(i64, Option<Uuid>, bool, String)> = sqlx::query_as(
        "SELECT v.sats, v.episode_id, v.podcast_id IS NOT NULL
                    AND (SELECT library_id FROM podcasts WHERE id = v.podcast_id) = $1,
                v.message
         FROM value_payments v ORDER BY v.sats",
    )
    .bind(t_pods)
    .fetch_all(&target_pool)
    .await
    .unwrap();
    let hello = || "hello".to_string();
    assert_eq!(
        held,
        [
            (100, Some(ep42), true, hello()),
            (200, None, true, hello()),
            (300, None, false, hello())
        ]
    );

    // ------------------------------------------------ 3. again; newer wins
    let (_, again) = target.import(bytes.clone()).await;
    assert_eq!(tally(&again, "book_progress"), (0, 0, 1, 1));
    assert_eq!(tally(&again, "episode_progress"), (0, 0, 1, 1));
    assert_eq!(tally(&again, "payments"), (0, 0, 3, 0));
    assert_eq!(book_held(&target_pool, "Books").await[0], *imported);

    // The target listened on after the export: its row is newer.
    sqlx::query(
        "UPDATE book_progress SET position_ms = 9000000, hidden = false,
                client_updated_at = '2026-12-05T10:00:00Z'
         WHERE item_id IS NOT NULL",
    )
    .execute(&target_pool)
    .await
    .unwrap();
    let (_, kept) = target.import(bytes.clone()).await;
    assert_eq!(tally(&kept, "book_progress"), (0, 0, 1, 1));
    let held = book_held(&target_pool, "Books").await;
    assert_eq!((held[0].position_ms, held[0].hidden), (9000000, false));

    // The target's row is older than the bundle's: the bundle's wins.
    // (A row with no client clock compares by its updated_at.)
    sqlx::query(
        "UPDATE book_progress SET position_ms = 1000, client_updated_at = NULL,
                updated_at = '2026-11-01T00:00:00Z'",
    )
    .execute(&target_pool)
    .await
    .unwrap();
    let (_, replaced) = target.import(bytes.clone()).await;
    assert_eq!(tally(&replaced, "book_progress"), (0, 1, 0, 1));
    assert_eq!(tally(&replaced, "episode_progress"), (0, 1, 0, 1));
    let held = book_held(&target_pool, "Books").await;
    assert_eq!((held[0].position_ms, held[0].hidden), (5423100, true));
    assert_eq!(
        held[0].client_updated_at,
        Some(at("2026-11-23T21:14:01.903127Z"))
    );
    assert_eq!(
        episode_held(&target_pool, "Pods", "ep-42").await[0].position_ms,
        1802000
    );
    assert_eq!(progress_rows(&target_pool).await, 2);

    // ------------------------------------------------ 4. older bundles
    // The v1 fixtures: no progress, and a note says why.
    let (_, v1) = target.import(v1_zip()).await;
    assert_eq!(v1["manifest"]["format_version"], 1);
    assert_eq!(tally(&v1, "book_progress"), (0, 0, 0, 0));
    assert_eq!(tally(&v1, "episode_progress"), (0, 0, 0, 0));
    assert!(
        notes(&v1).contains("This is a format version 1 bundle: it carries no audiobook"),
        "{}",
        notes(&v1)
    );
    // T6 (D82): its profiles set remote caps (4000, 2500 kb/s): read,
    // ignored, and the note says so.
    assert!(
        notes(&v1).contains("Some profiles carry a remote bitrate cap"),
        "{}",
        notes(&v1)
    );
    // This export as version 2: no lists, so it reads and imports.
    let mut v3 = bundle.clone();
    v3.manifest.format_version = 3;
    for group in &mut v3.user_data.profiles {
        group.payments = None;
    }
    v3.profiles.profiles[0].preferences.remote_bitrate_cap_kbps = Some(Some(4000));
    let (_, report) = target.import(raw_zip(&v3)).await;
    assert_eq!(report["manifest"]["format_version"], 3);
    assert!(notes(&report).contains("Some profiles carry a remote bitrate cap"));

    let mut v2 = bundle.clone();
    v2.manifest.format_version = 2;
    for group in &mut v2.user_data.profiles {
        group.books = None;
        group.episodes = None;
        group.payments = None;
    }
    let (_, v2_report) = target.import(raw_zip(&v2)).await;
    assert_eq!(v2_report["manifest"]["format_version"], 2);
    assert_eq!(tally(&v2_report, "book_progress"), (0, 0, 0, 0));
    assert!(notes(&v2_report).contains("This is a format version 2 bundle"));
    assert_eq!(progress_rows(&target_pool).await, 2);
    // Version 2 carrying version 3's lists: refused as inconsistent.
    let mut mixed = bundle.clone();
    mixed.manifest.format_version = 2;
    let (s, refused) = target.upload(raw_zip(&mixed)).await;
    assert_eq!(s, 400, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("books is a format-version-3 field, but the manifest says version 2"),
        "{refused}"
    );
    // Version 7: refused, naming what this server reads.
    let mut newer = bundle.clone();
    newer.manifest.format_version = 7;
    let (s, refused) = target.upload(raw_zip(&newer)).await;
    assert_eq!(s, 400, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("the bundle is format version 7; this server reads versions 1 to 6"),
        "{refused}"
    );
    assert_eq!(progress_rows(&target_pool).await, 2);

    target_pool.close().await;
    sqlx::query("DROP DATABASE IF EXISTS parlour_format_v3_flow_target WITH (FORCE)")
        .execute(&pool)
        .await
        .unwrap();
    let _ = std::fs::remove_dir_all(&root);
}

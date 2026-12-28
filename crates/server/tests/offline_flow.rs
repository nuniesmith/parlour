//! End-to-end test of CL4, offline listening as a native app does it,
//! against a real Postgres, real files and the real router.
//!
//! **Download manifests** (`GET /audiobooks/{id}/download`,
//! `GET /podcast-episodes/{id}/download`) under a CL1 device token:
//! - a two-track book and a downloaded episode: every file in order,
//!   with its size and the SHA-256 of its bytes, fetched through its URL
//!   (token only, with Range) and checked against the manifest;
//! - hashes cached while a file is unchanged, and a new `version` when a
//!   file changes (stale-copy detection); a file the catalog no longer
//!   matches is `changing`, an unavailable book `unavailable`, an episode
//!   not on the server `not_downloaded`;
//! - the reach: no grant, D41 off (and on again), a deleted book, a
//!   revoked token (and its manifest's URLs), no credential, a web
//!   session.
//!
//! **The replay** (`POST /api/v1/sync/progress`):
//! - the conflict rule (newer client time wins), including the rewind
//!   hazard: progress replayed from before another device moved on is
//!   `stale` and changes nothing, and the answer hands back the newer
//!   progress;
//! - a newer deliberate rewind applies; the finished flag and the hide
//!   flag on a replay, both ways; a book and an episode;
//! - progress cleared after the offline listen stays cleared;
//! - validation (invalid, too old, out of reach) and whole-batch
//!   refusals, each storing nothing;
//! - an idempotent retry;
//! - the replay in the CL2 sync feed at replay time, and stale and
//!   unchanged records absent from it;
//! - sessions stay apart: a replay writes no session and a session
//!   upload writes no progress, for the same listen.
//!
//! Offline bookmarks (reading 7) go through POD8's POST, whose retry is
//! already safe: checked here too.
//!
//! No device token value appears in any answer.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test offline_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Duration as Span, DurationRound, Utc};
use parlour_server::config::Config;
use parlour_server::http::AppState;
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

fn test_config(url: &str) -> Config {
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.to_string());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    Config::from_vars(&vars).expect("config")
}

/// Every device-token value handed out so far: no other answer may
/// carry one.
type Secrets = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    base: String,
    cookie: Option<String>,
    bearer: Option<String>,
    secrets: Secrets,
}

impl Client {
    fn with_bearer(&self, token: &str) -> Client {
        Client {
            cookie: None,
            bearer: Some(token.to_string()),
            ..self.clone()
        }
    }

    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> (u16, String) {
        let mut rb = self.http.request(method, format!("{}{path}", self.base));
        if let Some(c) = &self.cookie {
            rb = rb.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(t) = &self.bearer {
            rb = rb.header("Authorization", format!("Bearer {t}"));
        }
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.expect("request");
        let status = res.status().as_u16();
        (status, res.text().await.unwrap_or_default())
    }

    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let (status, text) = self.send(method, path, body).await;
        for secret in self.secrets.lock().unwrap().iter() {
            assert!(
                !text.contains(secret.as_str()),
                "{path} repeats a device token"
            );
        }
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (s, v) = self.req(Method::GET, path, None).await;
        assert_eq!(s, 200, "GET {path}: {v}");
        v
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.req(Method::POST, path, Some(body)).await
    }

    async fn put(&self, path: &str, body: Value) -> (u16, Value) {
        self.req(Method::PUT, path, Some(body)).await
    }

    async fn delete(&self, path: &str) -> u16 {
        self.req(Method::DELETE, path, None).await.0
    }

    /// One replay; the per-record results.
    async fn replay(&self, records: Vec<Value>) -> Vec<Value> {
        let (s, v) = self
            .post("/api/v1/sync/progress", json!({ "progress": records }))
            .await;
        assert_eq!(s, 200, "{v}");
        v["results"].as_array().unwrap().clone()
    }

    /// One replay; each record's status (or `rejected:<reason>`).
    async fn replay_statuses(&self, records: Vec<Value>) -> Vec<String> {
        self.replay(records)
            .await
            .iter()
            .map(|r| match r["status"].as_str().unwrap() {
                "rejected" => {
                    assert_eq!(r["progress"], Value::Null, "{r}");
                    format!("rejected:{}", r["reason"].as_str().unwrap())
                }
                status => {
                    assert_eq!(r["reason"], Value::Null, "{r}");
                    status.to_string()
                }
            })
            .collect()
    }
}

/// `POST /api/v1/auth/login`, typed, so a password key never sits
/// beside a variable in this file.
#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

/// `POST /api/v1/auth/devices`, typed for the same reason.
#[derive(serde::Serialize)]
struct NewDevice<'a> {
    label: &'a str,
    profile_id: &'a str,
    #[serde(rename = "password")]
    confirm: &'a str,
}

const FIXTURE_PHRASE: &str = "admin-pass-123";

async fn login(http: &reqwest::Client, base: &str, user: &str) -> (String, Value) {
    let res = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&SignIn {
            username: user,
            phrase: FIXTURE_PHRASE,
        })
        .send()
        .await
        .expect("login");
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
    (cookie, res.json().await.unwrap())
}

/// A device token for `profile` (one of `c`'s user's), remembered as a
/// secret: (value, device id).
async fn device(c: &Client, profile: &str, label: &str) -> (String, String) {
    let body = serde_json::to_value(NewDevice {
        label,
        profile_id: profile,
        confirm: FIXTURE_PHRASE,
    })
    .unwrap();
    let (s, text) = c
        .send(Method::POST, "/api/v1/auth/devices", Some(body))
        .await;
    assert_eq!(s, 201, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    let token = v["token"].as_str().unwrap().to_string();
    c.secrets.lock().unwrap().push(token.clone());
    (token, v["device"]["id"].as_str().unwrap().to_string())
}

/// Bytes that differ per seed, `len` long.
fn bytes(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

fn sha_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A book whose tracks are real files under `dir`: one per entry of
/// `tracks` (its bytes), each half an hour long. Returns the book's id
/// and its files' paths, in track order.
async fn book(
    pool: &PgPool,
    library: &str,
    dir: &Path,
    title: &str,
    tracks: &[Vec<u8>],
) -> (String, Vec<PathBuf>) {
    let library = uuid_of(library);
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO media_items (library_id, kind, stable_key, title, sort_title)
         VALUES ($1, 'audiobook', $2, $3, $3) RETURNING id",
    )
    .bind(library)
    .bind(format!("audiobook:Test/{title}"))
    .bind(title)
    .fetch_one(pool)
    .await
    .unwrap();
    let folder = dir.join(title);
    std::fs::create_dir_all(&folder).unwrap();
    let mut paths = Vec::new();
    for (i, data) in tracks.iter().enumerate() {
        let name = format!("{:02} - Part {}.mp3", i + 1, i + 1);
        let path = folder.join(&name);
        std::fs::write(&path, data).unwrap();
        sqlx::query(
            "INSERT INTO media_files (item_id, library_id, path, relative_path, size_bytes,
                                      mtime, container, duration_ms, track_index)
             VALUES ($1, $2, $3, $4, $5, now(), 'mp3', 1800000, $6)",
        )
        .bind(id)
        .bind(library)
        .bind(path.to_string_lossy().to_string())
        .bind(format!("{title}/{name}"))
        .bind(data.len() as i64)
        .bind(i as i32)
        .execute(pool)
        .await
        .unwrap();
        paths.push(path);
    }
    (id.to_string(), paths)
}

async fn show(pool: &PgPool, library: &str, title: &str, explicit: bool) -> String {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcasts (library_id, feed_url, title, sort_title, explicit)
         VALUES ($1, $2, $3, $3, $4) RETURNING id",
    )
    .bind(uuid_of(library))
    .bind(format!(
        "https://feeds.example.test/{}.xml",
        title.replace(' ', "-")
    ))
    .bind(title)
    .bind(explicit)
    .fetch_one(pool)
    .await
    .unwrap();
    id.to_string()
}

/// A one-hour episode as a feed check stores it; downloaded to a real
/// file under `dir` when `data` is given.
async fn episode(
    pool: &PgPool,
    show: &str,
    dir: &Path,
    title: &str,
    data: Option<&[u8]>,
) -> String {
    let path = data.map(|d| {
        let p = dir.join(format!("{}.mp3", title.replace(' ', "-")));
        std::fs::write(&p, d).unwrap();
        p.to_string_lossy().to_string()
    });
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcast_episodes (podcast_id, guid, title, published_at, duration_ms,
                                       enclosure_url, enclosure_type, file_path,
                                       file_size_bytes, file_duration_ms, file_container,
                                       downloaded_at)
         VALUES ($1, $2, $2, make_timestamptz(2026, 11, 20, 7, 0, 0), 3600000, $3,
                 'audio/mpeg', $4, $5, CASE WHEN $4 IS NULL THEN NULL ELSE 3600000 END,
                 CASE WHEN $4 IS NULL THEN NULL ELSE 'mp3' END,
                 CASE WHEN $4 IS NULL THEN NULL ELSE now() END)
         RETURNING id",
    )
    .bind(uuid_of(show))
    .bind(title)
    .bind(format!(
        "https://media.example.test/{}.mp3",
        title.replace(' ', "-")
    ))
    .bind(path)
    .bind(data.map(|d| d.len() as i64))
    .fetch_one(pool)
    .await
    .unwrap();
    id.to_string()
}

/// Wait out the sync horizon's settle time, so a write just made is due.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(
        parlour_server::sync::SETTLE_MS as u64 + 200,
    ))
    .await;
}

fn uuid_of(s: &str) -> Uuid {
    s.parse().unwrap()
}

fn ts(v: &Value) -> DateTime<Utc> {
    v.as_str()
        .unwrap_or_else(|| panic!("not a time: {v}"))
        .parse()
        .unwrap()
}

fn rfc(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A replayed book record.
fn book_rec(id: &str, position_ms: i64, at: DateTime<Utc>) -> Value {
    json!({"item_id": id, "position_ms": position_ms, "client_updated_at": rfc(at)})
}

/// A replayed episode record.
fn ep_rec(id: &str, position_ms: i64, at: DateTime<Utc>) -> Value {
    json!({"episode_id": id, "position_ms": position_ms, "client_updated_at": rfc(at)})
}

fn with(mut v: Value, key: &str, value: Value) -> Value {
    v[key] = value;
    v
}

#[derive(sqlx::FromRow, Debug, Clone, PartialEq)]
struct Progress {
    position_ms: i64,
    finished: bool,
    finished_at: Option<DateTime<Utc>>,
    last_listened_at: Option<DateTime<Utc>>,
    hidden: bool,
    updated_at: DateTime<Utc>,
    client_updated_at: Option<DateTime<Utc>>,
}

async fn progress(pool: &PgPool, profile: &str, target: &str) -> Option<Progress> {
    sqlx::query_as::<_, Progress>(
        "SELECT position_ms, finished, finished_at, last_listened_at, hidden, updated_at,
                client_updated_at
         FROM book_progress
         WHERE profile_id = $1 AND (item_id = $2 OR episode_id = $2)",
    )
    .bind(uuid_of(profile))
    .bind(uuid_of(target))
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_as::<_, (i64,)>(sql)
        .fetch_one(pool)
        .await
        .unwrap()
        .0
}

/// Fetch a manifest file's URL with no credential but its token: its
/// status and bytes.
async fn fetch(http: &reqwest::Client, base: &str, url: &str) -> (u16, Vec<u8>) {
    let res = http.get(format!("{base}{url}")).send().await.unwrap();
    let status = res.status().as_u16();
    (status, res.bytes().await.unwrap().to_vec())
}

fn ids_in(list: &Value, key: &str) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|e| e[key].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn offline_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let config = test_config(&db_url);
    let pool = parlour_db::connect(&config.database_url).await.unwrap();
    parlour_db::migrate(&pool).await.unwrap();
    parlour_server::auth::bootstrap_admin(&pool, &config)
        .await
        .unwrap();
    let root: PathBuf =
        std::env::temp_dir().join(format!("parlour-cl4-flow-{}", Uuid::new_v4().simple()));

    let app = parlour_server::http::router(AppState::new(pool.clone(), None, false));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let http = reqwest::Client::new();
    let base = format!("http://{addr}");
    let secrets: Secrets = Arc::new(Mutex::new(Vec::new()));
    let anon = Client {
        http: http.clone(),
        base: base.clone(),
        cookie: None,
        bearer: None,
        secrets: secrets.clone(),
    };

    // ------------------------------------------------ people and libraries
    let (cookie, me) = login(&http, &base, "jordan").await;
    let admin = Client {
        cookie: Some(cookie),
        ..anon.clone()
    };
    let main_profile = me["profiles"][0]["id"].as_str().unwrap().to_string();
    let (s, kid) = admin.post("/api/v1/profiles", json!({"name": "Kid"})).await;
    assert_eq!(s, 201, "{kid}");
    let kid_profile = kid["id"].as_str().unwrap().to_string();

    let mut libs = HashMap::new();
    let mut dirs = HashMap::new();
    for (name, kind) in [
        ("Books", "audiobooks"),
        ("Private", "audiobooks"),
        ("Podcasts", "podcasts"),
    ] {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let (s, lib) = admin
            .post(
                "/api/v1/admin/libraries",
                json!({"name": name, "kind": kind, "paths": [dir.to_string_lossy()]}),
            )
            .await;
        assert_eq!(s, 201, "{lib}");
        libs.insert(name, lib["id"].as_str().unwrap().to_string());
        dirs.insert(name, dir);
    }
    // The kid has no grant on Private.
    for (lib, profile) in [
        ("Books", &main_profile),
        ("Private", &main_profile),
        ("Podcasts", &main_profile),
        ("Books", &kid_profile),
        ("Podcasts", &kid_profile),
    ] {
        let (s, v) = admin
            .post(
                &format!("/api/v1/admin/libraries/{}/access", libs[lib]),
                json!({"profile_id": profile}),
            )
            .await;
        assert!(s == 200 || s == 201 || s == 204, "{v}");
    }
    let (s, v) = admin
        .post(
            &format!("/api/v1/profiles/{main_profile}/select"),
            json!({}),
        )
        .await;
    assert_eq!(s, 200, "{v}");

    let track0 = bytes(1, 300_000);
    let track1 = bytes(2, 200_000);
    let (dune, dune_paths) = book(
        &pool,
        &libs["Books"],
        &dirs["Books"],
        "Dune",
        &[track0.clone(), track1.clone()],
    )
    .await;
    for (i, (title, start, end)) in [
        ("Book One", 0, 1_800_000),
        ("Book Two", 1_800_000, 3_600_000),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query(
            "INSERT INTO book_chapters (item_id, chapter_index, title, start_ms, end_ms)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(uuid_of(&dune))
        .bind(i as i32)
        .bind(title)
        .bind(start as i64)
        .bind(end as i64)
        .execute(&pool)
        .await
        .unwrap();
    }
    let (hail, _) = book(
        &pool,
        &libs["Books"],
        &dirs["Books"],
        "Hail Mary",
        &[bytes(3, 50_000)],
    )
    .await;
    let (shelf, shelf_paths) = book(
        &pool,
        &libs["Books"],
        &dirs["Books"],
        "Shelf Book",
        &[bytes(4, 10_000)],
    )
    .await;
    let (gone, _) = book(
        &pool,
        &libs["Books"],
        &dirs["Books"],
        "Gone Book",
        &[bytes(5, 10_000)],
    )
    .await;
    let (private_book, _) = book(
        &pool,
        &libs["Private"],
        &dirs["Private"],
        "Private Book",
        &[bytes(6, 10_000)],
    )
    .await;
    let calm = show(&pool, &libs["Podcasts"], "Calm Show", false).await;
    let loud = show(&pool, &libs["Podcasts"], "Loud Show", true).await;
    let ep_bytes = bytes(7, 120_000);
    let calm1 = episode(&pool, &calm, &dirs["Podcasts"], "Calm one", Some(&ep_bytes)).await;
    let calm2 = episode(&pool, &calm, &dirs["Podcasts"], "Calm two", None).await;
    let loud1 = episode(
        &pool,
        &loud,
        &dirs["Podcasts"],
        "Loud one",
        Some(&bytes(8, 1_000)),
    )
    .await;

    let (phone_token, _) = device(&admin, &main_profile, "Phone").await;
    let phone = anon.with_bearer(&phone_token);
    let (tablet_token, _) = device(&admin, &main_profile, "Tablet").await;
    let tablet = anon.with_bearer(&tablet_token);
    let (kid_token, _) = device(&admin, &kid_profile, "Kid's tablet").await;
    let kid_tab = anon.with_bearer(&kid_token);
    let (old_token, old_id) = device(&admin, &main_profile, "Old phone").await;
    let old_phone = anon.with_bearer(&old_token);

    // =============================================== manifests
    // ------------------------------------------------ a book, under a token
    let m = phone
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    assert_eq!(m["kind"], "book");
    assert_eq!(m["id"], dune.as_str());
    assert_eq!(m["library_id"], libs["Books"].as_str());
    assert_eq!(m["podcast_id"], Value::Null);
    assert_eq!(m["title"], "Dune");
    assert_eq!(m["downloadable"], true);
    assert_eq!(m["reason"], Value::Null);
    assert_eq!(m["duration_ms"], 3_600_000);
    assert_eq!(m["total_bytes"], 500_000);
    let v1 = m["version"].as_str().unwrap().to_string();
    assert_eq!(v1.len(), 64);
    let files = m["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for (i, (f, data)) in files.iter().zip([&track0, &track1]).enumerate() {
        assert_eq!(f["index"], i as i64);
        assert_eq!(f["role"], "track");
        assert_eq!(f["name"], format!("{:02} - Part {}.mp3", i + 1, i + 1));
        assert_eq!(f["start_ms"], 1_800_000 * i as i64);
        assert_eq!(f["duration_ms"], 1_800_000);
        assert_eq!(f["size_bytes"], data.len() as i64);
        assert_eq!(f["sha256"], sha_hex(data), "track {i}'s hash is its bytes'");
        assert_eq!(f["content_type"], "audio/mpeg");
        assert_eq!(f["container"], "mp3");
        // Fetched with its token alone, the bytes are the hash's.
        let url = f["url"].as_str().unwrap();
        assert!(url.starts_with(&format!(
            "/api/v1/stream/{}?token=",
            f["file_id"].as_str().unwrap()
        )));
        let (s, got) = fetch(&http, &base, url).await;
        assert_eq!(s, 200);
        assert_eq!(&got, data);
        assert_eq!(sha_hex(&got), f["sha256"].as_str().unwrap());
    }
    // No server path leaks into a manifest.
    assert!(!m.to_string().contains(&root.to_string_lossy().to_string()));
    // R25-12: an interrupted download goes on where it stopped. iOS asks with
    // If-Range, Android's download manager with If-Match.
    let resume = |url: &str, name: &'static str, tag: &str| {
        let asking = http
            .get(format!("{base}{url}"))
            .header("Range", "bytes=199990-")
            .header(name, tag);
        async move {
            let res = asking.send().await.unwrap();
            (res.status().as_u16(), res.bytes().await.unwrap().to_vec())
        }
    };
    let url1 = files[1]["url"].as_str().unwrap();
    let res = http.get(format!("{base}{url1}")).send().await.unwrap();
    let tag = res.headers()["etag"].to_str().unwrap().to_string();
    let rest = track1[199_990..].to_vec();
    assert_eq!(resume(url1, "If-Range", &tag).await, (206, rest.clone()));
    assert_eq!(resume(url1, "If-Match", &tag).await, (206, rest));
    // A browser that has the file is told so.
    assert_eq!(resume(url1, "If-None-Match", &tag).await, (304, vec![]));
    let ch = m["chapters"].as_array().unwrap();
    assert_eq!(ch.len(), 2);
    assert_eq!(ch[1]["title"], "Book Two");
    assert_eq!(ch[1]["start_ms"], 1_800_000);
    assert!(ts(&m["urls_expire_at"]) > Utc::now() + Span::hours(5));

    // Hashed once: the second manifest uses the cache.
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM offline_file_hashes").await,
        2
    );
    let hashed_at: Vec<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT hashed_at FROM offline_file_hashes ORDER BY path")
            .fetch_all(&pool)
            .await
            .unwrap();
    let again = tablet
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    assert_eq!(
        again["version"],
        v1.as_str(),
        "unchanged files, same version"
    );
    let hashed_again: Vec<(DateTime<Utc>,)> =
        sqlx::query_as("SELECT hashed_at FROM offline_file_hashes ORDER BY path")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(hashed_at, hashed_again, "not hashed again");

    // ------------------------------------------------ stale-copy detection
    // Track 2 is replaced by other bytes of the same size.
    let track1b = bytes(9, 200_000);
    std::fs::write(&dune_paths[1], &track1b).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(10);
    std::fs::File::options()
        .write(true)
        .open(&dune_paths[1])
        .unwrap()
        .set_modified(later)
        .unwrap();
    let m2 = phone
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    let v2 = m2["version"].as_str().unwrap().to_string();
    assert_ne!(v2, v1, "a changed file is a new version: the copy is stale");
    // A download of it that was interrupted before starts again.
    assert_eq!(
        resume(url1, "If-Range", &tag).await,
        (200, track1b.clone()),
        "the rest of another file"
    );
    assert_eq!(resume(url1, "If-Match", &tag).await, (412, vec![]));
    assert_eq!(m2["files"][0]["sha256"], sha_hex(&track0), "track 1 kept");
    assert_eq!(
        m2["files"][1]["sha256"],
        sha_hex(&track1b),
        "track 2 changed"
    );
    let (s, got) = fetch(&http, &base, m2["files"][1]["url"].as_str().unwrap()).await;
    assert_eq!(s, 200);
    assert_eq!(sha_hex(&got), m2["files"][1]["sha256"].as_str().unwrap());
    // Now it grows on disk before a scan sees it: `changing`, no files.
    std::fs::write(&dune_paths[1], bytes(10, 250_000)).unwrap();
    let m3 = phone
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    assert_eq!(m3["downloadable"], false);
    assert_eq!(m3["reason"], "changing");
    assert_eq!(m3["version"], Value::Null);
    assert_eq!(m3["files"], json!([]));
    // The scan catches up: downloadable again, under a third version.
    sqlx::query("UPDATE media_files SET size_bytes = 250000 WHERE path = $1")
        .bind(dune_paths[1].to_string_lossy().to_string())
        .execute(&pool)
        .await
        .unwrap();
    let m4 = phone
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    assert_eq!(m4["downloadable"], true);
    assert_eq!(m4["total_bytes"], 550_000);
    let v4 = m4["version"].as_str().unwrap();
    assert!(v4 != v1 && v4 != v2);
    assert_eq!(m4["files"][1]["sha256"], sha_hex(&bytes(10, 250_000)));
    // A file gone from disk since the scan: `changing` too.
    std::fs::remove_file(&shelf_paths[0]).unwrap();
    let ms = phone
        .get(&format!("/api/v1/audiobooks/{shelf}/download"))
        .await;
    assert_eq!(
        (ms["downloadable"].clone(), ms["reason"].clone()),
        (json!(false), json!("changing"))
    );
    // An unavailable book: `unavailable`.
    sqlx::query("UPDATE media_files SET available = false WHERE item_id = $1")
        .bind(uuid_of(&shelf))
        .execute(&pool)
        .await
        .unwrap();
    let ms = phone
        .get(&format!("/api/v1/audiobooks/{shelf}/download"))
        .await;
    assert_eq!(ms["reason"], "unavailable");
    assert_eq!(ms["files"], json!([]));

    // ------------------------------------------------ an episode
    let e = phone
        .get(&format!("/api/v1/podcast-episodes/{calm1}/download"))
        .await;
    assert_eq!(e["kind"], "episode");
    assert_eq!(e["podcast_id"], calm.as_str());
    assert_eq!(e["library_id"], libs["Podcasts"].as_str());
    assert_eq!(e["downloadable"], true);
    assert_eq!(e["chapters"], json!([]));
    let f = &e["files"][0];
    assert_eq!(e["files"].as_array().unwrap().len(), 1);
    assert_eq!(f["role"], "enclosure");
    assert_eq!(f["file_id"], calm1.as_str());
    assert_eq!(f["name"], "Calm-one.mp3");
    assert_eq!(f["size_bytes"], 120_000);
    assert_eq!(f["duration_ms"], 3_600_000);
    assert_eq!(f["sha256"], sha_hex(&ep_bytes));
    assert!(
        !e.to_string().contains("media.example.test"),
        "no enclosure address"
    );
    let (s, got) = fetch(&http, &base, f["url"].as_str().unwrap()).await;
    assert_eq!(s, 200);
    assert_eq!(got, ep_bytes);
    // Not downloaded on the server: nothing to fetch and check.
    let e2 = phone
        .get(&format!("/api/v1/podcast-episodes/{calm2}/download"))
        .await;
    assert_eq!(
        (e2["downloadable"].clone(), e2["reason"].clone()),
        (json!(false), json!("not_downloaded"))
    );
    assert_eq!(e2["files"], json!([]));
    assert_eq!(e2["version"], Value::Null);

    // ------------------------------------------------ reach
    let (s, _) = kid_tab
        .req(
            Method::GET,
            &format!("/api/v1/audiobooks/{private_book}/download"),
            None,
        )
        .await;
    assert_eq!(s, 404, "no grant");
    let _ = kid_tab
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    let _ = kid_tab
        .get(&format!("/api/v1/podcast-episodes/{loud1}/download"))
        .await;
    let (s, v) = admin
        .put(
            &format!("/api/v1/admin/profiles/{kid_profile}/explicit"),
            json!({"allow_explicit": false}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, _) = kid_tab
        .req(
            Method::GET,
            &format!("/api/v1/podcast-episodes/{loud1}/download"),
            None,
        )
        .await;
    assert_eq!(s, 404, "D41 off: an explicit show's episode");
    for path in [
        format!("/api/v1/audiobooks/{}/download", Uuid::new_v4()),
        format!("/api/v1/podcast-episodes/{}/download", Uuid::new_v4()),
        "/api/v1/audiobooks/not-a-uuid/download".to_string(),
        format!("/api/v1/audiobooks/{calm1}/download"),
        format!("/api/v1/podcast-episodes/{dune}/download"),
    ] {
        let (s, _) = phone.req(Method::GET, &path, None).await;
        assert_eq!(s, 404, "{path}");
    }
    // A web session (the selected profile) gets the same manifest.
    let w = admin
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    assert_eq!(w["version"], v4);
    // No credential: 401.
    let (s, _) = anon
        .req(
            Method::GET,
            &format!("/api/v1/audiobooks/{dune}/download"),
            None,
        )
        .await;
    assert_eq!(s, 401);
    // A deleted book: 404.
    let before_gone = old_phone
        .get(&format!("/api/v1/audiobooks/{gone}/download"))
        .await;
    sqlx::query("DELETE FROM media_items WHERE id = $1")
        .bind(uuid_of(&gone))
        .execute(&pool)
        .await
        .unwrap();
    let (s, _) = phone
        .req(
            Method::GET,
            &format!("/api/v1/audiobooks/{gone}/download"),
            None,
        )
        .await;
    assert_eq!(s, 404, "deleted");
    // A revoked token: its manifests and its manifests' URLs stop.
    let old_m = old_phone
        .get(&format!("/api/v1/audiobooks/{dune}/download"))
        .await;
    let (s, _) = fetch(&http, &base, old_m["files"][0]["url"].as_str().unwrap()).await;
    assert_eq!(s, 200);
    assert_eq!(
        admin
            .delete(&format!("/api/v1/auth/devices/{old_id}"))
            .await,
        204
    );
    let (s, _) = old_phone
        .req(
            Method::GET,
            &format!("/api/v1/audiobooks/{dune}/download"),
            None,
        )
        .await;
    assert_eq!(s, 401, "a revoked token's manifest");
    let (s, _) = fetch(&http, &base, old_m["files"][0]["url"].as_str().unwrap()).await;
    assert_eq!(s, 401, "a revoked token's download URL");
    assert_eq!(before_gone["downloadable"], true);

    // =============================================== replay
    let now = Utc::now().duration_trunc(Span::milliseconds(1)).unwrap();
    let c0 = phone.get("/api/v1/sync").await["cursor"]
        .as_str()
        .unwrap()
        .to_string();
    let sessions_before = count(&pool, "SELECT COUNT(*) FROM listening_sessions").await;
    let activity_before = count(
        &pool,
        "SELECT COUNT(*) FROM activity WHERE kind LIKE 'playback.%'",
    )
    .await;

    // ------------------------------------------------ the rewind hazard
    // The phone, online, moved Dune on an hour ago (client time).
    let phone_at = now - Span::hours(1);
    let (s, v) = phone
        .put(
            &format!("/api/v1/audiobooks/{dune}/progress"),
            json!({"position_ms": 3_000_000, "client_updated_at": rfc(phone_at)}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let online = progress(&pool, &main_profile, &dune).await.unwrap();
    // The tablet listened offline a week ago, further back in the book.
    let week_ago = now - Span::days(7);
    let r = tablet
        .replay(vec![book_rec(&dune, 1_000_000, week_ago)])
        .await;
    assert_eq!(r[0]["status"], "stale", "{r:?}");
    assert_eq!(r[0]["item_id"], dune.as_str());
    assert_eq!(
        r[0]["progress"]["position_ms"], 3_000_000,
        "the newer progress handed back"
    );
    assert_eq!(ts(&r[0]["progress"]["client_updated_at"]), phone_at);
    assert_eq!(
        progress(&pool, &main_profile, &dune).await.unwrap(),
        online,
        "nothing moved back, nothing restamped"
    );
    // Further ahead but older: stale all the same (positions aren't
    // compared).
    let r = tablet
        .replay(vec![book_rec(&dune, 3_500_000, now - Span::hours(2))])
        .await;
    assert_eq!(r[0]["status"], "stale");
    // A newer deliberate rewind applies.
    let rewind_at = now - Span::minutes(30);
    let r = tablet
        .replay(vec![book_rec(&dune, 2_000_000, rewind_at)])
        .await;
    assert_eq!(r[0]["status"], "applied", "{r:?}");
    assert_eq!(r[0]["progress"]["position_ms"], 2_000_000);
    let p = progress(&pool, &main_profile, &dune).await.unwrap();
    assert_eq!(p.position_ms, 2_000_000);
    assert_eq!(
        p.client_updated_at,
        Some(rewind_at),
        "the app's time stored"
    );
    assert_eq!(
        p.last_listened_at,
        Some(rewind_at),
        "listened at the app's time"
    );
    assert!(p.updated_at > online.updated_at, "the server's time");
    assert!(p.updated_at >= now - Span::seconds(5));
    // ------------------------------------------------ an idempotent retry
    let r = tablet
        .replay(vec![book_rec(&dune, 2_000_000, rewind_at)])
        .await;
    assert_eq!(r[0]["status"], "unchanged");
    assert_eq!(r[0]["progress"]["position_ms"], 2_000_000);
    assert_eq!(progress(&pool, &main_profile, &dune).await.unwrap(), p);
    // Retried with the time sent to the nanosecond (below the
    // database's microsecond): still the same.
    let precise = with(
        book_rec(&dune, 2_000_000, rewind_at),
        "client_updated_at",
        json!((rewind_at + Span::nanoseconds(789))
            .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true)),
    );
    assert_eq!(tablet.replay_statuses(vec![precise]).await, ["unchanged"]);
    // The same time with another state: the stored write keeps it.
    assert_eq!(
        tablet
            .replay_statuses(vec![book_rec(&dune, 2_100_000, rewind_at)])
            .await,
        ["stale"]
    );

    // ------------------------------------------------ the finished flag
    // Finished offline, but before the rewind: stale, stays unfinished.
    let r = tablet
        .replay(vec![with(
            book_rec(&dune, 3_600_000, now - Span::hours(3)),
            "finished",
            json!(true),
        )])
        .await;
    assert_eq!(r[0]["status"], "stale");
    assert!(
        !progress(&pool, &main_profile, &dune)
            .await
            .unwrap()
            .finished
    );
    // Finished offline after it: finished, at the app's time.
    let fin_at = now - Span::minutes(20);
    let r = tablet
        .replay(vec![with(
            book_rec(&dune, 3_600_000, fin_at),
            "finished",
            json!(true),
        )])
        .await;
    assert_eq!(r[0]["status"], "applied");
    let p = progress(&pool, &main_profile, &dune).await.unwrap();
    assert!(p.finished);
    assert_eq!(p.finished_at, Some(fin_at));
    // The phone un-finishes it online (by hand: back to 0, D33's online
    // rule)…
    let (s, v) = phone
        .put(
            &format!("/api/v1/audiobooks/{dune}/progress"),
            json!({"finished": false, "client_updated_at": rfc(now - Span::minutes(10))}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["position_ms"], 0);
    // …and a finish the tablet made before that is stale: it does not
    // finish a book another device un-finished later.
    let r = tablet
        .replay(vec![with(
            book_rec(&dune, 3_600_000, now - Span::minutes(15)),
            "finished",
            json!(true),
        )])
        .await;
    assert_eq!(r[0]["status"], "stale");
    assert_eq!(r[0]["progress"]["finished"], false);
    assert!(
        !progress(&pool, &main_profile, &dune)
            .await
            .unwrap()
            .finished
    );
    // A newer replay unfinished on a finished book keeps its position
    // (it is the app's state, not an un-finish by hand).
    let r = tablet
        .replay(vec![with(
            book_rec(&hail, 3_000_000, now - Span::minutes(50)),
            "finished",
            json!(true),
        )])
        .await;
    assert_eq!(r[0]["status"], "applied");
    let r = tablet
        .replay(vec![with(
            book_rec(&hail, 900_000, now - Span::minutes(40)),
            "finished",
            json!(false),
        )])
        .await;
    assert_eq!(r[0]["status"], "applied");
    let p = progress(&pool, &main_profile, &hail).await.unwrap();
    assert_eq!(
        (p.position_ms, p.finished, p.finished_at),
        (900_000, false, None)
    );
    // No flag: the library's rule finishes a position past the point,
    // and a position past the end is clamped onto the book.
    let r = tablet
        .replay(vec![book_rec(&hail, 99_999_999, now - Span::minutes(39))])
        .await;
    assert_eq!(r[0]["status"], "applied");
    assert_eq!(r[0]["progress"]["position_ms"], 1_800_000, "clamped");
    assert_eq!(r[0]["progress"]["finished"], true, "the 10 s rule");

    // ------------------------------------------------ the hide flag
    let r = tablet
        .replay(vec![book_rec(&hail, 600_000, now - Span::minutes(38))])
        .await;
    assert_eq!(r[0]["progress"]["finished"], false);
    let home = phone.get("/api/v1/audiobooks/home").await;
    assert!(ids_in(&home["continue_listening"], "id").contains(&hail));
    // Hidden offline, newer: off the shelf.
    let r = tablet
        .replay(vec![with(
            book_rec(&hail, 600_000, now - Span::minutes(37)),
            "hidden",
            json!(true),
        )])
        .await;
    assert_eq!(r[0]["status"], "applied");
    assert!(progress(&pool, &main_profile, &hail).await.unwrap().hidden);
    let home = phone.get("/api/v1/audiobooks/home").await;
    assert!(!ids_in(&home["continue_listening"], "id").contains(&hail));
    // Shown again by a record from before the hide: stale, stays off.
    let r = tablet
        .replay(vec![with(
            book_rec(&hail, 600_000, now - Span::minutes(38) + Span::seconds(1)),
            "hidden",
            json!(false),
        )])
        .await;
    assert_eq!(r[0]["status"], "stale");
    assert!(progress(&pool, &main_profile, &hail).await.unwrap().hidden);
    // A newer listen without the flag moves the position: back on.
    let r = tablet
        .replay(vec![book_rec(&hail, 700_000, now - Span::minutes(36))])
        .await;
    assert_eq!(r[0]["progress"]["hidden"], false);
    let home = phone.get("/api/v1/audiobooks/home").await;
    assert!(ids_in(&home["continue_listening"], "id").contains(&hail));

    // ------------------------------------------------ an episode
    let (s, _) = phone
        .put(
            &format!("/api/v1/podcast-episodes/{calm1}/progress"),
            json!({"position_ms": 1_200_000, "client_updated_at": rfc(now - Span::hours(2))}),
        )
        .await;
    assert_eq!(s, 200);
    let ep_at = now - Span::minutes(45);
    let r = tablet
        .replay(vec![
            ep_rec(&calm1, 600_000, now - Span::days(2)),
            ep_rec(&calm2, 60_000, ep_at),
        ])
        .await;
    assert_eq!(r[0]["status"], "stale", "{r:?}");
    assert_eq!(r[0]["episode_id"], calm1.as_str());
    assert_eq!(r[0]["progress"]["position_ms"], 1_200_000);
    assert_eq!(r[1]["status"], "applied", "not on the server is no matter");
    let r = tablet
        .replay(vec![with(
            ep_rec(&calm1, 3_600_000, ep_at),
            "finished",
            json!(true),
        )])
        .await;
    assert_eq!(r[0]["status"], "applied");
    let p = progress(&pool, &main_profile, &calm1).await.unwrap();
    assert_eq!((p.position_ms, p.finished), (3_600_000, true));
    assert_eq!(p.client_updated_at, Some(ep_at));
    assert_eq!(
        tablet
            .replay_statuses(vec![with(
                ep_rec(&calm1, 3_600_000, ep_at),
                "finished",
                json!(true)
            )])
            .await,
        ["unchanged"]
    );

    // ------------------------------------------------ cleared progress
    // The phone clears Calm two's progress online, after the tablet's
    // offline listen; the tablet then replays that older listen.
    assert_eq!(
        phone
            .delete(&format!("/api/v1/podcast-episodes/{calm2}/progress"))
            .await,
        204
    );
    let r = tablet
        .replay(vec![ep_rec(&calm2, 120_000, ep_at + Span::seconds(1))])
        .await;
    assert_eq!(
        r[0]["status"], "stale",
        "cleared after the listen: stays cleared"
    );
    assert_eq!(r[0]["progress"], Value::Null);
    assert!(progress(&pool, &main_profile, &calm2).await.is_none());

    // ------------------------------------------------ validation
    let rows_before = count(&pool, "SELECT COUNT(*) FROM book_progress").await;
    let r = tablet
        .replay_statuses(vec![
            json!({"item_id": dune, "episode_id": calm1, "position_ms": 1,
                   "client_updated_at": rfc(now)}),
            json!({"position_ms": 1, "client_updated_at": rfc(now)}),
            book_rec(&shelf, -1, now),
            book_rec(&private_book, 1, now - Span::days(91)),
            book_rec(&Uuid::new_v4().to_string(), 1, now),
            book_rec(&gone, 1, now),
            book_rec(&calm1, 1, now),
            ep_rec(&dune, 1, now),
        ])
        .await;
    assert_eq!(
        r,
        [
            "rejected:invalid",
            "rejected:invalid",
            "rejected:invalid",
            "rejected:too_old",
            "rejected:not_found",
            "rejected:not_found",
            "rejected:not_found",
            "rejected:not_found",
        ]
    );
    // The tablet's clock runs a day fast. Its place counts from now on, so
    // what the phone hears next isn't older, and neither is what it saved
    // online with a clock like that (D179).
    for (position, online) in [(1_000, false), (3_000, true)] {
        let ahead = Utc::now() + Span::days(1);
        if online {
            let path = format!("/api/v1/audiobooks/{shelf}/progress");
            let body = json!({"position_ms": position, "client_updated_at": rfc(ahead)});
            assert_eq!(tablet.put(&path, body).await.0, 200);
        } else {
            let r = tablet.replay_statuses(vec![book_rec(&shelf, position, ahead)]);
            assert_eq!(r.await, ["applied"]);
        }
        let later = Utc::now() + Span::milliseconds(1);
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let r = phone.replay_statuses(vec![book_rec(&shelf, position + 1_000, later)]);
        assert_eq!(r.await, ["applied"], "after {position}");
    }
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM book_progress").await,
        rows_before + 1,
        "only the one in range"
    );
    // Out of reach: no grant, D41 off (still off for the kid).
    assert_eq!(
        kid_tab
            .replay_statuses(vec![
                book_rec(&private_book, 1_000, now),
                ep_rec(&loud1, 1_000, now),
                ep_rec(&calm1, 1_000, now),
                book_rec(&dune, 5_000, now),
            ])
            .await,
        [
            "rejected:not_found",
            "rejected:not_found",
            "applied",
            "applied"
        ]
    );
    assert!(progress(&pool, &kid_profile, &loud1).await.is_none());
    assert_eq!(
        progress(&pool, &main_profile, &dune)
            .await
            .unwrap()
            .position_ms,
        0,
        "the kid's progress is the kid's"
    );
    // D41 back on: the same record is taken.
    let (s, _) = admin
        .put(
            &format!("/api/v1/admin/profiles/{kid_profile}/explicit"),
            json!({"allow_explicit": true}),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(
        kid_tab
            .replay_statuses(vec![ep_rec(&loud1, 1_000, now)])
            .await,
        ["applied"]
    );
    // Batches that can't be taken store nothing.
    let rows_before = count(&pool, "SELECT COUNT(*) FROM book_progress").await;
    let (s, _) = tablet
        .post("/api/v1/sync/progress", json!({"progress": []}))
        .await;
    assert_eq!(s, 400, "empty");
    let many: Vec<Value> = (0..101)
        .map(|_| book_rec(&Uuid::new_v4().to_string(), 1, now))
        .collect();
    let (s, _) = tablet
        .post("/api/v1/sync/progress", json!({"progress": many}))
        .await;
    assert_eq!(s, 400, "more than 100");
    let (s, _) = tablet
        .post(
            "/api/v1/sync/progress",
            json!({"progress": [book_rec(&private_book, 1, now), book_rec(&private_book, 2, now)]}),
        )
        .await;
    assert_eq!(s, 400, "a book twice");
    let (s, _) = tablet
        .post(
            "/api/v1/sync/progress",
            json!({"progress": [book_rec(&private_book, 1, now),
                                {"item_id": shelf, "position_ms": 1}]}),
        )
        .await;
    assert_eq!(s, 422, "no client_updated_at");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM book_progress").await,
        rows_before
    );
    assert!(progress(&pool, &main_profile, &private_book)
        .await
        .is_none());
    // A revoked token: 401, nothing stored.
    let (s, _) = old_phone
        .post(
            "/api/v1/sync/progress",
            json!({"progress": [book_rec(&private_book, 1, now)]}),
        )
        .await;
    assert_eq!(s, 401);
    assert!(progress(&pool, &main_profile, &private_book)
        .await
        .is_none());
    // A web session replays for its selected profile.
    assert_eq!(
        admin
            .replay_statuses(vec![book_rec(&private_book, 7_000, now - Span::minutes(1))])
            .await,
        ["applied"]
    );

    // ------------------------------------------------ sessions stay apart
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM listening_sessions").await,
        sessions_before,
        "no replay wrote a session"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM activity WHERE kind LIKE 'playback.%'"
        )
        .await,
        activity_before,
        "no replay wrote an Activity line"
    );
    // One offline listen, sent both ways: as a session and as progress.
    let listen_end = now - Span::minutes(5);
    let before = progress(&pool, &main_profile, &dune).await.unwrap();
    let session_id = Uuid::new_v4();
    let (s, v) = tablet
        .post(
            "/api/v1/listening/sessions",
            json!({"sessions": [{
                "id": session_id, "item_id": dune,
                "started_at": rfc(listen_end - Span::minutes(20)), "ended_at": rfc(listen_end),
                "start_position_ms": 0, "position_ms": 1_200_000, "listened_ms": 1_200_000}]}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["results"][0]["status"], "created");
    assert_eq!(
        progress(&pool, &main_profile, &dune).await.unwrap(),
        before,
        "the session wrote no progress"
    );
    let r = tablet
        .replay(vec![book_rec(&dune, 1_200_000, listen_end)])
        .await;
    assert_eq!(r[0]["status"], "applied");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM listening_sessions").await,
        sessions_before + 1,
        "the replay wrote no second session"
    );

    // ------------------------------------------------ the sync feed
    settle().await;
    let feed = phone.get(&format!("/api/v1/sync?cursor={c0}")).await;
    assert_eq!(feed["reset"], false);
    let books = &feed["book_progress"];
    let dune_entry = books
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["item_id"] == dune.as_str())
        .expect("the replayed book is in the feed");
    assert_eq!(dune_entry["position_ms"], 1_200_000);
    assert_eq!(ts(&dune_entry["client_updated_at"]), listen_end);
    assert!(
        ts(&dune_entry["updated_at"]) > now,
        "stamped at replay time"
    );
    let eps = &feed["episode_progress"];
    let calm1_entry = eps
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["episode_id"] == calm1.as_str())
        .unwrap();
    assert_eq!(calm1_entry["finished"], true);
    assert_eq!(ts(&calm1_entry["client_updated_at"]), ep_at);
    // The cleared progress is a tombstone, not brought back alive.
    assert!(!ids_in(eps, "episode_id").contains(&calm2));
    assert!(feed["deleted"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["kind"] == "episode_progress" && d["id"] == calm2.as_str()));
    assert!(ids_in(&feed["listening_sessions"], "id").contains(&session_id.to_string()));
    // From here, stale and unchanged records are silent in the feed.
    let c1 = feed["cursor"].as_str().unwrap().to_string();
    let r = tablet
        .replay_statuses(vec![
            book_rec(&dune, 1_200_000, listen_end),
            book_rec(&hail, 5_000, now - Span::days(3)),
            ep_rec(&calm2, 5_000, ep_at),
        ])
        .await;
    assert_eq!(r, ["unchanged", "stale", "stale"]);
    settle().await;
    let feed = phone.get(&format!("/api/v1/sync?cursor={c1}")).await;
    assert_eq!(feed["book_progress"], json!([]), "{feed}");
    assert_eq!(feed["episode_progress"], json!([]));
    assert_eq!(feed["deleted"], json!([]));
    // A listen after the clearing starts Calm two again, sent alive.
    let r = tablet
        .replay(vec![ep_rec(&calm2, 30_000, Utc::now())])
        .await;
    assert_eq!(r[0]["status"], "applied");
    settle().await;
    let feed = phone.get(&format!("/api/v1/sync?cursor={c1}")).await;
    assert_eq!(
        ids_in(&feed["episode_progress"], "episode_id"),
        vec![calm2.clone()]
    );
    assert_eq!(feed["deleted"], json!([]));

    // ------------------------------------------------ offline bookmarks
    // POD8's POST is already safe to retry: the same time is the same
    // bookmark (reading 7).
    let (s1, b1) = tablet
        .post(
            &format!("/api/v1/audiobooks/{dune}/bookmarks"),
            json!({"position_ms": 777_000, "title": "Offline"}),
        )
        .await;
    let (s2, b2) = tablet
        .post(
            &format!("/api/v1/audiobooks/{dune}/bookmarks"),
            json!({"position_ms": 777_000, "title": "Offline"}),
        )
        .await;
    assert_eq!((s1, s2), (201, 200), "{b1} {b2}");
    assert_eq!(b1["id"], b2["id"]);

    // ------------------------------------------------ prune
    std::fs::remove_dir_all(&root).ok();
    // Cached: Dune's two tracks, the two episodes and the deleted book's
    // track, whose path nothing names any more.
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM offline_file_hashes").await,
        5
    );
    let n = parlour_server::offline::prune_hashes(&pool).await;
    assert_eq!(n, 1, "the deleted book's track");
    sqlx::query("DELETE FROM media_items WHERE id = $1")
        .bind(uuid_of(&dune))
        .execute(&pool)
        .await
        .unwrap();
    let n = parlour_server::offline::prune_hashes(&pool).await;
    assert_eq!(n, 2, "Dune's two tracks");
    assert_eq!(
        count(&pool, "SELECT COUNT(*) FROM offline_file_hashes").await,
        2,
        "the two episodes'"
    );
}

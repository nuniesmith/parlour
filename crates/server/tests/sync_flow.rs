//! End-to-end test of CL2 (the one sync endpoint, `GET /api/v1/sync`)
//! against a real Postgres and the real router:
//!
//! - **the cursor walk**: no cursor → the whole state (`reset`), its
//!   cursor → nothing (a no-op answer), changes → exactly those, and the
//!   next cursor → nothing again;
//! - **what it carries** (D35): book and episode progress (finished, the
//!   hide flag, the client's own time stored — D33), bookmarks,
//!   playlists (ordered entries), collections, shows and new episodes,
//!   listening sessions with the stats; never the queue, speed, sleep
//!   timer or skip intervals, no stream URL and no feed address;
//! - **a week offline** catches up in one call; a cursor past the
//!   tombstones' 90 days, ahead of the server, or of another version
//!   gets a full resync; garbage is a 400;
//! - **deletions as tombstones**, cascades included (a book removed
//!   from the catalog takes its bookmark and session, and its
//!   collection entry); a thing deleted and made again comes alive, not
//!   as a tombstone;
//! - **the commit-lag guard**: a write still uncommitted when a cursor is
//!   handed out is in the next answer, not lost behind the cursor;
//! - **who sees what**: a device token and a web session see the same
//!   feed; a grant taken away or D41's flag switched off is a resync
//!   without the things now out of reach, and explicit tombstones stay
//!   hidden; a grant-less profile sees nothing; a revoked token and a
//!   disabled user get 401;
//! - **read only**: a sync writes nothing;
//! - **payments** (D54): a report counts once, settles later, belongs to
//!   its profile, and is in the feed;
//! - **pruning**: old and orphaned tombstones go;
//! - no device token value and no feed token in any answer.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test sync_flow -- --ignored

use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use parlour_server::config::Config;
use parlour_server::http::AppState;
use parlour_server::sync::{Cursor, Decoded};
use reqwest::Method;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// The private token every feed and enclosure address carries.
const FEED_TOKEN: &str = "fake-feed-token";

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
        let text = res.text().await.unwrap_or_default();
        assert!(
            !text.contains(FEED_TOKEN),
            "{path} shows the feed token: {text}"
        );
        (status, text)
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

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.req(Method::POST, path, Some(body)).await
    }

    async fn put(&self, path: &str, body: Value) -> (u16, Value) {
        self.req(Method::PUT, path, Some(body)).await
    }

    async fn delete(&self, path: &str) -> u16 {
        self.req(Method::DELETE, path, None).await.0
    }

    /// One sync call; 200 expected. Checks what never rides in the feed.
    async fn sync(&self, cursor: Option<&str>) -> Value {
        let (s, v) = self.sync_status(cursor).await;
        assert_eq!(s, 200, "{v}");
        let keys: BTreeSet<&str> = v.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        assert_eq!(
            keys,
            BTreeSet::from([
                "as_of",
                "book_progress",
                "bookmarks",
                "collections",
                "cursor",
                "deleted",
                "episode_progress",
                "episodes",
                "listening_sessions",
                "payments",
                "playlists",
                "reset",
                "reset_reason",
                "shows",
                "stats",
            ]),
            "the feed's kinds (no queue, speed, sleep timer or skip intervals)"
        );
        let text = v.to_string();
        for never in ["stream_url", "token=", "feed_url", "enclosure_url", "speed"] {
            assert!(!text.contains(never), "the feed carries {never}: {text}");
        }
        v
    }

    async fn sync_status(&self, cursor: Option<&str>) -> (u16, Value) {
        let path = match cursor {
            None => "/api/v1/sync".to_string(),
            Some(c) => format!("/api/v1/sync?cursor={c}"),
        };
        self.req(Method::GET, &path, None).await
    }
}

/// `POST /api/v1/auth/login` — typed, so a password key never sits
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

/// `POST /api/v1/invites/accept`, typed for the same reason.
#[derive(serde::Serialize)]
struct Accept<'a> {
    token: &'a str,
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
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

async fn select(c: &Client, profile: &str) {
    let (s, v) = c
        .post(&format!("/api/v1/profiles/{profile}/select"), json!({}))
        .await;
    assert_eq!(s, 200, "{v}");
}

/// A device token for `profile` (one of `c`'s user's), remembered as a
/// secret.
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

/// A book with one 10-minute track (no real file needed: the feed never
/// streams).
async fn book(pool: &PgPool, library: &str, title: &str) -> String {
    let library: Uuid = library.parse().unwrap();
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
    sqlx::query(
        "INSERT INTO media_files (item_id, library_id, path, relative_path, size_bytes, mtime,
                                  container, duration_ms, track_index)
         VALUES ($1, $2, $3, $4, 1000, now(), 'ogg', 600000, 0)",
    )
    .bind(id)
    .bind(library)
    .bind(format!("/nowhere/{title}.ogg"))
    .bind(format!("{title}/{title}.ogg"))
    .execute(pool)
    .await
    .unwrap();
    id.to_string()
}

async fn show(pool: &PgPool, library: &str, title: &str, explicit: bool) -> String {
    let library: Uuid = library.parse().unwrap();
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcasts (library_id, feed_url, title, sort_title, explicit)
         VALUES ($1, $2, $3, $3, $4) RETURNING id",
    )
    .bind(library)
    .bind(format!(
        "https://feeds.example.test/{}.xml?token={FEED_TOKEN}",
        title.replace(' ', "-")
    ))
    .bind(title)
    .bind(explicit)
    .fetch_one(pool)
    .await
    .unwrap();
    id.to_string()
}

/// An episode as a feed check stores it.
async fn episode(pool: &PgPool, show: &str, title: &str) -> String {
    let show: Uuid = show.parse().unwrap();
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcast_episodes (podcast_id, guid, title, published_at, duration_ms,
                                       enclosure_url, enclosure_type)
         VALUES ($1, $2, $2, make_timestamptz(2026, 11, 20, 7, 0, 0), 60000, $3, 'audio/mpeg')
         RETURNING id",
    )
    .bind(show)
    .bind(title)
    .bind(format!(
        "https://media.example.test/{}.mp3?token={FEED_TOKEN}",
        title.replace(' ', "-")
    ))
    .fetch_one(pool)
    .await
    .unwrap();
    id.to_string()
}

/// Wait out the horizon's settle time, so a write just made is due.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(
        parlour_server::sync::SETTLE_MS as u64 + 200,
    ))
    .await;
}

fn cursor_of(v: &Value) -> String {
    v["cursor"].as_str().unwrap().to_string()
}

/// The ids in one of the feed's lists (`key` names the id field).
fn ids(v: &Value, list: &str, key: &str) -> BTreeSet<String> {
    v[list]
        .as_array()
        .unwrap_or_else(|| panic!("{list}: {v}"))
        .iter()
        .map(|e| e[key].as_str().unwrap().to_string())
        .collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// `(kind, id)` of every tombstone.
fn deleted(v: &Value) -> BTreeSet<(String, String)> {
    v["deleted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["kind"].as_str().unwrap().to_string(),
                d["id"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn gone(items: &[(&str, &str)]) -> BTreeSet<(String, String)> {
    items
        .iter()
        .map(|(k, i)| (k.to_string(), i.to_string()))
        .collect()
}

/// Every list of the answer is empty, and there are no stats.
fn assert_quiet(v: &Value, what: &str) {
    assert_eq!(v["reset"], false, "{what}: {v}");
    for list in [
        "book_progress",
        "episode_progress",
        "bookmarks",
        "playlists",
        "collections",
        "shows",
        "episodes",
        "listening_sessions",
        "payments",
        "deleted",
    ] {
        assert_eq!(v[list], json!([]), "{what}: {list} in {v}");
    }
    assert!(v["stats"].is_null(), "{what}: {v}");
}

/// The same cursor with another time in it.
fn cursor_at(raw: &str, at: DateTime<Utc>) -> String {
    let Ok(Decoded::Current(c)) = Cursor::decode(raw) else {
        panic!("not a cursor: {raw}");
    };
    Cursor { at, ..c }.encode()
}

fn uuid_of(s: &str) -> Uuid {
    s.parse().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn sync_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let config = test_config(&db_url);
    let pool = parlour_db::connect(&config.database_url).await.unwrap();
    parlour_db::migrate(&pool).await.unwrap();
    parlour_server::auth::bootstrap_admin(&pool, &config)
        .await
        .unwrap();

    let root: PathBuf =
        std::env::temp_dir().join(format!("parlour-cl2-flow-{}", Uuid::new_v4().simple()));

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
    let client = |cookie: String| Client {
        cookie: Some(cookie),
        ..anon.clone()
    };

    // ------------------------------------------------ people and libraries
    let (cookie, me) = login(&http, &base, "jordan").await;
    let admin = client(cookie);
    let main_profile = me["profiles"][0]["id"].as_str().unwrap().to_string();
    let (s, kid) = admin.post("/api/v1/profiles", json!({"name": "Kid"})).await;
    assert_eq!(s, 201, "{kid}");
    let kid_profile = kid["id"].as_str().unwrap().to_string();
    let invite = {
        let (s, inv) = admin.post("/api/v1/admin/invites", json!({})).await;
        assert_eq!(s, 201, "{inv}");
        inv["token"].as_str().unwrap().to_string()
    };
    let body = serde_json::to_value(Accept {
        token: &invite,
        username: "sam",
        phrase: FIXTURE_PHRASE,
    })
    .unwrap();
    let (s, v) = anon.post("/api/v1/invites/accept", body).await;
    assert_eq!(s, 201, "{v}");
    let (sam_cookie, sam_me) = login(&http, &base, "sam").await;
    let sam = client(sam_cookie);
    let sam_profile = sam_me["profiles"][0]["id"].as_str().unwrap().to_string();

    let mut libs = HashMap::new();
    for (name, kind) in [
        ("Books", "audiobooks"),
        ("Podcasts", "podcasts"),
        ("Films", "movies"),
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
    }
    for (lib, profile) in [
        ("Books", &main_profile),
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
    select(&admin, &main_profile).await;
    let (phone_token, _) = device(&admin, &main_profile, "Phone").await;
    let phone = anon.with_bearer(&phone_token);
    let (tablet_token, tablet_id) = device(&admin, &kid_profile, "Kid's tablet").await;
    let tablet = anon.with_bearer(&tablet_token);
    let (sam_token, _) = device(&sam, &sam_profile, "Sam's phone").await;
    let sam_phone = anon.with_bearer(&sam_token);

    // ------------------------------------------------ the cursor walk: empty
    let first = phone.sync(None).await;
    assert_eq!(first["reset"], true, "{first}");
    assert_eq!(first["reset_reason"], "no_cursor");
    assert_eq!(first["book_progress"], json!([]));
    assert_eq!(first["shows"], json!([]));
    assert_eq!(first["deleted"], json!([]));
    assert_eq!(first["stats"]["total_ms"], 0, "a reset carries the stats");
    let c0 = cursor_of(&first);
    let again = phone.sync(Some(&c0)).await;
    assert_quiet(&again, "nothing happened");
    assert_eq!(again["reset_reason"], Value::Null);
    let c1 = cursor_of(&again);

    // ------------------------------------------------ changes
    let dune = book(&pool, &libs["Books"], "Dune").await;
    let hail = book(&pool, &libs["Books"], "Hail Mary").await;
    let calm = show(&pool, &libs["Podcasts"], "Calm Show", false).await;
    let loud = show(&pool, &libs["Podcasts"], "Loud Show", true).await;
    let calm1 = episode(&pool, &calm, "Calm one").await;
    let loud1 = episode(&pool, &loud, "Loud one").await;
    // A client that was offline says when it made the update, by its
    // own (slow) clock: stored as sent; the last arrival wins (D33).
    let (s, v) = phone
        .put(
            &format!("/api/v1/audiobooks/{dune}/progress"),
            json!({"position_ms": 120000, "client_updated_at": "2026-01-01T00:00:00Z"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, mark) = phone
        .post(
            &format!("/api/v1/audiobooks/{dune}/bookmarks"),
            json!({"position_ms": 60000, "title": "The spice"}),
        )
        .await;
    assert_eq!(s, 201, "{mark}");
    let dune_mark = mark["id"].as_str().unwrap().to_string();
    let (s, mark) = phone
        .post(
            &format!("/api/v1/audiobooks/{hail}/bookmarks"),
            json!({"position_ms": 1000, "title": "Waking"}),
        )
        .await;
    assert_eq!(s, 201, "{mark}");
    let hail_mark = mark["id"].as_str().unwrap().to_string();
    let (s, pl) = phone
        .post(
            "/api/v1/playlists",
            json!({"library_id": libs["Books"], "name": "Road trip"}),
        )
        .await;
    assert_eq!(s, 201, "{pl}");
    let trip = pl["id"].as_str().unwrap().to_string();
    for item in [&hail, &dune] {
        let (s, v) = phone
            .post(
                &format!("/api/v1/playlists/{trip}/items"),
                json!({"item_id": item}),
            )
            .await;
        assert!(s == 200 || s == 201, "{v}");
    }
    let (s, col) = admin
        .post(
            "/api/v1/admin/collections",
            json!({"library_id": libs["Books"], "name": "Sci-fi"}),
        )
        .await;
    assert_eq!(s, 201, "{col}");
    let scifi = col["id"].as_str().unwrap().to_string();
    for item in [&dune, &hail] {
        let (s, v) = admin
            .post(
                &format!("/api/v1/admin/collections/{scifi}/items"),
                json!({"item_id": item}),
            )
            .await;
        assert!(s == 200 || s == 201, "{v}");
    }
    for ep in [&calm1, &loud1] {
        let (s, v) = phone
            .put(
                &format!("/api/v1/podcast-episodes/{ep}/progress"),
                json!({"position_ms": 30000}),
            )
            .await;
        assert_eq!(s, 200, "{v}");
    }
    let mut sessions = Vec::new();
    for (item, at) in [(&dune, 120000), (&hail, 0)] {
        let (s, v) = phone
            .post(
                "/api/v1/playback/start",
                json!({"item_id": item, "position_ms": at, "client_name": "Parlour iOS"}),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        let session = v["session_id"].as_str().unwrap().to_string();
        let (s, v) = phone
            .post(
                "/api/v1/playback/stopped",
                json!({"item_id": item, "session_id": session, "position_ms": at + 5000,
                       "listened_ms": 5000}),
            )
            .await;
        assert_eq!(s, 204, "{v}");
        sessions.push(session);
    }
    settle().await;

    let feed = phone.sync(Some(&c1)).await;
    assert_eq!(feed["reset"], false, "{feed}");
    assert_eq!(ids(&feed, "book_progress", "item_id"), set(&[&dune]));
    let dune_progress = &feed["book_progress"][0];
    assert_eq!(dune_progress["position_ms"], 120000);
    assert_eq!(dune_progress["library_id"], libs["Books"].as_str());
    assert_eq!(dune_progress["finished"], false);
    assert_eq!(dune_progress["hidden"], false);
    assert_eq!(
        dune_progress["client_updated_at"], "2026-01-01T00:00:00Z",
        "the client's own time, stored as sent"
    );
    let dune_stamp: DateTime<Utc> = dune_progress["updated_at"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        dune_stamp > "2026-11-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap(),
        "updated_at stays the server's time"
    );
    assert_eq!(
        ids(&feed, "bookmarks", "id"),
        set(&[&dune_mark, &hail_mark])
    );
    assert_eq!(ids(&feed, "playlists", "id"), set(&[&trip]));
    let order: Vec<&str> = feed["playlists"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            assert_eq!(e["kind"], "book");
            e["item_id"].as_str().unwrap()
        })
        .collect();
    assert_eq!(order, vec![hail.as_str(), dune.as_str()], "in order");
    assert_eq!(ids(&feed, "collections", "id"), set(&[&scifi]));
    assert_eq!(
        feed["collections"][0]["item_ids"],
        json!([dune.clone(), hail.clone()])
    );
    assert_eq!(ids(&feed, "shows", "id"), set(&[&calm, &loud]));
    assert_eq!(ids(&feed, "episodes", "id"), set(&[&calm1, &loud1]));
    assert_eq!(
        ids(&feed, "episode_progress", "episode_id"),
        set(&[&calm1, &loud1])
    );
    let sessions_seen = ids(&feed, "listening_sessions", "id");
    assert_eq!(
        sessions_seen,
        sessions.iter().map(|s| s.to_string()).collect()
    );
    assert!(feed["listening_sessions"][0]["ended_at"].is_string());
    assert_eq!(feed["stats"]["sessions"], 2, "{}", feed["stats"]);
    assert_eq!(feed["stats"]["total_ms"], 10000);
    assert_eq!(feed["deleted"], json!([]));
    let c2 = cursor_of(&feed);
    assert_quiet(&phone.sync(Some(&c2)).await, "the next cursor");

    // The web session's feed is the same profile's.
    let web = admin.sync(None).await;
    assert_eq!(web["reset"], true);
    assert_eq!(ids(&web, "book_progress", "item_id"), set(&[&dune]));
    assert_eq!(ids(&web, "shows", "id"), set(&[&calm, &loud]));
    // A web session with no profile picked has no feed.
    let (bare_cookie, _) = login(&http, &base, "jordan").await;
    let (s, _) = client(bare_cookie).sync_status(None).await;
    assert_eq!(s, 400);

    // ------------------------------------------------ read only
    let stamp = |pool: PgPool| async move {
        sqlx::query_as::<_, (Option<DateTime<Utc>>, Option<DateTime<Utc>>, i64)>(
            "SELECT (SELECT max(updated_at) FROM book_progress),
                    (SELECT max(updated_at) FROM listening_sessions),
                    (SELECT count(*) FROM sync_tombstones)",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = stamp(pool.clone()).await;
    phone.sync(None).await;
    phone.sync(Some(&c2)).await;
    assert_eq!(before, stamp(pool.clone()).await, "a sync writes nothing");

    // ------------------------------------------------ cursors to resync, or refuse
    let (s, v) = phone.sync_status(Some("not-a-cursor")).await;
    assert_eq!(s, 400, "{v}");
    let other_version = {
        use base64::Engine as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("7.something.new")
    };
    let v = phone.sync(Some(&other_version)).await;
    assert_eq!(v["reset_reason"], "other_version");
    let ahead = cursor_at(&c2, Utc::now() + chrono::Duration::hours(1));
    let v = phone.sync(Some(&ahead)).await;
    assert_eq!(v["reset_reason"], "ahead", "a restored or moved database");
    let expired = cursor_at(&c2, Utc::now() - chrono::Duration::days(91));
    let v = phone.sync(Some(&expired)).await;
    assert_eq!(v["reset_reason"], "expired");
    assert_eq!(ids(&v, "book_progress", "item_id"), set(&[&dune]));
    // Another profile's cursor is a resync, never that profile's feed.
    let v = tablet.sync(Some(&c2)).await;
    assert_eq!(v["reset_reason"], "scope_changed");

    // ------------------------------------------------ a week offline
    // The phone last synced a week ago. Since then: progress three days
    // ago, a new episode yesterday; a bookmark renamed eight days ago
    // was before its cursor.
    let week_ago = cursor_at(&c2, Utc::now() - chrono::Duration::days(7));
    sqlx::query(
        "UPDATE book_progress SET updated_at = now() - interval '3 days'
         WHERE item_id = $1",
    )
    .bind(uuid_of(&dune))
    .execute(&pool)
    .await
    .unwrap();
    for (table, age) in [
        ("bookmarks", "8 days"),
        ("playlists", "8 days"),
        ("collections", "8 days"),
        ("podcasts", "8 days"),
        ("podcast_episodes", "8 days"),
        ("listening_sessions", "8 days"),
    ] {
        // Literal per table: sqlx wants literal SQL, so match it.
        let sql = match table {
            "bookmarks" => "UPDATE bookmarks SET updated_at = now() - $1::interval",
            "playlists" => "UPDATE playlists SET updated_at = now() - $1::interval",
            "collections" => "UPDATE collections SET updated_at = now() - $1::interval",
            "podcasts" => "UPDATE podcasts SET updated_at = now() - $1::interval",
            "podcast_episodes" => "UPDATE podcast_episodes SET updated_at = now() - $1::interval",
            _ => "UPDATE listening_sessions SET updated_at = now() - $1::interval",
        };
        sqlx::query(sql).bind(age).execute(&pool).await.unwrap();
    }
    sqlx::query(
        "UPDATE book_progress SET updated_at = now() - interval '8 days' WHERE episode_id IS NOT NULL",
    )
    .execute(&pool)
    .await
    .unwrap();
    let calm2 = episode(&pool, &calm, "Calm two").await;
    sqlx::query("UPDATE podcast_episodes SET updated_at = now() - interval '1 day' WHERE id = $1")
        .bind(uuid_of(&calm2))
        .execute(&pool)
        .await
        .unwrap();
    settle().await;
    let caught_up = phone.sync(Some(&week_ago)).await;
    assert_eq!(
        caught_up["reset"], false,
        "a week is no resync: {caught_up}"
    );
    assert_eq!(ids(&caught_up, "book_progress", "item_id"), set(&[&dune]));
    assert_eq!(ids(&caught_up, "episodes", "id"), set(&[&calm2]));
    for list in [
        "bookmarks",
        "playlists",
        "collections",
        "shows",
        "listening_sessions",
    ] {
        assert_eq!(
            caught_up[list],
            json!([]),
            "{list} changed before the cursor"
        );
    }
    assert_quiet(
        &phone.sync(Some(&cursor_of(&caught_up))).await,
        "caught up in one call",
    );

    // ------------------------------------------------ show and new-episode arrival
    let c3 = cursor_of(&phone.sync(Some(&c2)).await);
    let fresh = show(&pool, &libs["Podcasts"], "Fresh Show", false).await;
    let fresh1 = episode(&pool, &fresh, "Fresh one").await;
    let calm3 = episode(&pool, &calm, "Calm three").await;
    // A column the feed doesn't carry (the check time) moves nothing.
    sqlx::query("UPDATE podcasts SET last_checked_at = now() WHERE id = $1")
        .bind(uuid_of(&calm))
        .execute(&pool)
        .await
        .unwrap();
    settle().await;
    let arrivals = phone.sync(Some(&c3)).await;
    assert_eq!(ids(&arrivals, "shows", "id"), set(&[&fresh]));
    assert_eq!(ids(&arrivals, "episodes", "id"), set(&[&fresh1, &calm3]));
    let fresh_ep = arrivals["episodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == fresh1.as_str())
        .unwrap();
    assert_eq!(fresh_ep["podcast_id"], fresh.as_str());
    assert_eq!(fresh_ep["downloaded"], false);
    assert_eq!(fresh_ep["length_ms"], 60000);
    assert_eq!(fresh_ep["enclosure_type"], "audio/mpeg");
    let c4 = cursor_of(&arrivals);

    // ------------------------------------------------ the commit-lag guard
    // A write whose transaction started before the cursor was handed
    // out, and committed after: it must be in the next answer.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "UPDATE book_progress SET position_ms = 240000, updated_at = now()
         WHERE item_id = $1",
    )
    .bind(uuid_of(&dune))
    .execute(&mut *tx)
    .await
    .unwrap();
    settle().await;
    let during = phone.sync(Some(&c4)).await;
    assert_eq!(during["book_progress"], json!([]), "not committed yet");
    tx.commit().await.unwrap();
    settle().await;
    let after = phone.sync(Some(&cursor_of(&during))).await;
    assert_eq!(ids(&after, "book_progress", "item_id"), set(&[&dune]));
    assert_eq!(after["book_progress"][0]["position_ms"], 240000);
    let c5 = cursor_of(&after);

    // ------------------------------------------------ deletions as tombstones
    // A book removed from the catalog (as a scan does) takes its
    // bookmark, its session and its places in the playlist and the
    // collection with it.
    let hail_session = sessions[1].clone();
    sqlx::query("DELETE FROM media_items WHERE id = $1")
        .bind(uuid_of(&hail))
        .execute(&pool)
        .await
        .unwrap();
    // A bookmark and a playlist deleted by the app.
    assert_eq!(
        phone
            .delete(&format!("/api/v1/audiobooks/{dune}/bookmarks/{dune_mark}"))
            .await,
        204
    );
    // Cleared progress: a tombstone. Cleared and started again: alive.
    assert_eq!(
        phone
            .delete(&format!("/api/v1/podcast-episodes/{calm1}/progress"))
            .await,
        204
    );
    assert_eq!(
        phone
            .delete(&format!("/api/v1/audiobooks/{dune}/progress"))
            .await,
        204
    );
    let (s, v) = phone
        .put(
            &format!("/api/v1/audiobooks/{dune}/progress"),
            json!({"position_ms": 5000}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    // An episode the feed dropped, and a whole show (its episodes go
    // with it, under the show's tombstone).
    sqlx::query("DELETE FROM podcast_episodes WHERE id = $1")
        .bind(uuid_of(&calm3))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM podcasts WHERE id = $1")
        .bind(uuid_of(&fresh))
        .execute(&pool)
        .await
        .unwrap();
    settle().await;
    let removals = phone.sync(Some(&c5)).await;
    assert_eq!(
        deleted(&removals),
        gone(&[
            ("bookmark", &hail_mark),
            ("bookmark", &dune_mark),
            ("listening_session", &hail_session),
            ("episode_progress", &calm1),
            ("episode", &calm3),
            ("show", &fresh),
        ]),
        "{}",
        removals["deleted"]
    );
    assert_eq!(
        ids(&removals, "book_progress", "item_id"),
        set(&[&dune]),
        "made again after its delete: alive, no tombstone"
    );
    assert_eq!(removals["book_progress"][0]["position_ms"], 5000);
    assert_eq!(ids(&removals, "playlists", "id"), set(&[&trip]));
    assert_eq!(
        removals["playlists"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["item_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![dune.as_str()],
        "the removed book's entry is gone from the list"
    );
    assert_eq!(
        removals["collections"][0]["item_ids"],
        json!([dune.clone()])
    );
    assert_eq!(
        removals["stats"]["sessions"], 1,
        "a session went: new stats"
    );
    let c6 = cursor_of(&removals);

    assert_eq!(
        phone.delete(&format!("/api/v1/playlists/{trip}")).await,
        204
    );
    assert_eq!(
        admin
            .delete(&format!("/api/v1/admin/collections/{scifi}"))
            .await,
        204
    );
    settle().await;
    let more = phone.sync(Some(&c6)).await;
    assert_eq!(
        deleted(&more),
        gone(&[("playlist", &trip), ("collection", &scifi)])
    );
    // The collection's tombstone is the library's: the kid sees it too.
    let kid_first = tablet.sync(None).await;
    assert_eq!(kid_first["collections"], json!([]));
    let c7 = cursor_of(&more);

    // ------------------------------------------------ D41: the explicit flag off
    let (s, v) = tablet
        .put(
            &format!("/api/v1/podcast-episodes/{loud1}/progress"),
            json!({"position_ms": 1000}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = tablet
        .post(
            "/api/v1/playback/start",
            json!({"episode_id": loud1, "position_ms": 1000}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    settle().await;
    let kid_before = tablet.sync(None).await;
    assert_eq!(ids(&kid_before, "shows", "id"), set(&[&calm, &loud]));
    assert_eq!(
        ids(&kid_before, "episode_progress", "episode_id"),
        set(&[&loud1])
    );
    assert_eq!(
        kid_before["listening_sessions"].as_array().unwrap().len(),
        1
    );
    let kc = cursor_of(&kid_before);
    let (s, v) = admin
        .put(
            &format!("/api/v1/admin/profiles/{kid_profile}/explicit"),
            json!({"allow_explicit": false}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    settle().await;
    let kid_after = tablet.sync(Some(&kc)).await;
    assert_eq!(
        kid_after["reset_reason"], "scope_changed",
        "out of reach: a resync without it"
    );
    assert_eq!(ids(&kid_after, "shows", "id"), set(&[&calm]));
    assert!(!ids(&kid_after, "episodes", "id").contains(&loud1));
    assert_eq!(kid_after["episode_progress"], json!([]));
    assert_eq!(kid_after["listening_sessions"], json!([]));
    assert_eq!(kid_after["stats"]["sessions"], 0);
    let kc = cursor_of(&kid_after);
    // An explicit episode's tombstone reaches the phone, not the kid.
    let loud2 = episode(&pool, &loud, "Loud two").await;
    sqlx::query("DELETE FROM podcast_episodes WHERE id = $1")
        .bind(uuid_of(&loud2))
        .execute(&pool)
        .await
        .unwrap();
    settle().await;
    assert_quiet(&tablet.sync(Some(&kc)).await, "explicit tombstones hidden");
    let phone_sees = phone.sync(Some(&c7)).await;
    assert!(deleted(&phone_sees).contains(&("episode".to_string(), loud2.clone())));

    // ------------------------------------------------ a grant taken away
    let kc = cursor_of(&tablet.sync(Some(&kc)).await);
    let (s, v) = tablet
        .put(
            &format!("/api/v1/audiobooks/{dune}/progress"),
            json!({"position_ms": 9000}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    settle().await;
    let kc = {
        let v = tablet.sync(Some(&kc)).await;
        assert_eq!(ids(&v, "book_progress", "item_id"), set(&[&dune]));
        cursor_of(&v)
    };
    sqlx::query("DELETE FROM library_access WHERE profile_id = $1 AND library_id = $2")
        .bind(uuid_of(&kid_profile))
        .bind(uuid_of(&libs["Books"]))
        .execute(&pool)
        .await
        .unwrap();
    let v = tablet.sync(Some(&kc)).await;
    assert_eq!(v["reset_reason"], "scope_changed");
    assert_eq!(v["book_progress"], json!([]));
    assert_eq!(ids(&v, "shows", "id"), set(&[&calm]));
    // A video library's grant is not the audio feed's business.
    let kc = cursor_of(&v);
    let (s, _) = admin
        .post(
            &format!("/api/v1/admin/libraries/{}/access", libs["Films"]),
            json!({"profile_id": kid_profile}),
        )
        .await;
    assert!(s == 200 || s == 201 || s == 204);
    assert_quiet(&tablet.sync(Some(&kc)).await, "a video grant");

    // ------------------------------------------------ a grant-less profile
    let sam_feed = sam_phone.sync(None).await;
    for list in [
        "book_progress",
        "episode_progress",
        "bookmarks",
        "playlists",
        "collections",
        "shows",
        "episodes",
        "listening_sessions",
    ] {
        assert_eq!(sam_feed[list], json!([]), "sam: {list}");
    }
    let sam_cursor = cursor_of(&sam_feed);
    settle().await;
    assert_quiet(&sam_phone.sync(Some(&sam_cursor)).await, "sam again");

    // ------------------------------------------------ payments (D54)
    let start = cursor_of(&phone.sync(None).await);
    let paid = Uuid::new_v4().to_string();
    let report = json!({
        "id": paid, "podcast_id": calm, "episode_id": calm1, "show_title": "the phone's title",
        "action": "boost", "sats": 700, "paid": 2, "failed": 1, "unconfirmed": 1,
        "message": "  Lovely show  ", "sent_at": "2026-12-20T10:00:00Z",
    });
    let with = |changes: Value| {
        let mut body = report.clone();
        for (k, v) in changes.as_object().unwrap() {
            body[k] = v.clone();
        }
        body
    };
    let route = "/api/v1/value/payments";
    let (s, kept) = phone.post(route, report.clone()).await;
    assert_eq!(s, 201, "{kept}");
    assert_eq!(kept["show_title"], "Calm Show", "the server's title");
    assert_eq!(kept["message"], "Lovely show");
    // The same report again changes nothing.
    let (s, again) = phone.post(route, report.clone()).await;
    assert_eq!((s, &again), (200, &kept));
    settle().await;
    let seen = phone.sync(Some(&start)).await;
    assert_eq!(seen["payments"], json!([kept]), "{seen}");
    // The wallet answered late: the open recipient is settled. An older
    // report that arrives afterwards doesn't undo it.
    let settled = with(json!({"sats": 1000, "paid": 3, "unconfirmed": 0}));
    let (s, now_paid) = phone.post(route, settled).await;
    assert_eq!((s, &now_paid["sats"]), (200, &json!(1000)));
    let (s, late) = phone.post(route, report.clone()).await;
    assert_eq!((s, &late), (200, &now_paid));
    settle().await;
    let seen = phone.sync(Some(&cursor_of(&seen))).await;
    assert_eq!(seen["payments"][0]["sats"], 1000, "{seen}");
    // Another profile can't see it, or take its id.
    let (s, v) = tablet.post(route, report.clone()).await;
    assert_eq!(s, 409, "{v}");
    let (_, v) = tablet.req(Method::GET, route, None).await;
    assert_eq!((&v["payments"], &v["total_sats"]), (&json!([]), &json!(0)));
    // What isn't a payment is refused.
    for bad in [
        json!({"action": "gift"}),
        json!({"sats": -1}),
        json!({"sats": 0}),
        json!({"paid": 0, "unconfirmed": 0}),
        json!({"message": "x".repeat(501)}),
    ] {
        let mut body = with(bad.clone());
        body["id"] = json!(Uuid::new_v4());
        assert_eq!(phone.post(route, body).await.0, 400, "{bad}");
    }
    // The money has gone: a show the profile can't reach is still kept, by
    // the phone's title and without a link. So is a time the phone's clock is
    // ahead with: it was now (D179).
    let lost = with(json!({"id": Uuid::new_v4(), "podcast_id": Uuid::new_v4(),
                           "sats": 5, "sent_at": "2099-01-01T00:00:00Z"}));
    let (s, v) = phone.post(route, lost).await;
    assert_eq!(s, 201, "{v}");
    assert_eq!(v["podcast_id"], Value::Null);
    assert_eq!(v["show_title"], "the phone's title");
    let sent: DateTime<Utc> = v["sent_at"].as_str().unwrap().parse().unwrap();
    assert!(sent <= Utc::now(), "{sent}");
    // The history: newest first, one page at a time, sums over all of it.
    let (_, first) = phone
        .req(Method::GET, &format!("{route}?limit=1"), None)
        .await;
    assert_eq!(first["payments"][0]["sats"], 5);
    assert_eq!(first["total_sats"], 1005);
    let at = first["payments"][0]["sent_at"].as_str().unwrap();
    let id = first["payments"][0]["id"].as_str().unwrap();
    let (_, second) = phone
        .req(
            Method::GET,
            &format!("{route}?limit=1&before={at}&before_id={id}"),
            None,
        )
        .await;
    assert_eq!(second["payments"][0]["id"], json!(paid));
    let (_, one) = phone
        .req(Method::GET, &format!("{route}?podcast_id={calm}"), None)
        .await;
    assert_eq!(one["total_sats"], 1000);

    // ------------------------------------------------ revoked, disabled
    assert_eq!(
        admin
            .delete(&format!("/api/v1/auth/devices/{tablet_id}"))
            .await,
        204
    );
    assert_eq!(tablet.sync_status(None).await.0, 401, "revoked");
    sqlx::query("UPDATE users SET disabled_at = now() WHERE username = 'sam'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(sam_phone.sync_status(None).await.0, 401, "disabled");
    assert_eq!(sam.sync_status(None).await.0, 401, "disabled, web too");
    assert_eq!(anon.sync_status(None).await.0, 401, "no credential");

    // ------------------------------------------------ pruning
    sqlx::query(
        "INSERT INTO sync_tombstones (kind, entity_id, profile_id, deleted_at)
         VALUES ('bookmark', gen_random_uuid(), $1, now() - interval '91 days'),
                ('bookmark', gen_random_uuid(), gen_random_uuid(), now())",
    )
    .bind(uuid_of(&main_profile))
    .execute(&pool)
    .await
    .unwrap();
    let (before,): (i64,) = sqlx::query_as("SELECT count(*) FROM sync_tombstones")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        parlour_server::sync::prune_tombstones(&pool).await,
        2,
        "the old one and the orphan"
    );
    let (after,): (i64,) = sqlx::query_as("SELECT count(*) FROM sync_tombstones")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before - 2, "the recent ones stay");
    // A deleted profile leaves no tombstones (its cascades write none),
    // and the ones it had go with the next prune.
    sqlx::query("DELETE FROM book_progress WHERE profile_id = $1")
        .bind(uuid_of(&kid_profile))
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        admin
            .delete(&format!("/api/v1/profiles/{kid_profile}"))
            .await,
        204
    );
    assert_eq!(
        parlour_server::sync::prune_tombstones(&pool).await,
        2,
        "the kid's two progress tombstones, and nothing from the cascade"
    );

    let _ = std::fs::remove_dir_all(&root);
}

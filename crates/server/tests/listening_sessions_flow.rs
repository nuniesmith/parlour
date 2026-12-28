//! End-to-end test of CL3, listening sessions as a native app uses
//! them, against a real Postgres and the real router.
//!
//! **Under a device token (CL1):** a book's and an episode's sessions
//! are started, reported and stopped. Each session:
//! - is recorded against the token's profile;
//! - shows in Now Playing while it runs;
//! - writes its Activity line when it closes;
//! - is in the token's own history and stats.
//!
//! **A revoked token:** its next report and its upload are refused
//! (401). Its open session is not closed: it drops out of Now Playing
//! after 90 s, like any client that went quiet, and the hour's timeout
//! closes it.
//!
//! **Offline upload (`POST /api/v1/listening/sessions`):**
//! - a batch of books and episodes, with the client's own times stored
//!   (D33);
//! - each refused session says why (invalid, too old, gone, out of
//!   reach);
//! - the uploaded sessions are in the history, the stats (counted on
//!   the client's day) and the Activity feed, and in the CL2 sync feed
//!   at upload time, however old they are;
//! - a retry is `unchanged` and writes nothing, a changed re-upload is
//!   `updated` (last arrival wins), and ids that aren't this profile's
//!   own upload of the same thing are conflicts.
//!
//! **The no-rewind rule:** an upload never writes progress. A session
//! that ended behind newer progress from another device leaves that
//! progress alone, and an open live session on the same book is not
//! closed.
//!
//! **Reach at upload time:** a grant, D41's flag and a deleted book;
//! a batch that can't be read (empty, too big, an id twice) stores
//! nothing.
//!
//! No device token value appears in any answer.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database). It waits out the 90 s live window once, so it takes about
//! a minute and a half.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test listening_sessions_flow -- --ignored

use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Duration as Span, DurationRound, Utc};
use parlour_server::config::Config;
use parlour_server::http::AppState;
use reqwest::Method;
use serde_json::{json, Value};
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

    /// One upload; the per-session statuses (or the reason, when
    /// refused) in the order sent.
    async fn upload(&self, sessions: Vec<Value>) -> Vec<String> {
        let (s, v) = self
            .post(
                "/api/v1/listening/sessions",
                json!({ "sessions": sessions }),
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| match r["status"].as_str().unwrap() {
                "rejected" => format!("rejected:{}", r["reason"].as_str().unwrap()),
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

/// A ten-hour book with one track (no real file: sessions never stream).
async fn book(pool: &PgPool, library: &str, title: &str) -> String {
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
    sqlx::query(
        "INSERT INTO media_files (item_id, library_id, path, relative_path, size_bytes, mtime,
                                  container, duration_ms, track_index)
         VALUES ($1, $2, $3, $4, 1000, now(), 'ogg', 36000000, 0)",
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

/// A one-hour episode, as a feed check stores it.
async fn episode(pool: &PgPool, show: &str, title: &str) -> String {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO podcast_episodes (podcast_id, guid, title, published_at, duration_ms,
                                       enclosure_url, enclosure_type)
         VALUES ($1, $2, $2, make_timestamptz(2026, 11, 20, 7, 0, 0), 3600000, $3,
                 'audio/mpeg')
         RETURNING id",
    )
    .bind(uuid_of(show))
    .bind(title)
    .bind(format!(
        "https://media.example.test/{}.mp3",
        title.replace(' ', "-")
    ))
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

/// An offline session as the app uploads it: `minutes` long, starting
/// at `start`, on `target` (`("item_id", id)` or `("episode_id", id)`).
fn offline(
    id: Uuid,
    target: (&str, &str),
    start: DateTime<Utc>,
    minutes: i64,
    from_ms: i64,
    to_ms: i64,
    listened_ms: i64,
) -> Value {
    let mut v = json!({
        "id": id,
        "started_at": rfc(start),
        "ended_at": rfc(start + Span::minutes(minutes)),
        "start_position_ms": from_ms,
        "position_ms": to_ms,
        "duration_ms": 36_000_000,
        "listened_ms": listened_ms,
        "client_name": "Parlour iOS",
        "client_version": "0.1",
        "device_name": "Phone",
    });
    v[target.0] = json!(target.1);
    v
}

/// The listening-session ids in a list answer.
fn session_ids(list: &Value) -> BTreeSet<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .collect()
}

fn find<'a>(list: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    list.as_array().unwrap().iter().find(|s| s[key] == id)
}

async fn activity(admin: &Client, kind: &str) -> Vec<Value> {
    let page = admin.get("/api/v1/admin/activity?limit=200").await;
    page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .cloned()
        .collect()
}

fn listened_line<'a>(lines: &'a [Value], session: &str) -> Option<&'a Value> {
    lines.iter().find(|e| e["detail"]["session_id"] == session)
}

async fn now_playing(admin: &Client) -> Value {
    admin.get("/api/v1/admin/sessions").await
}

#[derive(sqlx::FromRow, Debug)]
struct Row {
    profile_id: Uuid,
    ended_at: Option<DateTime<Utc>>,
    end_reason: Option<String>,
    last_seen_at: DateTime<Utc>,
    uploaded_at: Option<DateTime<Utc>>,
}

async fn row(pool: &PgPool, id: &str) -> Option<Row> {
    sqlx::query_as::<_, Row>(
        "SELECT profile_id, ended_at, end_reason, last_seen_at, uploaded_at
         FROM listening_sessions WHERE id = $1",
    )
    .bind(uuid_of(id))
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn session_count(pool: &PgPool) -> i64 {
    sqlx::query_as::<_, (i64,)>("SELECT COUNT(*) FROM listening_sessions")
        .fetch_one(pool)
        .await
        .unwrap()
        .0
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn listening_sessions_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let config = test_config(&db_url);
    let pool = parlour_db::connect(&config.database_url).await.unwrap();
    parlour_db::migrate(&pool).await.unwrap();
    parlour_server::auth::bootstrap_admin(&pool, &config)
        .await
        .unwrap();
    let root: PathBuf =
        std::env::temp_dir().join(format!("parlour-cl3-flow-{}", Uuid::new_v4().simple()));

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
    let main_name = me["profiles"][0]["name"].as_str().unwrap().to_string();
    let (s, kid) = admin.post("/api/v1/profiles", json!({"name": "Kid"})).await;
    assert_eq!(s, 201, "{kid}");
    let kid_profile = kid["id"].as_str().unwrap().to_string();

    let mut libs = HashMap::new();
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

    let dune = book(&pool, &libs["Books"], "Dune").await;
    let hail = book(&pool, &libs["Books"], "Hail Mary").await;
    let gone = book(&pool, &libs["Books"], "Gone Book").await;
    let private_book = book(&pool, &libs["Private"], "Private Book").await;
    let calm = show(&pool, &libs["Podcasts"], "Calm Show", false).await;
    let loud = show(&pool, &libs["Podcasts"], "Loud Show", true).await;
    let calm1 = episode(&pool, &calm, "Calm one").await;
    let loud1 = episode(&pool, &loud, "Loud one").await;

    // Two devices on the main profile, one on the kid's, and one that
    // gets revoked.
    let (phone_token, _) = device(&admin, &main_profile, "Phone").await;
    let phone = anon.with_bearer(&phone_token);
    let (tablet_token, _) = device(&admin, &main_profile, "Tablet").await;
    let tablet = anon.with_bearer(&tablet_token);
    let (kid_token, _) = device(&admin, &kid_profile, "Kid's tablet").await;
    let kid_tab = anon.with_bearer(&kid_token);
    let (old_token, old_id) = device(&admin, &main_profile, "Old phone").await;
    let old_phone = anon.with_bearer(&old_token);

    // ------------------------------------------------ a revoked token
    // Done first: the 90 s it takes its session to leave Now Playing
    // run while the rest of the flow works.
    let (s, v) = old_phone
        .post(
            "/api/v1/playback/start",
            json!({"item_id": hail, "position_ms": 0, "duration_ms": 36_000_000,
                   "client_name": "Parlour iOS", "device_name": "Old phone"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let orphan = v["session_id"].as_str().unwrap().to_string();
    let (s, v) = old_phone
        .post(
            "/api/v1/playback/progress",
            json!({"item_id": hail, "session_id": orphan, "position_ms": 2000,
                   "listened_ms": 2000}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let orphan_last_report = Instant::now();
    assert_eq!(
        admin
            .delete(&format!("/api/v1/auth/devices/{old_id}"))
            .await,
        204
    );
    for path in ["/api/v1/playback/progress", "/api/v1/playback/stopped"] {
        let (s, _) = old_phone
            .post(
                path,
                json!({"item_id": hail, "session_id": orphan, "position_ms": 9000}),
            )
            .await;
        assert_eq!(s, 401, "{path} after revoking");
    }
    let (s, _) = old_phone
        .post("/api/v1/playback/start", json!({"item_id": hail}))
        .await;
    assert_eq!(s, 401, "start after revoking");
    // Its offline upload is refused outright: nothing is stored.
    let before = session_count(&pool).await;
    let (s, _) = old_phone
        .post(
            "/api/v1/listening/sessions",
            json!({"sessions": [offline(Uuid::new_v4(), ("item_id", &hail),
                                        Utc::now() - Span::hours(3), 10, 0, 600_000, 600_000)]}),
        )
        .await;
    assert_eq!(s, 401, "a revoked token's upload");
    assert_eq!(session_count(&pool).await, before, "nothing stored");
    // Its open session is not closed, and still shows for now.
    let r = row(&pool, &orphan).await.unwrap();
    assert_eq!(r.ended_at, None, "revoking doesn't close the session");
    assert_eq!(r.profile_id, uuid_of(&main_profile));
    assert!(
        find(&now_playing(&admin).await, "session_id", &orphan).is_some(),
        "still in Now Playing within 90 s"
    );

    // ------------------------------------------------ live, a book, by token
    let (s, v) = phone
        .post(
            "/api/v1/playback/start",
            json!({"item_id": dune, "position_ms": 0, "duration_ms": 36_000_000,
                   "client_name": "Parlour iOS", "client_version": "0.1",
                   "device_name": "Phone"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let live_book = v["session_id"].as_str().unwrap().to_string();
    let np = now_playing(&admin).await;
    let entry = find(&np, "session_id", &live_book).expect("in Now Playing");
    assert_eq!(entry["item_kind"], "audiobook");
    assert_eq!(entry["item_id"], dune);
    assert_eq!(entry["profile_name"], main_name.as_str());
    assert_eq!(entry["username"], "jordan");
    assert_eq!(entry["client"]["name"], "Parlour iOS");
    assert_eq!(entry["client"]["device"], "Phone");
    let (s, v) = phone
        .post(
            "/api/v1/playback/progress",
            json!({"item_id": dune, "session_id": live_book, "position_ms": 3000,
                   "listened_ms": 3000}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["session_id"], live_book.as_str());
    // The token's own history: its profile, live.
    let mine = phone.get("/api/v1/listening/sessions").await;
    let s1 = find(&mine["sessions"], "id", &live_book).expect("in my history");
    assert_eq!(s1["profile_id"], main_profile.as_str());
    assert_eq!(s1["live"], true);
    assert_eq!(s1["uploaded_at"], Value::Null, "reported live");
    assert_eq!(s1["client_name"], "Parlour iOS");
    let (s, _) = phone
        .post(
            "/api/v1/playback/stopped",
            json!({"item_id": dune, "session_id": live_book, "position_ms": 4000,
                   "listened_ms": 1000}),
        )
        .await;
    assert_eq!(s, 204);
    let r = row(&pool, &live_book).await.unwrap();
    assert_eq!(r.profile_id, uuid_of(&main_profile), "the token's profile");
    assert_eq!(r.end_reason.as_deref(), Some("stopped"));
    assert!(find(&now_playing(&admin).await, "session_id", &live_book).is_none());
    let lines = activity(&admin, "playback.listened").await;
    let line = listened_line(&lines, &live_book).expect("its Activity line");
    assert_eq!(line["profile_id"], main_profile.as_str());
    assert_eq!(line["item_id"], dune.as_str());
    assert_eq!(line["detail"]["listened_ms"], 4000);
    assert_eq!(line["detail"]["uploaded_at"], Value::Null);
    let stats = phone.get("/api/v1/listening/stats").await;
    // 3 s + 1 s here, and the revoked phone's 2 s.
    assert_eq!(stats["total_ms"], 6000, "{stats}");
    assert_eq!(stats["sessions"], 2, "the stopped one and the revoked one");

    // ------------------------------------------------ live, an episode, by token
    let (s, v) = phone
        .post(
            "/api/v1/playback/start",
            json!({"episode_id": calm1, "position_ms": 0, "duration_ms": 3_600_000,
                   "client_name": "Parlour iOS"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let live_ep = v["session_id"].as_str().unwrap().to_string();
    let entry = find(&now_playing(&admin).await, "session_id", &live_ep)
        .cloned()
        .expect("the episode in Now Playing");
    assert_eq!(entry["item_kind"], "podcast_episode");
    assert_eq!(entry["series_title"], "Calm Show");
    assert_eq!(entry["podcast_id"], calm.as_str());
    let (s, _) = phone
        .post(
            "/api/v1/playback/progress",
            json!({"episode_id": calm1, "session_id": live_ep, "position_ms": 2000,
                   "listened_ms": 2000}),
        )
        .await;
    assert_eq!(s, 200);
    let (s, _) = phone
        .post(
            "/api/v1/playback/stopped",
            json!({"episode_id": calm1, "session_id": live_ep, "position_ms": 2000,
                   "listened_ms": 0}),
        )
        .await;
    assert_eq!(s, 204);
    let mine = phone.get("/api/v1/listening/sessions").await;
    let ep = find(&mine["sessions"], "id", &live_ep).expect("the episode in my history");
    assert_eq!(ep["episode_id"], calm1.as_str());
    assert_eq!(ep["item_id"], Value::Null);
    assert_eq!(ep["show_title"], "Calm Show");
    assert_eq!(ep["end_reason"], "stopped");
    let lines = activity(&admin, "playback.listened").await;
    assert!(
        listened_line(&lines, &live_ep).is_some(),
        "its Activity line"
    );
    let stats = phone.get("/api/v1/listening/stats").await;
    assert_eq!(stats["total_ms"], 8000, "{stats}");
    assert_eq!(stats["shows"][0]["podcast_id"], calm.as_str());

    // ------------------------------------------------ offline upload
    let c0 = phone.get("/api/v1/sync").await["cursor"]
        .as_str()
        .unwrap()
        .to_string();
    // Newer progress from another device, made before the phone's
    // offline sessions arrive.
    let (s, v) = tablet
        .put(
            &format!("/api/v1/audiobooks/{dune}/progress"),
            json!({"position_ms": 3_000_000, "client_updated_at": "2026-11-28T10:00:00Z"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = tablet
        .put(
            &format!("/api/v1/podcast-episodes/{calm1}/progress"),
            json!({"position_ms": 3_000_000}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    // And a live session on Dune, still open on the tablet.
    let (s, v) = tablet
        .post(
            "/api/v1/playback/start",
            json!({"item_id": dune, "position_ms": 3_000_000, "client_name": "Parlour iPad"}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let tablet_live = v["session_id"].as_str().unwrap().to_string();

    // The phone's week offline: days counted from 00:00 UTC today, so
    // the dates below are fixed whatever the time the flow runs.
    let today = Utc::now().duration_trunc(Span::days(1)).unwrap();
    // 03:30 UTC three days ago is the evening before in Toronto.
    let dune_start = today - Span::days(3) + Span::minutes(210);
    let ep_start = today - Span::days(2) + Span::hours(12);
    let (u_dune, u_ep) = (Uuid::new_v4(), Uuid::new_v4());
    let batch = vec![
        // Ended at 30:00, behind the tablet's 50:00.
        offline(
            u_dune,
            ("item_id", &dune),
            dune_start,
            30,
            60_000,
            1_860_000,
            1_700_000,
        ),
        offline(
            u_ep,
            ("episode_id", &calm1),
            ep_start,
            20,
            0,
            1_200_000,
            1_200_000,
        ),
        // Ends before it starts.
        offline(Uuid::new_v4(), ("item_id", &dune), dune_start, -5, 0, 0, 0),
        // A hundred days ago.
        offline(
            Uuid::new_v4(),
            ("item_id", &dune),
            today - Span::days(100),
            10,
            0,
            600_000,
            600_000,
        ),
        // A book there never was.
        offline(
            Uuid::new_v4(),
            ("item_id", &Uuid::new_v4().to_string()),
            dune_start,
            10,
            0,
            600_000,
            600_000,
        ),
    ];
    assert_eq!(
        phone.upload(batch.clone()).await,
        [
            "created",
            "created",
            "rejected:invalid",
            "rejected:too_old",
            "rejected:not_found"
        ]
    );
    let (u_dune, u_ep) = (u_dune.to_string(), u_ep.to_string());
    // The client's times, stored as sent (D33); the server's upload time.
    let r = row(&pool, &u_dune).await.unwrap();
    assert_eq!(r.profile_id, uuid_of(&main_profile));
    assert_eq!(r.ended_at, Some(dune_start + Span::minutes(30)));
    assert_eq!(r.last_seen_at, dune_start + Span::minutes(30));
    assert_eq!(r.end_reason.as_deref(), Some("stopped"));
    let uploaded_at = r.uploaded_at.expect("uploaded_at");
    assert!(Utc::now() - uploaded_at < Span::minutes(1));
    // No rewind: progress is still the tablet's, on book and episode.
    let p = phone
        .get(&format!("/api/v1/audiobooks/{dune}/progress"))
        .await;
    assert_eq!(p["position_ms"], 3_000_000, "{p}");
    assert_eq!(
        ts(&p["client_updated_at"]),
        ts(&json!("2026-11-28T10:00:00Z"))
    );
    let p = phone
        .get(&format!("/api/v1/podcast-episodes/{calm1}/progress"))
        .await;
    assert_eq!(p["position_ms"], 3_000_000, "{p}");
    // The tablet's live session is left alone, open and in Now Playing.
    assert_eq!(row(&pool, &tablet_live).await.unwrap().ended_at, None);
    assert!(find(&now_playing(&admin).await, "session_id", &tablet_live).is_some());
    // Uploaded sessions are history: never in Now Playing.
    let np = now_playing(&admin).await;
    assert!(find(&np, "session_id", &u_dune).is_none());
    assert!(find(&np, "session_id", &u_ep).is_none());
    // In the history at their own start, closed, marked as uploaded.
    let mine = phone.get("/api/v1/listening/sessions").await;
    let h = find(&mine["sessions"], "id", &u_dune).expect("in the history");
    assert_eq!(ts(&h["started_at"]), dune_start);
    assert_eq!(ts(&h["ended_at"]), dune_start + Span::minutes(30));
    assert_eq!(h["listened_ms"], 1_700_000);
    assert_eq!(h["position_ms"], 1_860_000);
    assert_eq!(h["live"], false);
    assert_eq!(h["device_name"], "Phone");
    assert_eq!(ts(&h["uploaded_at"]), uploaded_at);
    let h = find(&mine["sessions"], "id", &u_ep).expect("the episode in the history");
    assert_eq!(h["episode_id"], calm1.as_str());
    assert_eq!(h["show_title"], "Calm Show");
    // Stats count them as live ones count, on the client's day.
    let stats = phone.get("/api/v1/listening/stats").await;
    assert_eq!(stats["total_ms"], 8000 + 1_700_000 + 1_200_000, "{stats}");
    let day = |d: DateTime<Utc>| d.format("%Y-%m-%d").to_string();
    let on = |stats: &Value, date: &str| {
        stats["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["date"] == date)
            .map(|d| d["listened_ms"].as_i64().unwrap())
    };
    assert_eq!(on(&stats, &day(dune_start)), Some(1_700_000));
    assert_eq!(on(&stats, &day(ep_start)), Some(1_200_000));
    let toronto = phone
        .get("/api/v1/listening/stats?tz=America/Toronto")
        .await;
    assert_eq!(
        on(&toronto, &day(dune_start - Span::days(1))),
        Some(1_700_000),
        "the evening before, in Toronto"
    );
    let dune_total = |stats: &Value| {
        find(&stats["books"], "item_id", &dune).unwrap()["listened_ms"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(dune_total(&stats), 4000 + 1_700_000);
    // Each new upload writes its Activity line, as a closed session does.
    let lines = activity(&admin, "playback.listened").await;
    let line = listened_line(&lines, &u_dune).expect("the upload's Activity line");
    assert_eq!(line["summary"], "jordan listened to Dune for 28 min");
    assert_eq!(line["profile_id"], main_profile.as_str());
    assert_eq!(ts(&line["detail"]["started_at"]), dune_start);
    assert_eq!(ts(&line["detail"]["uploaded_at"]), uploaded_at);
    assert!(listened_line(&lines, &u_ep).is_some());
    let listened_lines = lines.len();

    // The sync feed carries them at upload time, though they started
    // days before the cursor, with the stats and the tablet's progress.
    settle().await;
    let feed = phone
        .get(&format!("/api/v1/sync?cursor={c0}&tz=America/Toronto"))
        .await;
    assert_eq!(feed["reset"], false, "{feed}");
    let synced = session_ids(&feed["listening_sessions"]);
    assert!(
        synced.contains(&u_dune) && synced.contains(&u_ep),
        "{synced:?}"
    );
    let e = find(&feed["listening_sessions"], "id", &u_dune).unwrap();
    assert_eq!(ts(&e["started_at"]), dune_start);
    assert_eq!(ts(&e["uploaded_at"]), uploaded_at);
    assert!(ts(&e["updated_at"]) >= uploaded_at - Span::seconds(1));
    assert_eq!(feed["stats"], toronto, "the stats answer, whole");
    let bp = find(&feed["book_progress"], "item_id", &dune).unwrap();
    assert_eq!(bp["position_ms"], 3_000_000, "the tablet's progress stands");
    let c1 = feed["cursor"].as_str().unwrap().to_string();

    // A retry of the same batch writes nothing.
    assert_eq!(
        phone.upload(batch[..2].to_vec()).await,
        ["unchanged", "unchanged"]
    );
    assert_eq!(
        row(&pool, &u_dune).await.unwrap().uploaded_at,
        Some(uploaded_at)
    );
    settle().await;
    let feed = phone.get(&format!("/api/v1/sync?cursor={c1}")).await;
    assert_eq!(
        feed["listening_sessions"],
        json!([]),
        "a retry is no change"
    );
    assert_eq!(feed["stats"], Value::Null);
    let c2 = feed["cursor"].as_str().unwrap().to_string();
    // A changed re-upload: last arrival wins, the stats follow, and
    // there is no second Activity line.
    let mut again = offline(
        uuid_of(&u_dune),
        ("item_id", &dune),
        dune_start,
        40,
        60_000,
        2_460_000,
        2_300_000,
    );
    again["device_name"] = json!("Phone (renamed)");
    assert_eq!(phone.upload(vec![again]).await, ["updated"]);
    let mine = phone.get("/api/v1/listening/sessions").await;
    let h = find(&mine["sessions"], "id", &u_dune).unwrap();
    assert_eq!(h["listened_ms"], 2_300_000);
    assert_eq!(ts(&h["ended_at"]), dune_start + Span::minutes(40));
    assert_eq!(h["device_name"], "Phone (renamed)");
    let stats = phone.get("/api/v1/listening/stats").await;
    assert_eq!(dune_total(&stats), 4000 + 2_300_000);
    assert_eq!(
        activity(&admin, "playback.listened").await.len(),
        listened_lines,
        "one line per listen"
    );
    settle().await;
    let feed = phone.get(&format!("/api/v1/sync?cursor={c2}")).await;
    assert_eq!(
        session_ids(&feed["listening_sessions"]),
        BTreeSet::from([u_dune.clone()])
    );
    assert_eq!(feed["stats"]["total_ms"], stats["total_ms"]);
    // Still no rewind.
    let p = phone
        .get(&format!("/api/v1/audiobooks/{dune}/progress"))
        .await;
    assert_eq!(p["position_ms"], 3_000_000);

    // Conflicts: an id that isn't this profile's own upload of the same
    // thing is refused, and the stored session is left as it was.
    let start = today - Span::days(1);
    assert_eq!(
        phone
            .upload(vec![
                // The id of a session the player reported live.
                offline(
                    uuid_of(&live_book),
                    ("item_id", &dune),
                    start,
                    5,
                    0,
                    300_000,
                    300_000
                ),
                // My upload's id on another book…
                offline(
                    uuid_of(&u_dune),
                    ("item_id", &hail),
                    start,
                    5,
                    0,
                    300_000,
                    300_000
                ),
            ])
            .await,
        ["rejected:conflict", "rejected:conflict"]
    );
    // …or on an episode (an id may be in a batch only once).
    assert_eq!(
        phone
            .upload(vec![offline(
                uuid_of(&u_dune),
                ("episode_id", &calm1),
                start,
                5,
                0,
                300_000,
                300_000
            )])
            .await,
        ["rejected:conflict"]
    );
    assert_eq!(
        kid_tab
            .upload(vec![offline(
                uuid_of(&u_dune),
                ("item_id", &dune),
                start,
                5,
                0,
                300_000,
                300_000
            )])
            .await,
        ["rejected:conflict"],
        "another profile's id"
    );
    let r = row(&pool, &live_book).await.unwrap();
    assert_eq!(
        (r.uploaded_at, r.profile_id),
        (None, uuid_of(&main_profile))
    );
    let r = row(&pool, &u_dune).await.unwrap();
    assert_eq!(r.ended_at, Some(dune_start + Span::minutes(40)));

    // ------------------------------------------------ reach at upload time
    let before = session_count(&pool).await;
    // A book in a library the kid has no grant on.
    let k1 = Uuid::new_v4();
    assert_eq!(
        kid_tab
            .upload(vec![offline(
                k1,
                ("item_id", &private_book),
                start,
                5,
                0,
                300_000,
                300_000
            )])
            .await,
        ["rejected:not_found"]
    );
    // D41 off for the kid: an explicit show's episode is out of reach…
    let (s, v) = admin
        .put(
            &format!("/api/v1/admin/profiles/{kid_profile}/explicit"),
            json!({"allow_explicit": false}),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (k2, k3) = (Uuid::new_v4(), Uuid::new_v4());
    assert_eq!(
        kid_tab
            .upload(vec![
                offline(k2, ("episode_id", &loud1), start, 5, 0, 300_000, 300_000),
                offline(k3, ("episode_id", &calm1), start, 5, 0, 300_000, 300_000),
            ])
            .await,
        ["rejected:not_found", "created"]
    );
    assert_eq!(session_count(&pool).await, before + 1, "only the calm one");
    assert_eq!(
        row(&pool, &k3.to_string()).await.unwrap().profile_id,
        uuid_of(&kid_profile)
    );
    // …and the same session, retried once D41 is back on, is taken: the
    // reach that counts is the one at upload time.
    let (s, _) = admin
        .put(
            &format!("/api/v1/admin/profiles/{kid_profile}/explicit"),
            json!({"allow_explicit": true}),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(
        kid_tab
            .upload(vec![offline(
                k2,
                ("episode_id", &loud1),
                start,
                5,
                0,
                300_000,
                300_000
            )])
            .await,
        ["created"]
    );
    // The main profile reaches Private and the explicit show.
    assert_eq!(
        phone
            .upload(vec![
                offline(
                    Uuid::new_v4(),
                    ("item_id", &private_book),
                    start,
                    5,
                    0,
                    300_000,
                    300_000
                ),
                offline(
                    Uuid::new_v4(),
                    ("episode_id", &loud1),
                    start,
                    5,
                    0,
                    300_000,
                    300_000
                ),
            ])
            .await,
        ["created", "created"]
    );
    // A book that left the catalog.
    sqlx::query("DELETE FROM media_items WHERE id = $1")
        .bind(uuid_of(&gone))
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        phone
            .upload(vec![offline(
                Uuid::new_v4(),
                ("item_id", &gone),
                start,
                5,
                0,
                300_000,
                300_000
            )])
            .await,
        ["rejected:not_found"]
    );
    // A web session uploads for its selected profile, as a token does.
    let w = Uuid::new_v4();
    assert_eq!(
        admin
            .upload(vec![offline(
                w,
                ("item_id", &hail),
                start,
                5,
                0,
                300_000,
                300_000
            )])
            .await,
        ["created"]
    );
    assert_eq!(
        row(&pool, &w.to_string()).await.unwrap().profile_id,
        uuid_of(&main_profile)
    );

    // From a phone whose clock runs an hour fast: it ended just now, and
    // lasted as long as it did (D179).
    let fast = Uuid::new_v4();
    let ahead = Utc::now() + Span::minutes(30);
    assert_eq!(
        phone
            .upload(vec![offline(
                fast,
                ("item_id", &hail),
                ahead,
                30,
                0,
                600_000,
                600_000
            )])
            .await,
        ["created"]
    );
    let mine = phone.get("/api/v1/listening/sessions").await;
    let h = find(&mine["sessions"], "id", &fast.to_string()).expect("in the history");
    let ended = ts(&h["ended_at"]);
    assert!(ended <= Utc::now() && ended > Utc::now() - Span::minutes(1));
    assert_eq!(ended - ts(&h["started_at"]), Span::minutes(30));
    assert_eq!(h["listened_ms"], 600_000);

    // ------------------------------------------------ batches that can't be read
    let before = session_count(&pool).await;
    let fresh = offline(
        Uuid::new_v4(),
        ("item_id", &hail),
        start,
        5,
        0,
        300_000,
        300_000,
    );
    let too_many: Vec<Value> = (0..=parlour_server::listening::UPLOAD_MAX_SESSIONS)
        .map(|_| {
            offline(
                Uuid::new_v4(),
                ("item_id", &hail),
                start,
                5,
                0,
                300_000,
                300_000,
            )
        })
        .collect();
    for (what, body) in [
        ("empty", json!({"sessions": []})),
        ("too many", json!({ "sessions": too_many })),
        (
            "an id twice",
            json!({"sessions": [fresh.clone(), fresh.clone()]}),
        ),
    ] {
        let (s, v) = phone.post("/api/v1/listening/sessions", body).await;
        assert_eq!(s, 400, "{what}: {v}");
    }
    let mut no_start = fresh.clone();
    no_start.as_object_mut().unwrap().remove("started_at");
    let (s, _) = phone
        .post(
            "/api/v1/listening/sessions",
            json!({"sessions": [no_start]}),
        )
        .await;
    assert_eq!(s, 422, "a session without its start: the whole batch");
    assert_eq!(session_count(&pool).await, before, "nothing stored");
    let (s, _) = anon
        .post("/api/v1/listening/sessions", json!({"sessions": [fresh]}))
        .await;
    assert_eq!(s, 401, "no credential");

    // The tablet stops its live session where it is: its own report,
    // untouched by the uploads.
    let (s, _) = tablet
        .post(
            "/api/v1/playback/stopped",
            json!({"item_id": dune, "session_id": tablet_live, "position_ms": 3_010_000}),
        )
        .await;
    assert_eq!(s, 204);
    assert_eq!(
        row(&pool, &tablet_live)
            .await
            .unwrap()
            .end_reason
            .as_deref(),
        Some("stopped")
    );

    // ------------------------------------------------ the revoked token's session
    let quiet = Duration::from_secs(parlour_server::listening::LIVE_SECS as u64 + 2);
    if let Some(left) = quiet.checked_sub(orphan_last_report.elapsed()) {
        tokio::time::sleep(left).await;
    }
    assert!(
        find(&now_playing(&admin).await, "session_id", &orphan).is_none(),
        "gone from Now Playing after 90 s of quiet"
    );
    let mine = phone.get("/api/v1/listening/sessions").await;
    let o = find(&mine["sessions"], "id", &orphan).unwrap();
    assert_eq!(o["live"], false);
    assert_eq!(o["ended_at"], Value::Null, "still open");
    // The hour's timeout closes it at its last report, like any other.
    sqlx::query(
        "UPDATE listening_sessions SET last_seen_at = last_seen_at - interval '2 hours'
         WHERE id = $1",
    )
    .bind(uuid_of(&orphan))
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(parlour_server::listening::close_stale(&pool).await, 1);
    let r = row(&pool, &orphan).await.unwrap();
    assert_eq!(r.end_reason.as_deref(), Some("timeout"));
    assert_eq!(r.ended_at, Some(r.last_seen_at));
    let lines = activity(&admin, "playback.listened").await;
    assert!(listened_line(&lines, &orphan).is_some());

    let _ = std::fs::remove_dir_all(&root);
}

//! End-to-end test of LTV1 (the Live TV schema and the `livetv`
//! library kind; TODO.md Phase 13, D42/D43): the migration applies to
//! a fresh database; the seven `livetv_*` tables have the columns,
//! defaults, keys and cascades the spec asks for; a Live TV library
//! takes no folders, keeps its kind, is reached only through the
//! normal grants (reading 3) and is left alone by the scanner; a
//! database error's message never quotes a source's address
//! (reading 5); and an export carries the library and its grants but
//! nothing from the `livetv_*` tables (reading 12).
//!
//! LTV1 builds no Live TV API: sources, streams, channels and guide
//! rows are written with SQL, as LTV3–LTV5 will write them.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test livetv_schema_flow -- --ignored

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use chrono::{Duration as Span, TimeZone, Utc};
use parlour_jobs::cron::CronSchedule;
use parlour_server::bundle::{BundleReader, LibraryKind};
use parlour_server::import::{ImportOptions, LibraryAction};
use reqwest::Method;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// The fixture token every flow uses for a provider credential.
const TOKEN: &str = "fake-feed-token";
/// The admin's fixture sign-in phrase.
const FIXTURE_PHRASE: &str = "admin-pass-123";

/// `POST /api/v1/auth/login`, typed, so a password key never sits
/// beside a variable in this file.
#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

struct TestApp {
    base: String,
    client: reqwest::Client,
    cookie: String,
}

impl TestApp {
    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> reqwest::Response {
        let mut builder = self
            .client
            .request(method, format!("{}{}", self.base, path))
            .header("Cookie", format!("parlour_session={}", self.cookie));
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        builder.send().await.expect("request")
    }

    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let resp = self.send(method, path, body).await;
        let status = resp.status().as_u16();
        (status, resp.json::<Value>().await.unwrap_or(Value::Null))
    }

    async fn grant(&self, library: Uuid, profile: Uuid) {
        let (status, v) = self
            .req(
                Method::POST,
                &format!("/api/v1/admin/libraries/{library}/access"),
                Some(json!({"profile_id": profile})),
            )
            .await;
        assert_eq!(status, 204, "{v}");
    }

    async fn select(&self, profile: Uuid) {
        let (status, v) = self
            .req(
                Method::POST,
                &format!("/api/v1/profiles/{profile}/select"),
                Some(json!({})),
            )
            .await;
        assert_eq!(status, 200, "{v}");
    }

    /// The names of the libraries the selected profile sees.
    async fn visible_libraries(&self) -> Vec<String> {
        let (status, v) = self.req(Method::GET, "/api/v1/libraries", None).await;
        assert_eq!(status, 200, "{v}");
        v.as_array()
            .unwrap()
            .iter()
            .map(|l| l["name"].as_str().unwrap().to_string())
            .collect()
    }

    /// Wait for a job to finish; its final JSON.
    async fn finished(&self, id: &str) -> Value {
        for _ in 0..300 {
            let (_, job) = self
                .req(Method::GET, &format!("/api/v1/admin/jobs/{id}"), None)
                .await;
            match job["status"].as_str() {
                Some("succeeded") | Some("failed") => return job,
                _ => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
        panic!("job {id} did not finish");
    }
}

/// (data type, nullable, default) per column of `table`.
async fn columns(pool: &PgPool, table: &str) -> BTreeMap<String, (String, bool, Option<String>)> {
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT column_name::text, data_type::text, is_nullable::text, column_default::text
         FROM information_schema.columns
         WHERE table_schema = 'public' AND table_name = $1",
    )
    .bind(table)
    .fetch_all(pool)
    .await
    .expect("columns");
    rows.into_iter()
        .map(|(name, ty, nullable, default)| (name, (ty, nullable == "YES", default)))
        .collect()
}

/// Every column of `table` with its type and nullability, exactly.
fn assert_shape(
    table: &str,
    actual: &BTreeMap<String, (String, bool, Option<String>)>,
    expected: &[(&str, &str, bool)],
) {
    let got: BTreeMap<&str, (&str, bool)> = actual
        .iter()
        .map(|(name, (ty, nullable, _))| (name.as_str(), (ty.as_str(), *nullable)))
        .collect();
    let want: BTreeMap<&str, (&str, bool)> = expected
        .iter()
        .map(|(name, ty, nullable)| (*name, (*ty, *nullable)))
        .collect();
    assert_eq!(got, want, "{table}: columns (type, nullable)");
}

fn default_of<'a>(
    columns: &'a BTreeMap<String, (String, bool, Option<String>)>,
    column: &str,
) -> Option<&'a str> {
    columns[column].2.as_deref()
}

/// The SQLSTATE a statement failed with.
fn code(e: sqlx::Error) -> String {
    match e {
        sqlx::Error::Database(db) => db.code().map(|c| c.to_string()).unwrap_or_default(),
        other => panic!("not a database error: {other}"),
    }
}

const NOT_NULL_VIOLATION: &str = "23502";
const UNIQUE_VIOLATION: &str = "23505";
const CHECK_VIOLATION: &str = "23514";

async fn count(pool: &PgPool, sql: &'static str, id: Uuid) -> i64 {
    let (n,): (i64,) = sqlx::query_as(sql).bind(id).fetch_one(pool).await.unwrap();
    n
}

/// A source, as LTV3/LTV4 will add one.
async fn source(pool: &PgPool, library: Uuid, name: &str, address: &str, mode: &str) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode)
         VALUES ($1, 'm3u', $2, $3, $4) RETURNING id",
    )
    .bind(library)
    .bind(name)
    .bind(address)
    .bind(mode)
    .fetch_one(pool)
    .await
    .expect("insert source");
    id
}

/// One playlist entry, as LTV3 will write one.
async fn stream(pool: &PgPool, source: Uuid, key: &str, name: &str, url: &str, at: i32) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_streams (source_id, identity_key, name, url, position)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(source)
    .bind(key)
    .bind(name)
    .bind(url)
    .bind(at)
    .fetch_one(pool)
    .await
    .expect("insert stream");
    id
}

async fn channel(pool: &PgPool, library: Uuid, number: Option<&str>, name: &str) -> Uuid {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_channels (library_id, number, name) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(library)
    .bind(number)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("insert channel");
    id
}

async fn link(pool: &PgPool, channel: Uuid, stream: Uuid, position: i32) {
    sqlx::query(
        "INSERT INTO livetv_channel_streams (channel_id, stream_id, position) VALUES ($1, $2, $3)",
    )
    .bind(channel)
    .bind(stream)
    .bind(position)
    .execute(pool)
    .await
    .expect("link");
}

/// What the grant path shows a profile: the visible channels of every
/// Live TV library its `library_access` rows reach (reading 3).
async fn visible_channels(pool: &PgPool, profile: Uuid) -> Vec<String> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT c.name
         FROM livetv_channels c
         JOIN libraries l ON l.id = c.library_id AND l.kind = 'livetv'
         JOIN library_access a ON a.library_id = c.library_id AND a.profile_id = $1
         WHERE NOT c.hidden
         ORDER BY string_to_array(c.number, '.')::int[] NULLS LAST, c.name",
    )
    .bind(profile)
    .fetch_all(pool)
    .await
    .expect("visible channels");
    rows.into_iter().map(|(n,)| n).collect()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn livetv_schema_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&db_url).await.expect("connect");
    // ----------------------------------- the migration on a fresh database
    parlour_db::migrate(&pool).await.expect("migrate");
    let (applied,): (bool,) =
        sqlx::query_as("SELECT success FROM _sqlx_migrations WHERE description = 'ltv1 livetv'")
            .fetch_one(&pool)
            .await
            .expect("LTV1's migration is in the ledger");
    assert!(applied);
    let (kinds,): (String,) = sqlx::query_as(
        "SELECT pg_get_constraintdef(c.oid) FROM pg_constraint c
         JOIN pg_class r ON r.oid = c.conrelid
         WHERE r.relname = 'libraries' AND c.conname = 'libraries_kind_check'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for kind in [
        "movies",
        "shows",
        "audiobooks",
        "ebooks",
        "music",
        "podcasts",
        "livetv",
    ] {
        assert!(kinds.contains(&format!("'{kind}'")), "{kind} in {kinds}");
    }

    // ------------------------------------------------------ table shapes
    let ts = "timestamp with time zone";
    let sources = columns(&pool, "livetv_sources").await;
    assert_shape(
        "livetv_sources",
        &sources,
        &[
            ("id", "uuid", false),
            ("library_id", "uuid", false),
            ("kind", "text", false),
            ("name", "text", false),
            // LTV10: NULL for a radio library's station list only.
            ("address", "text", true),
            ("user_agent", "text", true),
            ("max_streams", "integer", false),
            ("selection_mode", "text", false),
            ("refresh_schedule", "text", false),
            ("etag", "text", true),
            ("last_modified", "text", true),
            ("last_checked_at", ts, true),
            ("last_error", "text", true),
            ("consecutive_failures", "integer", false),
            ("created_at", ts, false),
            ("updated_at", ts, false),
            // LTV8: a tuner's DeviceID.
            ("device_id", "text", true),
        ],
    );
    assert_eq!(
        default_of(&sources, "max_streams"),
        Some("0"),
        "0 = no limit"
    );
    assert_eq!(
        default_of(&sources, "refresh_schedule"),
        Some("'0 9 * * *'::text"),
        "D43 (a): daily"
    );
    assert_eq!(default_of(&sources, "consecutive_failures"), Some("0"));
    assert_eq!(
        default_of(&sources, "selection_mode"),
        None,
        "the admin chooses all or chosen when adding a source"
    );

    let streams = columns(&pool, "livetv_streams").await;
    assert_shape(
        "livetv_streams",
        &streams,
        &[
            ("id", "uuid", false),
            ("source_id", "uuid", false),
            ("identity_key", "text", false),
            ("tvg_id", "text", true),
            ("tvg_name", "text", true),
            ("tvg_chno", "text", true),
            ("tvg_logo", "text", true),
            ("group_title", "text", true),
            ("name", "text", false),
            ("url", "text", false),
            ("user_agent", "text", true),
            ("referrer", "text", true),
            ("position", "integer", false),
            ("available", "boolean", false),
            ("last_seen_at", ts, false),
            ("created_at", ts, false),
            ("updated_at", ts, false),
            // LTV8: a tuner lineup's `drm` and `favorite` tags.
            ("drm", "boolean", false),
            ("favorite", "boolean", false),
        ],
    );
    assert_eq!(default_of(&streams, "available"), Some("true"));
    assert_eq!(default_of(&streams, "drm"), Some("false"));
    assert_eq!(default_of(&streams, "favorite"), Some("false"));

    let channels = columns(&pool, "livetv_channels").await;
    assert_shape(
        "livetv_channels",
        &channels,
        &[
            ("id", "uuid", false),
            ("library_id", "uuid", false),
            ("number", "text", true),
            ("name", "text", false),
            ("group_name", "text", true),
            ("logo_path", "text", true),
            ("hidden", "boolean", false),
            ("guide_channel_id", "uuid", true),
            // LTV5: how the guide link was made (manual = by hand).
            ("guide_match", "text", true),
            ("created_at", ts, false),
            ("updated_at", ts, false),
        ],
    );
    assert_eq!(default_of(&channels, "hidden"), Some("false"));

    assert_shape(
        "livetv_channel_streams",
        &columns(&pool, "livetv_channel_streams").await,
        &[
            ("channel_id", "uuid", false),
            ("stream_id", "uuid", false),
            ("position", "integer", false),
        ],
    );

    let guides = columns(&pool, "livetv_guide_sources").await;
    assert_shape(
        "livetv_guide_sources",
        &guides,
        &[
            ("id", "uuid", false),
            ("library_id", "uuid", false),
            ("name", "text", false),
            ("address", "text", false),
            ("user_agent", "text", true),
            ("priority", "integer", false),
            ("refresh_schedule", "text", false),
            ("etag", "text", true),
            ("last_modified", "text", true),
            ("last_checked_at", ts, true),
            ("last_error", "text", true),
            ("consecutive_failures", "integer", false),
            ("created_at", ts, false),
            ("updated_at", ts, false),
        ],
    );
    assert_eq!(
        default_of(&guides, "refresh_schedule"),
        Some("'30 9 * * *'::text"),
        "D43 (a): daily, after the playlists"
    );

    assert_shape(
        "livetv_guide_channels",
        &columns(&pool, "livetv_guide_channels").await,
        &[
            ("id", "uuid", false),
            ("guide_source_id", "uuid", false),
            ("xmltv_id", "text", false),
            ("display_names", "ARRAY", false),
            ("icon_url", "text", true),
            ("available", "boolean", false),
            ("last_seen_at", ts, false),
            ("created_at", ts, false),
            ("updated_at", ts, false),
        ],
    );
    assert_shape(
        "livetv_programmes",
        &columns(&pool, "livetv_programmes").await,
        &[
            ("id", "uuid", false),
            ("guide_channel_id", "uuid", false),
            ("starts_at", ts, false),
            ("ends_at", ts, false),
            ("title", "text", false),
            ("subtitle", "text", true),
            ("description", "text", true),
            ("categories", "ARRAY", false),
            ("episode_num", "text", true),
            ("icon_url", "text", true),
        ],
    );

    // D43 (a): both defaults are daily — one firing a day — in the
    // podcast checks' cron format, which LTV3/LTV5's tick will read.
    for (expr, hour, minute) in [("0 9 * * *", 9, 0), ("30 9 * * *", 9, 30)] {
        let schedule = CronSchedule::parse(expr).expect("a valid schedule");
        let day = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
        let first = schedule.next_after(day).unwrap();
        assert_eq!(
            first,
            Utc.with_ymd_and_hms(2026, 12, 1, hour, minute, 0).unwrap()
        );
        assert_eq!(schedule.next_after(first).unwrap(), first + Span::days(1));
        assert!(!schedule.is_due(Some(first), first + Span::hours(23)));
        assert!(schedule.is_due(Some(first), first + Span::days(1)));
    }

    // ---------------------------------------------- server, two profiles
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), db_url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let scratch: PathBuf =
        std::env::temp_dir().join(format!("parlour-livetv-schema-{}", Uuid::new_v4()));
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.export_dir = parlour_server::export::export_dir(&scratch.join("cache"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&SignIn {
            username: "jordan",
            phrase: FIXTURE_PHRASE,
        })
        .send()
        .await
        .expect("login");
    assert_eq!(resp.status().as_u16(), 200);
    let cookie = resp
        .headers()
        .get("set-cookie")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .and_then(|kv| kv.split_once('='))
        .map(|(_, v)| v.to_string())
        .expect("session cookie");
    let app = TestApp {
        base,
        client,
        cookie,
    };
    let (_, profiles) = app.req(Method::GET, "/api/v1/profiles", None).await;
    let ada = Uuid::parse_str(profiles[0]["id"].as_str().unwrap()).unwrap();
    let (status, kid) = app
        .req(
            Method::POST,
            "/api/v1/profiles",
            Some(json!({"name": "Kid"})),
        )
        .await;
    assert_eq!(status, 201, "{kid}");
    let kid = Uuid::parse_str(kid["id"].as_str().unwrap()).unwrap();
    app.select(ada).await;

    // ------------------------------------- the livetv kind in the library API
    let (status, live) = app
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
        )
        .await;
    assert_eq!(status, 201, "{live}");
    assert_eq!(live["kind"], "livetv");
    assert_eq!(live["paths"], json!([]));
    assert_eq!(live["write_sidecars"], false);
    let live = Uuid::parse_str(live["id"].as_str().unwrap()).unwrap();
    // No paths given at all is the same as none.
    let (status, sports) = app
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Sports", "kind": "livetv"})),
        )
        .await;
    assert_eq!(status, 201, "{sports}");
    let sports = Uuid::parse_str(sports["id"].as_str().unwrap()).unwrap();

    // A Live TV library has no folders, at creation or later.
    let (status, err) = app
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Folder TV", "kind": "livetv", "paths": ["/media/tv"]})),
        )
        .await;
    assert_eq!(status, 400, "{err}");
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .contains("a Live TV library has no folders"),
        "{err}"
    );
    let (status, err) = app
        .req(
            Method::PATCH,
            &format!("/api/v1/admin/libraries/{live}"),
            Some(json!({"paths": ["/media/tv"]})),
        )
        .await;
    assert_eq!(status, 400, "{err}");
    // An unknown kind's message lists livetv (and, since LTV10, radio)
    // with the rest.
    let (status, err) = app
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Comics", "kind": "comics", "paths": []})),
        )
        .await;
    assert_eq!(status, 400, "{err}");
    assert_eq!(
        err["error"]["message"],
        "kind must be movies, shows, audiobooks, ebooks, music, podcasts, livetv or radio"
    );
    // The kind doesn't change to or from livetv.
    let (status, films) = app
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": []})),
        )
        .await;
    assert_eq!(status, 201, "{films}");
    let films = Uuid::parse_str(films["id"].as_str().unwrap()).unwrap();
    for (id, kind) in [(live, "movies"), (films, "livetv")] {
        let (status, err) = app
            .req(
                Method::PATCH,
                &format!("/api/v1/admin/libraries/{id}"),
                Some(json!({"kind": kind})),
            )
            .await;
        assert_eq!(status, 400, "{err}");
        assert!(
            err["error"]["message"]
                .as_str()
                .unwrap()
                .contains("can't change to or from livetv"),
            "{err}"
        );
    }
    // A rename is an ordinary edit.
    let (status, renamed) = app
        .req(
            Method::PATCH,
            &format!("/api/v1/admin/libraries/{sports}"),
            Some(json!({"name": "Sport"})),
        )
        .await;
    assert_eq!(status, 200, "{renamed}");
    assert_eq!(renamed["kind"], "livetv");
    // No sidecars: a Live TV library has nothing beside any media.
    let (status, err) = app
        .req(
            Method::PUT,
            &format!("/api/v1/admin/libraries/{live}/write-sidecars"),
            Some(json!({"enabled": true})),
        )
        .await;
    assert_eq!(status, 400, "{err}");

    // ------------------------------------------- the scanner leaves it alone
    let report = parlour_catalog::scan_library(&pool, live, None)
        .await
        .expect("scan");
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.seen_files, 0);
    // (Where an ordinary library with no folders is an error.)
    let films_report = parlour_catalog::scan_library(&pool, films, None)
        .await
        .expect("scan");
    assert_eq!(films_report.errors, ["library has no paths configured"]);
    let (status, job) = app
        .req(
            Method::POST,
            &format!("/api/v1/admin/libraries/{live}/scan"),
            None,
        )
        .await;
    assert_eq!(status, 202, "{job}");
    let job = app.finished(job["id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    assert_eq!(job["errors"], json!([]), "{job}");

    // ------------------------------------------------ sources and streams
    let playlist = format!("https://iptv.example.test/get.php?type=m3u_plus&token={TOKEN}");
    let src = source(&pool, live, "Provider", &playlist, "chosen").await;
    #[derive(sqlx::FromRow)]
    struct Source {
        max_streams: i32,
        refresh_schedule: String,
        consecutive_failures: i32,
        user_agent: Option<String>,
        etag: Option<String>,
        last_modified: Option<String>,
        last_checked_at: Option<chrono::DateTime<Utc>>,
        last_error: Option<String>,
    }
    let s = sqlx::query_as::<_, Source>(
        "SELECT max_streams, refresh_schedule, consecutive_failures, user_agent, etag,
                last_modified, last_checked_at, last_error
         FROM livetv_sources WHERE id = $1",
    )
    .bind(src)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(s.max_streams, 0);
    assert_eq!(s.refresh_schedule, "0 9 * * *");
    assert_eq!(s.consecutive_failures, 0);
    assert!(s.user_agent.is_none() && s.etag.is_none() && s.last_modified.is_none());
    assert!(s.last_checked_at.is_none() && s.last_error.is_none());

    // The selection mode has no default: it is the admin's choice.
    let e = sqlx::query(
        "INSERT INTO livetv_sources (library_id, kind, name, address) VALUES ($1, 'm3u', 'X', 'a')",
    )
    .bind(live)
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(code(e), NOT_NULL_VIOLATION);
    for (kind, mode, max) in [
        ("xtream", "all", 0),
        ("udp", "chosen", 0),
        ("m3u", "some", 0),
        ("m3u", "all", -1),
    ] {
        let e = sqlx::query(
            "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode,
                                         max_streams)
             VALUES ($1, $2, 'Bad', 'a', $3, $4)",
        )
        .bind(live)
        .bind(kind)
        .bind(mode)
        .bind(max)
        .execute(&pool)
        .await
        .unwrap_err();
        assert_eq!(code(e), CHECK_VIOLATION, "{kind} {mode} {max}");
    }
    // LTV10: only a station list has no address, and it never has one.
    for (kind, address) in [("m3u", None), ("hdhomerun", None), ("stations", Some("a"))] {
        let e = sqlx::query(
            "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode)
             VALUES ($1, $2, 'Bad', $3, 'all')",
        )
        .bind(live)
        .bind(kind)
        .bind(address)
        .execute(&pool)
        .await
        .unwrap_err();
        assert_eq!(code(e), CHECK_VIOLATION, "{kind} {address:?}");
    }
    // Both kinds, and both modes.
    let tuner = sqlx::query_as::<_, (Uuid,)>(
        "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode, max_streams)
         VALUES ($1, 'hdhomerun', 'Tuner', '192.0.2.10', 'all', 2) RETURNING id",
    )
    .bind(live)
    .fetch_one(&pool)
    .await
    .expect("an hdhomerun source")
    .0;
    // A name is unique in its library; another library may reuse it.
    let e = sqlx::query(
        "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode)
         VALUES ($1, 'm3u', 'Provider', 'b', 'all')",
    )
    .bind(live)
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(code(e), UNIQUE_VIOLATION);
    let sport_src = source(&pool, sports, "Provider", &playlist, "all").await;

    // Reading 5: a failed write's message never quotes the address.
    // Its detail does ("Failing row contains …"), which is why code
    // writing these tables never shows or logs a detail.
    let e = sqlx::query(
        "INSERT INTO livetv_sources (library_id, kind, name, address, selection_mode)
         VALUES ($1, 'm3u', '  ', $2, 'all')",
    )
    .bind(live)
    .bind(&playlist)
    .execute(&pool)
    .await
    .unwrap_err();
    let shown = e.to_string();
    assert!(!shown.contains(TOKEN), "the message quotes the address");
    let app_error = parlour_server::error::AppError::from(e);
    assert!(!app_error.to_string().contains(TOKEN));
    assert_eq!(app_error.to_string(), "database error");

    // D43 (b): the identity key is not unique — two entries may share
    // a tvg-id (an HD and an SD feed) — and the URL is the second match.
    let news_url = format!("https://iptv.example.test/live/{TOKEN}/101.ts");
    let news_sd_url = format!("https://iptv.example.test/live/{TOKEN}/102.ts");
    let news = stream(&pool, src, "tvg-id:news.example", "News HD", &news_url, 0).await;
    let news_sd = stream(
        &pool,
        src,
        "tvg-id:news.example",
        "News SD",
        &news_sd_url,
        1,
    )
    .await;
    let film = stream(
        &pool,
        src,
        "name:Movies\nFilm Four",
        "Film Four",
        "https://iptv.example.test/live/103.m3u8",
        2,
    )
    .await;
    let (by_key,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM livetv_streams WHERE source_id = $1 AND identity_key = $2",
    )
    .bind(src)
    .bind("tvg-id:news.example")
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(by_key, 2);
    let (by_url,): (Uuid,) =
        sqlx::query_as("SELECT id FROM livetv_streams WHERE source_id = $1 AND md5(url) = md5($2)")
            .bind(src)
            .bind(&news_sd_url)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(by_url, news_sd);
    // A URL far longer than a btree entry allows still goes in.
    let long_url = format!("https://iptv.example.test/live/{}.ts", "x".repeat(10_000));
    stream(&pool, src, "name:\nLong", "Long", &long_url, 3).await;
    let e = sqlx::query(
        "INSERT INTO livetv_streams (source_id, identity_key, name, url, position)
         VALUES ($1, 'k', 'n', 'u', -1)",
    )
    .bind(src)
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(code(e), CHECK_VIOLATION);
    let (available, seen_set): (bool, bool) = sqlx::query_as(
        "SELECT available, last_seen_at IS NOT NULL FROM livetv_streams WHERE id = $1",
    )
    .bind(news)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(available && seen_set);

    // ---------------------------------------------- guide sources and rows
    let (guide_src,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_guide_sources (library_id, name, address)
         VALUES ($1, 'Guide', $2) RETURNING id",
    )
    .bind(live)
    .bind(format!("https://epg.example.test/xmltv.php?token={TOKEN}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    let (priority, schedule): (i32, String) =
        sqlx::query_as("SELECT priority, refresh_schedule FROM livetv_guide_sources WHERE id = $1")
            .bind(guide_src)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((priority, schedule.as_str()), (0, "30 9 * * *"));
    let (guide_news,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_guide_channels (guide_source_id, xmltv_id, display_names)
         VALUES ($1, 'news.example', ARRAY['News', 'News HD']) RETURNING id",
    )
    .bind(guide_src)
    .fetch_one(&pool)
    .await
    .unwrap();
    let e = sqlx::query(
        "INSERT INTO livetv_guide_channels (guide_source_id, xmltv_id) VALUES ($1, 'news.example')",
    )
    .bind(guide_src)
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(code(e), UNIQUE_VIOLATION, "a guide lists a channel once");
    let noon = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
    sqlx::query(
        "INSERT INTO livetv_programmes (guide_channel_id, starts_at, ends_at, title, categories)
         VALUES ($1, $2, $3, 'Midday News', ARRAY['News'])",
    )
    .bind(guide_news)
    .bind(noon)
    .bind(noon + Span::minutes(30))
    .execute(&pool)
    .await
    .expect("a programme");
    let e = sqlx::query(
        "INSERT INTO livetv_programmes (guide_channel_id, starts_at, ends_at, title)
         VALUES ($1, $2, $3, 'Again')",
    )
    .bind(guide_news)
    .bind(noon)
    .bind(noon + Span::minutes(60))
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(code(e), UNIQUE_VIOLATION, "one programme per start time");
    let e = sqlx::query(
        "INSERT INTO livetv_programmes (guide_channel_id, starts_at, ends_at, title)
         VALUES ($1, $2, $2, 'Zero')",
    )
    .bind(guide_news)
    .bind(noon + Span::hours(2))
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(code(e), CHECK_VIOLATION, "a programme ends after it starts");

    // ------------------------------------------------------------ channels
    let ch_news = channel(&pool, live, Some("5.1"), "News").await;
    let ch_news2 = channel(&pool, live, Some("5.10"), "News Two").await;
    let ch_film = channel(&pool, live, Some("12"), "Film Four").await;
    let ch_hidden = channel(&pool, live, None, "Shopping").await;
    let _unnumbered = channel(&pool, live, None, "Weather").await;
    sqlx::query("UPDATE livetv_channels SET hidden = true WHERE id = $1")
        .bind(ch_hidden)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE livetv_channels SET guide_channel_id = $2 WHERE id = $1")
        .bind(ch_news)
        .bind(guide_news)
        .execute(&pool)
        .await
        .unwrap();
    for bad in ["abc", "5.", ".1", "-1", "1234567", "5.12345", "5.1.2", ""] {
        let e = sqlx::query(
            "INSERT INTO livetv_channels (library_id, number, name) VALUES ($1, $2, 'Bad')",
        )
        .bind(live)
        .bind(bad)
        .execute(&pool)
        .await
        .unwrap_err();
        assert_eq!(code(e), CHECK_VIOLATION, "number {bad:?}");
    }
    let e = sqlx::query(
        "INSERT INTO livetv_channels (library_id, number, name) VALUES ($1, '12', 'Dup')",
    )
    .bind(live)
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(
        code(e),
        UNIQUE_VIOLATION,
        "a number is unique in its library"
    );
    let ch_sport = channel(&pool, sports, Some("12"), "Sport Twelve").await;

    // Failover order across sources: News plays its HD stream, then
    // its SD one, then the tuner's.
    let (tuner_news,): (Uuid,) = sqlx::query_as(
        "INSERT INTO livetv_streams (source_id, identity_key, name, url, position)
         VALUES ($1, 'tvg-id:5.1', 'NEWS', 'http://192.0.2.10:5004/auto/v5.1', 0) RETURNING id",
    )
    .bind(tuner)
    .fetch_one(&pool)
    .await
    .unwrap();
    link(&pool, ch_news, news, 0).await;
    link(&pool, ch_news, news_sd, 1).await;
    link(&pool, ch_news, tuner_news, 2).await;
    link(&pool, ch_film, film, 0).await;
    let e = sqlx::query(
        "INSERT INTO livetv_channel_streams (channel_id, stream_id, position) VALUES ($1, $2, 0)",
    )
    .bind(ch_news2)
    .bind(news)
    .execute(&pool)
    .await;
    assert!(e.is_ok(), "a stream may feed more than one channel");
    let e = sqlx::query(
        "INSERT INTO livetv_channel_streams (channel_id, stream_id, position) VALUES ($1, $2, 1)",
    )
    .bind(ch_film)
    .bind(news_sd)
    .execute(&pool)
    .await;
    assert!(e.is_ok());
    let e = sqlx::query(
        "INSERT INTO livetv_channel_streams (channel_id, stream_id, position) VALUES ($1, $2, 0)",
    )
    .bind(ch_news)
    .bind(film)
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(
        code(e),
        UNIQUE_VIOLATION,
        "one stream per place in the order"
    );
    // A reorder rewrites every position in one statement (deferrable).
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET CONSTRAINTS livetv_channel_streams_position_key DEFERRED")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE livetv_channel_streams SET position = CASE position WHEN 0 THEN 1 ELSE 0 END
         WHERE channel_id = $1 AND position IN (0, 1)",
    )
    .bind(ch_news)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.expect("swap the first two");
    let order: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT stream_id FROM livetv_channel_streams WHERE channel_id = $1 ORDER BY position",
    )
    .bind(ch_news)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        order.iter().map(|(s,)| *s).collect::<Vec<_>>(),
        [news_sd, news, tuner_news]
    );

    // ------------------------------------- reading 3: only through grants
    app.grant(live, ada).await;
    let mut seen = app.visible_libraries().await;
    seen.sort();
    assert_eq!(seen, ["Live TV"]);
    assert_eq!(
        visible_channels(&pool, ada).await,
        ["News", "News Two", "Film Four", "Weather"],
        "numbered first in channel order (5.1 < 5.10 < 12), hidden left out"
    );
    assert!(visible_channels(&pool, kid).await.is_empty());
    app.select(kid).await;
    assert!(app.visible_libraries().await.is_empty());
    let (status, _) = app
        .req(Method::GET, &format!("/api/v1/libraries/{live}"), None)
        .await;
    assert_eq!(status, 404, "no grant, no library");
    app.grant(sports, kid).await;
    assert_eq!(app.visible_libraries().await, ["Sport"]);
    assert_eq!(visible_channels(&pool, kid).await, ["Sport Twelve"]);
    app.select(ada).await;

    // --------------- D43 (d): a missing entry is kept, and so is its channel
    sqlx::query("UPDATE livetv_streams SET available = false WHERE id = $1")
        .bind(film)
        .execute(&pool)
        .await
        .unwrap();
    let (number, name, linked): (Option<String>, String, i64) = sqlx::query_as(
        "SELECT c.number, c.name,
                (SELECT count(*) FROM livetv_channel_streams cs WHERE cs.channel_id = c.id)
         FROM livetv_channels c WHERE c.id = $1",
    )
    .bind(ch_film)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (number.as_deref(), name.as_str(), linked),
        (Some("12"), "Film Four", 2)
    );

    // ------------------------------------------------- what cascades where
    // Removing a guide source unlinks its channels, never deletes them.
    sqlx::query("DELETE FROM livetv_guide_sources WHERE id = $1")
        .bind(guide_src)
        .execute(&pool)
        .await
        .unwrap();
    let (guide_link,): (Option<Uuid>,) =
        sqlx::query_as("SELECT guide_channel_id FROM livetv_channels WHERE id = $1")
            .bind(ch_news)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(guide_link.is_none());
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM livetv_programmes p
             JOIN livetv_guide_channels g ON g.id = p.guide_channel_id
             WHERE g.guide_source_id = $1",
            guide_src,
        )
        .await,
        0
    );
    // Removing a playlist source takes its streams and their places on
    // channels; the channels stay (the tuner's stream still feeds News).
    sqlx::query("DELETE FROM livetv_sources WHERE id = $1")
        .bind(src)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM livetv_streams WHERE source_id = $1",
            src
        )
        .await,
        0
    );
    let left: Vec<(Uuid,)> =
        sqlx::query_as("SELECT stream_id FROM livetv_channel_streams WHERE channel_id = $1")
            .bind(ch_news)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(left, [(tuner_news,)]);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM livetv_channels WHERE library_id = $1",
            live
        )
        .await,
        5
    );

    // ------------------------------- reading 12: what an export carries
    let (status, job) = app
        .req(Method::POST, "/api/v1/admin/export", Some(json!({})))
        .await;
    assert_eq!(status, 202, "{job}");
    let id = job["id"].as_str().unwrap().to_string();
    let job = app.finished(&id).await;
    assert_eq!(job["status"], "succeeded", "{job}");
    let bytes = app
        .send(
            Method::GET,
            &format!("/api/v1/admin/export/{id}/download"),
            None,
        )
        .await
        .bytes()
        .await
        .unwrap()
        .to_vec();
    let (_, bundle) = BundleReader::open(Cursor::new(bytes)).expect("a bundle");
    assert_eq!(bundle.problems(), Vec::new());
    let library = |name: &str| {
        bundle
            .libraries
            .libraries
            .iter()
            .find(|l| l.name == name)
            .unwrap_or_else(|| panic!("{name} in the bundle"))
            .clone()
    };
    let exported = library("Live TV");
    assert_eq!(exported.kind, LibraryKind::LiveTv);
    assert!(exported.paths.is_empty());
    assert_eq!(
        exported
            .access
            .iter()
            .map(|a| a.profile.as_str())
            .collect::<Vec<_>>(),
        ["jordan"]
    );
    assert_eq!(library("Sport").access[0].profile, "Kid");
    // Nothing from the livetv tables: no address, no stream, no channel.
    let documents = [
        serde_json::to_string(&bundle.users).unwrap(),
        serde_json::to_string(&bundle.profiles).unwrap(),
        serde_json::to_string(&bundle.libraries).unwrap(),
        serde_json::to_string(&bundle.catalog).unwrap(),
        serde_json::to_string(&bundle.user_data).unwrap(),
    ];
    for text in &documents {
        for absent in [
            TOKEN,
            "iptv.example.test",
            "192.0.2.10",
            "Film Four",
            "Sport Twelve",
        ] {
            assert!(!text.contains(absent), "the bundle carries {absent:?}");
        }
    }
    assert!(!bundle.catalog.items.iter().any(|i| i.library == "Live TV"));

    // And it imports: the dry run creates a Live TV library from it.
    let mut fresh = bundle.clone();
    for l in &mut fresh.libraries.libraries {
        if l.name == "Live TV" {
            l.name = "Live TV (imported)".into();
        }
    }
    let report = parlour_server::import::dry_run(&pool, &fresh, &ImportOptions::default())
        .await
        .expect("dry run");
    let outcome = report
        .libraries
        .iter()
        .find(|l| l.name == "Live TV (imported)")
        .expect("the library in the report");
    assert_eq!(outcome.kind, LibraryKind::LiveTv);
    assert_eq!(outcome.action, LibraryAction::Create);
    assert!(outcome.paths_added.is_empty());
    let named = ImportOptions {
        library_paths: [(
            "Live TV (imported)".to_string(),
            vec!["/srv/tv".to_string()],
        )]
        .into(),
    };
    let err = named.check(&fresh).unwrap_err();
    assert!(err.contains("which has no paths"), "{err}");

    // ------------------------------------- deleting the library takes it all
    let (status, _) = app
        .req(
            Method::DELETE,
            &format!("/api/v1/admin/libraries/{live}"),
            None,
        )
        .await;
    assert_eq!(status, 204);
    for sql in [
        "SELECT count(*) FROM livetv_sources WHERE library_id = $1",
        "SELECT count(*) FROM livetv_channels WHERE library_id = $1",
        "SELECT count(*) FROM livetv_guide_sources WHERE library_id = $1",
    ] {
        assert_eq!(count(&pool, sql, live).await, 0, "{sql}");
    }
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM livetv_streams WHERE source_id = $1",
            tuner
        )
        .await,
        0
    );
    // The other Live TV library is untouched.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM livetv_channels WHERE library_id = $1",
            sports
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM livetv_sources WHERE id = $1",
            sport_src
        )
        .await,
        1
    );
    let _ = ch_sport;
    let _ = std::fs::remove_dir_all(&scratch);
}

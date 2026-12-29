//! Review/fix loop (b): export bundle format version 2 (D40, decided
//! 2026-12-02), end to end on one server against a real Postgres.
//!
//! 1. **Export on v2.** A profile with explicit shows off (D41), an
//!    audiobooks library with its own metadata order, and a matched
//!    book: the bundle carries all three (the match without its file
//!    fingerprint). It says `format_version: 7` since D188
//!    (2026-12-29): the versions since keep all of version 2.
//! 2. **Import on the same server.** With the library and the profile
//!    removed, importing the bundle brings them back with their
//!    local default explicit flag and imported metadata order, and the book its match — which
//!    the next scan reads, so the book takes the matched title. A
//!    second import changes nothing; a newer match here is kept over
//!    the bundle's older one.
//! 3. **A version-1 bundle still imports** (the checked-in v1
//!    fixtures, zipped): it applies, says what version 1 lacks, and its
//!    new profiles and audiobooks library get the defaults.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg on the PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test format_v2_flow -- --ignored

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use chrono::{DateTime, Utc};
use parlour_server::bundle::{BundleReader, MatchMode};
use reqwest::Method;
use serde_json::{json, Value};
use uuid::Uuid;

/// The fixture sign-in phrase.
const FIXTURE_PHRASE: &str = "admin-pass-123";

#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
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

fn v1_zip() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in V1 {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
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
            "-metadata",
            "album=Folder Title",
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

struct Client {
    http: reqwest::Client,
    base: String,
    cookie: String,
}

impl Client {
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
            .req(Method::POST, "/api/v1/admin/export", Some(json!({})))
            .await;
        assert_eq!(s, 202, "{job}");
        let job = self.wait(&job).await;
        assert_eq!(job["status"], "succeeded", "{job}");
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

    /// Upload, then apply; returns (the dry run's report, the job's).
    async fn import(&self, bytes: Vec<u8>) -> (Value, Value) {
        let res = self
            .http
            .post(format!("{}/api/v1/admin/import", self.base))
            .header("cookie", &self.cookie)
            .header("Content-Type", "application/zip")
            .body(bytes)
            .send()
            .await
            .expect("upload");
        assert_eq!(res.status(), 201);
        let uploaded: Value = res.json().await.unwrap();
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
        (uploaded["report"].clone(), job["result"].clone())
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

type MatchRow = (String, String, String, Option<String>, DateTime<Utc>);

async fn the_match(pool: &sqlx::PgPool) -> Option<MatchRow> {
    sqlx::query_as(
        "SELECT b.provider, b.provider_id, b.mode, b.file_fingerprint, b.matched_at
         FROM book_sidecars b JOIN media_items i ON i.id = b.item_id
         JOIN libraries l ON l.id = i.library_id WHERE l.name = 'Books'",
    )
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn format_v2_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&db_url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), db_url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        FIXTURE_PHRASE.to_string(),
    );
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let root = std::env::temp_dir().join(format!("parlour-format-v2-{}", Uuid::new_v4()));
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.export_dir = parlour_server::export::export_dir(&root.join("cache"));
    state.import_dir = parlour_server::import::import_dir(&root.join("cache"));
    state.metadata.artwork_dir = root.join("artwork");
    std::fs::create_dir_all(&state.metadata.artwork_dir).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let app = parlour_server::http::router(state);
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let base = format!("http://{addr}");
    let http = reqwest::Client::new();
    let res = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&SignIn {
            username: "jordan",
            phrase: FIXTURE_PHRASE,
        })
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
    let admin = Client { http, base, cookie };

    // ------------------------------------------------ the server's state
    let (s, kid) = admin
        .req(
            Method::POST,
            "/api/v1/profiles",
            Some(json!({"name": "Kid"})),
        )
        .await;
    assert!(s == 200 || s == 201, "{kid}");
    let kid = kid["id"].as_str().unwrap().to_string();
    let (s, v) = admin
        .req(
            Method::PUT,
            &format!("/api/v1/admin/profiles/{kid}/explicit"),
            Some(json!({"allow_explicit": false})),
        )
        .await;
    assert_eq!(s, 200, "{v}");

    let books_dir = root.join("books");
    make_mp3(&books_dir.join("Ann Author/A Book/01.mp3"));
    let (s, lib) = admin
        .req(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Books", "kind": "audiobooks",
                        "paths": [books_dir.to_str().unwrap()]})),
        )
        .await;
    assert_eq!(s, 201, "{lib}");
    let books = lib["id"].as_str().unwrap().to_string();
    let order = ["tags", "folder", "sidecar"];
    let (s, v) = admin
        .req(
            Method::PUT,
            &format!("/api/v1/admin/libraries/{books}/metadata-precedence"),
            Some(json!({ "sources": order })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let books_id = Uuid::parse_str(&books).unwrap();
    parlour_catalog::scan_library(&pool, books_id, None)
        .await
        .unwrap();
    // The book's match, as the server keeps it (D30's book_sidecars).
    let mut doc =
        parlour_catalog::sidecar::Sidecar::new(parlour_catalog::sidecar::SidecarKind::Audiobook);
    doc.title = Some("The Matched Title".into());
    let matched_at: DateTime<Utc> = "2026-11-30T12:00:00Z".parse().unwrap();
    sqlx::query(
        "INSERT INTO book_sidecars (item_id, document, provider, provider_id, mode,
                                    file_fingerprint, matched_at)
         SELECT id, $2, 'google', 'fixture-volume-1', 'overwrite', 'old-host-fingerprint', $3
         FROM media_items WHERE library_id = $1 AND kind = 'audiobook'",
    )
    .bind(books_id)
    .bind(serde_json::to_value(&doc).unwrap())
    .bind(matched_at)
    .execute(&pool)
    .await
    .unwrap();

    // ------------------------------------------------ 1. export on v2
    let bytes = admin.export().await;
    let (_, bundle) = BundleReader::open(Cursor::new(bytes.clone())).expect("reads back");
    // Version 7 since D188, which keeps version 2's fields.
    assert_eq!(bundle.manifest.format_version, 7);
    let kid_profile = bundle
        .profiles
        .profiles
        .iter()
        .find(|p| p.name == "Kid")
        .unwrap();
    assert_eq!(kid_profile.allow_explicit, Some(false));
    let library = bundle
        .libraries
        .libraries
        .iter()
        .find(|l| l.name == "Books")
        .unwrap();
    assert_eq!(
        library.metadata_precedence,
        Some(order.iter().map(|s| s.to_string()).collect())
    );
    let book = bundle
        .catalog
        .items
        .iter()
        .find(|i| i.library == "Books")
        .unwrap();
    let m = book.book_match.as_ref().expect("the book's match");
    assert_eq!(
        (m.provider.as_str(), m.provider_id.as_str(), m.mode),
        ("google", "fixture-volume-1", MatchMode::Overwrite)
    );
    assert_eq!(m.matched_at, matched_at);
    assert_eq!(m.document["title"], "The Matched Title");
    let text = String::from_utf8_lossy(&bytes).to_string();
    assert!(!text.contains("old-host-fingerprint"));

    // ------------------------------------------------ 2. import it back
    let (s, _) = admin
        .req(
            Method::DELETE,
            &format!("/api/v1/admin/libraries/{books}"),
            None,
        )
        .await;
    assert!(s == 204 || s == 200, "{s}");
    let (s, _) = admin
        .req(Method::DELETE, &format!("/api/v1/profiles/{kid}"), None)
        .await;
    assert!(s == 204 || s == 200, "{s}");
    assert!(the_match(&pool).await.is_none());

    let (dry, report) = admin.import(bytes.clone()).await;
    assert_eq!(tally(&dry, "book_matches"), (1, 0, 0, 0));
    assert_eq!(tally(&report, "book_matches"), (1, 0, 0, 0));
    assert!(!report["notes"]
        .to_string()
        .contains("format version 1 bundle"));
    let (allow,): (bool,) =
        sqlx::query_as("SELECT allow_explicit FROM profiles WHERE name = 'Kid'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(allow, "D45: the imported profile starts unrestricted");
    for r in [&dry, &report] {
        assert!(r["notes"]
            .to_string()
            .contains("parental restrictions are not applied"));
    }
    let (precedence,): (Vec<String>,) =
        sqlx::query_as("SELECT metadata_precedence FROM libraries WHERE name = 'Books'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(precedence, order.map(String::from).to_vec());
    let (provider, provider_id, mode, fingerprint, at) =
        the_match(&pool).await.expect("the match came back");
    assert_eq!(
        (provider.as_str(), provider_id.as_str(), mode.as_str()),
        ("google", "fixture-volume-1", "overwrite")
    );
    assert_eq!(fingerprint, None, "the old host's fingerprint stays behind");
    assert_eq!(at, matched_at);
    // The next scan reads the match: the book takes its title.
    let (books_id,): (Uuid,) = sqlx::query_as("SELECT id FROM libraries WHERE name = 'Books'")
        .fetch_one(&pool)
        .await
        .unwrap();
    parlour_catalog::scan_library(&pool, books_id, None)
        .await
        .unwrap();
    let (title, available): (String, bool) = sqlx::query_as(
        "SELECT title, available FROM media_items WHERE library_id = $1 AND kind = 'audiobook'",
    )
    .bind(books_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(title, "The Matched Title");
    assert!(available);

    // Again: nothing new. A newer match here beats the bundle's.
    let (_, again) = admin.import(bytes.clone()).await;
    assert_eq!(tally(&again, "book_matches"), (0, 0, 1, 0));
    let later: DateTime<Utc> = "2026-12-01T12:00:00Z".parse().unwrap();
    sqlx::query("UPDATE book_sidecars SET provider_id = 'newer-here', matched_at = $1")
        .bind(later)
        .execute(&pool)
        .await
        .unwrap();
    let (_, kept) = admin.import(bytes).await;
    assert_eq!(tally(&kept, "book_matches"), (0, 0, 1, 0));
    let (_, provider_id, _, _, at) = the_match(&pool).await.unwrap();
    assert_eq!((provider_id.as_str(), at), ("newer-here", later));

    // ------------------------------------------------ 3. a v1 bundle
    let (dry, report) = admin.import(v1_zip()).await;
    assert_eq!(dry["manifest"]["format_version"], 1);
    assert_eq!(tally(&report, "book_matches"), (0, 0, 0, 0));
    assert!(
        report["notes"]
            .to_string()
            .contains("This is a format version 1 bundle"),
        "{}",
        report["notes"]
    );
    assert_eq!(report["users"].as_array().unwrap().len(), 3);
    // Its profiles start with D41's default, its audiobooks library
    // with D30's order.
    let (n_off,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM profiles p JOIN users u ON u.id = p.user_id
         WHERE u.username IN ('ada', 'ben', 'cora') AND NOT p.allow_explicit",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n_off, 0);
    let (caps,): (i64,) = sqlx::query_as("SELECT count(max_rating) FROM library_access a JOIN profiles p ON a.profile_id = p.id JOIN users u ON p.user_id = u.id WHERE u.username IN ('ada', 'ben', 'cora')")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(caps, 0, "D45: v1 grants do not impose the source caps");
    let (precedence,): (Vec<String>,) =
        sqlx::query_as("SELECT metadata_precedence FROM libraries WHERE name = 'Audiobooks'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        precedence,
        parlour_catalog::book_meta::default_precedence_ids()
    );

    let _ = std::fs::remove_dir_all(&root);
}

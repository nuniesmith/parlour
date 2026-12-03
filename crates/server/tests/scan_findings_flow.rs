//! Review/fix loop: the sullivan live-test findings of 2026-11-27,
//! reproduced and pinned on a private loopback instance with synthetic
//! fixtures (never the real library):
//!
//! - **A — ebooks and music "ingest 0 files".** Parlour has no catalogue
//!   for either (no item kind holds them; ROADMAP "Growth after that"):
//!   a scan of one used to walk it as videos and find nothing. Now the
//!   scan route answers 409 with a plain sentence, a queued scan walks
//!   nothing and says why, and no file in them is ever catalogued as a
//!   video (a music video included).
//! - **B — audiobook tracks end `available=false`.** The ABS layout
//!   (Author/Title/numbered MP3s with embedded pictures, `cover.jpg`,
//!   `metadata.json`) ingests and stays available over re-scans with
//!   the worker and watcher running. What could flip every track is a
//!   walk that *looked* clean but lost its tree: a folder it couldn't
//!   look into (taken for a file and skipped in silence), or a root that
//!   is an empty mount point. Both now leave the files alone and say
//!   why; a book really removed is still marked missing.
//! - **C — every video `unmatched`.** Matching only ran when an admin
//!   pressed "Match metadata". Now a scan of a movies or shows library
//!   queues a match of what no match has seen (then the artwork),
//!   when a provider is configured; an unchanged library queues
//!   nothing; with no provider the match route is a 503 that says what
//!   to set. The stub TMDB checks the credential arrives as a bearer
//!   header, never in the URL (review/fix item (a)).
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg on the PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test scan_findings_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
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

/// A JWT-shaped fixture credential (a TMDB read access token's form),
/// built from parts so no token-like literal sits in the source.
fn fixture_token() -> String {
    ["eyJ", "fixture", ".", "fixture", ".", "fake-feed-token"].concat()
}

// ------------------------------------------------------------ stub TMDB

/// One request to the stub: its Authorization header, and whether the
/// URL held an `api_key`.
type Call = (Option<String>, bool);

/// How each request to the stub carried its credential.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<Call>>>);

impl Seen {
    fn note(&self, headers: &HeaderMap, query: &HashMap<String, String>) {
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        self.0
            .lock()
            .unwrap()
            .push((auth, query.contains_key("api_key")));
    }
}

async fn stub_search_movie(
    State(seen): State<Seen>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Json<Value> {
    seen.note(&headers, &q);
    let results = match q.get("query").map(String::as_str) {
        Some("Test Movie") => json!([
            {"id": 101, "title": "Test Movie", "release_date": "2021-05-01",
             "overview": "A test.", "poster_path": "/poster101.jpg", "vote_average": 7.5}
        ]),
        _ => json!([]),
    };
    Json(json!({ "results": results }))
}

async fn stub_movie(
    State(seen): State<Seen>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    AxumPath(id): AxumPath<i64>,
) -> Json<Value> {
    seen.note(&headers, &q);
    Json(json!({
        "id": id, "title": "Test Movie", "release_date": "2021-05-01",
        "overview": "A test movie.", "runtime": 95, "vote_average": 7.5,
        "poster_path": "/poster101.jpg",
        "genres": [{"name": "Drama"}],
        "external_ids": {"imdb_id": "tt0000101"},
        "release_dates": {"results": [
            {"iso_3166_1": "US", "release_dates": [{"certification": "PG"}]}
        ]},
        "credits": {"cast": []}
    }))
}

async fn stub_image(AxumPath((_size, _file)): AxumPath<(String, String)>) -> Vec<u8> {
    b"FAKEJPEGDATA".to_vec()
}

fn stub_app(seen: Seen) -> Router {
    Router::new()
        .route("/search/movie", get(stub_search_movie))
        .route("/movie/{id}", get(stub_movie))
        .route("/images/{size}/{file}", get(stub_image))
        .with_state(seen)
}

// ------------------------------------------------------------ fixtures

fn ffmpeg(args: &[String]) {
    let ok = Command::new("ffmpeg")
        .args(args)
        .status()
        .expect("ffmpeg on the PATH")
        .success();
    assert!(ok, "ffmpeg failed: {args:?}");
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

fn make_picture(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut a = strings(&["-y", "-v", "error", "-f", "lavfi", "-i"]);
    a.push("color=c=red:s=64x64".into());
    a.extend(strings(&["-frames:v", "1"]));
    a.push(path.to_str().unwrap().into());
    ffmpeg(&a);
}

/// A tagged two-second MP3 with an embedded front cover, as the ABS
/// layout's tracks often are.
fn make_track(path: &Path, album: &str, author: &str, n: usize, of: usize, picture: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut a = strings(&["-y", "-v", "error", "-f", "lavfi", "-i"]);
    a.push("sine=frequency=440:duration=2".into());
    a.push("-i".into());
    a.push(picture.to_str().unwrap().into());
    a.extend(strings(&[
        "-map",
        "0:a",
        "-map",
        "1:v",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "64k",
        "-c:v",
        "mjpeg",
        "-id3v2_version",
        "3",
        "-metadata:s:v",
        "comment=Cover (front)",
    ]));
    for (k, v) in [
        ("album", album.to_string()),
        ("artist", author.to_string()),
        ("title", format!("{album} {n:02}")),
        ("track", format!("{n}/{of}")),
    ] {
        a.push("-metadata".into());
        a.push(format!("{k}={v}"));
    }
    a.push(path.to_str().unwrap().into());
    ffmpeg(&a);
}

/// A two-second video with sound.
fn make_video(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut a = strings(&["-y", "-v", "error", "-f", "lavfi", "-i"]);
    a.push("testsrc=duration=2:size=160x120:rate=10".into());
    a.extend(strings(&["-f", "lavfi", "-i"]));
    a.push("sine=frequency=440:duration=2".into());
    a.extend(strings(&[
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
    ]));
    a.push(path.to_str().unwrap().into());
    ffmpeg(&a);
}

/// Audiobookshelf's own `metadata.json` for a book.
fn abs_metadata(title: &str, author: &str) -> Vec<u8> {
    serde_json::to_vec_pretty(&json!({
        "tags": [],
        "chapters": [
            {"id": 0, "start": 0, "end": 2, "title": "One"},
            {"id": 1, "start": 2, "end": 4, "title": "Two"},
            {"id": 2, "start": 4, "end": 6, "title": "Three"}
        ],
        "title": title, "subtitle": null, "authors": [author],
        "narrators": ["Nia Narrator"], "series": [], "genres": ["Fiction"],
        "publishedYear": "2020", "publishedDate": null, "publisher": null,
        "description": "<p>About the book.</p>", "isbn": null, "asin": null,
        "language": "English", "explicit": false, "abridged": false
    }))
    .unwrap()
}

// ------------------------------------------------------------ client

struct Client {
    http: reqwest::Client,
    base: String,
    cookie: String,
}

impl Client {
    async fn login(base: &str) -> Client {
        let http = reqwest::Client::new();
        let res = http
            .post(format!("{base}/api/v1/auth/login"))
            .json(&SignIn {
                username: "jordan",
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
            .and_then(|s| s.split(';').next())
            .expect("session cookie")
            .to_string();
        Client {
            http,
            base: base.to_string(),
            cookie,
        }
    }

    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut rb = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("cookie", &self.cookie);
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.expect("request");
        let status = res.status().as_u16();
        let text = res.text().await.unwrap_or_default();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn wait_job(&self, job_id: &str) -> Value {
        for _ in 0..240 {
            let (_, job) = self
                .req(Method::GET, &format!("/api/v1/admin/jobs/{job_id}"), None)
                .await;
            match job["status"].as_str() {
                Some("succeeded") => return job,
                Some("failed") => panic!("job failed: {job}"),
                _ => tokio::time::sleep(Duration::from_millis(250)).await,
            }
        }
        panic!("job {job_id} did not finish");
    }

    async fn scan(&self, library_id: &str) -> Value {
        let (s, job) = self
            .req(
                Method::POST,
                &format!("/api/v1/admin/libraries/{library_id}/scan"),
                None,
            )
            .await;
        assert_eq!(s, 202, "{job}");
        self.wait_job(job["id"].as_str().unwrap()).await
    }

    async fn library(&self, name: &str, kind: &str, root: &Path) -> String {
        let (s, lib) = self
            .req(
                Method::POST,
                "/api/v1/admin/libraries",
                Some(json!({"name": name, "kind": kind, "paths": [root.to_str().unwrap()]})),
            )
            .await;
        assert_eq!(s, 201, "{lib}");
        lib["id"].as_str().unwrap().to_string()
    }

    /// The library's jobs of one kind, newest first.
    async fn jobs(&self, library_id: &str, kind: &str) -> Vec<Value> {
        let (s, v) = self
            .req(
                Method::GET,
                &format!("/api/v1/admin/jobs?library_id={library_id}&kind={kind}&limit=100"),
                None,
            )
            .await;
        assert_eq!(s, 200, "{v}");
        v.as_array().unwrap().clone()
    }

    /// Wait for the library's first job of this kind to finish.
    async fn wait_first(&self, library_id: &str, kind: &str) -> Value {
        for _ in 0..240 {
            if let Some(job) = self.jobs(library_id, kind).await.last() {
                if job["status"] == "succeeded" || job["status"] == "failed" {
                    return job.clone();
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        panic!("no finished {kind} job for {library_id}");
    }
}

async fn serve(state: parlour_server::http::AppState) -> String {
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
    format!("http://{addr}")
}

/// (relative path, available) of a library's files, sorted.
async fn files(pool: &parlour_db::PgPool, library_id: &str) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT relative_path, available FROM media_files
         WHERE library_id = $1 ORDER BY relative_path",
    )
    .bind(Uuid::parse_str(library_id).unwrap())
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn books(pool: &parlour_db::PgPool, library_id: &str) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT title, available FROM media_items
         WHERE library_id = $1 AND kind = 'audiobook' ORDER BY title",
    )
    .bind(Uuid::parse_str(library_id).unwrap())
    .fetch_all(pool)
    .await
    .unwrap()
}

// ------------------------------------------------------------ the flow

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn scan_findings_flow() {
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

    let seen = Seen::default();
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_base = format!("http://{}", stub_listener.local_addr().unwrap());
    let stub = stub_app(seen.clone());
    tokio::spawn(async move { axum::serve(stub_listener, stub).await.unwrap() });

    let root = std::env::temp_dir().join(format!("parlour-scan-findings-{}", Uuid::new_v4()));
    let artwork = root.join("artwork");
    let token = fixture_token();
    let settings = parlour_server::metadata::MetadataSettings {
        tmdb_api_key: Some(token.clone()),
        tmdb_base: Some(stub_base),
        artwork_dir: artwork.clone(),
        ..Default::default()
    };
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.metadata = settings.clone();
    let base = serve(state).await;
    // The worker claims the queued jobs (the scan's match among them),
    // and the watcher runs, as on a real instance.
    parlour_server::catalog::spawn_background(
        pool.clone(),
        settings,
        parlour_catalog::EmbySettings::default(),
        None,
    );
    let app = Client::login(&base).await;

    // ------------------------------------------------ A: ebooks, music
    let ebooks = root.join("ebooks");
    std::fs::create_dir_all(&ebooks).unwrap();
    for name in ["One.epub", "Two.pdf", "Three.mobi"] {
        std::fs::write(ebooks.join(name), b"not really a book").unwrap();
    }
    make_video(&ebooks.join("Trailer (2020).mp4"));
    let music = root.join("music");
    let picture = root.join("picture.jpg");
    make_picture(&picture);
    make_track(
        &music.join("Artist/Album/01 - Song.mp3"),
        "Album",
        "Artist",
        1,
        1,
        &picture,
    );
    make_video(&music.join("Artist/Music Video (2019).mkv"));
    for (name, kind, dir) in [("Ebooks", "ebooks", &ebooks), ("Music", "music", &music)] {
        let id = app.library(name, kind, dir).await;
        let (s, v) = app
            .req(
                Method::POST,
                &format!("/api/v1/admin/libraries/{id}/scan"),
                None,
            )
            .await;
        assert_eq!(s, 409, "{v}");
        assert_eq!(v["error"]["code"], "conflict");
        assert_eq!(
            v["error"]["message"],
            parlour_catalog::scan::uncatalogued_message(kind)
        );
        assert!(
            v["error"]["message"]
                .as_str()
                .unwrap()
                .contains(&format!("doesn't catalogue {kind} yet")),
            "{v}"
        );
        // A scan queued anyway (one from before the upgrade) walks
        // nothing and says why: not a single file becomes a "movie".
        let report = parlour_catalog::scan_library(&pool, Uuid::parse_str(&id).unwrap(), None)
            .await
            .unwrap();
        assert_eq!(report.seen_files, 0);
        assert_eq!(
            report.errors,
            vec![parlour_catalog::scan::uncatalogued_message(kind)]
        );
        assert!(files(&pool, &id).await.is_empty());
        let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM media_items WHERE library_id = $1")
            .bind(Uuid::parse_str(&id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{kind}");
    }

    // ------------------------------------------------ B: ABS layout
    let abooks = root.join("audiobooks");
    let layout = [
        ("Ann Author", "First Book"),
        ("Ann Author", "Second Book"),
        ("Ben Writer", "Third Book"),
    ];
    for (author, title) in layout {
        let dir = abooks.join(author).join(title);
        for n in 1..=3 {
            make_track(
                &dir.join(format!("{n:02}.mp3")),
                title,
                author,
                n,
                3,
                &picture,
            );
        }
        make_picture(&dir.join("cover.jpg"));
        std::fs::write(dir.join("metadata.json"), abs_metadata(title, author)).unwrap();
    }
    let lib_b = app.library("Audiobooks", "audiobooks", &abooks).await;
    let lib_b_id = Uuid::parse_str(&lib_b).unwrap();
    let job = app.scan(&lib_b).await;
    assert_eq!(job["errors"], json!([]), "{job}");
    let all_on = |rows: &[(String, bool)]| rows.len() == 9 && rows.iter().all(|r| r.1);
    let rows = files(&pool, &lib_b).await;
    assert!(all_on(&rows), "{rows:?}");
    assert_eq!(
        books(&pool, &lib_b).await,
        vec![
            ("First Book".to_string(), true),
            ("Second Book".to_string(), true),
            ("Third Book".to_string(), true)
        ]
    );
    // A second scan (the book unchanged) keeps every track available.
    let job = app.scan(&lib_b).await;
    assert_eq!(job["errors"], json!([]), "{job}");
    assert!(all_on(&files(&pool, &lib_b).await));

    // A folder the scan can't look into: an error, and nothing under the
    // root is marked missing (before, the folder was taken for a file
    // and its books were marked unavailable).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ann = abooks.join("Ann Author");
        std::fs::set_permissions(&ann, std::fs::Permissions::from_mode(0o644)).unwrap();
        let blocked = std::fs::metadata(ann.join("First Book")).is_err();
        let report = parlour_catalog::scan_library(&pool, lib_b_id, None)
            .await
            .unwrap();
        std::fs::set_permissions(&ann, std::fs::Permissions::from_mode(0o755)).unwrap();
        if blocked {
            assert_eq!(report.missing_files, 0, "{:?}", report.errors);
            assert!(
                report.errors.iter().any(|e| e.contains("cannot stat")),
                "{:?}",
                report.errors
            );
            assert!(all_on(&files(&pool, &lib_b).await));
        }
    }

    // The root an empty mount point (a disk not mounted when the
    // container started): its files are left alone, and the job says
    // why.
    let away = root.join("audiobooks-away");
    std::fs::rename(&abooks, &away).unwrap();
    std::fs::create_dir_all(&abooks).unwrap();
    let job = app.scan(&lib_b).await;
    let why = parlour_catalog::scan::empty_root_message(abooks.to_str().unwrap());
    let errors: Vec<String> = job["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["message"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(errors.contains(&why), "{job}");
    assert!(all_on(&files(&pool, &lib_b).await));
    assert!(books(&pool, &lib_b).await.iter().all(|b| b.1));
    std::fs::remove_dir(&abooks).unwrap();
    std::fs::rename(&away, &abooks).unwrap();

    // A book really taken away is still marked missing; the others stay.
    let third = abooks.join("Ben Writer").join("Third Book");
    let parked = root.join("parked-third");
    std::fs::rename(&third, &parked).unwrap();
    let report = parlour_catalog::scan_library(&pool, lib_b_id, None)
        .await
        .unwrap();
    assert_eq!(report.missing_files, 3, "{:?}", report.errors);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    let rows = files(&pool, &lib_b).await;
    for (path, available) in &rows {
        assert_eq!(*available, !path.starts_with("Ben Writer/"), "{path}");
    }
    assert_eq!(
        books(&pool, &lib_b).await,
        vec![
            ("First Book".to_string(), true),
            ("Second Book".to_string(), true),
            ("Third Book".to_string(), false)
        ]
    );
    std::fs::rename(&parked, &third).unwrap();
    app.scan(&lib_b).await;
    assert!(all_on(&files(&pool, &lib_b).await));
    assert!(books(&pool, &lib_b).await.iter().all(|b| b.1));

    // ------------------------------------------------ C: matching
    let movies = root.join("movies");
    make_video(&movies.join("Test Movie (2021)/Test Movie (2021).mkv"));
    let lib_c = app.library("Movies", "movies", &movies).await;
    // The scan queues the match by itself (no admin action), which
    // then queues the artwork.
    app.scan(&lib_c).await;
    let matched = app.wait_first(&lib_c, "fetch_metadata").await;
    assert_eq!(matched["status"], "succeeded", "{matched}");
    assert_eq!(matched["payload"]["trigger"], "scan", "{matched}");
    assert_eq!(matched["payload"]["only_new"], true, "{matched}");
    assert_eq!(matched["result"]["matched"], 1, "{matched}");
    let item: (String, String, Option<String>) = sqlx::query_as(
        "SELECT title, metadata_status, content_rating FROM media_items
         WHERE library_id = $1 AND kind = 'movie'",
    )
    .bind(Uuid::parse_str(&lib_c).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        item,
        (
            "Test Movie".to_string(),
            "matched".to_string(),
            Some("PG".to_string())
        )
    );
    let art = app.wait_first(&lib_c, "download_artwork").await;
    assert_eq!(art["status"], "succeeded", "{art}");
    assert_eq!(art["payload"]["trigger"], "match", "{art}");
    let (posters,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM images im JOIN media_items i ON i.id = im.item_id
         WHERE i.library_id = $1 AND im.kind = 'poster' AND im.path NOT LIKE 'pending:%'
           AND im.path <> ''",
    )
    .bind(Uuid::parse_str(&lib_c).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(posters > 0, "the matched poster was cached");
    // Item (a): every TMDB request carried the read access token as a
    // bearer header, and none put a key in the URL.
    {
        let calls = seen.0.lock().unwrap().clone();
        assert!(!calls.is_empty());
        let want = format!("Bearer {token}");
        for (auth, key_in_url) in &calls {
            assert_eq!(auth.as_deref(), Some(want.as_str()));
            assert!(!key_in_url);
        }
    }
    // An unchanged library queues no second match.
    app.scan(&lib_c).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(app.jobs(&lib_c, "fetch_metadata").await.len(), 1);

    // With no provider configured: a scan queues no match, and the match
    // route is a 503 that says what to set (it was a hidden 500).
    let bare = serve(parlour_server::http::AppState::new(
        pool.clone(),
        None,
        false,
    ))
    .await;
    let bare = Client::login(&bare).await;
    make_video(&movies.join("Other Film (1999)/Other Film (1999).mkv"));
    bare.scan(&lib_c).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(bare.jobs(&lib_c, "fetch_metadata").await.len(), 1);
    let (s, v) = bare
        .req(
            Method::POST,
            &format!("/api/v1/admin/libraries/{lib_c}/metadata"),
            None,
        )
        .await;
    assert_eq!(s, 503, "{v}");
    assert_eq!(v["error"]["code"], "unavailable");
    assert_eq!(
        v["error"]["message"],
        parlour_server::metadata::NO_PROVIDER,
        "{v}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

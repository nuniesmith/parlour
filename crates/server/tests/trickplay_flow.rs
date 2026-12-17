//! T28 (D90): scrub thumbnails.
//!
//! A 27 s clip: 5 s red, 10 s green, 12 s blue, a keyframe every 2 s.
//! Before the window, playback-info names no thumbnails. Inside T14's
//! window, one `trickplay` job makes them: three tiles (0, 10 and 20 s),
//! red, green and blue, on one sheet that playback-info names and the
//! server serves. A second tick in the same window makes nothing more.
//!
//! Ignored by default: needs PARLOUR_TEST_DATABASE_URL (a throwaway
//! database) and ffmpeg on PATH.

use std::net::SocketAddr;

use reqwest::header::{COOKIE, SET_COOKIE};
use serde_json::{json, Value};
use tokio::time::{sleep, Duration, Instant};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";

async fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let run = parlour_transcode::ffmpeg::run("ffmpeg", &args, Duration::from_secs(60))
        .await
        .expect("ffmpeg available");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    run.stdout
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
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn trickplay_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t28-{}", uuid::Uuid::new_v4()));
    let film = fixtures.join("media").join("Colour Film (2020)");
    let cache = fixtures.join("cache");
    std::fs::create_dir_all(&film).unwrap();
    let mkv = film.join("Colour Film (2020).mkv");
    ffmpeg(&[
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=red:s=640x360:r=24:d=5",
        "-f",
        "lavfi",
        "-i",
        "color=lime:s=640x360:r=24:d=10",
        "-f",
        "lavfi",
        "-i",
        "color=blue:s=640x360:r=24:d=12",
        "-filter_complex",
        "[0][1][2]concat=n=3:v=1[v]",
        "-map",
        "[v]",
        "-c:v",
        "libx264",
        "-g",
        "48",
        mkv.to_str().unwrap(),
    ])
    .await;

    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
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
        .configure(cache.clone(), None);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = state.clone();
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
    use reqwest::Method;

    let (_, profiles) = app.json(Method::GET, "/api/v1/profiles", None).await;
    let profile_id = profiles[0]["id"].as_str().unwrap().to_string();
    let select = format!("/api/v1/profiles/{profile_id}/select");
    assert_eq!(
        app.json(Method::POST, &select, Some(json!({}))).await.0,
        200
    );
    let paths = json!([fixtures.join("media").to_str().unwrap()]);
    let (status, lib) = app
        .json(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": paths})),
        )
        .await;
    assert_eq!(status, 201, "{lib}");
    let library_id = lib["id"].as_str().unwrap().to_string();
    let access = format!("/api/v1/admin/libraries/{library_id}/access");
    let grant = json!({"profile_id": profile_id});
    assert_eq!(app.json(Method::POST, &access, Some(grant)).await.0, 204);
    let scan = format!("/api/v1/admin/libraries/{library_id}/scan");
    let (status, job) = app.json(Method::POST, &scan, None).await;
    assert_eq!(status, 202);
    parlour_server::catalog::spawn_background(
        pool.clone(),
        parlour_server::metadata::MetadataSettings::default(),
        parlour_catalog::EmbySettings::default(),
        None,
    );
    let job_path = format!("/api/v1/admin/jobs/{}", job["id"].as_str().unwrap());
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (_, job) = app.json(Method::GET, &job_path, None).await;
        match job["status"].as_str() {
            Some("succeeded") => break,
            Some("failed") => panic!("scan failed: {job}"),
            _ => assert!(Instant::now() < deadline, "the scan never finished"),
        }
        sleep(Duration::from_millis(300)).await;
    }
    let (_, items) = app
        .json(
            Method::GET,
            &format!("/api/v1/libraries/{library_id}/items"),
            None,
        )
        .await;
    let item = items[0]["id"].as_str().expect("the film").to_string();
    parlour_server::transcoding::probe_now(&server, "admin").await;
    assert!(server.transcoding.software_works());
    let info_path = format!("/api/v1/items/{item}/playback-info?client=web");

    // --- Before the window: none.
    let (status, info) = app.json(Method::GET, &info_path, None).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["trickplay"], Value::Null, "{info}");

    // --- In the window: one job, three thumbnails on one sheet.
    let now = chrono::Utc::now();
    let window = (
        now - chrono::Duration::minutes(1),
        now + chrono::Duration::minutes(5),
    );
    parlour_server::transcode::prewarm::tick(&server, window.0, window.1)
        .await
        .unwrap();
    let jobs: Vec<(String, Value)> =
        sqlx::query_as("SELECT status, result FROM jobs WHERE kind = 'trickplay'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        jobs,
        vec![("succeeded".into(), json!({"completed": 1, "failed": 0}))]
    );
    let (_, info) = app.json(Method::GET, &info_path, None).await;
    let tp = &info["trickplay"];
    assert_eq!(
        (
            &tp["interval_ms"],
            &tp["width"],
            &tp["height"],
            &tp["count"]
        ),
        (&json!(10_000), &json!(320), &json!(180), &json!(3)),
        "{info}"
    );
    assert_eq!((&tp["columns"], &tp["rows"]), (&json!(10), &json!(10)));
    let sheets = tp["sheets"].as_array().unwrap();
    assert_eq!(sheets.len(), 1, "{tp}");
    let url = sheets[0].as_str().unwrap();
    assert!(url.contains("/sheet-000.jpg?token="), "{url}");

    // Served to anyone with the token, as the player's image requests are.
    let resp = reqwest::get(format!("{}{url}", app.base)).await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "image/jpeg");
    let jpg = fixtures.join("sheet.jpg");
    std::fs::write(&jpg, resp.bytes().await.unwrap()).unwrap();
    let bad = url.replace("sheet-000.jpg", "../index.json");
    let resp = reqwest::get(format!("{}{bad}", app.base)).await.unwrap();
    assert_ne!(resp.status(), 200);

    // Each tile's centre: red at 0 s, green at 10 s, blue at 20 s.
    let rgb = ffmpeg(&[
        "-v",
        "error",
        "-i",
        jpg.to_str().unwrap(),
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-",
    ])
    .await;
    assert_eq!(rgb.len(), 3200 * 1800 * 3);
    let at = |tile: usize| {
        let (x, y) = (tile * 320 + 160, 90);
        let i = (y * 3200 + x) * 3;
        (rgb[i], rgb[i + 1], rgb[i + 2])
    };
    let near = |(r, g, b): (u8, u8, u8), want: (u8, u8, u8)| {
        r.abs_diff(want.0) < 40 && g.abs_diff(want.1) < 40 && b.abs_diff(want.2) < 40
    };
    assert!(near(at(0), (255, 0, 0)), "{:?}", at(0));
    assert!(near(at(1), (0, 255, 0)), "{:?}", at(1));
    assert!(near(at(2), (0, 0, 255)), "{:?}", at(2));

    // --- The same window again: the job ran, nothing more is made.
    parlour_server::transcode::prewarm::tick(&server, window.0, window.1)
        .await
        .unwrap();
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM jobs WHERE kind = 'trickplay'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);

    let _ = std::fs::remove_dir_all(&fixtures);
}

//! End-to-end test of whose place in a title is saved (D173), against a real
//! Postgres: two browser tabs on two profiles, an app whose sign-in moved
//! to another profile, and a paused film that another device went on with.
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL to a throwaway database
//! and run `cargo test -p parlour-server --test places_flow -- --ignored`.

use std::net::SocketAddr;

use parlour_server::config::Config;
use parlour_server::http::AppState;
use reqwest::Method;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

/// A browser tab or an app: how it signs in, and whose pages it shows.
#[derive(Clone)]
struct Screen {
    http: reqwest::Client,
    base: String,
    sign_in: (&'static str, String),
    profile: Option<String>,
}

impl Screen {
    fn of(&self, profile: Uuid) -> Screen {
        Screen {
            profile: Some(profile.to_string()),
            ..self.clone()
        }
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut request = self
            .http
            .request(method, format!("{}/api/v1/{path}", self.base))
            .header(self.sign_in.0, &self.sign_in.1);
        if let Some(profile) = &self.profile {
            request = request.header("X-Parlour-Profile", profile);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let answer = request.send().await.unwrap();
        let status = answer.status().as_u16();
        (status, answer.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.ask(Method::POST, path, Some(body)).await
    }

    async fn put(&self, path: &str, body: Value) -> (u16, Value) {
        self.ask(Method::PUT, path, Some(body)).await
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        self.ask(Method::GET, path, None).await
    }

    async fn choose(&self, profile: Uuid) {
        let (status, body) = self
            .post(&format!("profiles/{profile}/select"), json!({}))
            .await;
        assert_eq!(status, 200, "{body}");
    }
}

async fn title(pool: &PgPool, library: &str, kind: &str, profiles: [Uuid; 2]) -> Uuid {
    let library: Uuid =
        sqlx::query_scalar("INSERT INTO libraries (name, kind) VALUES ($1, $1) RETURNING id")
            .bind(library)
            .fetch_one(pool)
            .await
            .unwrap();
    for profile in profiles {
        sqlx::query("INSERT INTO library_access (profile_id, library_id) VALUES ($1, $2)")
            .bind(profile)
            .bind(library)
            .execute(pool)
            .await
            .unwrap();
    }
    let item: Uuid = sqlx::query_scalar(
        "INSERT INTO media_items (library_id, kind, stable_key, title, sort_title)
         VALUES ($1, $2, $2, 'Harbour', 'harbour') RETURNING id",
    )
    .bind(library)
    .bind(kind)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media_files (item_id, library_id, path, relative_path, size_bytes, mtime,
                                  container, duration_ms, track_index)
         VALUES ($1, $2, $3, $3, 1000, now(), 'mp4', 6000000, 0)",
    )
    .bind(item)
    .bind(library)
    .bind(kind)
    .execute(pool)
    .await
    .unwrap();
    item
}

/// Where a profile is in the film and in the book, in ms.
async fn places(pool: &PgPool, profile: Uuid) -> (Option<i64>, Option<i64>) {
    let film = sqlx::query_scalar("SELECT position_ms FROM user_data WHERE profile_id = $1");
    let book = sqlx::query_scalar("SELECT position_ms FROM book_progress WHERE profile_id = $1");
    (
        film.bind(profile).fetch_optional(pool).await.unwrap(),
        book.bind(profile).fetch_optional(pool).await.unwrap(),
    )
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn places_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let vars = [
        ("PARLOUR_DATABASE_URL", url.as_str()),
        ("PARLOUR_ADMIN_USER", "jordan"),
        ("PARLOUR_ADMIN_PASSWORD", "admin-pass-123"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()));
    let cfg = Config::from_vars(&vars.into()).expect("config");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let router = parlour_server::http::router(AppState::new(pool.clone(), None, false));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });

    let http = reqwest::Client::new();
    let login = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": "jordan", "password": "admin-pass-123"}))
        .send()
        .await
        .unwrap();
    let cookie = login.headers()["set-cookie"].to_str().unwrap().to_string();
    let browser = Screen {
        http,
        base,
        sign_in: ("Cookie", cookie),
        profile: None,
    };
    let me: Value = login.json().await.unwrap();
    let jordan: Uuid = me["profiles"][0]["id"].as_str().unwrap().parse().unwrap();
    let (status, made) = browser.post("profiles", json!({"name": "Mia"})).await;
    assert_eq!(status, 201, "{made}");
    let mia: Uuid = made["id"].as_str().unwrap().parse().unwrap();
    let film = title(&pool, "movies", "movie", [jordan, mia]).await;
    let book = title(&pool, "audiobooks", "audiobook", [jordan, mia]).await;

    two_tabs(&pool, &browser, jordan, mia, film, book).await;
    sqlx::raw_sql("DELETE FROM user_data; DELETE FROM book_progress")
        .execute(&pool)
        .await
        .unwrap();
    let phone = an_app(&pool, &browser, jordan, mia, book).await;
    browser.choose(jordan).await;
    a_paused_film(&pool, &browser, &phone, jordan, film).await;
}

/// R25-08: a film and a book play in one tab, and another chooses Mia.
async fn two_tabs(
    pool: &PgPool,
    browser: &Screen,
    jordan: Uuid,
    mia: Uuid,
    film: Uuid,
    book: Uuid,
) {
    browser.choose(jordan).await;
    let first = browser.of(jordan);
    let report = |id: Uuid, at: i64, session: &Value| {
        json!({"item_id": id, "position_ms": at, "duration_ms": 6_000_000,
               "session_id": session["session_id"]})
    };
    let (_, film_session) = first
        .post("playback/start", report(film, 600_000, &Value::Null))
        .await;
    let (_, book_session) = first
        .post("playback/start", report(book, 0, &Value::Null))
        .await;
    first.choose(mia).await;

    let (status, _) = first
        .post("playback/progress", report(film, 1_200_000, &film_session))
        .await;
    assert_eq!(status, 204);
    let place = format!("audiobooks/{book}/progress");
    let (status, _) = first.put(&place, json!({"position_ms": 50_000})).await;
    assert_eq!(status, 200);
    assert_eq!(places(pool, jordan).await, (Some(1_200_000), Some(50_000)));
    assert_eq!(places(pool, mia).await, (None, None));

    // The other tab is Mia's, and so is a request that names nobody.
    let (status, _) = browser
        .of(mia)
        .put(&place, json!({"position_ms": 7_000}))
        .await;
    assert_eq!(status, 200);
    let (_, own) = browser.get(&place).await;
    assert_eq!(own["position_ms"], 7_000);

    // The first tab keeps its profile until what it plays has stopped.
    for (id, at, session) in [
        (film, 1_500_000, &film_session),
        (book, 60_000, &book_session),
    ] {
        let (status, _) = first
            .post("playback/stopped", report(id, at, session))
            .await;
        assert_eq!(status, 204);
    }
    assert_eq!(places(pool, jordan).await.0, Some(1_500_000));
    let (status, refused) = first
        .post(&format!("items/{film}/mark"), json!({"favorite": true}))
        .await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (412, &json!("other_profile"))
    );
    let marked: i64 = sqlx::query_scalar("SELECT count(*) FROM user_data WHERE is_favorite")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(marked, 0);
    let (_, me) = first.get("auth/me").await;
    assert_eq!(me["active_profile"]["name"], "Mia", "how a tab finds out");
    assert_eq!(first.get("admin/users").await.0, 200, "no one's page");
}

/// R25-07, 58 and 59: the server moved the app to Mia, but the app doesn't
/// know, or still has things of Jordan's to send.
async fn an_app(pool: &PgPool, browser: &Screen, jordan: Uuid, mia: Uuid, book: Uuid) -> Screen {
    let (status, signed) = browser
        .post(
            "auth/devices/sign-in",
            json!({"username": "jordan", "password": "admin-pass-123", "label": "Phone",
                   "profile_id": jordan}),
        )
        .await;
    assert_eq!(status, 201, "{signed}");
    let phone = Screen {
        sign_in: (
            "Authorization",
            format!("Bearer {}", signed["token"].as_str().unwrap()),
        ),
        ..browser.of(jordan)
    };
    phone.choose(mia).await;

    let place = format!("audiobooks/{book}/progress");
    let at = json!({"progress": [{"item_id": book, "position_ms": 90_000,
                                  "client_updated_at": chrono::Utc::now()}]});
    let payment = json!({"id": Uuid::new_v4(), "podcast_id": Uuid::new_v4(), "show_title": "Calm",
                         "action": "boost", "sats": 21, "paid": 1, "failed": 0, "unconfirmed": 0, "sent_at": chrono::Utc::now()});
    assert_eq!(phone.get("home").await.0, 412);
    assert_eq!(
        phone.put(&place, json!({"position_ms": 9_000})).await.0,
        412
    );
    assert_eq!(phone.post("sync/progress", at.clone()).await.0, 412);
    assert_eq!(phone.post("value/payments", payment.clone()).await.0, 412);
    assert_eq!(places(pool, jordan).await, (None, None));
    assert_eq!(places(pool, mia).await, (None, None));
    assert_eq!(phone.of(mia).get("home").await.0, 200);

    // Choosing Jordan again lets them go out.
    phone.choose(jordan).await;
    assert_eq!(phone.post("sync/progress", at).await.0, 200);
    let (status, body) = phone.post("value/payments", payment).await;
    assert!(status < 300, "{status} {body}");
    assert_eq!(places(pool, jordan).await, (None, Some(90_000)));
    let payer: Uuid = sqlx::query_scalar("SELECT profile_id FROM value_payments")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(payer, jordan);
    phone
}

/// R25-06: paused here at 10 minutes and closed later, while the phone went on
/// to 50.
async fn a_paused_film(pool: &PgPool, tab: &Screen, phone: &Screen, jordan: Uuid, film: Uuid) {
    let report = |at: i64, session: &Value| {
        json!({"item_id": film, "position_ms": at, "duration_ms": 6_000_000,
               "session_id": session["session_id"]})
    };
    // As it stood, hours later.
    let still = |session: &Value| {
        let mut body = report(600_000, session);
        body["moved"] = json!(false);
        body
    };
    let (_, here) = tab
        .post("playback/start", report(600_000, &Value::Null))
        .await;
    let (_, there) = phone
        .post("playback/start", report(600_000, &Value::Null))
        .await;
    let (status, _) = phone
        .post("playback/stopped", report(3_000_000, &there))
        .await;
    assert_eq!(status, 204);
    let saved = "SELECT position_ms, play_count, position_at, last_played_at
                 FROM user_data WHERE profile_id = $1";
    type Saved = (
        i64,
        i32,
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
    );
    let before: Saved = sqlx::query_as(saved)
        .bind(jordan)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!((before.0, before.1), (3_000_000, 2));
    for event in ["progress", "stopped"] {
        let (status, _) = tab.post(&format!("playback/{event}"), still(&here)).await;
        assert_eq!(status, 204);
    }
    let after: Saved = sqlx::query_as(saved)
        .bind(jordan)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(after, before);

    // The same player goes on where it stood: a play, and still no new place.
    let (status, _) = tab.post("playback/start", still(&Value::Null)).await;
    assert_eq!(status, 200);
    let again: Saved = sqlx::query_as(saved)
        .bind(jordan)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!((again.0, again.1, again.2), (3_000_000, 3, before.2));
}

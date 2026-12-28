//! T24 (D65): what a video playback measured, posted with its stopped
//! report, and the start estimate the next playback gets back.
//!
//! Checked against a real Postgres and the real router, with a real
//! film made by ffmpeg:
//! - a stopped report's `qoe` is kept for the session it names, with
//!   what the registry knew (client, network, plan); a second stopped
//!   report for the same session (the page closing after the video
//!   ended) brings the numbers up to date, and keeps one row;
//! - playback-info answers `last_bandwidth_kbps` from the same device
//!   (web sign-in) on the same kind of network (T19): not another
//!   sign-in's, not another network's, and the newest;
//! - QoE never costs a report its position: a `qoe` that isn't an
//!   object is ignored, a bad field costs only itself, and a report
//!   without a session id keeps nothing;
//! - a session id that is another profile's isn't written to;
//! - a device token's report is kept under the token, and the lookup for
//!   a device token reads only its own rows;
//! - the admin page lists the rows newest first and pages; it isn't
//!   open to a device token or to nobody;
//! - the nightly Activity clean-up removes rows past 90 days and counts
//!   them in its result; newer ones stay.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg on PATH with libx264.

use std::net::SocketAddr;

use reqwest::header::{AUTHORIZATION, COOKIE, SET_COOKIE};
use reqwest::Method;
use serde_json::{json, Value};
use tokio::time::{sleep, Duration};

const ADMIN: &str = "jordan";
const PASSWORD: &str = "admin-pass-123";
/// An address on the internet, as a trusted proxy forwards it (T19).
const AWAY: &str = "203.0.113.7";

struct App {
    base: String,
    http: reqwest::Client,
}

/// Who a request comes from: a web sign-in's cookie or an app's device
/// token, and the address a trusted proxy forwards for, if any.
#[derive(Clone, Copy)]
struct As<'a> {
    cookie: Option<&'a str>,
    bearer: Option<&'a str>,
    forwarded_for: Option<&'a str>,
}

impl<'a> As<'a> {
    fn web(cookie: &'a str) -> Self {
        As {
            cookie: Some(cookie),
            bearer: None,
            forwarded_for: None,
        }
    }
    fn away(self) -> Self {
        As {
            forwarded_for: Some(AWAY),
            ..self
        }
    }
}

impl App {
    async fn call(
        &self,
        who: As<'_>,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut req = self.http.request(method, format!("{}{path}", self.base));
        if let Some(cookie) = who.cookie {
            req = req.header(COOKIE, cookie);
        }
        if let Some(token) = who.bearer {
            req = req.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        if let Some(addr) = who.forwarded_for {
            req = req.header("x-forwarded-for", addr);
        }
        if let Some(body) = body {
            req = req.json(&body);
        }
        let resp = req.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn login(&self) -> String {
        let resp = self
            .http
            .post(format!("{}/api/v1/auth/login", self.base))
            .json(&json!({"username": ADMIN, "password": PASSWORD}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        resp.headers()
            .get(SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .expect("session cookie")
            .to_string()
    }

    /// Playback-info's answer for `item`, as the web asks without a report.
    async fn info(&self, who: As<'_>, item: &str) -> Value {
        let (status, info) = self
            .call(
                who,
                Method::GET,
                &format!("/api/v1/items/{item}/playback-info?client=web"),
                None,
            )
            .await;
        assert_eq!(status, 200, "{info}");
        info
    }

    /// Start a session on `item` as the web player does: its id.
    async fn start(&self, who: As<'_>, item: &str, file: &str) -> String {
        let (status, started) = self
            .call(
                who,
                Method::POST,
                "/api/v1/playback/start",
                Some(json!({
                    "item_id": item, "file_id": file, "position_ms": 0,
                    "client_name": "Parlour Web", "device_name": "Chrome on Linux",
                })),
            )
            .await;
        assert_eq!(status, 200, "{started}");
        started["session_id"].as_str().unwrap().to_string()
    }

    /// A stopped report: `extra` holds `session_id` and `qoe` as wanted.
    async fn stopped(
        &self,
        who: As<'_>,
        item: &str,
        file: &str,
        position_ms: i64,
        extra: Value,
    ) -> u16 {
        let mut body = json!({
            "item_id": item, "file_id": file, "position_ms": position_ms, "duration_ms": 2000,
        });
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        let (status, answer) = self
            .call(who, Method::POST, "/api/v1/playback/stopped", Some(body))
            .await;
        assert!(status == 204, "stopped: {status} {answer}");
        status
    }

    async fn quality(&self, who: As<'_>, query: &str) -> (u16, Value) {
        self.call(
            who,
            Method::GET,
            &format!("/api/v1/admin/playback/quality{query}"),
            None,
        )
        .await
    }
}

/// A full set of numbers, the bandwidth as given.
fn numbers(bandwidth_kbps: i64) -> Value {
    json!({
        "startup_ms": 1234, "played_ms": 60000, "rebuffer_count": 1, "rebuffer_ms": 800,
        "switch_count": 0, "dropped_frames": 3, "total_frames": 1500,
        "avg_bitrate_kbps": 2500, "bandwidth_kbps": bandwidth_kbps, "recoveries": 1,
        "error": null,
    })
}

async fn row(pool: &parlour_db::PgPool, session: &str) -> Option<Value> {
    let found: Option<(Value,)> =
        sqlx::query_as("SELECT to_jsonb(q) FROM playback_qoe q WHERE session_id = $1::uuid")
            .bind(session)
            .fetch_optional(pool)
            .await
            .unwrap();
    found.map(|(v,)| v)
}

/// The profile's saved position in the item.
async fn position(pool: &parlour_db::PgPool, profile: &str, item: &str) -> i64 {
    let (ms,): (i64,) = sqlx::query_as(
        "SELECT position_ms FROM user_data WHERE profile_id = $1::uuid AND item_id = $2::uuid",
    )
    .bind(profile)
    .bind(item)
    .fetch_one(pool)
    .await
    .unwrap();
    ms
}

async fn rows(pool: &parlour_db::PgPool) -> i64 {
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM playback_qoe")
        .fetch_one(pool)
        .await
        .unwrap();
    n
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn qoe_flow() {
    let fixtures = std::env::temp_dir().join(format!("parlour-t24-{}", uuid::Uuid::new_v4()));
    let media = fixtures.join("media").join("Steady Film (2020)");
    std::fs::create_dir_all(&media).unwrap();
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x240:r=25:d=2",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2:sample_rate=48000",
        ])
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
        ])
        .args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
        .arg(media.join("Steady Film (2020).mp4"))
        .status()
        .expect("ffmpeg available");
    assert!(status.success());

    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&db_url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), db_url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), ADMIN.to_string());
    vars.insert("PARLOUR_ADMIN_PASSWORD".to_string(), PASSWORD.to_string());
    // The test connects from loopback: as a trusted proxy, it can say a
    // request comes from the internet.
    vars.insert(
        "PARLOUR_TRUSTED_PROXIES".to_string(),
        "127.0.0.1".to_string(),
    );
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.trusted_proxies = std::sync::Arc::new(cfg.trusted_proxies.clone());
    std::sync::Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(fixtures.join("cache"), None);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let app = App {
        base,
        http: reqwest::Client::new(),
    };
    let laptop_cookie = app.login().await;
    let laptop = As::web(&laptop_cookie);

    // The film's library, granted to the admin's profile.
    let (_, profiles) = app
        .call(laptop, Method::GET, "/api/v1/profiles", None)
        .await;
    let main_profile = profiles[0]["id"].as_str().unwrap().to_string();
    let select = format!("/api/v1/profiles/{main_profile}/select");
    let (status, _) = app
        .call(laptop, Method::POST, &select, Some(json!({})))
        .await;
    assert_eq!(status, 200);
    let paths = json!([fixtures.join("media").to_str().unwrap()]);
    let (status, lib) = app
        .call(
            laptop,
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Films", "kind": "movies", "paths": paths})),
        )
        .await;
    assert_eq!(status, 201, "{lib}");
    let library_id = lib["id"].as_str().unwrap().to_string();
    let access = format!("/api/v1/admin/libraries/{library_id}/access");
    let (status, _) = app
        .call(
            laptop,
            Method::POST,
            &access,
            Some(json!({"profile_id": main_profile})),
        )
        .await;
    assert_eq!(status, 204);
    let (status, job) = app
        .call(
            laptop,
            Method::POST,
            &format!("/api/v1/admin/libraries/{library_id}/scan"),
            None,
        )
        .await;
    assert_eq!(status, 202);
    parlour_server::catalog::spawn_background(
        pool.clone(),
        parlour_server::metadata::MetadataSettings::default(),
        parlour_catalog::EmbySettings::default(),
        None,
    );
    let job_path = format!("/api/v1/admin/jobs/{}", job["id"].as_str().unwrap());
    let mut scanned = false;
    for _ in 0..120 {
        let (_, job) = app.call(laptop, Method::GET, &job_path, None).await;
        match job["status"].as_str() {
            Some("succeeded") => {
                scanned = true;
                break;
            }
            Some("failed") => panic!("scan failed: {job}"),
            _ => sleep(Duration::from_millis(500)).await,
        }
    }
    assert!(scanned, "the scan finished");
    let (_, items) = app
        .call(
            laptop,
            Method::GET,
            &format!("/api/v1/libraries/{library_id}/items"),
            None,
        )
        .await;
    let film = items[0]["id"].as_str().unwrap().to_string();

    // --- Nothing measured yet: no estimate to start from.
    let info = app.info(laptop, &film).await;
    assert_eq!(info["last_bandwidth_kbps"], Value::Null, "{info}");
    let file = info["file_id"].as_str().unwrap().to_string();

    // --- A playback at home, stopped with its numbers.
    let first = app.start(laptop, &film, &file).await;
    app.stopped(
        laptop,
        &film,
        &file,
        2000,
        json!({"session_id": first, "qoe": numbers(42_000)}),
    )
    .await;
    let kept = row(&pool, &first).await.expect("the numbers are kept");
    assert_eq!(kept["profile_id"], main_profile);
    assert_eq!(kept["item_id"], film);
    assert_eq!(kept["file_id"], file);
    assert_eq!(kept["network"], "lan", "loopback is home");
    assert_eq!(kept["delivery"], "file");
    assert_eq!(kept["action"], "DirectPlay");
    assert_eq!(kept["client_name"], "Parlour Web");
    assert_eq!(kept["device_name"], "Chrome on Linux");
    assert!(kept["web_session_id"].is_string(), "{kept}");
    assert_eq!(kept["device_token_id"], Value::Null);
    for (field, value) in numbers(42_000).as_object().unwrap() {
        assert_eq!(&kept[field], value, "{field}");
    }
    // ...and the position is saved as ever.
    assert_eq!(position(&pool, &main_profile, &film).await, 2000);

    // The page closing after the video ended sends it again, with more
    // played: the same row, brought up to date.
    let mut more = numbers(42_000);
    more["played_ms"] = json!(61_000);
    more["error"] = json!("networkError: fragLoadError");
    app.stopped(
        laptop,
        &film,
        &file,
        2000,
        json!({"session_id": first, "qoe": more}),
    )
    .await;
    assert_eq!(rows(&pool).await, 1);
    let kept = row(&pool, &first).await.unwrap();
    assert_eq!(kept["played_ms"], 61_000);
    assert_eq!(kept["error"], "networkError: fragLoadError");
    assert_eq!(
        kept["client_name"], "Parlour Web",
        "what the registry knew stays"
    );

    // --- The next playback on this laptop at home starts from there.
    let info = app.info(laptop, &film).await;
    assert_eq!(info["last_bandwidth_kbps"], 42_000, "{info}");
    // Away from home it's another network: nothing measured there yet.
    let info = app.info(laptop.away(), &film).await;
    assert_eq!(info["last_bandwidth_kbps"], Value::Null, "{info}");
    // Another sign-in is another device.
    let phone_cookie = app.login().await;
    let phone = As::web(&phone_cookie);
    let (status, _) = app
        .call(phone, Method::POST, &select, Some(json!({})))
        .await;
    assert_eq!(status, 200);
    let info = app.info(phone, &film).await;
    assert_eq!(info["last_bandwidth_kbps"], Value::Null, "{info}");

    // --- A playback away from home: its own estimate there, and home's
    // stays as it was.
    let away = app.start(laptop.away(), &film, &file).await;
    app.stopped(
        laptop.away(),
        &film,
        &file,
        1500,
        json!({"session_id": away, "qoe": numbers(8_000)}),
    )
    .await;
    assert_eq!(row(&pool, &away).await.unwrap()["network"], "public");
    assert_eq!(
        app.info(laptop.away(), &film).await["last_bandwidth_kbps"],
        8_000
    );
    assert_eq!(app.info(laptop, &film).await["last_bandwidth_kbps"], 42_000);

    // The newest measurement wins; one that measured nothing doesn't count.
    let again = app.start(laptop, &film, &file).await;
    app.stopped(
        laptop,
        &film,
        &file,
        2000,
        json!({"session_id": again, "qoe": numbers(30_000)}),
    )
    .await;
    assert_eq!(app.info(laptop, &film).await["last_bandwidth_kbps"], 30_000);
    let unmeasured = app.start(laptop, &film, &file).await;
    let mut none = numbers(0);
    none["bandwidth_kbps"] = Value::Null;
    app.stopped(
        laptop,
        &film,
        &file,
        2000,
        json!({"session_id": unmeasured, "qoe": none}),
    )
    .await;
    assert_eq!(
        row(&pool, &unmeasured).await.unwrap()["bandwidth_kbps"],
        Value::Null
    );
    assert_eq!(app.info(laptop, &film).await["last_bandwidth_kbps"], 30_000);

    // --- QoE never costs a report its position.
    let before = rows(&pool).await;
    let odd = app.start(laptop, &film, &file).await;
    app.stopped(
        laptop,
        &film,
        &file,
        700,
        json!({"session_id": odd, "qoe": "fast"}),
    )
    .await;
    assert_eq!(rows(&pool).await, before, "not an object: nothing kept");
    assert_eq!(
        position(&pool, &main_profile, &film).await,
        700,
        "the position is saved"
    );
    let partly = app.start(laptop, &film, &file).await;
    app.stopped(
        laptop,
        &film,
        &file,
        900,
        json!({"session_id": partly, "qoe": {"startup_ms": "quick", "played_ms": 5000,
               "rebuffer_count": -2, "total_frames": 100}}),
    )
    .await;
    let kept = row(&pool, &partly)
        .await
        .expect("a bad field costs only itself");
    assert_eq!(kept["startup_ms"], Value::Null);
    assert_eq!(kept["played_ms"], 5000);
    assert_eq!(kept["rebuffer_count"], 0);
    assert_eq!(kept["total_frames"], Value::Null, "frames only as a pair");
    // A report that names no session keeps nothing.
    let before = rows(&pool).await;
    app.start(laptop, &film, &file).await;
    app.stopped(laptop, &film, &file, 1000, json!({"qoe": numbers(99_000)}))
        .await;
    assert_eq!(rows(&pool).await, before);

    // --- Another profile can't write to this profile's row, even on
    // the same sign-in.
    let (status, kid) = app
        .call(
            laptop,
            Method::POST,
            "/api/v1/profiles",
            Some(json!({"name": "Kid"})),
        )
        .await;
    assert_eq!(status, 201, "{kid}");
    let kid_profile = kid["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .call(
            laptop,
            Method::POST,
            &access,
            Some(json!({"profile_id": kid_profile})),
        )
        .await;
    assert_eq!(status, 204);
    let (status, _) = app
        .call(
            laptop,
            Method::POST,
            &format!("/api/v1/profiles/{kid_profile}/select"),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 200);
    let mut forged = numbers(1);
    forged["played_ms"] = json!(1);
    app.stopped(
        laptop,
        &film,
        &file,
        100,
        json!({"session_id": first, "qoe": forged}),
    )
    .await;
    let kept = row(&pool, &first).await.unwrap();
    assert_eq!(kept["played_ms"], 61_000, "untouched");
    assert_eq!(kept["bandwidth_kbps"], 42_000, "untouched");
    // The kid's own playback is the kid's.
    let kids = app.start(laptop, &film, &file).await;
    app.stopped(
        laptop,
        &film,
        &file,
        2000,
        json!({"session_id": kids, "qoe": numbers(5_000)}),
    )
    .await;
    assert_eq!(row(&pool, &kids).await.unwrap()["profile_id"], kid_profile);
    let (status, _) = app
        .call(laptop, Method::POST, &select, Some(json!({})))
        .await;
    assert_eq!(status, 200);

    // --- An app's device token: its report is kept under the token.
    let (status, made) = app
        .call(
            laptop,
            Method::POST,
            "/api/v1/auth/devices",
            Some(json!({"label": "TV", "profile_id": main_profile, "password": PASSWORD})),
        )
        .await;
    assert_eq!(status, 201, "{made}");
    let token = made["token"].as_str().unwrap().to_string();
    let tv = As {
        cookie: None,
        bearer: Some(&token),
        forwarded_for: None,
    };
    let on_tv = app.start(tv, &film, &file).await;
    app.stopped(
        tv,
        &film,
        &file,
        2000,
        json!({"session_id": on_tv, "qoe": numbers(90_000)}),
    )
    .await;
    let kept = row(&pool, &on_tv).await.expect("kept for the token");
    assert_eq!(kept["web_session_id"], Value::Null);
    let token_id = kept["device_token_id"]
        .as_str()
        .expect("the token's id")
        .to_string();
    // The lookup for a device token reads only that token's rows.
    let (user_id,): (uuid::Uuid,) = sqlx::query_as("SELECT id FROM users WHERE username = $1")
        .bind(ADMIN)
        .fetch_one(&pool)
        .await
        .unwrap();
    let as_token = |id: uuid::Uuid| parlour_server::auth::AuthUser {
        user_id,
        username: ADMIN.to_string(),
        is_admin: false,
        credential: parlour_server::auth::Credential::Device(id),
        active_profile_id: Some(main_profile.parse().unwrap()),
    };
    let seed =
        parlour_server::qoe::last_bandwidth(&pool, &as_token(token_id.parse().unwrap()), "lan")
            .await
            .unwrap();
    assert_eq!(seed, Some(90_000));
    let other = parlour_server::qoe::last_bandwidth(&pool, &as_token(uuid::Uuid::new_v4()), "lan")
        .await
        .unwrap();
    assert_eq!(other, None);
    // The laptop's estimate doesn't take the TV's. It is the kid's, the
    // newest on this sign-in: a device's link, whoever was watching.
    assert_eq!(app.info(laptop, &film).await["last_bandwidth_kbps"], 5_000);

    // --- The admin page: newest first, with the title and who, paged.
    let (status, page) = app.quality(laptop, "?limit=2").await;
    assert_eq!(status, 200, "{page}");
    let listed = page["sessions"].as_array().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["session_id"], on_tv, "{page}");
    assert_eq!(listed[0]["title"], "Steady Film");
    assert_eq!(listed[0]["username"], ADMIN);
    assert_eq!(listed[0]["bandwidth_kbps"], 90_000);
    assert_eq!(listed[1]["session_id"], kids);
    assert_eq!(listed[1]["profile_name"], "Kid");
    let next = page["next_before"]
        .as_str()
        .expect("more to come")
        .to_string();
    let mut seen = 2;
    let mut cursor = Some(next);
    while let Some(before) = cursor {
        let (status, page) = app
            .quality(laptop, &format!("?limit=2&before={}", urlencode(&before)))
            .await;
        assert_eq!(status, 200, "{page}");
        seen += page["sessions"].as_array().unwrap().len();
        cursor = page["next_before"].as_str().map(str::to_string);
    }
    assert_eq!(seen as i64, rows(&pool).await, "every row, once");
    // R6: rows that end at the same moment, paged two at a time: the
    // cursor is the pair, so none is skipped at a page's edge.
    sqlx::query("UPDATE playback_qoe SET ended_at = date_trunc('second', now())")
        .execute(&pool)
        .await
        .unwrap();
    let mut ids = Vec::new();
    let mut cursor = String::from("?limit=2");
    loop {
        let (status, page) = app.quality(laptop, &cursor).await;
        assert_eq!(status, 200, "{page}");
        for s in page["sessions"].as_array().unwrap() {
            ids.push(s["session_id"].as_str().unwrap().to_string());
        }
        let Some(before) = page["next_before"].as_str() else {
            break;
        };
        cursor = format!(
            "?limit=2&before={}&before_session={}",
            urlencode(before),
            page["next_before_session"].as_str().expect("the pair")
        );
    }
    let total = rows(&pool).await;
    assert!(total > 2, "ties across a page edge");
    assert_eq!(ids.len() as i64, total, "{ids:?}");
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len() as i64, total, "each once");
    // Not for an app, and not for nobody.
    assert_eq!(app.quality(tv, "").await.0, 401);
    let nobody = As {
        cookie: None,
        bearer: None,
        forwarded_for: None,
    };
    assert_eq!(app.quality(nobody, "").await.0, 401);

    // --- The nightly clean-up: rows past 90 days go, newer ones stay.
    sqlx::query(
        "UPDATE playback_qoe SET ended_at = now() - interval '91 days' WHERE session_id = $1::uuid",
    )
    .bind(&away)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE playback_qoe SET ended_at = now() - interval '89 days' WHERE session_id = $1::uuid",
    )
    .bind(&again)
    .execute(&pool)
    .await
    .unwrap();
    let before = rows(&pool).await;
    let job_id = parlour_jobs::enqueue(
        &pool,
        parlour_jobs::JobKind::PurgeActivity,
        None,
        json!({"trigger": "test"}),
    )
    .await
    .unwrap();
    let mut finished = None;
    for _ in 0..120 {
        let job = parlour_jobs::get(&pool, job_id).await.unwrap().unwrap();
        if job.status == "succeeded" || job.status == "failed" {
            finished = Some(job);
            break;
        }
        sleep(Duration::from_millis(250)).await;
    }
    let job = finished.expect("the clean-up finished");
    assert_eq!(job.status, "succeeded");
    let result = job.result.unwrap();
    // After 07:30 UTC the server starts one itself, which can be first.
    let deleted: i64 = sqlx::query_scalar(
        "SELECT sum((result->>'quality_deleted')::int) FROM jobs WHERE kind = 'purge_activity'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(deleted, 1, "{result}");
    assert!(
        result["deleted"].is_u64(),
        "Activity's count is still there: {result}"
    );
    assert!(row(&pool, &away).await.is_none(), "91 days: gone");
    assert!(row(&pool, &again).await.is_some(), "89 days: kept");
    assert_eq!(rows(&pool).await, before - 1);

    let _ = std::fs::remove_dir_all(&fixtures);
}

/// The `before` cursor, as a query value.
fn urlencode(raw: &str) -> String {
    raw.replace('+', "%2B").replace(':', "%3A")
}

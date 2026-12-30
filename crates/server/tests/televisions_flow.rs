//! A phone as the remote of a TV (D190), against a real Postgres and the
//! real router, with the waits made short:
//!
//! - a TV is seen while it asks, and for a moment after, by its own profile
//!   and nobody else;
//! - an order reaches the request the TV has open, is given again until the
//!   TV says it did it, and answers with what plays then;
//! - an order nobody waits for any more is never given;
//! - the place moves on while something plays, and never past its end.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh database).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parlour_server::config::Config;
use parlour_server::http::AppState;
use parlour_server::televisions::Televisions;
use reqwest::Method;
use serde_json::{json, Value};
use tokio::time::sleep;
use uuid::Uuid;

const WAIT: Duration = Duration::from_millis(1500);
const PATIENCE: Duration = Duration::from_millis(1000);
const GRACE: Duration = Duration::from_millis(600);

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Somebody signed in: a browser with a cookie, or an app with a token.
#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    base: String,
    header: (&'static str, String),
}

impl Client {
    fn app(&self, token: &str) -> Client {
        Client {
            header: ("Authorization", format!("Bearer {token}")),
            ..self.clone()
        }
    }

    async fn req(&self, method: Method, path: &str, body: Value) -> (u16, Value) {
        let mut rb = self
            .http
            .request(method, format!("{}/api/v1/{path}", self.base))
            .header(self.header.0, &self.header.1);
        if !body.is_null() {
            rb = rb.json(&body);
        }
        let res = rb.send().await.expect("request");
        let status = res.status().as_u16();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.req(Method::POST, path, body).await
    }

    /// Picks the account's first profile.
    async fn choose(&self) -> Value {
        let (_, all) = self.req(Method::GET, "profiles", Value::Null).await;
        let id = all[0]["id"].clone();
        let select = format!("profiles/{}/select", id.as_str().unwrap());
        assert_eq!(self.post(&select, json!({})).await.0, 200);
        id
    }

    /// The TVs it sees.
    async fn tvs(&self) -> Vec<Value> {
        let (status, tvs) = self.req(Method::GET, "televisions", Value::Null).await;
        assert_eq!(status, 200, "{tvs}");
        tvs.as_array().expect("a list").clone()
    }

    /// Once the TV's request has arrived.
    async fn sees(&self, name: &str) -> Value {
        for _ in 0..50 {
            if let Some(tv) = self.tvs().await.into_iter().find(|t| t["name"] == name) {
                return tv;
            }
            sleep(ms(10)).await;
        }
        panic!("{name} never came on");
    }

    /// As a TV: the order it is given, if any.
    async fn listen(&self, name: &str, playing: Value, done: &Value) -> Value {
        let (status, told) = self
            .post(
                "televisions/listen",
                json!({"name": name, "playing": playing, "done": done}),
            )
            .await;
        assert_eq!(status, 200, "{told}");
        told["order"].clone()
    }

    async fn order(&self, tv: &str, order: Value) -> (u16, Value) {
        self.post(&format!("televisions/{tv}/orders"), order).await
    }
}

async fn login(http: &reqwest::Client, base: &str, user: &str, password: &str) -> Client {
    let res = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": user, "password": password}))
        .send()
        .await
        .expect("login");
    assert_eq!(res.status(), 200);
    let cookie = res.headers()["set-cookie"].to_str().unwrap();
    Client {
        http: http.clone(),
        base: base.into(),
        header: ("Cookie", cookie.split(';').next().unwrap().into()),
    }
}

/// An app signed in as one of `web`'s profiles.
async fn app(web: &Client, password: &str, profile: &Value) -> Client {
    let (status, made) = web
        .post(
            "auth/devices",
            json!({"label": "Parlour Android", "profile_id": profile, "password": password}),
        )
        .await;
    assert_eq!(status, 201, "{made}");
    web.app(made["token"].as_str().unwrap())
}

fn film(position: i64, paused: bool) -> Value {
    json!({
        "title": "The Long Quay", "line": "1998", "artwork": "items/x/artwork/poster",
        "position_ms": position, "duration_ms": 100_000,
        "paused": paused, "loading": false, "problem": null, "next": false,
    })
}

fn place(tv: &Value) -> i64 {
    tv["playing"]["position_ms"].as_i64().expect("a place")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn televisions_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let vars = HashMap::from([
        ("PARLOUR_DATABASE_URL".to_string(), url.clone()),
        ("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string()),
        (
            "PARLOUR_ADMIN_PASSWORD".to_string(),
            "admin-pass-123".to_string(),
        ),
    ]);
    let cfg = Config::from_vars(&vars).expect("config");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");

    let mut state = AppState::new(pool, None, false);
    state.televisions = Arc::new(Televisions::waiting(WAIT, PATIENCE, GRACE));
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
    let http = reqwest::Client::new();

    // Jordan has two profiles; Sam has an account of their own.
    let web = login(&http, &base, "jordan", "admin-pass-123").await;
    let mine = web.choose().await;
    let (status, kids) = web.post("profiles", json!({"name": "Kids"})).await;
    assert_eq!(status, 201, "{kids}");
    let (_, invite) = web.post("admin/invites", json!({})).await;
    let (status, body) = web
        .post(
            "invites/accept",
            json!({"token": invite["token"], "username": "sam", "password": "sam-pass-123"}),
        )
        .await;
    assert!(status < 300, "{body}");
    let sam = login(&http, &base, "sam", "sam-pass-123").await;
    sam.choose().await;

    let tv = app(&web, "admin-pass-123", &mine).await;
    let phone = app(&web, "admin-pass-123", &mine).await;
    let kids_phone = app(&web, "admin-pass-123", &kids["id"]).await;

    // Nothing is on yet.
    assert!(phone.tvs().await.is_empty());
    let nobody = Uuid::new_v4().to_string();
    for id in [nobody.as_str(), "x"] {
        let (status, no) = phone.order(id, json!({"action": "pause"})).await;
        assert_eq!((status, &no["error"]["code"]), (404, &json!("not_found")));
    }

    // It comes on, and only its own profile sees it: on a phone and in a browser.
    let asked = {
        let tv = tv.clone();
        tokio::spawn(async move { tv.listen("Living room", Value::Null, &Value::Null).await })
    };
    let seen = phone.sees("Living room").await;
    assert_eq!(seen["playing"], Value::Null);
    let id = seen["id"].as_str().unwrap().to_string();
    assert_eq!(web.tvs().await.len(), 1);
    for other in [&kids_phone, &sam] {
        assert!(other.tvs().await.is_empty());
        let (status, _) = other.order(&id, json!({"action": "stop"})).await;
        assert_eq!(status, 404, "another profile's TV");
    }
    // Its request is open for longer than a TV that is gone would be kept.
    sleep(GRACE + ms(200)).await;
    assert_eq!(phone.tvs().await.len(), 1);

    // An order reaches the request it has open.
    let (item, list) = (Uuid::new_v4(), Uuid::new_v4());
    let ordered = {
        let (phone, id) = (phone.clone(), id.clone());
        let watch = json!({"action": "watch", "item_id": item, "playlist_id": list});
        tokio::spawn(async move { phone.order(&id, watch).await })
    };
    let order = asked.await.unwrap();
    assert_eq!(order["action"], "watch");
    assert_eq!(order["item_id"], json!(item));
    assert_eq!(order["playlist_id"], json!(list));
    assert_eq!(order["file_id"], Value::Null);
    // The TV never got that answer, so it is given the order again.
    let again = tv.listen("Living room", Value::Null, &Value::Null).await;
    assert_eq!(again, order);
    assert!(
        !ordered.is_finished(),
        "answered before the TV said it did it"
    );
    // It did it, and says what plays. That is what the phone hears.
    let holding = {
        let (tv, done) = (tv.clone(), order["id"].clone());
        tokio::spawn(async move { tv.listen("Living room", film(60_000, false), &done).await })
    };
    let (status, now) = ordered.await.unwrap();
    assert_eq!(status, 200, "{now}");
    assert_eq!(now["playing"]["title"], "The Long Quay");
    assert_eq!(now["name"], "Living room");
    // The place moves on by itself.
    sleep(ms(400)).await;
    let at = place(&phone.tvs().await[0]);
    assert!((60_400..61_400).contains(&at), "{at}");

    // Two orders at once are done one after the other, each phone hearing its own.
    let pause = {
        let (phone, id) = (phone.clone(), id.clone());
        tokio::spawn(async move { phone.order(&id, json!({"action": "pause"})).await })
    };
    let first = holding.await.unwrap();
    assert_eq!(first["action"], "pause");
    let seek = {
        let (web, id) = (web.clone(), id.clone());
        let to = json!({"action": "seek", "position_ms": 90_000});
        tokio::spawn(async move { web.order(&id, to).await })
    };
    sleep(ms(100)).await;
    let second = tv
        .listen("Living room", film(61_000, true), &first["id"])
        .await;
    assert_eq!(
        (&second["action"], &second["position_ms"]),
        (&json!("seek"), &json!(90_000))
    );
    let (_, paused) = pause.await.unwrap();
    assert_eq!(paused["playing"]["paused"], true);
    assert_eq!(place(&paused), 61_000);
    assert!(!seek.is_finished());
    // Paused, the place stands still.
    sleep(ms(300)).await;
    assert_eq!(place(&phone.tvs().await[0]), 61_000);
    // Near its end, it never runs past it.
    let nothing = tv
        .listen("Living room", film(99_800, false), &second["id"])
        .await;
    assert_eq!(nothing, Value::Null, "there was nothing left to do");
    assert_eq!(seek.await.unwrap().0, 200);
    assert_eq!(place(&phone.tvs().await[0]), 100_000);
    // Nor does it move while the TV still opens it.
    let mut opening = film(5_000, false);
    opening["loading"] = json!(true);
    tv.listen("Living room", opening, &Value::Null).await;
    assert_eq!(place(&phone.tvs().await[0]), 5_000);

    // The TV is given an order and never says it did it.
    let holding = {
        let tv = tv.clone();
        tokio::spawn(async move { tv.listen("Living room", Value::Null, &Value::Null).await })
    };
    sleep(ms(50)).await;
    let from = Instant::now();
    let (status, no) = phone.order(&id, json!({"action": "next"})).await;
    assert_eq!(status, 404, "{no}");
    assert!(from.elapsed() >= PATIENCE, "it gave up early");
    assert_eq!(holding.await.unwrap()["action"], "next");
    // By now it is too late: the TV waits for something else.
    let late = tv.listen("Living room", Value::Null, &Value::Null).await;
    assert_eq!(late, Value::Null);
    // The same when the phone went away meanwhile.
    let gone = phone
        .http
        .post(format!("{base}/api/v1/televisions/{id}/orders"))
        .header(phone.header.0, &phone.header.1)
        .json(&json!({"action": "watch", "item_id": item}))
        .timeout(ms(150))
        .send()
        .await;
    assert!(gone.is_err());
    sleep(ms(50)).await;
    let late = tv.listen("Living room", Value::Null, &Value::Null).await;
    assert_eq!(late, Value::Null, "a film nobody waits for");

    // It stops asking: seen for a moment more, then gone.
    assert_eq!(phone.tvs().await.len(), 1);
    sleep(GRACE + ms(100)).await;
    assert!(phone.tvs().await.is_empty());
    let from = Instant::now();
    let (status, _) = phone.order(&id, json!({"action": "pause"})).await;
    assert_eq!(status, 404);
    assert!(from.elapsed() < PATIENCE, "it waited for a TV that is off");

    // Somebody picks another profile on the TV. What was asked of the first
    // is not for the second.
    let holding = {
        let tv = tv.clone();
        tokio::spawn(async move { tv.listen("", film(1_000, true), &Value::Null).await })
    };
    phone.sees("TV").await; // It has no name of its own.
    let watch = {
        let (phone, id) = (phone.clone(), id.clone());
        let what = json!({"action": "watch", "item_id": item});
        tokio::spawn(async move { phone.order(&id, what).await })
    };
    assert_eq!(holding.await.unwrap()["action"], "watch");
    let to = format!("profiles/{}/select", kids["id"].as_str().unwrap());
    assert_eq!(tv.post(&to, json!({})).await.0, 200);
    let holding = {
        let tv = tv.clone();
        tokio::spawn(async move { tv.listen("TV", Value::Null, &Value::Null).await })
    };
    assert_eq!(kids_phone.sees("TV").await["playing"], Value::Null);
    assert!(phone.tvs().await.is_empty());
    assert_eq!(watch.await.unwrap().0, 404);
    assert_eq!(holding.await.unwrap(), Value::Null);

    // Not anybody, not a browser as the TV, and nothing it can't do.
    let stranger = web.app("nobody");
    let (status, _) = stranger.req(Method::GET, "televisions", Value::Null).await;
    assert_eq!(status, 401);
    let hello = json!({"name": "Laptop"});
    assert_eq!(web.post("televisions/listen", hello).await.0, 400);
    let (status, no) = kids_phone.order(&id, json!({"action": "dance"})).await;
    assert_eq!(
        (status, &no["error"]["code"]),
        (422, &json!("unprocessable"))
    );
}

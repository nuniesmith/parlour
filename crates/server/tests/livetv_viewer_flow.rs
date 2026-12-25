//! End-to-end test of LTV7 (the viewer's Live TV: the channel list, the
//! guide grid, a programme's detail and its cached icon, channel
//! up/down) against a real Postgres and a local stub that serves
//! programme icons. The playlist and the guide are uploaded through
//! LTV3's and LTV5's admin routes; every address in them is a fixture:
//! the stub's loopback address or an `.example.test` host.
//!
//! - access: a profile with no grant sees no channel, and every
//!   channel, programme and icon route is a 404 to it; with a grant it
//!   sees the library's channels but not a hidden one, which an admin
//!   sees, marked;
//! - the channel list in channel order (by number, then the unnumbered
//!   by name), with what is on now and next, a gap in the guide, and a
//!   channel with no guide;
//! - channel up/down wrapping round the library, over what the caller
//!   may see;
//! - the guide grid: the default stretch, a whole day, the range for the
//!   day picker, and the checks on `from`/`to`;
//! - a programme's detail; a programme only a hidden channel shows;
//! - icons: fetched on first sight into the artwork cache, shared by
//!   programmes with one icon, a dead host and a page that isn't an
//!   image each answered 404 and not asked again; the prune;
//! - no answer carries a guide's, a stream's or an icon's address.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database).
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test livetv_viewer_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Duration, DurationRound, Utc};
use reqwest::Method;
use serde_json::{json, Value};
use uuid::Uuid;

/// The fixture token every flow uses for a provider credential.
const TOKEN: &str = "fake-feed-token";
/// The fixture sign-in phrase.
const FIXTURE_PHRASE: &str = "admin-pass-123";

/// A 1×1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0x00, 0x02, 0x00,
    0x00, 0x05, 0x00, 0x01, 0xE9, 0xFA, 0xDC, 0xD8, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
    0xAE, 0x42, 0x60, 0x82,
];

#[derive(serde::Serialize)]
struct SignIn<'a> {
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

#[derive(serde::Serialize)]
struct Accept<'a> {
    token: &'a str,
    username: &'a str,
    #[serde(rename = "password")]
    phrase: &'a str,
}

// ------------------------------------------------------------ the stub

#[derive(Clone, Default)]
struct Stub {
    hits: Arc<Mutex<HashMap<String, usize>>>,
}

impl Stub {
    fn hits(&self, name: &str) -> usize {
        self.hits.lock().unwrap().get(name).copied().unwrap_or(0)
    }
}

async fn stub_icon(State(stub): State<Stub>, Path((_t, name)): Path<(String, String)>) -> Response {
    *stub.hits.lock().unwrap().entry(name.clone()).or_default() += 1;
    match name.as_str() {
        "show.png" => (
            StatusCode::OK,
            [("content-type", "image/png")],
            PNG.to_vec(),
        )
            .into_response(),
        "page.png" => (
            StatusCode::OK,
            [("content-type", "text/html")],
            b"<html>not an image</html>".to_vec(),
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

// --------------------------------------------------------------- client

#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    base: String,
    cookie: Option<String>,
}

impl Client {
    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        raw: Option<Vec<u8>>,
    ) -> (u16, String, Vec<u8>) {
        let mut b = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(c) = &self.cookie {
            b = b.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(body) = body {
            b = b.json(&body);
        }
        if let Some(raw) = raw {
            b = b.body(raw);
        }
        let resp = b.send().await.expect("request");
        let status = resp.status().as_u16();
        let ct = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        (status, ct, resp.bytes().await.unwrap().to_vec())
    }

    async fn req(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let (status, _, bytes) = self.send(method, path, body, None).await;
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn ok(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (status, value) = self.req(method, path, body).await;
        assert!((200..300).contains(&status), "{path}: {status} {value}");
        value
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        self.req(Method::GET, path, None).await
    }
}

async fn login(http: &reqwest::Client, base: &str, user: &str) -> (Client, Value) {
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
        .and_then(|s| s.split(';').next())
        .and_then(|kv| kv.split_once('='))
        .map(|(_, v)| v.to_string())
        .expect("session cookie");
    let me: Value = res.json().await.unwrap();
    let client = Client {
        http: http.clone(),
        base: base.to_string(),
        cookie: Some(cookie),
    };
    let profile = me["profiles"][0]["id"].as_str().unwrap().to_string();
    let (s, v) = client
        .req(
            Method::POST,
            &format!("/api/v1/profiles/{profile}/select"),
            Some(json!({})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    (client, me)
}

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("an id").to_string()
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect()
}

fn by_name<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {list}"))
}

fn xmltv_time(t: DateTime<Utc>) -> String {
    t.format("%Y%m%d%H%M%S +0000").to_string()
}

fn programme(
    channel: &str,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    title: &str,
    icon: Option<&str>,
) -> String {
    let icon = icon
        .map(|src| format!("<icon src=\"{src}\"/>"))
        .unwrap_or_default();
    format!(
        "<programme start=\"{}\" stop=\"{}\" channel=\"{channel}\"><title>{title}</title>\
         <sub-title>Part of {title}</sub-title><desc>About {title}.</desc>\
         <category>News</category><episode-num system=\"onscreen\">E1</episode-num>{icon}</programme>\n",
        xmltv_time(start),
        xmltv_time(end),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn livetv_viewer_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let lab = std::env::temp_dir().join(format!("parlour-ltv7-{}", Uuid::new_v4().simple()));
    let art = lab.join("artwork");
    std::fs::create_dir_all(&art).unwrap();

    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        FIXTURE_PHRASE.to_string(),
    );
    let cfg = parlour_server::config::Config::from_vars(&vars).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.metadata.artwork_dir = art.clone();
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

    let stub = Stub::default();
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_host = stub_listener.local_addr().unwrap().to_string();
    {
        let app = Router::new()
            .route("/icons/{token}/{name}", get(stub_icon))
            .with_state(stub.clone());
        tokio::spawn(async move {
            axum::serve(stub_listener, app).await.unwrap();
        });
    }

    let http = reqwest::Client::new();
    let (admin, _) = login(&http, &base, "jordan").await;
    let (s, invite) = admin
        .req(Method::POST, "/api/v1/admin/invites", Some(json!({})))
        .await;
    assert_eq!(s, 201, "{invite}");
    let resp = http
        .post(format!("{base}/api/v1/invites/accept"))
        .json(&Accept {
            token: invite["token"].as_str().unwrap(),
            username: "sam",
            phrase: FIXTURE_PHRASE,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 201);
    let (sam, sam_me) = login(&http, &base, "sam").await;
    let sam_profile = sam_me["profiles"][0]["id"].as_str().unwrap().to_string();

    // ------------------------------------------------ the library
    let lib = admin
        .ok(
            Method::POST,
            "/api/v1/admin/libraries",
            Some(json!({"name": "Live TV", "kind": "livetv", "paths": []})),
        )
        .await;
    let library = id_of(&lib);
    let source = admin
        .ok(
            Method::POST,
            &format!("/api/v1/admin/livetv/libraries/{library}/sources"),
            Some(json!({"name": "Harbour IPTV", "selection_mode": "all",
                        "address": format!("http://playlist.example.test/get.m3u?token={TOKEN}")})),
        )
        .await;
    let entry = |attrs: &str, name: &str, path: &str| {
        format!("#EXTINF:-1 {attrs},{name}\nhttp://streams.example.test/{TOKEN}/{path}\n")
    };
    let playlist = format!(
        "#EXTM3U\n{}{}{}{}{}",
        entry(
            r#"tvg-id="news.example" tvg-chno="101""#,
            "Harbour News",
            "news.ts"
        ),
        entry(
            r#"tvg-id="sports.example" tvg-chno="102""#,
            "Lighthouse Sports",
            "sports.ts"
        ),
        entry(r#"tvg-chno="7""#, "Seven", "seven.ts"),
        entry(
            r#"tvg-id="spare.example" tvg-chno="900""#,
            "Spare",
            "spare.ts"
        ),
        entry("", "Quiet Channel", "quiet.ts"),
    );
    let (s, _, body) = admin
        .send(
            Method::POST,
            &format!("/api/v1/admin/livetv/sources/{}/playlist", id_of(&source)),
            None,
            Some(playlist.into_bytes()),
        )
        .await;
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&body));

    // The guide: News half-hourly with icons, Sports with a gap around
    // now, Seven matched by name, Spare's own guide channel.
    let now = Utc::now();
    let hour = now.duration_trunc(Duration::hours(1)).unwrap();
    let icon = |name: &str| format!("http://{stub_host}/icons/{TOKEN}/{name}");
    let dead = format!("http://img.example.test/{TOKEN}/dead.png");
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tv>\n\
         <channel id=\"news.example\"><display-name>Harbour News</display-name></channel>\n\
         <channel id=\"sports.example\"><display-name>Lighthouse Sports</display-name></channel>\n\
         <channel id=\"seven.example\"><display-name>Seven HD</display-name></channel>\n\
         <channel id=\"spare.example\"><display-name>Spare</display-name></channel>\n",
    );
    let first = hour - Duration::hours(2);
    for i in 0..60i64 {
        let start = first + Duration::minutes(30 * i);
        let icon = match i % 4 {
            0 => Some(icon("show.png")),
            1 => Some(dead.clone()),
            2 => Some(icon("page.png")),
            _ => None,
        };
        xml.push_str(&programme(
            "news.example",
            start,
            start + Duration::minutes(30),
            &format!("News {i}"),
            icon.as_deref(),
        ));
    }
    let minute = now.duration_trunc(Duration::minutes(1)).unwrap();
    xml.push_str(&programme(
        "sports.example",
        minute - Duration::hours(3),
        minute - Duration::minutes(10),
        "Sports Earlier",
        None,
    ));
    xml.push_str(&programme(
        "sports.example",
        minute + Duration::minutes(20),
        minute + Duration::minutes(80),
        "Sports Later",
        None,
    ));
    for i in 0..30i64 {
        let start = hour - Duration::hours(1) + Duration::hours(i);
        xml.push_str(&programme(
            "seven.example",
            start,
            start + Duration::hours(1),
            &format!("Seven {i}"),
            None,
        ));
    }
    xml.push_str(&programme(
        "spare.example",
        hour - Duration::hours(1),
        hour + Duration::hours(5),
        "Spare Show",
        Some(&icon("show.png")),
    ));
    xml.push_str("</tv>\n");
    let guide_source = admin
        .ok(
            Method::POST,
            &format!("/api/v1/admin/livetv/libraries/{library}/guide-sources"),
            Some(json!({"name": "Harbour Guide",
                        "address": format!("http://guide.example.test/xmltv.xml?token={TOKEN}")})),
        )
        .await;
    let (s, _, body) = admin
        .send(
            Method::POST,
            &format!(
                "/api/v1/admin/livetv/guide-sources/{}/guide",
                id_of(&guide_source)
            ),
            None,
            Some(xml.into_bytes()),
        )
        .await;
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&body));
    let admin_channels = admin
        .ok(
            Method::GET,
            &format!("/api/v1/admin/livetv/libraries/{library}/channels"),
            None,
        )
        .await;
    let ch = |name: &str| id_of(by_name(&admin_channels, name));
    let (news, sports, seven, spare, quiet) = (
        ch("Harbour News"),
        ch("Lighthouse Sports"),
        ch("Seven"),
        ch("Spare"),
        ch("Quiet Channel"),
    );
    admin
        .ok(
            Method::PATCH,
            &format!("/api/v1/admin/livetv/channels/{spare}"),
            Some(json!({"hidden": true})),
        )
        .await;
    let mut seen: Vec<String> = Vec::new();

    // ------------------------------------------------ 1. no grant, nothing
    let list = sam.ok(Method::GET, "/api/v1/livetv/channels", None).await;
    assert_eq!(list, json!([]), "no grant, no channels");
    let on = sam.ok(Method::GET, "/api/v1/livetv/on-now", None).await;
    assert_eq!(on, json!([]), "nor on Home");
    let grid = sam
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/guide?library={library}"),
            None,
        )
        .await;
    assert_eq!(grid["channels"], json!([]));
    let (s, _) = sam.get(&format!("/api/v1/livetv/channels/{news}")).await;
    assert_eq!(s, 404);
    let any_programme: (Uuid,) =
        sqlx::query_as("SELECT p.id FROM livetv_programmes p WHERE p.title = 'News 4'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (s, _) = sam
        .get(&format!("/api/v1/livetv/programmes/{}", any_programme.0))
        .await;
    assert_eq!(s, 404);
    let (s, _, _) = sam
        .send(
            Method::GET,
            &format!("/api/v1/livetv/programmes/{}/icon", any_programme.0),
            None,
            None,
        )
        .await;
    assert_eq!(s, 404);
    assert_eq!(stub.hits("show.png"), 0, "nothing fetched for a 404");
    let anon = Client {
        http: http.clone(),
        base: base.clone(),
        cookie: None,
    };
    let (s, _) = anon.get("/api/v1/livetv/channels").await;
    assert_eq!(s, 401);
    let (s, _) = admin
        .req(
            Method::POST,
            &format!("/api/v1/admin/libraries/{library}/access"),
            Some(json!({"profile_id": sam_profile})),
        )
        .await;
    assert_eq!(s, 204);

    // ------------------------------------------------ 2. the channel list
    let list = sam.ok(Method::GET, "/api/v1/livetv/channels", None).await;
    seen.push(list.to_string());
    assert_eq!(
        names(&list),
        [
            "Seven",
            "Harbour News",
            "Lighthouse Sports",
            "Quiet Channel"
        ],
        "by number, the unnumbered last; the hidden one left out"
    );
    // D164: Home's row has only the channels with something on.
    let on = sam.ok(Method::GET, "/api/v1/livetv/on-now", None).await;
    assert_eq!(names(&on), ["Seven", "Harbour News"], "{on}");
    assert!(on[0]["now"]["title"].is_string(), "{on}");
    let home = sam.ok(Method::GET, "/api/v1/home", None).await;
    assert_eq!(home["libraries"][0]["item_count"], 4, "{home}");
    let on = admin.ok(Method::GET, "/api/v1/livetv/on-now", None).await;
    assert_eq!(on, json!([]), "an admin's Home too needs the grant");
    let same = sam
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/channels?library={library}"),
            None,
        )
        .await;
    assert_eq!(names(&same), names(&list));
    let (s, _) = sam
        .get(&format!(
            "/api/v1/livetv/channels?library={}",
            Uuid::new_v4()
        ))
        .await;
    assert_eq!(s, 200, "an unknown library lists nothing");
    let n = by_name(&list, "Harbour News");
    assert_eq!(n["number"], "101");
    assert_eq!(n["library_id"], library.as_str());
    assert_eq!(n["has_guide"], true);
    assert_eq!(n["hidden"], false);
    let on_now = n["now"]["title"].as_str().unwrap().to_string();
    let k: i64 = on_now.strip_prefix("News ").unwrap().parse().unwrap();
    let starts = first + Duration::minutes(30 * k);
    assert!(starts <= Utc::now() && Utc::now() < starts + Duration::minutes(31));
    assert_eq!(n["next"]["title"], format!("News {}", k + 1));
    assert_eq!(n["now"]["subtitle"], format!("Part of News {k}"));
    assert_eq!(n["now"]["episode"], "E1");
    assert_eq!(n["now"]["categories"], json!(["News"]));
    assert!(
        n["now"].get("description").is_none(),
        "the list has no descriptions"
    );
    assert!(n["now"].get("has_icon").is_none());
    let s_ = by_name(&list, "Lighthouse Sports");
    assert!(s_["now"].is_null(), "a gap: nothing on now");
    assert_eq!(s_["next"]["title"], "Sports Later");
    assert_eq!(
        by_name(&list, "Seven")["has_guide"],
        true,
        "matched by name"
    );
    let q = by_name(&list, "Quiet Channel");
    assert_eq!(q["has_guide"], false);
    assert!(q["now"].is_null() && q["next"].is_null());
    // An admin sees the hidden channel, marked, in its place.
    let admin_list = admin
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/channels?library={library}"),
            None,
        )
        .await;
    assert_eq!(
        names(&admin_list),
        [
            "Seven",
            "Harbour News",
            "Lighthouse Sports",
            "Spare",
            "Quiet Channel"
        ]
    );
    assert_eq!(by_name(&admin_list, "Spare")["hidden"], true);

    // ------------------------------------------------ 3. channel up/down
    let detail = sam
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/channels/{news}"),
            None,
        )
        .await;
    seen.push(detail.to_string());
    assert_eq!(detail["name"], "Harbour News");
    assert_eq!(detail["now"]["title"], on_now);
    assert_eq!(detail["up"]["id"], sports.as_str());
    assert_eq!(detail["up"]["number"], "102");
    assert_eq!(detail["down"]["id"], seven.as_str());
    let last = sam
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/channels/{quiet}"),
            None,
        )
        .await;
    assert_eq!(
        last["up"]["id"],
        seven.as_str(),
        "up from the last wraps round"
    );
    assert_eq!(
        last["down"]["id"],
        sports.as_str(),
        "the hidden one is skipped"
    );
    let first_ch = sam
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/channels/{seven}"),
            None,
        )
        .await;
    assert_eq!(
        first_ch["down"]["id"],
        quiet.as_str(),
        "down from the first wraps"
    );
    let admin_sports = admin
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/channels/{sports}"),
            None,
        )
        .await;
    assert_eq!(
        admin_sports["up"]["id"],
        spare.as_str(),
        "an admin's order has it"
    );
    let (s, _) = sam.get(&format!("/api/v1/livetv/channels/{spare}")).await;
    assert_eq!(s, 404, "hidden from viewers");
    let (s, _) = sam.get("/api/v1/livetv/channels/not-a-uuid").await;
    assert_eq!(s, 404);
    // LTV9 discrepancy 3 (review/fix loop): playback-info and the HLS
    // answer a malformed id as every other Live TV route does — a JSON
    // 404, not the framework's plain-text 400.
    for path in [
        "/api/v1/livetv/channels/not-a-uuid/playback-info?client=web",
        "/api/v1/livetv/channels/not-a-uuid/hls/index.m3u8",
    ] {
        let (s, v) = sam.get(path).await;
        assert_eq!(s, 404, "{path}: {v}");
        assert_eq!(v["error"]["code"], "not_found", "{path}: {v}");
        assert_eq!(v["error"]["message"], "no such channel", "{path}: {v}");
    }

    // ------------------------------------------------ 4. the guide grid
    let grid = sam
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/guide?library={library}"),
            None,
        )
        .await;
    seen.push(grid.to_string());
    let from: DateTime<Utc> = grid["from"].as_str().unwrap().parse().unwrap();
    let to: DateTime<Utc> = grid["to"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        from,
        Utc::now().duration_trunc(Duration::minutes(30)).unwrap()
    );
    assert_eq!(to - from, Duration::hours(3));
    assert_eq!(
        names(&grid["channels"]),
        [
            "Seven",
            "Harbour News",
            "Lighthouse Sports",
            "Quiet Channel"
        ]
    );
    let news_row = by_name(&grid["channels"], "Harbour News");
    assert_eq!(
        news_row["programmes"].as_array().unwrap().len(),
        6,
        "3 hours of half hours"
    );
    assert_eq!(news_row["now"]["title"], on_now, "rows carry now/next too");
    let seven_now = by_name(&grid["channels"], "Seven")["programmes"]
        .as_array()
        .unwrap()
        .len();
    assert!(
        (3..=4).contains(&seven_now),
        "hourly over three hours from the half hour"
    );
    assert_eq!(
        by_name(&grid["channels"], "Quiet Channel")["programmes"],
        json!([])
    );
    let first_start: DateTime<Utc> = grid["first_start"].as_str().unwrap().parse().unwrap();
    let last_end: DateTime<Utc> = grid["last_end"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        first_start,
        minute - Duration::hours(3),
        "the earliest kept start"
    );
    assert_eq!(last_end, hour + Duration::hours(29), "Seven's last end");
    // A whole day.
    let day_from = hour + Duration::hours(1);
    let day = sam
        .ok(
            Method::GET,
            &format!(
                "/api/v1/livetv/guide?library={library}&from={}&to={}",
                day_from.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                (day_from + Duration::hours(24)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            ),
            None,
        )
        .await;
    assert_eq!(
        by_name(&day["channels"], "Harbour News")["programmes"]
            .as_array()
            .unwrap()
            .len(),
        48
    );
    let seven_day = by_name(&day["channels"], "Seven")["programmes"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(seven_day.len(), 24);
    assert_eq!(seven_day[0]["title"], "Seven 2");
    // An offset other than Z is read as the time it names.
    let offset = (day_from + Duration::hours(2))
        .with_timezone(&chrono::FixedOffset::east_opt(-5 * 3600).unwrap())
        .to_rfc3339();
    let shifted = sam
        .ok(
            Method::GET,
            &format!(
                "/api/v1/livetv/guide?library={library}&from={}",
                urlencode(&offset)
            ),
            None,
        )
        .await;
    let shifted_from: DateTime<Utc> = shifted["from"].as_str().unwrap().parse().unwrap();
    assert_eq!(shifted_from, day_from + Duration::hours(2));
    for bad in [
        format!("from={}&to={}", urlencode(&offset), urlencode(&offset)),
        "from=yesterday".to_string(),
        format!(
            "from={}&to={}",
            day_from.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            (day_from + Duration::hours(37)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        ),
    ] {
        let (s, v) = sam.get(&format!("/api/v1/livetv/guide?{bad}")).await;
        assert_eq!(s, 400, "{bad}: {v}");
    }
    // Without a library: every Live TV library the profile may see.
    let all = sam.ok(Method::GET, "/api/v1/livetv/guide", None).await;
    assert_eq!(all["channels"].as_array().unwrap().len(), 4);

    // ------------------------------------------------ 5. a programme
    let now_id = news_row["now"]["id"].as_str().unwrap().to_string();
    let p = sam
        .ok(
            Method::GET,
            &format!("/api/v1/livetv/programmes/{now_id}"),
            None,
        )
        .await;
    seen.push(p.to_string());
    assert_eq!(p["title"], on_now);
    assert_eq!(p["description"], format!("About {on_now}."));
    assert_eq!(p["subtitle"], format!("Part of {on_now}"));
    let spare_show: (Uuid,) =
        sqlx::query_as("SELECT id FROM livetv_programmes WHERE title = 'Spare Show'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (s, _) = sam
        .get(&format!("/api/v1/livetv/programmes/{}", spare_show.0))
        .await;
    assert_eq!(s, 404, "only a hidden channel shows it");
    let (s, _) = admin
        .get(&format!("/api/v1/livetv/programmes/{}", spare_show.0))
        .await;
    assert_eq!(s, 200);

    // ------------------------------------------------ 6. icons
    let icon_of = |title: &str| {
        let pool = pool.clone();
        let title = title.to_string();
        async move {
            let (id,): (Uuid,) =
                sqlx::query_as("SELECT id FROM livetv_programmes WHERE title = $1")
                    .bind(&title)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            format!("/api/v1/livetv/programmes/{id}/icon")
        }
    };
    // News 4, 8: show.png; 5: the dead host; 6: a page; 7: none.
    let grid_icon = by_name(&day["channels"], "Harbour News")["programmes"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|p| p["icon_url"].as_str().map(str::to_string))
        .expect("an icon route in the grid");
    assert!(grid_icon.starts_with("/api/v1/livetv/programmes/") && grid_icon.ends_with("/icon"));
    let (s, ct, bytes) = sam
        .send(Method::GET, &icon_of("News 4").await, None, None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(ct, "image/png");
    assert_eq!(bytes, PNG);
    assert_eq!(stub.hits("show.png"), 1, "fetched on first sight");
    let (s, _, bytes) = sam
        .send(Method::GET, &icon_of("News 8").await, None, None)
        .await;
    assert_eq!((s, bytes.as_slice()), (200, PNG));
    let (s, _, _) = sam
        .send(Method::GET, &icon_of("News 4").await, None, None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(stub.hits("show.png"), 1, "one copy, shared and kept");
    let icons = art.join("livetv").join("icons");
    let key = parlour_catalog::livetv_channels::logo_key(&icon("show.png"));
    assert!(icons.join(format!("{key}.png")).is_file());
    for title in ["News 5", "News 6"] {
        for _ in 0..2 {
            let (s, _, body) = sam
                .send(Method::GET, &icon_of(title).await, None, None)
                .await;
            assert_eq!(s, 404, "{title}");
            seen.push(String::from_utf8_lossy(&body).to_string());
        }
    }
    assert_eq!(
        stub.hits("page.png"),
        1,
        "a failure isn't asked again at once"
    );
    let dead_key = parlour_catalog::livetv_channels::logo_key(&dead);
    assert!(icons.join(format!("{dead_key}.miss")).is_file());
    let (s, _, _) = sam
        .send(Method::GET, &icon_of("News 7").await, None, None)
        .await;
    assert_eq!(s, 404, "no icon named");
    let (s, _, _) = sam
        .send(
            Method::GET,
            &format!("/api/v1/livetv/programmes/{}/icon", spare_show.0),
            None,
            None,
        )
        .await;
    assert_eq!(s, 404, "a hidden channel's icon isn't a viewer's");

    // The prune: copies no programme names go; young misses stay, old
    // ones go.
    let report = parlour_server::livetv_viewer::prune_icons(&pool, &art)
        .await
        .unwrap();
    assert_eq!(report, parlour_server::livetv_viewer::IconPrune::default());
    sqlx::query("UPDATE livetv_programmes SET icon_url = NULL WHERE icon_url LIKE '%show.png'")
        .execute(&pool)
        .await
        .unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7 * 3600);
    std::fs::File::options()
        .write(true)
        .open(icons.join(format!("{dead_key}.miss")))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let report = parlour_server::livetv_viewer::prune_icons(&pool, &art)
        .await
        .unwrap();
    assert_eq!(report.removed, 1);
    assert_eq!(report.misses_cleared, 1);
    assert!(!icons.join(format!("{key}.png")).exists());
    assert!(!icons.join(format!("{dead_key}.miss")).exists());

    // ------------------------------------------------ 7. no addresses
    for text in &seen {
        for needle in [TOKEN, "example.test", stub_host.as_str(), "icons/"] {
            assert!(!text.contains(needle), "{needle} in {text}");
        }
    }
    let _ = std::fs::remove_dir_all(&lab);
}

/// Percent-encode a query value (RFC 3339 times carry `+` and `:`).
fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

//! R21-10: the MCP write tools against a real server, Postgres and
//! FFmpeg fixtures, driven through the JSON-RPC session as a client
//! would drive it.
//!
//! - `scan_library` asks first; a decline queues nothing. Accepted, it
//!   follows the job to `succeeded`. When the scan is held up, the wait
//!   runs out and it reports the job still running; `job_status` then
//!   follows that job to completion.
//! - `playback_trial` asks first; a decline writes nothing. Accepted, it
//!   plans, reads the stream, starts, reports progress and stops, saving
//!   the position. Cancelled mid-play, it still reports `stopped`, so no
//!   session is left in Now Playing.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL and ffmpeg.

use std::net::SocketAddr;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use parlour_mcp::{Context, Server, Session, Trials};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use uuid::Uuid;

/// A 4-second H.264/AAC film. FFmpeg is started as T1's runner starts it:
/// stdin closed, killed when dropped, and bounded in time.
async fn make_mp4(dir: &Path, name: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let mut child = tokio::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=teal:s=320x240:d=4",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=4"])
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(dir.join(name))
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("ffmpeg available");
    let status = tokio::time::timeout(Duration::from_secs(60), child.wait())
        .await
        .expect("ffmpeg finished in time")
        .unwrap();
    assert!(status.success());
}

/// One MCP client conversation with a session.
struct Client {
    to: mpsc::UnboundedSender<Value>,
    from: mpsc::UnboundedReceiver<Value>,
    done: tokio::task::JoinHandle<()>,
    next: u64,
}

impl Client {
    async fn start(server: Server) -> Self {
        let (out, from) = mpsc::unbounded_channel();
        let (to, incoming) = mpsc::unbounded_channel();
        let done = tokio::spawn(Session::new(server, out).run(incoming));
        let mut c = Self {
            to,
            from,
            done,
            next: 0,
        };
        c.send(
            "initialize",
            json!({"protocolVersion": "2025-11-25",
            "capabilities": {"elicitation": {}}, "clientInfo": {"name": "flow", "version": "0"}}),
        );
        assert!(c.recv().await["result"]["protocolVersion"].is_string());
        c
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        self.to
            .send(json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}))
            .unwrap();
        self.next
    }

    async fn recv(&mut self) -> Value {
        tokio::time::timeout(Duration::from_secs(60), self.from.recv())
            .await
            .expect("a message in time")
            .expect("session still open")
    }

    /// Call a write tool and answer its confirmation. Returns the
    /// request ID and the confirmation's message.
    async fn ask(&mut self, name: &str, args: Value, confirm: bool) -> (u64, String) {
        let id = self.send("tools/call", json!({"name": name, "arguments": args}));
        let ask = self.recv().await;
        assert_eq!(ask["method"], "elicitation/create", "{ask}");
        let answer = if confirm {
            json!({"action": "accept", "content": {"confirm": true}})
        } else {
            json!({"action": "decline"})
        };
        self.to
            .send(json!({"jsonrpc": "2.0", "id": ask["id"], "result": answer}))
            .unwrap();
        (id, ask["params"]["message"].as_str().unwrap().to_owned())
    }

    async fn reply(&mut self, id: u64) -> Value {
        let reply = self.recv().await;
        assert_eq!(reply["id"], id, "{reply}");
        reply["result"].clone()
    }

    async fn close(self) {
        drop(self.to);
        self.done.await.unwrap();
    }
}

async fn count(pool: &sqlx::PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn mcp_writes_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let mut vars = std::collections::HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.clone());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    let config = parlour_server::config::Config::from_vars(&vars).expect("config");
    let pool = parlour_db::connect(&url).await.unwrap();
    parlour_db::migrate(&pool).await.unwrap();
    parlour_server::auth::bootstrap_admin(&pool, &config)
        .await
        .unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let fixtures = std::env::temp_dir().join(format!("parlour-mcp-writes-{}", addr.port()));
    let _ = std::fs::remove_dir_all(&fixtures);
    let films = fixtures.join("films");
    make_mp4(
        &films.join("Harbour Lights (2020)"),
        "Harbour Lights (2020).mp4",
    )
    .await;
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    std::sync::Arc::get_mut(&mut state.playback)
        .unwrap()
        .configure(fixtures.join("cache"), None);
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let base = format!("http://{addr}");
    let http = reqwest::Client::new();

    // ------------------------------------------------ fixtures
    let res = http
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": "jordan", "password": "admin-pass-123"}))
        .send()
        .await
        .unwrap();
    let cookie = res.headers()["set-cookie"].to_str().unwrap();
    let cookie = cookie
        .split(';')
        .next()
        .unwrap()
        .split_once('=')
        .unwrap()
        .1
        .to_owned();
    let admin_call = |method: reqwest::Method, path: String, body: Value| {
        let req = http
            .request(method, format!("{base}/api/v1/{path}"))
            .header("Cookie", format!("parlour_session={cookie}"))
            .json(&body);
        async move {
            let res = req.send().await.unwrap();
            (
                res.status().as_u16(),
                res.json::<Value>().await.unwrap_or(Value::Null),
            )
        }
    };
    let (s, tester) = admin_call(
        reqwest::Method::POST,
        "profiles".into(),
        json!({"name": "MCP tester"}),
    )
    .await;
    assert_eq!(s, 201, "{tester}");
    let tester: Uuid = tester["id"].as_str().unwrap().parse().unwrap();
    let (s, lib) = admin_call(
        reqwest::Method::POST,
        "admin/libraries".into(),
        json!({"name": "Test films", "kind": "movies", "paths": [films]}),
    )
    .await;
    assert_eq!(s, 201, "{lib}");
    let library: Uuid = lib["id"].as_str().unwrap().parse().unwrap();
    let (s, _) = admin_call(
        reqwest::Method::POST,
        format!("admin/libraries/{library}/access"),
        json!({"profile_id": tester}),
    )
    .await;
    assert_eq!(s, 204);
    let (s, made) = admin_call(
        reqwest::Method::POST,
        "auth/devices".into(),
        json!({"label": "MCP", "profile_id": tester, "password": "admin-pass-123"}),
    )
    .await;
    assert_eq!(s, 201, "{made}");
    let token = made["token"].as_str().unwrap().to_owned();
    let admin_call = &admin_call;
    let now_playing = move || async move {
        let (s, sessions) =
            admin_call(reqwest::Method::GET, "admin/sessions".into(), json!(null)).await;
        assert_eq!(s, 200);
        sessions.as_array().unwrap().len()
    };

    // ------------------------------------------------ scan_library
    let admin = Server::new(Context::Admin, &base, &cookie)
        .unwrap()
        .with_trials(Trials {
            libraries: vec![(library, "Test films".into())],
            ..Trials::default()
        });
    let mut c = Client::start(admin).await;
    let (id, message) = c
        .ask(
            "scan_library",
            json!({"id": library, "wait_seconds": 60}),
            false,
        )
        .await;
    for part in [base.as_str(), "\"Test films\"", "60 seconds", "scan job"] {
        assert!(message.contains(part), "{part:?} missing from {message:?}");
    }
    assert_eq!(c.reply(id).await["isError"], true);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM jobs").await,
        0,
        "a decline queues nothing"
    );

    let (id, _) = c
        .ask(
            "scan_library",
            json!({"id": library, "wait_seconds": 60}),
            true,
        )
        .await;
    let scanned = c.reply(id).await;
    let scanned = &scanned["structuredContent"];
    assert_eq!(scanned["status"], "succeeded", "{scanned}");
    assert_eq!(scanned["finished"], true);
    let movie: Uuid = sqlx::query_scalar("SELECT id FROM media_items WHERE kind = 'movie'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // Timeout: hold the catalogue so a second scan cannot write its new
    // film, and let a 5-second wait run out.
    make_mp4(&films.join("Tide Tables (2021)"), "Tide Tables (2021).mp4").await;
    let mut hold = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE media_items IN EXCLUSIVE MODE")
        .execute(&mut *hold)
        .await
        .unwrap();
    let (id, _) = c
        .ask(
            "scan_library",
            json!({"id": library, "wait_seconds": 5}),
            true,
        )
        .await;
    let waited = c.reply(id).await;
    let waited = &waited["structuredContent"];
    assert_eq!(waited["finished"], false, "{waited}");
    assert_eq!(waited["status"], "running");
    hold.rollback().await.unwrap();
    let job = waited["job_id"].clone();
    let mut status = Value::Null;
    for _ in 0..60 {
        let id = c.send(
            "tools/call",
            json!({"name": "job_status", "arguments": {"id": job}}),
        );
        status = c.reply(id).await["structuredContent"]["status"].clone();
        if status == "succeeded" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(
        status, "succeeded",
        "job_status follows the scan to completion"
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM media_items WHERE kind = 'movie'"
        )
        .await,
        2
    );
    c.close().await;

    // ------------------------------------------------ playback_trial
    let profile = || {
        Server::new(Context::Profile, &base, &token)
            .unwrap()
            .with_trials(Trials {
                profile: Some("MCP tester".into()),
                items: vec![(movie, "Harbour Lights".into())],
                libraries: vec![],
            })
    };
    let history = "SELECT count(*) FROM user_data WHERE position_ms > 0 OR played";
    let mut c = Client::start(profile()).await;
    let (id, message) = c
        .ask("playback_trial", json!({"id": movie, "seconds": 2}), false)
        .await;
    for part in [
        base.as_str(),
        "\"MCP tester\"",
        "\"Harbour Lights\"",
        "2 seconds",
        "watch history",
    ] {
        assert!(message.contains(part), "{part:?} missing from {message:?}");
    }
    assert_eq!(c.reply(id).await["isError"], true);
    assert_eq!(count(&pool, history).await, 0, "a decline writes nothing");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM activity WHERE kind LIKE 'playback.%'"
        )
        .await,
        0
    );

    let (id, _) = c
        .ask("playback_trial", json!({"id": movie, "seconds": 2}), true)
        .await;
    let played = c.reply(id).await;
    let played = &played["structuredContent"];
    assert_eq!(played["outcome"], "completed", "{played}");
    assert!(played["stream_bytes"].as_u64().unwrap() > 0);
    assert!(played["position_ms"].as_i64().unwrap() >= 2000);
    assert!(!played.to_string().contains(&token));
    assert_eq!(now_playing().await, 0, "the trial ended its session");
    assert_eq!(count(&pool, history).await, 1, "the position was saved");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM activity WHERE kind IN ('playback.start', 'playback.stop')"
        )
        .await,
        2
    );

    // Cancellation mid-play: no reply, but `stopped` is still sent.
    let (id, _) = c
        .ask("playback_trial", json!({"id": movie, "seconds": 120}), true)
        .await;
    let mut seen = 0;
    for _ in 0..100 {
        seen = now_playing().await;
        if seen == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(seen, 1, "the trial is visible in Now Playing");
    c.to.send(
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id}}),
    )
    .unwrap();
    let Client {
        to, mut from, done, ..
    } = c;
    drop(to);
    tokio::time::timeout(Duration::from_secs(30), done)
        .await
        .unwrap()
        .unwrap();
    assert!(
        from.recv().await.is_none(),
        "a cancelled call gets no reply"
    );
    assert_eq!(now_playing().await, 0, "cancelling still ended the session");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM activity WHERE kind = 'playback.stop'"
        )
        .await,
        2
    );

    let _ = std::fs::remove_dir_all(&fixtures);
}

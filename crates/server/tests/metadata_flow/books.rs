use super::{request_scan, Client};
use axum::{
    extract::Query,
    routing::{get, post},
    Json, Router,
};
use reqwest::Method;
use serde_json::json;
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

const GET: Method = Method::GET;
const POST: Method = Method::POST;
const PUT: Method = Method::PUT;

async fn provider(root: &Path, retry: Arc<AtomicBool>) -> String {
    let audio = root.join("audiobooks");
    let ebooks = root.join("ebooks");
    let app = Router::new()
        .route("/api/v1/system/status", get(async || Json(json!({"appName":"Prowlarr","version":"1"}))))
        .route("/api/v1/search", get(async |Query(q): Query<HashMap<String,String>>| {
            let category = q["categories"].parse::<i32>().unwrap();
            let hash = if category == 3030 {"a"} else {"b"};
            Json(json!([{"title":q["query"],"infoHash":hash.repeat(40),"protocol":"torrent","categories":[{"id":category}]}]))
        }))
        .route("/api/v2/auth/login", post(async || [("set-cookie","SID=fixture")]))
        .route("/api/v2/app/version", get(async || "v5.0"))
        .route("/api/v2/torrents/add", post(async || "Ok."))
        .route("/api/v2/torrents/info", get(move || {
            let destination = if retry.load(Ordering::SeqCst) { &audio } else { &ebooks };
            let rows = json!([
                {"hash":"a".repeat(40),"progress":1.0,"save_path":destination},
                {"hash":"b".repeat(40),"progress":1.0,"save_path":ebooks}
            ]);
            async move { Json(rows) }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

async fn wait_status(client: &Client, cookie: &str, kind: &str, expected: &str) {
    // The real request worker checks qBittorrent once per minute.
    tokio::time::timeout(Duration::from_secs(75), async {
        loop {
            let (code, rows) = client
                .req(GET, "/api/v1/requests", Some(cookie), None)
                .await;
            assert_eq!(code, 200);
            let row = rows
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["book_kind"] == kind)
                .unwrap();
            if row["status"] == expected {
                break;
            }
            assert_eq!(row["status"], "processing");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("book status did not change");
}

pub(super) async fn check(
    client: &Client,
    cookie: &str,
    pool: &parlour_db::PgPool,
    root: &Path,
    settings: &parlour_server::metadata::MetadataSettings,
) {
    let retry = Arc::new(AtomicBool::new(false));
    let endpoint = provider(root, retry.clone()).await;
    let auth = Some(cookie);
    for service in ["prowlarr", "qbittorrent"] {
        let input = json!({"endpoint":endpoint,"username":"tester","secret":uuid::Uuid::new_v4()});
        let (code, body) = client
            .req(
                PUT,
                &format!("/api/v1/admin/integrations/{service}"),
                auth,
                Some(input),
            )
            .await;
        assert_eq!(code, 204, "{body}");
    }
    sqlx::query("UPDATE request_limits SET movies=2")
        .execute(pool)
        .await
        .unwrap();
    let mut approvals = Vec::new();
    for (kind, title) in [("audiobooks", "Odyssey"), ("ebooks", "Iliad")] {
        let dir = root.join(kind);
        std::fs::create_dir_all(&dir).unwrap();
        sqlx::query("WITH lib AS (INSERT INTO libraries(name,kind) VALUES($1,$1) RETURNING id),
            access AS (INSERT INTO library_access(profile_id,library_id) SELECT DISTINCT profile_id,lib.id FROM media_requests CROSS JOIN lib)
            INSERT INTO library_paths(library_id,path) SELECT id,$2 FROM lib")
            .bind(kind).bind(dir.to_str().unwrap()).execute(pool).await.unwrap();
        let (code, body) = client
            .req(
                POST,
                "/api/v1/requests/books",
                auth,
                Some(json!({"kind":kind,"title":title})),
            )
            .await;
        assert_eq!(code, 201, "{body}");
        let id: uuid::Uuid = sqlx::query_scalar(
            "SELECT id FROM media_requests WHERE book_kind=$1 AND status='pending'",
        )
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap();
        let url = format!("/api/v1/admin/requests/books/{id}");
        let (code, choices) = client.req(GET, &url, auth, None).await;
        assert_eq!(code, 200);
        assert_eq!(choices["paths"][0]["path"], json!(dir));
        let selection =
            json!({"hash":choices["releases"][0]["hash"],"path":choices["paths"][0]["id"]});
        approvals.push((url, selection));
    }
    let (url, selection) = &approvals[0];
    let wrong = json!({"hash":selection["hash"],"path":approvals[1].1["path"]});
    assert_eq!(client.req(POST, url, auth, Some(wrong)).await.0, 400);
    for (path, body) in &approvals {
        assert_eq!(
            client.req(POST, path, auth, Some(body.clone())).await.0,
            204
        );
    }
    let ebook = root.join("ebooks/Iliad.epub");
    std::fs::write(&ebook, b"disk-only fixture").unwrap();
    parlour_server::requests::spawn(pool.clone());
    wait_status(client, cookie, "audiobooks", "failed").await;
    wait_status(client, cookie, "ebooks", "available").await;
    let alerts = "/api/v1/requests/notifications";
    let (_, notices) = client.req(GET, alerts, auth, None).await;
    assert_eq!(notices.as_array().unwrap().len(), 1);
    assert_eq!(notices[0]["title"], "Iliad");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs j JOIN libraries l ON l.id=j.library_id WHERE l.kind IN ('ebooks','audiobooks') AND j.kind='scan_library'").fetch_one(pool).await.unwrap();
    assert_eq!(count, 0);
    assert!(ebook.is_file());

    assert_eq!(
        client.req(POST, url, auth, Some(selection.clone())).await.0,
        204
    );
    let mut ffmpeg = tokio::process::Command::new("ffmpeg");
    ffmpeg
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=2",
            "-metadata",
            "album=Odyssey",
        ])
        .arg(root.join("audiobooks/Odyssey.mp3"));
    assert!(
        tokio::time::timeout(Duration::from_secs(10), ffmpeg.status())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    retry.store(true, Ordering::SeqCst);
    wait_status(client, cookie, "audiobooks", "available").await;
    let (_, notices) = client.req(GET, alerts, auth, None).await;
    assert!(notices
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["title"] == "Odyssey"));
    let list = "/api/v1/audiobooks";
    assert_eq!(client.req(GET, list, auth, None).await.1, json!([]));
    request_scan(pool, "audiobooks", settings).await;
    let (code, books) = client.req(GET, list, auth, None).await;
    assert_eq!(code, 200);
    assert_eq!(books[0]["title"], "Odyssey");
    let detail = format!("{list}/{}", books[0]["id"].as_str().unwrap());
    assert_eq!(client.req(GET, &detail, auth, None).await.0, 200);
}

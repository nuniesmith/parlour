//! End-to-end metadata flow (MD1–MD4) against a real Postgres
//! and a **stub TMDB server** — no real API key, no internet:
//! the client's base URL points at a tiny local axum app serving
//! fixture JSON + fake poster bytes.
//!
//! Covers: auto-match (exact title+year), needs_review (two
//! equal-scoring candidates — never auto-guessed), unmatched,
//! series + episode enrichment, review queue, manual apply,
//! artwork download at two sizes, generated tile for a posterless
//! item, and artwork serving with library access.
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use axum::extract::{Path as AxumPath, Query};
use axum::routing::get;
use axum::{Json, Router};
use parlour_server::config::Config;
use parlour_server::http::AppState;
use serde_json::{json, Value};

#[path = "metadata_flow/books.rs"]
mod books;

// ------------------------------------------------------------ stub TMDB

async fn stub_search_movie(Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let results = match q.get("query").map(String::as_str) {
        Some("Test Movie") => json!([
            {"id": 101, "title": "Test Movie", "release_date": "2021-05-01",
             "overview": "A test.", "poster_path": "/poster101.jpg", "vote_average": 7.5}
        ]),
        Some("Ambiguous Tale") => json!([
            {"id": 201, "title": "Ambiguous Tale", "release_date": "2020-01-01"},
            {"id": 202, "title": "Ambiguous Tale", "release_date": "2020-06-01"}
        ]),
        Some("Obscure Thing") => json!([
            {"id": 999, "title": "Totally Different", "release_date": "2001-01-01"}
        ]),
        _ => json!([]),
    };
    Json(json!({ "results": results }))
}

async fn stub_search_tv(Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let results = match q.get("query").map(String::as_str) {
        Some("Test Show") => json!([
            {"id": 301, "name": "Test Show", "first_air_date": "2020-03-01",
             "overview": "A show.", "poster_path": "/poster301.jpg", "vote_average": 8.1}
        ]),
        _ => json!([]),
    };
    Json(json!({ "results": results }))
}

async fn stub_movie(AxumPath(id): AxumPath<i64>) -> Result<Json<Value>, axum::http::StatusCode> {
    Ok(Json(match id {
        404 => return Err(axum::http::StatusCode::NOT_FOUND),
        101 => json!({
            "id": 101, "title": "Test Movie", "release_date": "2021-05-01",
            "overview": "A test movie.", "runtime": 95, "vote_average": 7.5,
            "keywords":{"keywords":[{"name":"coast"}]},"vote_count":78,
            "recommendations":{"results":[{"id":45},{"id":8}]},"similar":{"results":[{"id":9}]},
            "poster_path": "/poster101.jpg", "backdrop_path": "/backdrop101.jpg",
            "belongs_to_collection": {"id": 70, "name": "Tale Collection", "poster_path": "/tales.png"},
            "genres": [{"name": "Drama"}],
            "external_ids": {"imdb_id": "tt0000101", "tvdb_id": null},
            "release_dates": {"results": [
                {"iso_3166_1": "US", "release_dates": [{"certification": "PG"}]}
            ]},
            "credits": {"cast": [
                {"name": "Ada Actor", "character": "Lead", "order": 0, "id": 501, "profile_path": "/ada.png"}
            ]}
        }),
        201 | 202 => json!({
            "id": id, "title": "Ambiguous Tale", "release_date": "2020-01-01",
            "belongs_to_collection": {"id": 70, "name": "Tale Collection", "poster_path": "/tales.png"},
            "overview": "One of them.", "runtime": 88, "vote_average": 6.0,
            "poster_path": "/poster201.jpg",
            "genres": [{"name": "Comedy"}],
            "external_ids": {}, "release_dates": {"results": []},
            "credits": {"cast": []}
        }),
        _ => json!({"id": id, "title": "Stub"}),
    }))
}

async fn stub_tv(AxumPath(id): AxumPath<i64>) -> Json<Value> {
    Json(json!({
        "id": id, "name": "Test Show", "first_air_date": "2020-03-01",
        "seasons":[{"season_number":0},{"season_number":1},{"season_number":2},{"season_number":3}],
        "overview": "A show.", "episode_run_time": [42], "vote_average": 8.1,
        "poster_path": "/poster301.jpg",
        "genres": [{"name": "Sci-Fi"}],
        "external_ids": {"imdb_id": "tt0000301", "tvdb_id": 777},
        "content_ratings": {"results": [
            {"iso_3166_1": "US", "rating": "TV-PG"}
        ]},
        "credits": {"cast": []}
    }))
}

async fn stub_season(
    AxumPath((show, season)): AxumPath<(i64, i32)>,
) -> Result<Json<Value>, axum::http::StatusCode> {
    // As TMDB does for a season it doesn't have.
    if season > 100 {
        return Err(axum::http::StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({ "episodes": [
        {"season_number": season, "episode_number": 1, "name": if season == 2 { "The Return" } else { "The Beginning" },
         "overview": "It begins.", "air_date": "2020-03-01", "runtime": 42,
         "still_path": format!("/still{show}.jpg")},
        {"season_number": season, "episode_number": 5, "name": "Low Tide",
         "overview": "Out.", "air_date": "2020-03-29", "runtime": 40},
        {"season_number": season, "episode_number": 6, "name": "High Tide",
         "overview": "In.", "air_date": "2020-03-29", "runtime": 41}
    ]})))
}

const PHOTO: &[u8] = b"\x89PNG\r\n\x1a\nAda";

async fn stub_image(AxumPath((size, file)): AxumPath<(String, String)>) -> Vec<u8> {
    match (size.as_str(), file.as_str()) {
        ("w300", "ada.png" | "tales.png") => PHOTO.to_vec(),
        _ => b"FAKEJPEGDATA".to_vec(),
    }
}

fn stub_app() -> Router {
    Router::new()
        .route("/search/movie", get(stub_search_movie))
        .route(
            "/trending/{kind}/{period}",
            get(async || Json(json!({"results":[{"id":89,"title":"First"},{"id":2,"title":"Second"}]}))),
        )
        .route("/movie/popular",get(async ||Json(json!({"results":[{"id":101,"title":"Owned"},{"id":89,"title":"First"},{"id":73,"title":"Third"}]}))))
        .route("/movie/89/recommendations",get(async ||Json(json!({"results":[{"id":74,"title":"Fourth"}]}))))
        .route("/search/tv", get(stub_search_tv))
        .route("/movie/{id}", get(stub_movie))
        .route("/tv/{id}", get(stub_tv))
        .route("/tv/{id}/season/{n}", get(stub_season))
        .route("/images/{size}/{file}", get(stub_image))
}

// ------------------------------------------------------------ helpers

fn test_config(url: &str) -> Config {
    let mut vars = HashMap::new();
    vars.insert("PARLOUR_DATABASE_URL".to_string(), url.to_string());
    vars.insert("PARLOUR_ADMIN_USER".to_string(), "jordan".to_string());
    vars.insert(
        "PARLOUR_ADMIN_PASSWORD".to_string(),
        "admin-pass-123".to_string(),
    );
    Config::from_vars(&vars).expect("config")
}

struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    async fn req(
        &self,
        method: reqwest::Method,
        path: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> (reqwest::StatusCode, Value) {
        let mut rb = self.http.request(method, format!("{}{path}", self.base));
        if let Some(c) = cookie {
            rb = rb.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.expect("request");
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn login(&self) -> (String, Value) {
        let res = self
            .http
            .request(
                reqwest::Method::POST,
                format!("{}/api/v1/auth/login", self.base),
            )
            .json(&json!({"username": "jordan", "password": "admin-pass-123"}))
            .send()
            .await
            .expect("login");
        assert_eq!(res.status(), 200);
        let cookie = res
            .headers()
            .get("set-cookie")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.split(';')
                    .next()
                    .and_then(|kv| kv.split_once('='))
                    .map(|(_, v)| v.to_string())
            })
            .expect("session cookie");
        (cookie, res.json().await.unwrap())
    }

    async fn wait_job(&self, cookie: &str, job_id: &str) -> Value {
        for _ in 0..80 {
            let (_, job) = self
                .req(
                    reqwest::Method::GET,
                    &format!("/api/v1/admin/jobs/{job_id}"),
                    Some(cookie),
                    None,
                )
                .await;
            match job["status"].as_str() {
                Some("succeeded") => return job,
                Some("failed") => panic!("job failed: {job}"),
                _ => tokio::time::sleep(std::time::Duration::from_millis(250)).await,
            }
        }
        panic!("job did not finish");
    }
}

fn make_media(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let ok = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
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
        ])
        .arg(path)
        .status()
        .expect("ffmpeg")
        .success();
    assert!(ok, "ffmpeg failed for {}", path.display());
}

// ------------------------------------------------------------ the flow

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn metadata_flow_end_to_end() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let config = test_config(&db_url);
    let pool = parlour_db::connect(&config.database_url).await.unwrap();
    parlour_db::migrate(&pool).await.unwrap();
    parlour_server::auth::bootstrap_admin(&pool, &config)
        .await
        .unwrap();

    // Stub TMDB on an ephemeral port.
    let stub_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stub_addr = stub_listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(stub_listener, stub_app()).await.unwrap();
    });
    let stub_base = format!("http://{stub_addr}");

    // Fixture media tree.
    let root: PathBuf = std::env::temp_dir().join(format!("parlour-meta-{}", uuid::Uuid::new_v4()));
    let media = root.join("media");
    make_media(&media.join("Test Movie (2021)/Test Movie (2021).mkv"));
    make_media(&media.join("Ambiguous Tale (2020)/Ambiguous Tale (2020).mkv"));
    make_media(&media.join("Obscure Thing (1984)/Obscure Thing (1984).mkv"));
    make_media(&media.join("Test Show/Season 1/Test Show - S01E01.mkv"));
    make_media(&media.join("Test Show/Season 1/Test Show - S01E05-E06.mkv"));

    let artwork_dir = root.join("artwork");
    let mut state = AppState::new(pool.clone(), None, false);
    let hook = uuid::Uuid::new_v4().to_string();
    state.webhook_token = hook.clone().into();
    state.metadata = parlour_server::metadata::MetadataSettings {
        tmdb_api_key: Some("test-key".to_string()),
        tmdb_base: Some(stub_base),
        artwork_dir: artwork_dir.clone(),
        picture_http: parlour_metadata::books::http_client(),
        ..Default::default()
    };
    let tmdb = state.metadata.tmdb().unwrap();
    let settings = state.metadata.clone();
    let app = parlour_server::http::router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = Client {
        http: reqwest::Client::new(),
        base: format!("http://{addr}"),
    };

    let (cookie, me) = client.login().await;
    let profile_id = me["profiles"][0]["id"].as_str().unwrap().to_string();
    let (s, _) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/profiles/{profile_id}/select"),
            Some(&cookie),
            Some(json!({})),
        )
        .await;
    assert_eq!(s, 200);

    let (s, lib) = client
        .req(
            reqwest::Method::POST,
            "/api/v1/admin/libraries",
            Some(&cookie),
            Some(json!({"name": "Mixed", "kind": "movies", "paths": [media.to_string_lossy().to_string()]})),
        )
        .await;
    assert_eq!(s, 201, "{lib}");
    let lib_id = lib["id"].as_str().unwrap().to_string();
    let (s, _) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{lib_id}/access"),
            Some(&cookie),
            Some(json!({"profile_id": profile_id})),
        )
        .await;
    assert_eq!(s, 204);

    // Scan first (the catalog the matcher works on).
    let (s, job) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{lib_id}/scan"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(s, 202);
    client.wait_job(&cookie, job["id"].as_str().unwrap()).await;

    // Match the library.
    let (s, job) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/libraries/{lib_id}/metadata"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(s, 202, "{job}");
    let job = client.wait_job(&cookie, job["id"].as_str().unwrap()).await;
    let result = &job["result"];
    assert_eq!(result["matched"], json!(2), "{result}");
    assert_eq!(result["needs_review"], json!(1), "{result}");
    assert_eq!(result["unmatched"], json!(1), "{result}");

    // Item states.
    let (_, items) = client
        .req(
            reqwest::Method::GET,
            &format!("/api/v1/libraries/{lib_id}/items"),
            Some(&cookie),
            None,
        )
        .await;
    let by_title = |t: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["title"] == json!(t))
            .unwrap_or_else(|| panic!("no item {t}"))
            .clone()
    };
    let movie = by_title("Test Movie");
    assert_eq!(movie["metadata_status"], json!("matched"));
    assert_eq!(movie["genres"], json!(["Drama"]));
    let movie_id = movie["id"].as_str().unwrap().to_string();
    use parlour_catalog::recommendations::{recompute, refresh};
    let film = uuid::Uuid::parse_str(&movie_id).unwrap();
    let viewer = uuid::Uuid::parse_str(&profile_id).unwrap();
    let cached: bool = sqlx::query_scalar("SELECT recommended='{45,8}' AND similar_ids='{9}' AND vote_count=78 AND keywords='{coast}' FROM tmdb_recommendations WHERE item_id=$1")
        .bind(film).fetch_one(&pool).await.unwrap();
    assert!(cached);
    let ranked: Vec<i64> = sqlx::query_scalar(
        "SELECT target_tmdb FROM tmdb_edges WHERE item_id=$1 ORDER BY weight DESC,rank",
    )
    .bind(film)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ranked, [45, 8, 9]);
    // D186: the match says where Ada's picture is. A title matched before that
    // was kept learns it from the refresh, unless its Ada is someone else.
    // D187: so it is with a film's collection.
    let placed = async || -> Vec<(i64, String)> {
        sqlx::query_as(
            "SELECT collection_id, released_on::text FROM film_collection_items WHERE item_id=$1",
        )
        .bind(film)
        .fetch_all(&pool)
        .await
        .unwrap()
    };
    for (is, was, learns) in [(501, "matched", true), (777, "", false), (501, "", true)] {
        if was.is_empty() {
            sqlx::query("UPDATE people SET tmdb_id=$1,photo_url=NULL WHERE name='Ada Actor'")
                .bind(is)
                .execute(&pool)
                .await
                .unwrap();
            for forget in [
                "DELETE FROM tmdb_recommendations WHERE item_id=$1",
                "DELETE FROM film_collection_items WHERE item_id=$1",
            ] {
                sqlx::query(forget).bind(film).execute(&pool).await.unwrap();
            }
            refresh(&pool, &tmdb).await.unwrap();
        }
        assert_eq!(placed().await, [(70, "2021-05-01".to_string())]);
        let known: bool = sqlx::query_scalar(
            "SELECT photo_url LIKE '%/images/w300/ada.png' IS TRUE FROM people WHERE name='Ada Actor'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(known, learns, "{is} {was}");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM tmdb_trending WHERE ids='{89,2}'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        4
    );
    let weights: Vec<f64> = sqlx::query_scalar("SELECT unnest(ARRAY[
        parlour_interest(false,true,2,850,1000,180),parlour_interest(false,false,1,200,1000,0),
        parlour_interest(false,false,1,300000,2000000,13),parlour_interest(false,false,1,300000,2000000,180),
        parlour_interest(false,false,1,299999,2000000,180)])").fetch_all(&pool).await.unwrap();
    assert_eq!(weights, [4., 1., 0., -1., 0.]);
    recompute(&pool, true).await.unwrap();
    sqlx::query("INSERT INTO user_data(profile_id,item_id,played) VALUES($1,$2,true)")
        .bind(viewer)
        .bind(film)
        .execute(&pool)
        .await
        .unwrap();
    recompute(&pool, false).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM profile_affinity WHERE profile_id=$1 AND score=1"
        )
        .bind(viewer)
        .fetch_one(&pool)
        .await
        .unwrap(),
        3
    );
    // The first provider edge outranks a title with just the same quality prior.
    sqlx::query(
        "INSERT INTO media_items(library_id,kind,title,sort_title,stable_key,tmdb_id)
        SELECT library_id,'movie','Edge','edge','rec-fixture',45 FROM media_items WHERE id=$1",
    )
    .bind(film)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE user_data SET last_played_at=now() WHERE profile_id=$1 AND item_id=$2")
        .bind(viewer)
        .bind(film)
        .execute(&pool)
        .await
        .unwrap();
    recompute(&pool, false).await.unwrap();
    let edge: f64 = sqlx::query_scalar("SELECT score-0.5*quality FROM recommendation_scores s JOIN media_items i ON i.id=s.item_id WHERE s.profile_id=$1 AND i.stable_key='rec-fixture'")
        .bind(viewer).fetch_one(&pool).await.unwrap();
    assert!((edge - 2.5).abs() < 0.001);
    for path in [
        "/api/v1/recommendations".to_owned(),
        format!("/api/v1/recommendations?seed={film}"),
    ] {
        let (status, rows) = client
            .req(reqwest::Method::GET, &path, Some(&cookie), None)
            .await;
        assert_eq!(status, 200, "{rows}");
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["seed_id"] == movie_id)
            .unwrap();
        assert_eq!(row["items"][0]["title"], "Edge");
        assert!(row["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["id"] != movie_id));
    }
    sqlx::query("DELETE FROM media_items WHERE stable_key='rec-fixture'")
        .execute(&pool)
        .await
        .unwrap();
    let other: uuid::Uuid = sqlx::query_scalar("INSERT INTO profiles(user_id,name) SELECT user_id,'Other viewer' FROM profiles WHERE id=$1 RETURNING id")
        .bind(viewer).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO library_access(profile_id,library_id) SELECT $1,library_id FROM media_items WHERE id=$2")
        .bind(other).bind(film).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO profile_feedback(profile_id,item_id,signal) VALUES($1,$2,'not_interested')",
    )
    .bind(other)
    .bind(film)
    .execute(&pool)
    .await
    .unwrap();
    recompute(&pool, true).await.unwrap();
    let opposite: Vec<f64> = sqlx::query_scalar("SELECT score FROM profile_affinity WHERE feature_kind='genre' AND feature_key='Drama' AND profile_id IN ($1,$2) ORDER BY profile_id=$1")
        .bind(viewer).bind(other).fetch_all(&pool).await.unwrap();
    assert_eq!(opposite, [-1., 1.]);
    sqlx::query("DELETE FROM library_access WHERE profile_id=$1")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    recompute(&pool, false).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM profile_affinity WHERE profile_id=$1")
            .bind(other)
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    sqlx::query("DELETE FROM profiles WHERE id=$1")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_data WHERE profile_id=$1 AND item_id=$2")
        .bind(viewer)
        .bind(film)
        .execute(&pool)
        .await
        .unwrap();
    recompute(&pool, false).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM profile_affinity WHERE profile_id=$1")
            .bind(viewer)
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    let ambig = by_title("Ambiguous Tale");
    assert_eq!(ambig["metadata_status"], json!("needs_review"));
    let ambig_id = ambig["id"].as_str().unwrap().to_string();
    assert_eq!(
        by_title("Obscure Thing")["metadata_status"],
        json!("unmatched")
    );
    let obscure_id = by_title("Obscure Thing")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let show_id = by_title("Test Show")["id"].as_str().unwrap().to_string();

    // Movie detail: overview + cast-side data + image rows exist.
    let (_, detail) = client
        .req(
            reqwest::Method::GET,
            &format!("/api/v1/items/{movie_id}"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(detail["overview"], json!("A test movie."));
    assert_eq!(detail["content_rating"], json!("PG"));
    assert!(detail["images"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["kind"] == json!("poster") && i["variant"] == json!("original")));

    // D186: the cast leads to each person's page, and their picture.
    let ada = &detail["cast"][0];
    assert_eq!(ada["name"], json!("Ada Actor"));
    let page = format!("people/{}", ada["id"].as_str().unwrap());
    assert_eq!(ada["photo"], json!(format!("{page}/artwork")));
    let (s, person) = client
        .req(
            reqwest::Method::GET,
            &format!("/api/v1/{page}"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(s, 200, "{person}");
    assert_eq!(
        (&person["name"], &person["photo"]),
        (&ada["name"], &ada["photo"])
    );
    assert_eq!(person["items"][0]["id"], json!(movie_id));
    // Without the film there is nothing to show her for.
    for (max_rating, status) in [(None, 200), (Some("G"), 404)] {
        sqlx::query("UPDATE library_access SET max_rating=$1")
            .bind(max_rating)
            .execute(&pool)
            .await
            .unwrap();
        let photo = client
            .http
            .get(format!("{}/api/v1/{page}/artwork", client.base))
            .header("Cookie", format!("parlour_session={cookie}"))
            .send()
            .await
            .unwrap();
        assert_eq!(photo.status(), status);
        if status == 200 {
            assert_eq!(photo.headers()["content-type"], "image/png");
            assert_eq!(photo.bytes().await.unwrap(), PHOTO);
        }
    }
    sqlx::query("UPDATE library_access SET max_rating=NULL")
        .execute(&pool)
        .await
        .unwrap();

    // Series: episode got the provider title/overview.
    let (_, show) = client
        .req(
            reqwest::Method::GET,
            &format!("/api/v1/items/{show_id}"),
            Some(&cookie),
            None,
        )
        .await;
    let season = &show["children"][0];
    let (_, season_detail) = client
        .req(
            reqwest::Method::GET,
            &format!("/api/v1/items/{}", season["id"].as_str().unwrap()),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(
        season_detail["children"][0]["title"],
        json!("The Beginning")
    );
    assert_eq!(
        season_detail["children"][0]["overview"],
        json!("It begins.")
    );
    // D134: one file, two episodes, both described.
    let pair = &season_detail["children"][1];
    assert_eq!(
        (&pair["episode_number"], &pair["episode_number_end"]),
        (&json!(5), &json!(6))
    );
    assert_eq!(pair["title"], json!("Low Tide / High Tide"));
    assert_eq!(pair["overview"], json!("Out.\n\nIn."));

    // Review queue carries both candidates for the ambiguous item.
    let (_, queue) = client
        .req(
            reqwest::Method::GET,
            "/api/v1/admin/metadata/review-queue",
            Some(&cookie),
            None,
        )
        .await;
    let entry = queue
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(ambig_id))
        .expect("review queue entry");
    assert_eq!(entry["candidates"].as_array().unwrap().len(), 2);

    // Fix match (R25-84): the admin searches, and picks. A refusal says so.
    let (s, found) = client
        .req(
            reqwest::Method::GET,
            "/api/v1/admin/metadata/search?kind=movie&q=Ambiguous%20Tale&year=2020",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(s, 200, "{found}");
    let ids: Vec<_> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["provider"].as_str(), c["provider_id"].as_i64()))
        .collect();
    assert_eq!(ids, [(Some("tmdb"), Some(201)), (Some("tmdb"), Some(202))]);
    let (s, refused) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/items/{ambig_id}/metadata/apply"),
            Some(&cookie),
            Some(json!({"provider_id": 404, "provider": "tmdb"})),
        )
        .await;
    assert_eq!(s, 502, "{refused}");
    assert_eq!(refused["error"]["message"], "TMDB refused that (HTTP 404).");

    // Manual fix: apply candidate 201; status flips, artwork is
    // cached by the apply flow itself.
    let (s, applied) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/items/{ambig_id}/metadata/apply"),
            Some(&cookie),
            Some(json!({"provider_id": 201})),
        )
        .await;
    assert_eq!(s, 200, "{applied}");
    let (_, detail) = client
        .req(
            reqwest::Method::GET,
            &format!("/api/v1/items/{ambig_id}"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(detail["metadata_status"], json!("matched"));
    assert!(detail["images"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["kind"] == json!("poster")
            && i["path"].as_str().map(|p| !p.is_empty()) == Some(true)));
    // D187: its second film makes it a collection, with a poster of its own.
    let tales = &detail["collection"];
    assert_eq!(tales["film_count"], 2, "{tales}");
    assert_eq!(tales["items"][0]["title"], "Test Movie");
    let poster = client
        .http
        .get(format!(
            "{}/api/v1/{}",
            client.base,
            tales["picture"].as_str().unwrap()
        ))
        .header("Cookie", format!("parlour_session={cookie}"))
        .send()
        .await
        .unwrap();
    assert_eq!(poster.status(), 200);
    assert_eq!(poster.bytes().await.unwrap(), PHOTO);
    // Nobody is told where files and pictures lie, and only an admin why a
    // file couldn't be read, which names its place (R25-32).
    let broken = "UPDATE media_files SET probe_error = path WHERE item_id = $1::uuid";
    sqlx::query(broken)
        .bind(&ambig_id)
        .execute(&pool)
        .await
        .unwrap();
    for (admin, places) in [(false, 0), (true, 1)] {
        sqlx::query("UPDATE users SET is_admin = $1")
            .bind(admin)
            .execute(&pool)
            .await
            .unwrap();
        let (_, detail) = client
            .req(
                reqwest::Method::GET,
                &format!("/api/v1/items/{ambig_id}"),
                Some(&cookie),
                None,
            )
            .await;
        let told = detail.to_string();
        let named = told.matches(root.to_str().unwrap()).count();
        assert_eq!(named, places, "{told}");
    }

    // Artwork job for the movie: original + w300 cached, served.
    let (s, job) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/items/{movie_id}/artwork"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(s, 202);
    client.wait_job(&cookie, job["id"].as_str().unwrap()).await;
    let poster = artwork_dir.join(&movie_id).join("poster-original.jpg");
    let poster_small = artwork_dir.join(&movie_id).join("poster-w300.jpg");
    assert!(poster.exists(), "original poster cached");
    assert!(poster_small.exists(), "w300 poster cached");
    let res = client
        .http
        .get(format!(
            "{}/api/v1/items/{movie_id}/artwork/poster",
            client.base
        ))
        .header("Cookie", format!("parlour_session={cookie}"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"FAKEJPEGDATA");

    // Posterless item: generated tile instead of an error.
    let (s, job) = client
        .req(
            reqwest::Method::POST,
            &format!("/api/v1/admin/items/{obscure_id}/artwork"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(s, 202);
    client.wait_job(&cookie, job["id"].as_str().unwrap()).await;
    let res = client
        .http
        .get(format!(
            "{}/api/v1/items/{obscure_id}/artwork/poster",
            client.base
        ))
        .header("Cookie", format!("parlour_session={cookie}"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    let ct = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(ct.contains("svg"), "generated tile served as svg, got {ct}");
    // An SVG opened by itself runs no script (R25-34).
    let policy = res.headers()["content-security-policy"].to_str().unwrap();
    assert!(
        policy.contains("default-src 'none'") && policy.contains("sandbox"),
        "{policy}"
    );

    // Another match replaces a show's episodes' pictures. The second
    // download used to fail, because the first one's row had the path.
    for id in [302, 301] {
        let (s, applied) = client
            .req(
                reqwest::Method::POST,
                &format!("/api/v1/admin/items/{show_id}/metadata/apply"),
                Some(&cookie),
                Some(json!({"provider_id": id})),
            )
            .await;
        assert_eq!(s, 200, "{applied}");
        // The choice itself queues the job that fetches them (R25-84). The
        // first time one was still waiting.
        let job: uuid::Uuid = sqlx::query_scalar(
            "SELECT id FROM jobs WHERE kind = 'download_artwork' AND status = 'queued'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(parlour_jobs::claim_by_id(&pool, job).await.unwrap());
        let claimed = parlour_jobs::get(&pool, job).await.unwrap().unwrap();
        parlour_server::metadata::run_artwork_job_claimed(pool.clone(), claimed, &settings).await;
        let job = parlour_jobs::get(&pool, job).await.unwrap().unwrap();
        assert_eq!(
            (job.status.as_str(), &job.errors),
            ("succeeded", &json!([]))
        );
        let stills: Vec<String> =
            sqlx::query_scalar("SELECT path || source_url FROM images WHERE kind = 'still'")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(stills.len(), 1, "{stills:?}");
        assert!(stills[0].contains("still-original.jpg"), "{stills:?}");
        assert!(stills[0].ends_with(&format!("still{id}.jpg")), "{stills:?}");
    }

    let requests = "/api/v1/requests";
    let limits = "/api/v1/admin/requests/limits";
    let (status, search) = client
        .req(
            reqwest::Method::GET,
            "/api/v1/requests/search?kind=movie&q=Test%20Movie",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, 200, "{search}");
    assert_eq!(search["owned"], json!([101]));
    let (status, rows) = client
        .req(
            reqwest::Method::GET,
            "/api/v1/discover/movie",
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, 200, "{rows}");
    assert_eq!(rows[1]["items"].as_array().unwrap().len(), 1);
    assert_eq!(rows[1]["items"][0]["provider_id"], 73);
    assert_eq!(rows[2]["title"], "More like First");
    assert_eq!(
        client
            .req(
                reqwest::Method::GET,
                "/api/v1/discover/series",
                Some(&cookie),
                None
            )
            .await
            .0,
        404
    );
    assert_eq!(
        client
            .req(
                reqwest::Method::POST,
                requests,
                Some(&cookie),
                Some(json!({"tmdb_id":101,"kind":"movie","seasons":[]}))
            )
            .await
            .0,
        409
    );
    let show = |seasons: Vec<i32>| Some(json!({"tmdb_id":301,"kind":"series","seasons":seasons}));
    assert_eq!(
        client
            .req(
                reqwest::Method::POST,
                requests,
                Some(&cookie),
                show(vec![2])
            )
            .await
            .0,
        404
    );
    sqlx::query("WITH lib AS (INSERT INTO libraries(name,kind) VALUES('Request TV','shows') RETURNING id) INSERT INTO library_access(profile_id,library_id) SELECT $1,id FROM lib").bind(viewer).execute(&pool).await.unwrap();
    let tv = root.join("tv");
    sqlx::query("INSERT INTO library_paths(library_id,path) SELECT id,$1 FROM libraries WHERE name='Request TV'")
        .bind(tv.to_str().unwrap()).execute(&pool).await.unwrap();
    let (_, accounts) = client
        .req(reqwest::Method::GET, limits, Some(&cookie), None)
        .await;
    let policy = json!({"user_id":accounts[0]["user_id"],"movies":1,"seasons":2,"days":7,"auto_approve":false});
    assert_eq!(
        client
            .req(
                reqwest::Method::PUT,
                limits,
                Some(&cookie),
                Some(policy.clone())
            )
            .await
            .0,
        204
    );
    for (numbers, expected) in [(vec![4], 400), (vec![1, 3, 3], 201), (vec![2], 409)] {
        let (code, body) = client
            .req(
                reqwest::Method::POST,
                requests,
                Some(&cookie),
                show(numbers),
            )
            .await;
        assert_eq!(code, expected, "{body}");
    }
    let (_, items) = client
        .req(reqwest::Method::GET, requests, Some(&cookie), None)
        .await;
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[0]["season"], 1);
    assert_eq!(items[1]["season"], 3);
    for (i, action) in ["approve", "decline"].iter().enumerate() {
        let path = format!(
            "/api/v1/admin/requests/{}/{action}",
            items[i]["id"].as_str().unwrap()
        );
        assert_eq!(
            client
                .req(reqwest::Method::POST, &path, Some(&cookie), None)
                .await
                .0,
            204
        );
        assert_eq!(
            client
                .req(reqwest::Method::POST, &path, Some(&cookie), None)
                .await
                .0,
            409
        );
    }
    let mut auto = policy;
    auto["auto_approve"] = json!(true);
    assert_eq!(
        client
            .req(reqwest::Method::PUT, limits, Some(&cookie), Some(auto))
            .await
            .0,
        204
    );
    assert_eq!(
        client
            .req(
                reqwest::Method::POST,
                requests,
                Some(&cookie),
                show(vec![2])
            )
            .await
            .0,
        201
    );
    let (_, items) = client
        .req(reqwest::Method::GET, requests, Some(&cookie), None)
        .await;
    assert_eq!(items[0]["status"], "approved");

    let url = format!("{}/api/v1/webhooks/sonarr", client.base);
    let send = |event: &str| {
        client.http.post(&url).json(
            &json!({"eventType":event,"series":{"tvdbId":777},"episodes":[{"seasonNumber":2}]}),
        )
    };
    assert_eq!(send("Download").send().await.unwrap().status(), 401);
    make_media(&tv.join("Test Show/Season 2/Test Show - S02E01.mkv"));
    for (event, status) in [
        ("Grab", "processing"),
        ("DownloadFailed", "failed"),
        ("Download", "available"),
        ("Grab", "available"),
    ] {
        assert_eq!(
            send(event)
                .header("X-Parlour-Token", &hook)
                .send()
                .await
                .unwrap()
                .status(),
            204
        );
        let (_, rows) = client
            .req(reqwest::Method::GET, requests, Some(&cookie), None)
            .await;
        assert_eq!(rows[0]["status"], status);
        assert_eq!(rows[1]["status"], "approved");
    }
    let alerts = "/api/v1/requests/notifications";
    let (_, notices) = client
        .req(reqwest::Method::GET, alerts, Some(&cookie), None)
        .await;
    assert_eq!(notices[0]["season"], 2);
    let scan = request_scan(&pool, "shows", &settings).await;
    let job: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM jobs WHERE kind='fetch_metadata' AND payload->>'scan_job_id'=$1",
    )
    .bind(scan.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(parlour_jobs::claim_by_id(&pool, job).await.unwrap());
    let claimed = parlour_jobs::get(&pool, job).await.unwrap().unwrap();
    parlour_server::metadata::run_metadata_job_claimed(pool.clone(), claimed, &settings).await;
    client.wait_job(&cookie, &job.to_string()).await;
    let episode: uuid::Uuid = sqlx::query_scalar("SELECT id FROM media_items WHERE library_id=(SELECT library_id FROM jobs WHERE id=$1) AND season_number=2 AND episode_number=1")
        .bind(scan).fetch_one(&pool).await.unwrap();
    let (status, detail) = client
        .req(
            reqwest::Method::GET,
            &format!("/api/v1/items/{episode}"),
            Some(&cookie),
            None,
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(detail["title"], "The Return");
    assert_eq!(
        client
            .req(
                reqwest::Method::DELETE,
                alerts,
                Some(&cookie),
                Some(json!([notices[0]["id"]]))
            )
            .await
            .0,
        204
    );
    assert_eq!(
        send("Upgrade")
            .header("X-Parlour-Token", &hook)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        client
            .req(reqwest::Method::GET, alerts, Some(&cookie), None)
            .await
            .1,
        json!([])
    );

    books::check(&client, &cookie, &pool, &root, &settings).await;

    // D157: a dated episode is found by the day it aired, in a season the
    // provider numbers another way. One that isn't found keeps its date.
    let daily = root.join("daily");
    make_media(&daily.join("Test Show/Season 2020/Test Show - 2020-03-01.mkv"));
    make_media(&daily.join("Test Show/Season 2020/Test Show - 2020-03-02.mkv"));
    let (s, lib) = client
        .req(
            reqwest::Method::POST,
            "/api/v1/admin/libraries",
            Some(&cookie),
            Some(json!({"name": "Daily", "kind": "shows", "paths": [daily.to_string_lossy()]})),
        )
        .await;
    assert_eq!(s, 201, "{lib}");
    for step in ["scan", "metadata"] {
        let path = format!(
            "/api/v1/admin/libraries/{}/{step}",
            lib["id"].as_str().unwrap()
        );
        let (s, job) = client
            .req(reqwest::Method::POST, &path, Some(&cookie), None)
            .await;
        assert_eq!(s, 202, "{job}");
        client.wait_job(&cookie, job["id"].as_str().unwrap()).await;
    }
    let dated: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT title, overview FROM media_items WHERE aired_on IS NOT NULL ORDER BY aired_on",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        dated,
        [
            ("The Beginning".to_string(), Some("It begins.".to_string())),
            ("2 Mar 2020".to_string(), None)
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

async fn request_scan(
    pool: &parlour_db::PgPool,
    kind: &str,
    settings: &parlour_server::metadata::MetadataSettings,
) -> uuid::Uuid {
    let scans: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT j.id FROM jobs j JOIN libraries l ON l.id=j.library_id WHERE j.kind='scan_library' AND payload->>'trigger'='request' AND l.kind=$1")
        .bind(kind).fetch_all(pool).await.unwrap();
    assert_eq!(scans.len(), 1);
    let id = scans[0];
    parlour_server::catalog::run_scan_job(pool.clone(), id, settings.clone()).await;
    let status: String = sqlx::query_scalar("SELECT status FROM jobs WHERE id=$1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(status, "succeeded");
    id
}

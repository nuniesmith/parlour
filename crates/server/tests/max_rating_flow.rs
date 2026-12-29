//! Review/fix loop (e): `library_access.max_rating` is enforced.
//!
//! A grant's cap hides every video item rated above it — or not rated
//! at all — from the profile, everywhere the grant is checked: library
//! lists, the item page and its "similar" row, playback-info, the
//! stream itself, artwork, Home (continue watching, recently added,
//! the library tiles' counts, Latest), search, film collections, which
//! this flow is the test of (D187), and extras (D188), which no list has.
//! A season, an episode or an extra
//! follows its title's rating. A hidden item answers 404, like one with
//! no grant. Audiobooks aren't rated and stay. The cap is checked when
//! set (the ladder's own names, any case), and lifting it brings
//! everything back. The profile without a cap sees everything.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh
//! database) and ffmpeg on the PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test max_rating_flow -- --ignored

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;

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

fn ffmpeg(args: &[&str], out: &Path) {
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    let ok = Command::new("ffmpeg")
        .args(args)
        .arg(out)
        .status()
        .expect("ffmpeg on the PATH")
        .success();
    assert!(ok, "ffmpeg failed for {}", out.display());
}

fn make_video(out: &Path) {
    ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=160x120:rate=10",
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
        ],
        out,
    );
}

fn make_mp3(out: &Path) {
    ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "64k",
        ],
        out,
    );
}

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

    async fn get(&self, path: &str) -> Value {
        let (s, v) = self.req(Method::GET, path, None).await;
        assert_eq!(s, 200, "GET {path}: {v}");
        v
    }

    async fn status(&self, path: &str) -> u16 {
        self.req(Method::GET, path, None).await.0
    }

    async fn select(&self, profile_id: &str) {
        let (s, v) = self
            .req(
                Method::POST,
                &format!("/api/v1/profiles/{profile_id}/select"),
                Some(json!({})),
            )
            .await;
        assert_eq!(s, 200, "{v}");
    }

    async fn grant(&self, library: &str, profile: &str, cap: Value) -> (u16, Value) {
        self.req(
            Method::POST,
            &format!("/api/v1/admin/libraries/{library}/access"),
            Some(json!({"profile_id": profile, "max_rating": cap})),
        )
        .await
    }

    async fn titles(&self, path: &str) -> Vec<String> {
        let mut t: Vec<String> = self
            .get(path)
            .await
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["title"].as_str().unwrap().to_string())
            .collect();
        t.sort();
        t
    }
}

fn titles_of(list: &Value) -> Vec<String> {
    let mut t: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap().to_string())
        .collect();
    t.sort();
    t
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn max_rating_flow() {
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
    let root = std::env::temp_dir().join(format!("parlour-max-rating-{}", Uuid::new_v4()));
    let mut state = parlour_server::http::AppState::new(pool.clone(), None, false);
    state.metadata.artwork_dir = root.join("artwork");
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

    // Two sessions of one account: the grown-up's profile and a child's.
    let adult = Client::login(&base).await;
    let profiles = adult.get("/api/v1/profiles").await;
    let adult_profile = profiles[0]["id"].as_str().unwrap().to_string();
    adult.select(&adult_profile).await;
    let (s, kid_profile) = adult
        .req(
            Method::POST,
            "/api/v1/profiles",
            Some(json!({"name": "Kid"})),
        )
        .await;
    assert!(s == 200 || s == 201, "{kid_profile}");
    let kid_profile = kid_profile["id"].as_str().unwrap().to_string();
    let kid = Client::login(&base).await;
    kid.select(&kid_profile).await;

    // The fixture tree.
    let films = [
        ("Kids Film", 2020, Some("G")),
        ("Family Film", 2021, Some("PG")),
        ("Teen Film", 2019, Some("PG-13")),
        ("Adult Film", 2018, Some("R")),
        ("Mystery Film", 2017, None),
    ];
    for (title, year, _) in films {
        make_video(&root.join(format!("movies/{title} ({year})/{title} ({year}).mkv")));
    }
    for show in ["Kid Show", "Grown Show"] {
        make_video(&root.join(format!("shows/{show}/Season 1/{show} - S01E01.mkv")));
    }
    for extra in [
        "movies/Kids Film (2020)/Extras/Another Film.mkv",
        "movies/Kids Film (2020)/Extras/Gone.mkv",
        "movies/Adult Film (2018)/Featurettes/Making Of.mkv",
        "shows/Grown Show/Extras/Bloopers.mkv",
    ] {
        make_video(&root.join(extra));
    }
    // It begins black, as trailers do.
    ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=30:size=160x120:rate=10,drawbox=t=fill:color=black:enable='lt(t,5.5)'",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ],
        &root.join("movies/Kids Film (2020)/Kids Film (2020)-trailer.mkv"),
    );
    make_mp3(&root.join("books/Ann Author/A Book/01.mp3"));

    let mut libs = HashMap::new();
    for (name, kind, dir) in [
        ("Movies", "movies", "movies"),
        ("Shows", "shows", "shows"),
        ("Books", "audiobooks", "books"),
    ] {
        let (s, lib) = adult
            .req(
                Method::POST,
                "/api/v1/admin/libraries",
                Some(json!({"name": name, "kind": kind,
                            "paths": [root.join(dir).to_str().unwrap()]})),
            )
            .await;
        assert_eq!(s, 201, "{lib}");
        let id = lib["id"].as_str().unwrap().to_string();
        let report = parlour_catalog::scan_library(&pool, Uuid::parse_str(&id).unwrap(), None)
            .await
            .unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        for profile in [&adult_profile, &kid_profile] {
            let (s, v) = adult
                .req(
                    Method::POST,
                    &format!("/api/v1/admin/libraries/{id}/access"),
                    Some(json!({"profile_id": profile})),
                )
                .await;
            assert_eq!(s, 204, "{v}");
        }
        libs.insert(kind, id);
    }
    // Ratings as a match would leave them; one genre, so every film is
    // "similar" to every other.
    for (title, _, rating) in films {
        sqlx::query(
            "UPDATE media_items SET content_rating = $2, genres = '{Drama}'
             WHERE title = $1 AND kind = 'movie'",
        )
        .bind(title)
        .bind(rating)
        .execute(&pool)
        .await
        .unwrap();
    }
    for (show, rating) in [("Kid Show", "TV-Y"), ("Grown Show", "TV-MA")] {
        sqlx::query(
            "UPDATE media_items SET content_rating = $2 WHERE title = $1 AND kind = 'series'",
        )
        .bind(show)
        .bind(rating)
        .execute(&pool)
        .await
        .unwrap();
    }
    let id_of = |title: &'static str, kind: &'static str| {
        let pool = pool.clone();
        async move {
            let (id,): (Uuid,) =
                sqlx::query_as("SELECT id FROM media_items WHERE title = $1 AND kind = $2")
                    .bind(title)
                    .bind(kind)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            id.to_string()
        }
    };
    let episode_of = |show: &'static str| {
        let pool = pool.clone();
        async move {
            let (id,): (Uuid,) = sqlx::query_as(
                "SELECT e.id FROM media_items e
                 JOIN media_items se ON se.id = e.parent_id
                 JOIN media_items sr ON sr.id = se.parent_id
                 WHERE sr.title = $1 AND e.kind = 'episode'",
            )
            .bind(show)
            .fetch_one(&pool)
            .await
            .unwrap();
            id.to_string()
        }
    };
    let kids_film = id_of("Kids Film", "movie").await;
    let adult_film = id_of("Adult Film", "movie").await;
    let teen_film = id_of("Teen Film", "movie").await;
    let mystery_film = id_of("Mystery Film", "movie").await;
    let grown_show = id_of("Grown Show", "series").await;
    let grown_ep = episode_of("Grown Show").await;
    let kid_ep = episode_of("Kid Show").await;
    let extra = id_of("Another Film", "extra").await;
    let hidden_extra = id_of("Making Of", "extra").await;
    let bloopers = id_of("Bloopers", "extra").await;
    // A cached poster for two of them, and something in progress.
    let poster = root.join("poster.jpg");
    std::fs::write(&poster, b"FAKEJPEGDATA").unwrap();
    for item in [&kids_film, &adult_film, &extra] {
        sqlx::query("INSERT INTO images (item_id, kind, path) VALUES ($1, 'poster', $2)")
            .bind(Uuid::parse_str(item).unwrap())
            .bind(poster.to_str().unwrap())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, last_played_at)
             VALUES ($1, $2, 1000, 2000, now())",
        )
        .bind(Uuid::parse_str(&kid_profile).unwrap())
        .bind(Uuid::parse_str(item).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    }
    let file_of = |item: String| {
        let pool = pool.clone();
        async move {
            let (id,): (Uuid,) = sqlx::query_as("SELECT id FROM media_files WHERE item_id = $1")
                .bind(Uuid::parse_str(&item).unwrap())
                .fetch_one(&pool)
                .await
                .unwrap();
            id.to_string()
        }
    };
    let adult_file = file_of(adult_film.clone()).await;
    let kids_file = file_of(kids_film.clone()).await;

    let all_films = strs(&[
        "Adult Film",
        "Family Film",
        "Kids Film",
        "Mystery Film",
        "Teen Film",
    ]);
    let movies = format!("/api/v1/libraries/{}/items", libs["movies"]);
    let shows = format!("/api/v1/libraries/{}/items", libs["shows"]);

    // The same untouched profile can select an explicitly marked podcast.
    let (lib,): (Uuid,) = sqlx::query_as(
        "INSERT INTO libraries (name, kind) VALUES ('Podcasts', 'podcasts') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (pod,): (Uuid,) = sqlx::query_as("INSERT INTO podcasts (library_id, feed_url, title, sort_title, explicit) VALUES ($1, 'https://fixture.invalid/feed', 'Explicit show', 'explicit show', true) RETURNING id").bind(lib).fetch_one(&pool).await.unwrap();
    assert_eq!(
        adult
            .req(
                Method::POST,
                &format!("/api/v1/admin/libraries/{lib}/access"),
                Some(json!({"profile_id": kid_profile}))
            )
            .await
            .0,
        204
    );
    assert_eq!(
        kid.get(&format!("/api/v1/podcasts/{pod}")).await["title"],
        "Explicit show"
    );

    // ------------------------------------------------ the cap is checked
    for bad in ["14A", "NR", "PG13", "Unrated"] {
        let (s, v) = adult.grant(&libs["movies"], &kid_profile, json!(bad)).await;
        assert_eq!(s, 400, "{bad}: {v}");
        assert_eq!(v["error"]["code"], "bad_request");
        assert!(
            v["error"]["message"]
                .as_str()
                .unwrap()
                .contains("max_rating must be one of"),
            "{v}"
        );
    }
    // Before any cap, the child sees everything.
    assert_eq!(kid.titles(&movies).await, all_films);

    // ------------------------------------------------ capped at PG
    for lib in [&libs["movies"], &libs["shows"], &libs["audiobooks"]] {
        let (s, v) = adult.grant(lib, &kid_profile, json!("pg")).await;
        assert_eq!(s, 204, "{v}");
    }
    let (cap,): (Option<String>,) = sqlx::query_as(
        "SELECT max_rating FROM library_access WHERE profile_id = $1 AND library_id = $2",
    )
    .bind(Uuid::parse_str(&kid_profile).unwrap())
    .bind(Uuid::parse_str(&libs["movies"]).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        cap.as_deref(),
        Some("PG"),
        "stored in the ladder's spelling"
    );

    // Lists: above the cap, or unrated, is gone.
    assert_eq!(
        kid.titles(&movies).await,
        strs(&["Family Film", "Kids Film"])
    );
    assert_eq!(kid.titles(&shows).await, strs(&["Kid Show"]));
    // The filters don't name a rating the child can't see (D127).
    let filters = format!("/api/v1/libraries/{}/filters", libs["movies"]);
    assert_eq!(kid.get(&filters).await["ratings"], json!(["G", "PG"]));
    assert!(adult.get(&filters).await["ratings"]
        .as_array()
        .unwrap()
        .contains(&json!("R")));
    // The grown-up's profile is untouched.
    assert_eq!(adult.titles(&movies).await, all_films);
    assert_eq!(
        adult.titles(&shows).await,
        strs(&["Grown Show", "Kid Show"])
    );

    // The item page: hidden is 404, as with no grant; an episode and a
    // season follow their series.
    for id in [
        &adult_film,
        &teen_film,
        &mystery_film,
        &grown_show,
        &grown_ep,
        &hidden_extra,
        &bloopers,
    ] {
        let (s, v) = kid
            .req(Method::GET, &format!("/api/v1/items/{id}"), None)
            .await;
        assert_eq!(s, 404, "{id}: {v}");
        assert_eq!(v["error"]["code"], "not_found");
        assert_eq!(adult.status(&format!("/api/v1/items/{id}")).await, 200);
    }
    let page = kid.get(&format!("/api/v1/items/{kid_ep}")).await;
    assert_eq!(page["kind"], "episode");
    let page = kid.get(&format!("/api/v1/items/{kids_film}")).await;
    assert_eq!(titles_of(&page["similar"]), strs(&["Family Film"]));
    let page = adult.get(&format!("/api/v1/items/{kids_film}")).await;
    assert_eq!(page["similar"].as_array().unwrap().len(), 4);

    // D187: a collection has the films a profile may open, in the order they
    // came out. One film is none, and then nothing names it.
    sqlx::query(
        "INSERT INTO film_collections (tmdb_id, name, poster_url)
         VALUES (71, 'Pier Collection', NULL), (70, 'harbour Collection', 'ftp://nowhere')",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (title, tmdb, collection, day) in [
        ("Family Film", 1, 70, "2021-11-01"),
        ("Kids Film", 2, 70, "2021-05-01"),
        ("Adult Film", 3, 70, "2021-07-01"),
        ("Mystery Film", 4, 71, "2017-01-01"),
        ("Teen Film", 5, 71, "2019-01-01"),
    ] {
        sqlx::query(
            "WITH film AS (UPDATE media_items SET tmdb_id = $2 WHERE title = $1 RETURNING id)
             INSERT INTO film_collection_items (item_id, collection_id, released_on)
             SELECT id, $3, $4::text::date FROM film",
        )
        .bind(title)
        .bind(tmdb as i64)
        .bind(collection as i64)
        .bind(day)
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO images (item_id, kind, variant, path)
         SELECT id, 'poster', 'original', 'teen.jpg' FROM media_items WHERE title = 'Teen Film'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let in_order = |films: &Value| -> Vec<String> {
        let films = films.as_array().unwrap().iter();
        films.map(|f| f["title"].as_str().unwrap().into()).collect()
    };
    let page = |id: i64| format!("/api/v1/film-collections/{id}");
    let kids_page = format!("/api/v1/items/{kids_film}");
    let whole = ["Kids Film", "Adult Film", "Family Film"];
    assert_eq!(
        adult.get(&filters).await["collections"],
        json!([
            {"id": 70, "name": "harbour Collection", "film_count": 3,
             "picture": "film-collections/70/artwork"},
            {"id": 71, "name": "Pier Collection", "film_count": 2,
             "picture": format!("items/{teen_film}/artwork/poster?v=w300")},
        ])
    );
    let none = format!("/api/v1/libraries/{}/filters", libs["shows"]);
    assert_eq!(adult.get(&none).await["collections"], json!([]));
    assert_eq!(in_order(&adult.get(&page(70)).await["items"]), whole);
    // A film's page has the others.
    let its = &adult.get(&kids_page).await["collection"];
    assert_eq!(its["name"], "harbour Collection");
    assert_eq!(its["film_count"], 3);
    assert_eq!(in_order(&its["items"]), whole[1..]);
    // Its row stands above "More like this", which leaves its films out.
    let more = adult
        .get(&format!("/api/v1/recommendations?seed={kids_film}"))
        .await;
    assert_eq!(
        titles_of(&more[0]["items"]),
        strs(&["Mystery Film", "Teen Film"])
    );

    let theirs = kid.get(&page(70)).await;
    assert_eq!(in_order(&theirs["items"]), ["Kids Film", "Family Film"]);
    assert_eq!(theirs["film_count"], 2);
    let list = kid.get(&filters).await;
    assert_eq!(list["collections"].as_array().unwrap().len(), 1, "{list}");
    assert_eq!(kid.status(&page(71)).await, 404);
    // Its films by its name, though none has it in the title.
    let found = kid.get("/api/v1/search?q=harbour").await;
    assert_eq!(
        titles_of(&found["items"]),
        strs(&["Family Film", "Kids Film"])
    );
    let found = kid.get("/api/v1/search?q=collection").await;
    assert_eq!(found["items"], json!([]));

    // Two copies of one film are none either.
    for alone in [
        "UPDATE media_items SET tmdb_id = 2 WHERE title = 'Family Film'",
        "DELETE FROM film_collection_items
         WHERE item_id = (SELECT id FROM media_items WHERE title = 'Family Film')",
    ] {
        sqlx::query(alone).execute(&pool).await.unwrap();
        assert_eq!(kid.get(&filters).await["collections"], json!([]));
        assert_eq!(kid.get(&kids_page).await["collection"], Value::Null);
        for id in [70, 71, 72] {
            for path in [page(id), format!("{}/artwork", page(id))] {
                assert_eq!(kid.status(&path).await, 404, "{path}");
            }
        }
    }

    // Playback-info, the stream and the artwork.
    assert_eq!(
        kid.status(&format!("/api/v1/items/{adult_film}/playback-info"))
            .await,
        404
    );
    assert_eq!(
        kid.status(&format!("/api/v1/items/{grown_ep}/playback-info"))
            .await,
        404
    );
    assert_eq!(
        kid.status(&format!("/api/v1/items/{kids_film}/playback-info"))
            .await,
        200
    );
    let s = kid.status(&format!("/api/v1/stream/{adult_file}")).await;
    assert!(s == 401 || s == 404, "the hidden film's stream: {s}");
    let s = kid.status(&format!("/api/v1/stream/{kids_file}")).await;
    assert!(s == 200 || s == 206, "the allowed film's stream: {s}");
    assert_eq!(
        kid.status(&format!("/api/v1/items/{adult_film}/artwork/poster"))
            .await,
        404
    );
    assert_eq!(
        kid.status(&format!("/api/v1/items/{kids_film}/artwork/poster"))
            .await,
        200
    );

    // D188: a film's page has the extras that are here, the trailer first,
    // each with a picture taken from it.
    sqlx::query("UPDATE media_items SET available = false WHERE title = 'Gone'")
        .execute(&pool)
        .await
        .unwrap();
    let page = kid.get(&kids_page).await;
    let extras: Vec<Value> = page["extras"].as_array().unwrap().to_vec();
    let read = |e: &Value| json!([e["title"], e["what"], e["user_state"]["position_ms"]]);
    assert_eq!(
        extras.iter().map(read).collect::<Vec<_>>(),
        [
            json!(["Trailer", "Trailer", 0]),
            json!(["Another Film", "Extra", 1000])
        ]
    );
    assert!(extras[0]["duration_ms"].as_i64().unwrap() >= 2000);
    assert_eq!(page["children"], json!([]));
    let page = kid.get(&format!("/api/v1/items/{extra}")).await;
    assert_eq!(page["series_title"], "Kids Film");
    let still = |id: &str| format!("/api/v1/items/{id}/artwork/still?v=w780");
    let trailer = extras[0]["id"].as_str().unwrap();
    let picture = extras[0]["wide_artwork"].as_str().unwrap();
    assert_eq!(format!("/api/v1/{picture}"), still(trailer));
    let shown = kid.http.get(format!("{base}{}", still(trailer)));
    let shown = shown.header("cookie", &kid.cookie).send().await.unwrap();
    assert_eq!(shown.status(), 200);
    assert_eq!(shown.headers()["content-type"], "image/jpeg");
    let picture = shown.bytes().await.unwrap();
    assert!(picture.starts_with(&[0xff, 0xd8]));
    assert!(picture.len() > 2000, "a black one: {} bytes", picture.len());
    // An episode without a still doesn't get one that way.
    for (who, id, want) in [
        (&kid, &kid_ep, 404),
        (&kid, &hidden_extra, 404),
        (&kid, &bloopers, 404),
        (&adult, &hidden_extra, 200),
    ] {
        assert_eq!(who.status(&still(id)).await, want, "{id}");
    }
    for (who, want) in [(&kid, 404), (&adult, 200)] {
        let plan = format!("/api/v1/items/{hidden_extra}/playback-info");
        assert_eq!(who.status(&plan).await, want);
    }
    let play = json!({"item_id": extra, "file_id": file_of(extra.clone()).await});
    let (s, v) = kid
        .req(Method::POST, "/api/v1/playback/start", Some(play))
        .await;
    assert_eq!(s, 200, "{v}");
    let activity = adult.get("/api/v1/admin/activity?category=playback").await;
    assert_eq!(
        activity["entries"][0]["summary"],
        "jordan started playing Kids Film · Another Film"
    );

    let genres = "/api/v1/recommendations/genres";
    assert_eq!(
        kid.req(Method::PUT, genres, Some(json!(["unknown"])))
            .await
            .0,
        400
    );
    assert_eq!(
        kid.req(Method::PUT, genres, Some(json!(["Drama"]))).await.0,
        204
    );
    assert!(kid
        .get(genres)
        .await
        .as_array()
        .unwrap()
        .contains(&json!({"genre":"Drama","selected":true})));
    let rows = kid.get("/api/v1/recommendations").await;
    assert!(rows
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["kind"] == "genres" && row["seed"] == "Drama"));
    let popular = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "popular")
        .unwrap();
    assert!(titles_of(&popular["items"]).contains(&"Family Film".to_owned()));
    let family = popular["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"] == "Family Film")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let impression = popular["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == family)
        .unwrap()["impression"]
        .as_str()
        .unwrap();
    let open = format!("/api/v1/recommendations/{impression}/open");
    let stats = "/api/v1/admin/recommendations";
    assert_eq!(adult.req(Method::POST, &open, None).await.0, 204);
    assert!(adult
        .get(stats)
        .await
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["opens"] == 0));
    for _ in 0..2 {
        assert_eq!(kid.req(Method::POST, &open, None).await.0, 204);
    }
    let path = format!("/api/v1/items/{family}/feedback");
    let hidden = format!("/api/v1/items/{adult_film}/feedback");
    assert_eq!(
        kid.req(Method::PUT, &hidden, Some(json!({"signal":"up"})))
            .await
            .0,
        404
    );
    assert_eq!(kid.req(Method::DELETE, &hidden, None).await.0, 404);
    assert_eq!(
        kid.req(Method::PUT, &path, Some(json!({"signal":"other"})))
            .await
            .0,
        400
    );
    for signal in ["up", "down", "not_interested"] {
        assert_eq!(
            kid.req(Method::PUT, &path, Some(json!({"signal":signal})))
                .await
                .0,
            204
        );
        assert_eq!(kid.get("/api/v1/feedback").await[family], signal);
        assert_eq!(
            kid.get("/api/v1/recommendations")
                .await
                .to_string()
                .contains(family),
            signal == "up"
        );
        assert!(adult.get("/api/v1/feedback").await[family].is_null());
    }
    assert_eq!(kid.req(Method::DELETE, &path, None).await.0, 204);
    assert!(kid
        .get("/api/v1/recommendations")
        .await
        .to_string()
        .contains(family));
    assert!(!rows.to_string().contains(&adult_film.to_string()));
    assert_eq!(
        kid.get(&format!("/api/v1/recommendations?seed={adult_film}"))
            .await,
        json!([])
    );
    // Home: continue watching, recently added, the tiles, Latest.
    // Extras that came after their film don't make it new.
    sqlx::query(
        "UPDATE media_items SET created_at = now() - interval '1 day' WHERE title = 'Kids Film'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let home = kid.get("/api/v1/home").await;
    assert_eq!(titles_of(&home["continue_watching"]), strs(&["Kids Film"]));
    let mut recent = titles_of(&home["recently_added"]);
    recent.retain(|t| t != "A Book");
    assert_eq!(recent, strs(&["Family Film", "Kid Show", "Kids Film"]));
    for tile in home["libraries"].as_array().unwrap() {
        let want = match tile["kind"].as_str().unwrap() {
            "movies" => 2,
            "shows" => 1,
            _ => 1,
        };
        assert_eq!(tile["item_count"], want, "{tile}");
    }
    let mut latest: Vec<&Value> = Vec::new();
    for rail in home["latest"].as_array().unwrap() {
        latest.extend(rail["items"].as_array().unwrap());
    }
    let latest: Vec<&Value> = latest.iter().map(|item| &item["title"]).collect();
    assert_eq!(latest, ["A Book", "Family Film", "Kids Film", "Kid Show"]);
    // Search.
    let found = kid.get("/api/v1/search?q=Film").await;
    assert_eq!(
        titles_of(&found["items"]),
        strs(&["Family Film", "Kids Film"])
    );
    let found = adult.get("/api/v1/search?q=Film").await;
    assert_eq!(titles_of(&found["items"]), all_films);

    // Audiobooks carry no rating: the cap leaves them alone.
    let books = kid.get("/api/v1/audiobooks").await;
    let books = books["items"].as_array().or(books.as_array()).cloned();
    assert_eq!(books.map(|b| b.len()), Some(1));

    // A higher cap shows more: R lets everything rated through, but the
    // unrated film stays hidden.
    let (s, _) = adult.grant(&libs["movies"], &kid_profile, json!("R")).await;
    assert_eq!(s, 204);
    assert_eq!(
        kid.titles(&movies).await,
        strs(&["Adult Film", "Family Film", "Kids Film", "Teen Film"])
    );
    // No cap: everything is back.
    let (s, _) = adult
        .grant(&libs["movies"], &kid_profile, Value::Null)
        .await;
    assert_eq!(s, 204);
    assert_eq!(kid.titles(&movies).await, all_films);
    assert_eq!(
        kid.status(&format!("/api/v1/items/{mystery_film}")).await,
        200
    );

    let viewer = Uuid::parse_str(&kid_profile).unwrap();
    sqlx::query("UPDATE media_items SET available=false WHERE id=$1")
        .bind(Uuid::parse_str(family).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    assert!(!kid
        .get("/api/v1/recommendations")
        .await
        .to_string()
        .contains(family));
    sqlx::query("UPDATE media_items SET available=true WHERE id=$1")
        .bind(Uuid::parse_str(family).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    assert!(kid
        .get("/api/v1/recommendations")
        .await
        .to_string()
        .contains(family));
    sqlx::query("INSERT INTO user_data(profile_id,item_id,played,last_played_at) SELECT $1,id,true,now() FROM recommendation_titles($1) WHERE kind='movie' ON CONFLICT(profile_id,item_id) DO UPDATE SET played=true,last_played_at=now()")
        .bind(viewer).execute(&pool).await.unwrap();
    assert!(!kid
        .get("/api/v1/recommendations")
        .await
        .to_string()
        .contains(family));
    let metrics = adult.get(stats).await;
    assert!(metrics
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["rail"] == "popular" && r["opens"] == 1 && r["plays"] == 1));
    let (status, trials) = adult.req(Method::POST, stats, None).await;
    assert_eq!(status, 200, "{trials}");
    assert_eq!(trials, json!([[0.0, 5, 5], [0.5, 5, 5], [1.0, 5, 5]]));

    // Twenty stronger titles win on quality but lose the UUID tie-break.
    // Leaking the held-out Drama watches into affinity would reverse that result.
    sqlx::query("DELETE FROM genre_picks WHERE profile_id=$1")
        .bind(viewer)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE media_items SET vote_average=1 WHERE kind='movie'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("WITH added AS (
        INSERT INTO media_items(id,library_id,kind,stable_key,title,sort_title,tmdb_id,vote_average,available)
        SELECT ('ffffffff-ffff-ffff-ffff-'||lpad(n::text,12,'0'))::uuid,library_id,'movie',
            'trial-'||n,'Trial','Trial',90000+n,10,true FROM media_items,generate_series(1,20) n WHERE id=$1
        RETURNING id,tmdb_id)
        INSERT INTO tmdb_recommendations(item_id,tmdb_id,keywords,vote_count,recommended,similar_ids)
        SELECT id,tmdb_id,'{}',2000,'{}','{}' FROM added")
        .bind(Uuid::parse_str(family).unwrap()).execute(&pool).await.unwrap();
    let (_, trials) = adult.req(Method::POST, stats, None).await;
    assert_eq!(trials, json!([[0.0, 5, 5], [0.5, 0, 5], [1.0, 0, 5]]));

    let _ = std::fs::remove_dir_all(&root);
}

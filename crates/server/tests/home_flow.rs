//! End-to-end Home flow against a real Postgres (UI8): the
//! library tile row and the per-library Latest rails on
//! `GET /api/v1/home`, and the two new rail ids on the profile.
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL to a
//! throwaway database and run `cargo test -- --ignored`.
//! The database is migrated fresh by the server code itself.

use std::net::SocketAddr;

use parlour_server::config::Config;
use parlour_server::http::AppState;
use serde_json::{json, Value};
use uuid::Uuid;

fn test_config(url: &str) -> Config {
    let mut vars = std::collections::HashMap::new();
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
    ) -> (reqwest::StatusCode, Value, Option<String>) {
        let mut rb = self.http.request(method, format!("{}{path}", self.base));
        if let Some(c) = cookie {
            rb = rb.header("Cookie", format!("parlour_session={c}"));
        }
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let res = rb.send().await.expect("request");
        let status = res.status();
        let set_cookie = res
            .headers()
            .get("set-cookie")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| {
                s.split(';')
                    .next()
                    .and_then(|kv| kv.split_once('='))
                    .map(|(_, v)| v.to_string())
            });
        let text = res.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        (status, value, set_cookie)
    }

    async fn login(
        &self,
        username: &str,
        password: &str,
    ) -> (reqwest::StatusCode, Value, Option<String>) {
        self.req(
            reqwest::Method::POST,
            "/api/v1/auth/login",
            None,
            Some(json!({"username": username, "password": password})),
        )
        .await
    }
}

async fn library(pool: &sqlx::PgPool, name: &str, kind: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO libraries (name, kind) VALUES ($1, $2) RETURNING id")
        .bind(name)
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Insert an item created `hours_ago` hours in the past.
async fn item(
    pool: &sqlx::PgPool,
    library: Uuid,
    parent: Option<Uuid>,
    kind: &str,
    title: &str,
    hours_ago: i32,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO media_items (library_id, parent_id, kind, stable_key, title, sort_title, created_at)
         VALUES ($1, $2, $3, $4, $5, $5, now() - make_interval(hours => $6))
         RETURNING id",
    )
    .bind(library)
    .bind(parent)
    .bind(kind)
    .bind(format!("{kind}:{title}"))
    .bind(title)
    .bind(hours_ago)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn image(pool: &sqlx::PgPool, item: Uuid, kind: &str, path: &str) {
    sqlx::query("INSERT INTO images (item_id, kind, path) VALUES ($1, $2, $3)")
        .bind(item)
        .bind(kind)
        .bind(path)
        .execute(pool)
        .await
        .unwrap();
}

fn titles(items: &Value) -> Vec<&str> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn home_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test db url");
    let cfg = test_config(&url);
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");

    let state = AppState::new(pool.clone(), None, false);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            parlour_server::http::router(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = Client {
        http: reqwest::Client::new(),
        base: format!("http://{addr}"),
    };
    use reqwest::Method;

    let (status, body, cookie) = client.login("jordan", "admin-pass-123").await;
    assert_eq!(status, 200, "{body}");
    let cookie = cookie.expect("session cookie");
    let c = Some(cookie.as_str());
    let profile_str = body["profiles"][0]["id"].as_str().unwrap().to_string();
    let profile = Uuid::parse_str(&profile_str).unwrap();

    // The two UI8 rails are known to the profile: the tile row
    // first and the Latest group last of the video rails (AB8's book
    // shelves follow), all visible by default.
    let rails: Vec<&str> = body["profiles"][0]["home_rails"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        rails,
        [
            "libraries",
            "continue_watching",
            "next_up",
            "on_now",
            "recommendations",
            "recently_added",
            "latest",
            // AB8: the audiobook shelves follow.
            "continue_listening",
            "continue_series",
            "recently_added_books",
            "recent_series",
            "discover_books",
            "listen_again",
            "newest_authors",
        ]
    );

    // Home needs a profile.
    let (status, _, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(status, 400);
    let (status, _, _) = client
        .req(
            Method::POST,
            &format!("/api/v1/profiles/{profile_str}/select"),
            c,
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 200);

    // Nothing granted yet: no tiles, no Latest rails.
    let (status, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(status, 200, "{home}");
    assert_eq!(home["libraries"], json!([]));
    assert_eq!(home["latest"], json!([]));

    // Seed: Films (movies), Shows (shows), an empty library, and a
    // library this profile cannot see.
    let films = library(&pool, "Films", "movies").await;
    let shows = library(&pool, "Shows", "shows").await;
    let empty = library(&pool, "Archive", "movies").await;
    let hidden = library(&pool, "Private", "movies").await;
    for lib in [films, shows, empty] {
        sqlx::query("INSERT INTO library_access (profile_id, library_id) VALUES ($1, $2)")
            .bind(profile)
            .bind(lib)
            .execute(&pool)
            .await
            .unwrap();
    }

    let old_film = item(&pool, films, None, "movie", "Old Film", 72).await;
    let new_film = item(&pool, films, None, "movie", "New Film", 24).await;
    for n in 0..18 {
        item(
            &pool,
            films,
            None,
            "movie",
            &format!("Filler {n:02}"),
            720 + n,
        )
        .await;
    }
    // Old Film has real backdrop art; New Film's is still pending,
    // so the tile uses Old Film's.
    image(
        &pool,
        old_film,
        "backdrop",
        "/artwork/old-film-backdrop.jpg",
    )
    .await;
    image(
        &pool,
        new_film,
        "backdrop",
        "pending:https://example.invalid/b.jpg",
    )
    .await;

    // Show A is old but just got a new episode; Show B is newer
    // as a series but nothing has been added to it since.
    let show_a = item(&pool, shows, None, "series", "Show A", 240).await;
    let season = item(&pool, shows, Some(show_a), "season", "Show A Season 1", 240).await;
    item(&pool, shows, Some(season), "episode", "Show A S01E02", 1).await;
    item(&pool, shows, None, "series", "Show B", 48).await;

    item(&pool, hidden, None, "movie", "Secret Film", 0).await;

    let (status, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(status, 200, "{home}");

    // Tile row: every visible library by name, with counts and art.
    let tiles = home["libraries"].as_array().unwrap();
    let names: Vec<&str> = tiles.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Archive", "Films", "Shows"], "{home}");
    assert_eq!(tiles[0]["item_count"], 0);
    assert_eq!(tiles[0]["art_item_id"], Value::Null);
    assert_eq!(tiles[1]["kind"], "movies");
    assert_eq!(tiles[1]["item_count"], 20);
    assert_eq!(tiles[1]["art_item_id"], old_film.to_string());
    assert_eq!(
        tiles[2]["item_count"], 2,
        "seasons/episodes are not counted"
    );
    assert_eq!(tiles[2]["art_item_id"], Value::Null);

    // Latest: one rail per non-empty library, in tile order.
    let latest = home["latest"].as_array().unwrap();
    let rail_names: Vec<&str> = latest
        .iter()
        .map(|r| r["library_name"].as_str().unwrap())
        .collect();
    assert_eq!(rail_names, ["Films", "Shows"], "{home}");
    assert_eq!(latest[0]["library_id"], films.to_string());
    assert_eq!(latest[0]["library_kind"], "movies");
    let film_titles = titles(&latest[0]["items"]);
    assert_eq!(film_titles.len(), 16, "capped per library");
    assert_eq!(&film_titles[..3], ["New Film", "Old Film", "Filler 00"]);
    // A new episode lifts its series; only top-level items appear.
    assert_eq!(titles(&latest[1]["items"]), ["Show A", "Show B"]);

    // Nothing from the library the profile cannot see, anywhere.
    let all = home.to_string();
    assert!(!all.contains("Secret Film"), "{all}");
    assert!(!all.contains("Private"), "{all}");
    assert!(!all.contains(&hidden.to_string()), "{all}");

    // UI11: Continue Watching and Next Up rows say which show an
    // episode belongs to and whose poster to draw — the series'
    // when it has one, else the item's own, else null.
    let show_a_ep2 =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM media_items WHERE title = 'Show A S01E02'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let show_a_ep1 = item(&pool, shows, Some(season), "episode", "Show A S01E01", 2).await;
    let show_b = sqlx::query_scalar::<_, Uuid>("SELECT id FROM media_items WHERE title = 'Show B'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let season_b = item(&pool, shows, Some(show_b), "season", "Show B Season 1", 48).await;
    let show_b_ep1 = item(&pool, shows, Some(season_b), "episode", "Show B S01E01", 48).await;
    for (id, s, e) in [(show_a_ep1, 1, 1), (show_a_ep2, 1, 2), (show_b_ep1, 1, 1)] {
        sqlx::query("UPDATE media_items SET season_number = $2, episode_number = $3 WHERE id = $1")
            .bind(id)
            .bind(s)
            .bind(e)
            .execute(&pool)
            .await
            .unwrap();
    }
    image(&pool, show_a, "poster", "/artwork/show-a-poster.jpg").await;
    image(
        &pool,
        show_b,
        "poster",
        "pending:https://example.invalid/p.jpg",
    )
    .await;
    image(&pool, old_film, "poster", "/artwork/old-film-poster.jpg").await;
    // A tile's wide picture: the series' backdrop until the episode has a
    // still of its own. One still being fetched is no picture.
    image(&pool, show_b, "backdrop", "/artwork/show-b-backdrop.jpg").await;
    image(&pool, show_b_ep1, "still", "pending:still:original").await;
    // Show A E1 watched (so E2 is Next Up); Show B E1 and Old Film
    // are part-way through (Continue Watching, newest first).
    for (id, played, position, mins_ago) in [
        (show_a_ep1, true, 0_i64, 30),
        (show_b_ep1, false, 60_000, 10),
        (old_film, false, 90_000, 20),
    ] {
        sqlx::query(
            "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, played,
                                    last_played_at)
             VALUES ($1, $2, $3, 1200000, $4, now() - make_interval(mins => $5))",
        )
        .bind(profile)
        .bind(id)
        .bind(position)
        .bind(played)
        .bind(mins_ago)
        .execute(&pool)
        .await
        .unwrap();
    }
    let (status, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(status, 200, "{home}");
    let cw = home["continue_watching"].as_array().unwrap();
    assert_eq!(
        titles(&home["continue_watching"]),
        ["Show B S01E01", "Old Film"],
        "{home}"
    );
    assert_eq!(cw[0]["series_title"], "Show B");
    assert_eq!(
        cw[0]["poster_item_id"],
        Value::Null,
        "a pending series poster is no poster, and the episode has none"
    );
    assert_eq!(cw[0]["season_number"], 1);
    assert_eq!(cw[0]["episode_number"], 1);
    assert_eq!(cw[1]["series_title"], Value::Null, "a movie has no series");
    assert_eq!(cw[1]["poster_item_id"], old_film.to_string());
    assert_eq!(
        cw[0]["wide_artwork"],
        format!("items/{show_b}/artwork/backdrop?v=w780")
    );
    assert_eq!(cw[0]["duration_ms"], 1_200_000);
    assert_eq!(
        cw[1]["wide_artwork"],
        format!("items/{old_film}/artwork/backdrop?v=w780")
    );
    let next_up = home["next_up"].as_array().unwrap();
    assert_eq!(titles(&home["next_up"]), ["Show A S01E02"], "{home}");
    assert_eq!(next_up[0]["series_title"], "Show A");
    assert_eq!(next_up[0]["poster_item_id"], show_a.to_string());

    image(&pool, show_b_ep1, "still", "/artwork/show-b-s1e1.jpg").await;
    let (_, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(
        home["continue_watching"][0]["wide_artwork"],
        format!("items/{show_b_ep1}/artwork/still?v=w780")
    );

    // D134: once a file holding episodes 1 to 3 is watched, 4 is next.
    let show_a_ep4 = item(&pool, shows, Some(season), "episode", "Show A S01E04", 2).await;
    for (id, number, end) in [(show_a_ep1, 1, Some(3)), (show_a_ep4, 4, None::<i32>)] {
        sqlx::query(
            "UPDATE media_items SET season_number = 1, episode_number = $2,
                 episode_number_end = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(number)
        .bind(end)
        .execute(&pool)
        .await
        .unwrap();
    }
    let (_, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(titles(&home["next_up"]), ["Show A S01E04"], "{home}");

    // D163: a library says what is left of each title. Of Show A, E1 is
    // watched, E2 and E4 aren't, and an episode whose file is gone doesn't
    // count. Show B's only episode is part-way through.
    let gone = item(&pool, shows, Some(season), "episode", "Show A S01E05", 2).await;
    sqlx::query("UPDATE media_items SET available = (id <> $1), sort_title = lower(sort_title) WHERE library_id = $2")
        .bind(gone)
        .bind(shows)
        .execute(&pool)
        .await
        .unwrap();
    let list = format!("/api/v1/libraries/{shows}/items");
    let left = |list: &Value| -> Vec<(String, Value, bool)> {
        let rows = list.as_array().unwrap().iter();
        rows.map(|i| {
            (
                i["title"].as_str().unwrap().to_string(),
                i["unwatched_episodes"].clone(),
                i["user_state"]["played"].as_bool().unwrap(),
            )
        })
        .collect()
    };
    let (_, all, _) = client.req(Method::GET, &list, c, None).await;
    assert_eq!(
        left(&all),
        [
            ("Show A".to_string(), json!(2), false),
            ("Show B".to_string(), json!(1), false)
        ],
        "{all}"
    );
    let (_, detail, _) = client
        .req(Method::GET, &format!("/api/v1/items/{show_a}"), c, None)
        .await;
    assert_eq!(detail["unwatched_episodes"], 2);
    assert_eq!(detail["children"][0]["unwatched_episodes"], 2, "{detail}");
    let (_, episodes, _) = client
        .req(Method::GET, &format!("/api/v1/items/{season_b}"), c, None)
        .await;
    let episode = &episodes["children"][0];
    assert_eq!(episode["user_state"]["position_ms"], 60_000, "{episode}");
    assert_eq!(
        episode["wide_artwork"],
        format!("items/{show_b_ep1}/artwork/still?v=w780")
    );
    // The last episode watched, the show is: it leaves "unwatched".
    let (status, _, _) = client
        .req(
            Method::POST,
            &format!("/api/v1/items/{show_b_ep1}/mark"),
            c,
            Some(json!({"played": true})),
        )
        .await;
    assert_eq!(status, 200);
    let (_, all, _) = client.req(Method::GET, &list, c, None).await;
    assert_eq!(left(&all)[1], ("Show B".to_string(), json!(0), true));
    let (_, watched, _) = client
        .req(Method::GET, &format!("/api/v1/items/{season_b}"), c, None)
        .await;
    assert_eq!(watched["user_state"]["played"], true, "{watched}");
    let (_, some, _) = client
        .req(Method::GET, &format!("{list}?unwatched=true"), c, None)
        .await;
    assert_eq!(titles(&some), ["Show A"]);
    // D165: marking a show marks its episodes, the one without a row too,
    // and leaves the other show alone. A season does the same for its own.
    let mark = |id: Uuid, body: Value| {
        let (client, path) = (&client, format!("/api/v1/items/{id}/mark"));
        async move { client.req(Method::POST, &path, c, Some(body)).await }
    };
    let (status, state, _) = mark(show_a, json!({"played": true})).await;
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["played"], true);
    let (_, state, _) = mark(season_b, json!({"played": false})).await;
    assert_eq!(state["played"], false);
    let (_, all, _) = client.req(Method::GET, &list, c, None).await;
    assert_eq!(
        left(&all),
        [
            ("Show A".to_string(), json!(0), true),
            ("Show B".to_string(), json!(1), false)
        ],
        "{all}"
    );
    let (_, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(
        titles(&home["continue_watching"]),
        ["Old Film"],
        "B starts afresh"
    );
    // A favourite show, and the list of favourites.
    let (_, state, _) = mark(show_b, json!({"favorite": true})).await;
    assert_eq!(
        (&state["is_favorite"], &state["played"]),
        (&json!(true), &json!(false))
    );
    let (_, some, _) = client
        .req(Method::GET, &format!("{list}?favorite=true"), c, None)
        .await;
    assert_eq!(titles(&some), ["Show B"]);

    // The letter index starts the list further down, in title order only.
    sqlx::query("UPDATE media_items SET sort_title = 'harbour' WHERE id = $1")
        .bind(show_a)
        .execute(&pool)
        .await
        .unwrap();
    for (from, expected) in [("h", 2), ("I", 1), ("t", 0)] {
        let (_, some, _) = client
            .req(Method::GET, &format!("{list}?from={from}"), c, None)
            .await;
        assert_eq!(some.as_array().unwrap().len(), expected, "{from}: {some}");
    }
    for bad in ["from=5", "from=h&sort=year"] {
        let (status, _, _) = client
            .req(Method::GET, &format!("{list}?{bad}"), c, None)
            .await;
        assert_eq!(status, 400, "{bad}");
    }

    // Next Up has one tile a show, whatever season it is at: the episode
    // after the furthest one watched that has a file. Last watched is first.
    for (show, seasons, episodes, watched, days_ago) in [
        ("Long", 1..=3, 3, vec![(1, 1)], 10),
        ("Gap", 1..=1, 4, vec![(1, 1), (1, 3)], 2),
        ("Late", 5..=5, 3, vec![(5, 1)], 1),
    ] {
        let series = item(&pool, shows, None, "series", show, 500).await;
        for s in seasons {
            let title = format!("{show} {s}");
            let season = item(&pool, shows, Some(series), "season", &title, 500).await;
            for e in 1..=episodes {
                let title = format!("{show} {s}x{e}");
                let id = item(&pool, shows, Some(season), "episode", &title, 500).await;
                sqlx::query(
                    "UPDATE media_items SET season_number = $2, episode_number = $3,
                         available = title <> 'Late 5x2' WHERE id = $1",
                )
                .bind(id)
                .bind(s)
                .bind(e)
                .execute(&pool)
                .await
                .unwrap();
                if watched.contains(&(s, e)) {
                    sqlx::query(
                        "INSERT INTO user_data (profile_id, item_id, played, last_played_at)
                         VALUES ($1, $2, true, now() - make_interval(days => $3))",
                    )
                    .bind(profile)
                    .bind(id)
                    .bind(days_ago)
                    .execute(&pool)
                    .await
                    .unwrap();
                }
            }
        }
    }
    let (_, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(
        titles(&home["next_up"]),
        ["Late 5x3", "Gap 1x4", "Long 1x2"],
        "{home}"
    );

    // So has Continue Watching: the episode watched last, whatever its
    // season, and none once that is finished. Another profile's viewing of
    // the show changes nothing.
    let other = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO profiles (user_id, name) SELECT user_id, 'Other' FROM profiles WHERE id = $1
         RETURNING id",
    )
    .bind(profile)
    .fetch_one(&pool)
    .await
    .unwrap();
    for (who, title, minutes_ago) in [
        (profile, "Long 1x3", 30),
        (profile, "Long 2x1", 5),
        (other, "Long 2x2", 1),
        (profile, "Gap 1x2", 3 * 24 * 60),
        (profile, "Late 5x3", 60),
    ] {
        sqlx::query(
            "INSERT INTO user_data (profile_id, item_id, position_ms, duration_ms, last_played_at)
             SELECT $1, id, 60000, 1200000, now() - make_interval(mins => $3)
             FROM media_items WHERE title = $2",
        )
        .bind(who)
        .bind(title)
        .bind(minutes_ago)
        .execute(&pool)
        .await
        .unwrap();
    }
    let (_, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(
        titles(&home["continue_watching"]),
        ["Long 2x1", "Old Film", "Late 5x3"],
        "{home}"
    );
    // Late's next episode is in that row, so Next Up leaves it out.
    assert_eq!(titles(&home["next_up"]), ["Gap 1x4", "Long 1x2"], "{home}");

    // The new rails can be hidden and reordered like the others.
    let (status, body, _) = client
        .req(
            Method::PATCH,
            &format!("/api/v1/profiles/{profile_str}"),
            c,
            Some(json!({"home_rails": [
                {"id": "latest", "visible": true},
                {"id": "libraries", "visible": false},
                {"id": "continue_watching", "visible": false},
            ]})),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["home_rails"][0],
        json!({"id": "latest", "visible": true})
    );
    assert_eq!(
        body["home_rails"][1],
        json!({"id": "libraries", "visible": false})
    );
    // With Continue Watching hidden, Next Up has every show's next episode.
    let (_, home, _) = client.req(Method::GET, "/api/v1/home", c, None).await;
    assert_eq!(
        titles(&home["next_up"]),
        ["Late 5x3", "Gap 1x4", "Long 1x2"],
        "{home}"
    );

    // Signed out is 401.
    let (status, _, _) = client.req(Method::GET, "/api/v1/home", None, None).await;
    assert_eq!(status, 401);
}

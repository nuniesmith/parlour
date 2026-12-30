//! End-to-end search flow against a real Postgres: what search reaches
//! (L11: episodes, podcasts, channels and stations, each under its own
//! access rule), someone's page with what they are in (D186), and
//! recent searches (UI9): `/api/v1/search/recent`
//! records committed searches per profile, dedupes case-insensitively,
//! keeps the newest ten, and never shows or deletes another profile's
//! entries.
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL to a
//! throwaway database and run `cargo test -- --ignored`.
//! The database is migrated fresh by the server code itself.

use std::net::SocketAddr;

use parlour_server::config::Config;
use parlour_server::http::AppState;
use serde_json::{json, Value};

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

fn queries(list: &Value) -> Vec<&str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|r| r["query"].as_str().unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL"]
async fn search_flow() {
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
    let profile = body["profiles"][0]["id"].as_str().unwrap().to_string();
    const RECENT: &str = "/api/v1/search/recent";

    // Recent searches belong to a profile: none selected is a 400.
    let (status, _, _) = client.req(Method::GET, RECENT, c, None).await;
    assert_eq!(status, 400);
    let (status, _, _) = client
        .req(Method::POST, RECENT, c, Some(json!({"query": "dune"})))
        .await;
    assert_eq!(status, 400);

    let select = |id: String| format!("/api/v1/profiles/{id}/select");
    let (status, _, _) = client
        .req(Method::POST, &select(profile.clone()), c, Some(json!({})))
        .await;
    assert_eq!(status, 200);

    // --- Review L11: search reaches episodes, podcasts, channels and
    // stations, each by the rule its own list uses.
    let profile_id: uuid::Uuid = profile.parse().unwrap();
    let library = |name: &'static str, kind: &'static str, granted: bool| {
        let pool = pool.clone();
        async move {
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO libraries (name, kind) VALUES ($1, $2) RETURNING id",
            )
            .bind(name)
            .bind(kind)
            .fetch_one(&pool)
            .await
            .unwrap();
            if granted {
                sqlx::query("INSERT INTO library_access (profile_id, library_id) VALUES ($1, $2)")
                    .bind(profile_id)
                    .bind(id)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
            id
        }
    };
    let item = |lib: uuid::Uuid,
                parent: Option<uuid::Uuid>,
                kind: &'static str,
                title: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, uuid::Uuid>(
                "INSERT INTO media_items (library_id, parent_id, kind, stable_key, title, sort_title,
                                          season_number, episode_number)
                 VALUES ($1, $2, $3, $4, $5, $5, 1, 1) RETURNING id",
            )
            .bind(lib)
            .bind(parent)
            .bind(kind)
            .bind(format!("{kind}:{title}"))
            .bind(title)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let shows = library("Shows", "shows", true).await;
    let series = item(shows, None, "series", "Harbour Lights").await;
    let season = item(shows, Some(series), "season", "Season 1").await;
    item(shows, Some(season), "episode", "The Lighthouse Keeper").await;
    let private = library("Private", "shows", false).await;
    let other = item(private, None, "series", "Elsewhere").await;
    let other_season = item(private, Some(other), "season", "Season 1").await;
    item(private, Some(other_season), "episode", "Lighthouse Blues").await;

    let pods = library("Podcasts", "podcasts", true).await;
    let hidden_pods = library("Their podcasts", "podcasts", false).await;
    for (lib, title, explicit) in [
        (pods, "Lighthouse Hour", false),
        (pods, "Lighthouse After Dark", true),
        (hidden_pods, "Lighthouse Private", false),
    ] {
        sqlx::query(
            "INSERT INTO podcasts (library_id, feed_url, title, sort_title, explicit)
             VALUES ($1, $2, $3, $3, $4)",
        )
        .bind(lib)
        .bind(format!("https://feeds.example/{title}"))
        .bind(title)
        .bind(explicit)
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE profiles SET allow_explicit = false WHERE id = $1")
        .bind(profile_id)
        .execute(&pool)
        .await
        .unwrap();

    let tv = library("TV", "livetv", true).await;
    let radio = library("Radio", "radio", true).await;
    for (lib, number, name, hidden) in [
        (tv, "7", "Lighthouse TV", false),
        (tv, "8", "Lighthouse Hidden", true),
        (radio, "1", "Lighthouse FM", false),
    ] {
        sqlx::query(
            "INSERT INTO livetv_channels (library_id, number, name, hidden) VALUES ($1, $2, $3, $4)",
        )
        .bind(lib)
        .bind(number)
        .bind(name)
        .bind(hidden)
        .execute(&pool)
        .await
        .unwrap();
    }

    // R25-32: a name shows only with something it is in that this profile
    // may open.
    let films = library("Films", "movies", true).await;
    let open = item(films, None, "movie", "Open Water").await;
    let rated = item(films, None, "movie", "Late Shift").await;
    for (film, rating) in [(open, "G"), (rated, "R")] {
        sqlx::query("UPDATE media_items SET content_rating = $2 WHERE id = $1")
            .bind(film)
            .bind(rating)
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE library_access SET max_rating = 'PG' WHERE library_id = $1")
        .bind(films)
        .execute(&pool)
        .await
        .unwrap();
    let books = library("Books", "audiobooks", true).await;
    let book = item(books, None, "audiobook", "Tide Tables").await;
    for (title, year) in [(open, 2001), (book, 2010)] {
        sqlx::query("UPDATE media_items SET year = $2 WHERE id = $1")
            .bind(title)
            .bind(year)
            .execute(&pool)
            .await
            .unwrap();
    }
    for (name, role, title) in [
        ("Mara Keeper", "actor", open),
        ("Mara Keeper", "actor", rated),
        ("Mara Keeper", "actor", other),
        // She wrote it and reads it.
        ("Mara Keeper", "author", book),
        ("Mara Keeper", "narrator", book),
        ("Ivo Keeper", "actor", rated),
        ("Nora Keeper", "actor", other),
    ] {
        sqlx::query(
            "WITH p AS (INSERT INTO people (name) VALUES ($1)
                        ON CONFLICT (name) DO UPDATE SET name = EXCLUDED.name RETURNING id)
             INSERT INTO item_people (item_id, person_id, role) SELECT $3, id, $2 FROM p",
        )
        .bind(name)
        .bind(role)
        .bind(title)
        .execute(&pool)
        .await
        .unwrap();
    }

    let names = |v: &Value, key: &str, field: &str| -> Vec<String> {
        v[key]
            .as_array()
            .unwrap_or_else(|| panic!("{key}: {v}"))
            .iter()
            .map(|r| r[field].as_str().unwrap().to_string())
            .collect()
    };
    let (status, found, _) = client
        .req(Method::GET, "/api/v1/search?q=lighthouse", c, None)
        .await;
    assert_eq!(status, 200, "{found}");
    assert_eq!(
        names(&found, "items", "title"),
        Vec::<String>::new(),
        "top level only"
    );
    assert_eq!(
        names(&found, "episodes", "title"),
        ["The Lighthouse Keeper"]
    );
    assert_eq!(found["episodes"][0]["series_title"], "Harbour Lights");
    assert_eq!(names(&found, "podcasts", "title"), ["Lighthouse Hour"]);
    // The admin sees hidden channels, as on the channel list.
    assert_eq!(
        names(&found, "channels", "name"),
        ["Lighthouse Hidden", "Lighthouse TV"]
    );
    assert_eq!(names(&found, "stations", "name"), ["Lighthouse FM"]);
    assert!(found["podcasts"][0].get("image_path").is_none(), "{found}");
    assert!(found["channels"][0].get("kind").is_none(), "{found}");

    // Anyone else doesn't.
    sqlx::query("UPDATE users SET is_admin = false WHERE username = 'jordan'")
        .execute(&pool)
        .await
        .unwrap();
    let (_, found, _) = client
        .req(Method::GET, "/api/v1/search?q=lighthouse", c, None)
        .await;
    assert_eq!(names(&found, "channels", "name"), ["Lighthouse TV"]);
    sqlx::query("UPDATE users SET is_admin = true WHERE username = 'jordan'")
        .execute(&pool)
        .await
        .unwrap();

    let (status, list, _) = client.req(Method::GET, RECENT, c, None).await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(list, json!([]));

    let (_, found, _) = client
        .req(Method::GET, "/api/v1/search?q=keeper", c, None)
        .await;
    assert_eq!(names(&found, "people", "name"), ["Mara Keeper"]);
    assert_eq!(
        names(&found["people"][0], "items", "title"),
        ["Open Water", "Tide Tables"]
    );

    // D186: her page has the same titles, newest first, with their ticks.
    // Someone in nothing this profile may open has no page.
    sqlx::query("INSERT INTO user_data (profile_id, item_id, played) VALUES ($1, $2, true)")
        .bind(profile_id)
        .bind(open)
        .execute(&pool)
        .await
        .unwrap();
    let people: Vec<(String, uuid::Uuid)> =
        sqlx::query_as("SELECT name, id FROM people ORDER BY name")
            .fetch_all(&pool)
            .await
            .unwrap();
    for (name, id) in &people {
        let page = format!("/api/v1/people/{id}");
        let (status, person, _) = client.req(Method::GET, &page, c, None).await;
        if name == "Mara Keeper" {
            assert_eq!(status, 200, "{person}");
            assert_eq!(
                names(&person, "items", "title"),
                ["Tide Tables", "Open Water"]
            );
            assert_eq!(person["items"][0]["user_state"]["played"], false);
            assert_eq!(person["items"][1]["user_state"]["played"], true);
        } else {
            assert_eq!(status, 404, "{name}: {person}");
        }
    }

    // Recording returns the updated list, newest first, trimmed.
    let (status, list, _) = client
        .req(Method::POST, RECENT, c, Some(json!({"query": "  Dune "})))
        .await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(queries(&list), ["Dune"]);
    let (_, list, _) = client
        .req(Method::POST, RECENT, c, Some(json!({"query": "Arrival"})))
        .await;
    assert_eq!(queries(&list), ["Arrival", "Dune"]);

    // The same search again, in any case, moves to the top with
    // its latest spelling instead of adding a second row.
    let (_, list, _) = client
        .req(Method::POST, RECENT, c, Some(json!({"query": "dune"})))
        .await;
    assert_eq!(queries(&list), ["dune", "Arrival"]);

    // Too short or too long is refused, and nothing is stored.
    for bad in [json!({"query": " a "}), json!({"query": "x".repeat(201)})] {
        let (status, _, _) = client.req(Method::POST, RECENT, c, Some(bad)).await;
        assert_eq!(status, 400);
    }

    // Only the newest ten are kept.
    for n in 0..10 {
        client
            .req(
                Method::POST,
                RECENT,
                c,
                Some(json!({"query": format!("query {n:02}")})),
            )
            .await;
    }
    let (_, list, _) = client.req(Method::GET, RECENT, c, None).await;
    let got = queries(&list);
    assert_eq!(got.len(), 10, "{list}");
    assert_eq!(got[0], "query 09");
    assert_eq!(got[9], "query 00");
    assert!(!got.contains(&"dune") && !got.contains(&"Arrival"));
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM recent_searches")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 10, "older rows are deleted, not just hidden");

    // Forget one.
    let first_id = list[0]["id"].as_str().unwrap().to_string();
    let one = format!("{RECENT}/{first_id}");
    let (status, _, _) = client.req(Method::DELETE, &one, c, None).await;
    assert_eq!(status, 204);
    let (status, _, _) = client.req(Method::DELETE, &one, c, None).await;
    assert_eq!(status, 404);
    let (status, _, _) = client
        .req(Method::DELETE, &format!("{RECENT}/not-a-uuid"), c, None)
        .await;
    assert_eq!(status, 404);
    let (_, list, _) = client.req(Method::GET, RECENT, c, None).await;
    assert_eq!(queries(&list).len(), 9);
    let second_id = list[0]["id"].as_str().unwrap().to_string();

    // A second profile on the same account has its own list and
    // cannot see or delete the first profile's entries.
    let (status, kids, _) = client
        .req(
            Method::POST,
            "/api/v1/profiles",
            c,
            Some(json!({"name": "Kids"})),
        )
        .await;
    assert_eq!(status, 201, "{kids}");
    let kids_id = kids["id"].as_str().unwrap().to_string();
    let (status, _, _) = client
        .req(Method::POST, &select(kids_id), c, Some(json!({})))
        .await;
    assert_eq!(status, 200);
    let (_, list, _) = client.req(Method::GET, RECENT, c, None).await;
    assert_eq!(list, json!([]));
    let (status, _, _) = client
        .req(Method::DELETE, &format!("{RECENT}/{second_id}"), c, None)
        .await;
    assert_eq!(status, 404);
    let (_, list, _) = client
        .req(Method::POST, RECENT, c, Some(json!({"query": "Bluey"})))
        .await;
    assert_eq!(queries(&list), ["Bluey"]);
    // Clearing only clears the active profile's list.
    let (status, _, _) = client.req(Method::DELETE, RECENT, c, None).await;
    assert_eq!(status, 204);
    let (_, list, _) = client.req(Method::GET, RECENT, c, None).await;
    assert_eq!(list, json!([]));

    let (status, _, _) = client
        .req(Method::POST, &select(profile.clone()), c, Some(json!({})))
        .await;
    assert_eq!(status, 200);
    let (_, list, _) = client.req(Method::GET, RECENT, c, None).await;
    assert_eq!(queries(&list).len(), 9, "{list}");

    // Deleting a profile deletes its searches.
    let (status, _, _) = client
        .req(
            Method::DELETE,
            &format!("/api/v1/profiles/{profile}"),
            c,
            None,
        )
        .await;
    assert_eq!(status, 204);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM recent_searches")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);

    // Signed out is 401.
    let (status, _, _) = client.req(Method::GET, RECENT, None, None).await;
    assert_eq!(status, 401);
}

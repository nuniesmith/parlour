//! Music end to end (D147; `docs/MUSIC.md`): a library scanned into
//! albums, tracks and artists; the `/api/v1/music` routes; what each
//! player gets to play; plays and likes, and how both outlive a rename, a
//! retag and a missing disk.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh database)
//! and ffmpeg/ffprobe on PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test music_flow -- --ignored

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use reqwest::header::{COOKIE, SET_COOKIE};
use reqwest::Method;
use serde_json::{json, Value};
use uuid::Uuid;

fn ffmpeg(args: &[&str]) {
    let done = Command::new("ffmpeg").args(args).status().expect("ffmpeg");
    assert!(done.success(), "ffmpeg failed: {args:?}");
}

/// A tagged song of `secs` seconds; the name's extension picks the codec.
fn song(path: &Path, secs: u32, tags: &[(&str, &str)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let tone = format!("sine=frequency=440:duration={secs}");
    let tags: Vec<String> = tags.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let mut args = vec!["-y", "-v", "error", "-f", "lavfi", "-i", &tone];
    for t in &tags {
        args.extend(["-metadata", t]);
    }
    args.push(path.to_str().unwrap());
    ffmpeg(&args);
}

struct App {
    base: String,
    client: reqwest::Client,
    cookie: String,
    pool: parlour_db::PgPool,
    library: Uuid,
}

impl App {
    async fn req(&self, method: Method, path: &str, body: Value) -> (u16, Value) {
        let mut req = self
            .client
            .request(method, format!("{}/api/v1{path}", self.base))
            .header(COOKIE, &self.cookie);
        if !body.is_null() {
            req = req.json(&body);
        }
        let resp = req.send().await.expect("request");
        let status = resp.status().as_u16();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.req(Method::GET, path, Value::Null).await;
        assert_eq!(status, 200, "{path}: {body}");
        body
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let (status, body) = self.req(Method::POST, path, body).await;
        assert!((200..300).contains(&status), "{path}: {status} {body}");
        body
    }

    async fn scan(&self) -> parlour_catalog::ScanReport {
        parlour_catalog::scan_library(&self.pool, self.library, None)
            .await
            .expect("scan")
    }

    /// Play a song from its start to `position` of `duration`.
    async fn play(&self, track: &Value, position: i64, duration: i64) -> Value {
        let report = |at: i64, session: &Value| {
            json!({"item_id": track["id"], "file_id": track["file_id"], "position_ms": at,
                   "duration_ms": duration, "session_id": session})
        };
        let started =
            self.post("/playback/start", report(0, &Value::Null)).await["session_id"].clone();
        self.post("/playback/progress", report(position, &started))
            .await;
        let stopped = report(position, &started);
        self.post("/playback/stopped", stopped.clone()).await;
        // Players may say so twice: at the end, and when the page goes.
        self.post("/playback/stopped", stopped).await;
        started
    }
}

fn named<'a>(list: &'a Value, title: &str) -> &'a Value {
    let all = list.as_array().unwrap();
    let found: Vec<_> = all
        .iter()
        .filter(|i| i["title"] == title || i["name"] == title)
        .collect();
    assert_eq!(found.len(), 1, "one {title} in {list}");
    found[0]
}

fn names(list: &Value) -> Vec<&str> {
    let name = |i: &'static str| move |v: &Value| v[i].is_string();
    let all = list.as_array().unwrap();
    all.iter()
        .map(|i| {
            let key = if name("title")(i) { "title" } else { "name" };
            i[key].as_str().unwrap()
        })
        .collect()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn music_flow() {
    let db_url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&db_url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let root = PathBuf::from(format!("/tmp/parlour-music-{}", Uuid::new_v4().simple()));

    // Two discs, each song by its own guests, one song in two formats.
    let moon = root.join("Air/Moon Safari");
    let disc1 = moon.join("CD 1");
    let common = [
        ("album", "Moon Safari"),
        ("album_artist", "Air"),
        ("genre", "Electronic; Downtempo"),
    ];
    let with = |more: &[(&'static str, &'static str)]| [&common[..], more].concat();
    let sexy = with(&[
        ("title", "Sexy Boy"),
        ("artist", "Air"),
        ("track", "2/2"),
        ("date", "1998"),
    ]);
    song(&disc1.join("b.mp3"), 4, &sexy);
    song(&root.join("Lossless/b.flac"), 4, &sexy);
    song(
        &disc1.join("a.mp3"),
        3,
        &with(&[
            ("title", "La Femme"),
            ("artist", "Air feat. Beth Hirsch"),
            ("track", "1/2"),
            ("date", "1998-01-16"),
        ]),
    );
    song(
        &moon.join("CD 2/a.mp3"),
        2,
        &with(&[
            ("title", "Remix"),
            ("artist", "Air"),
            ("track", "1"),
            ("date", "1998"),
        ]),
    );
    ffmpeg(&[
        "-y",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=64x64",
        "-frames:v",
        "1",
        moon.join("cover.jpg").to_str().unwrap(),
    ]);
    // A mix without an album artist; Opus, which not every player opens.
    for (file, title, artist) in [
        ("1.opus", "One", "Beck"),
        ("2.opus", "Two", "The Knife"),
        ("3.opus", "Three", "Beth Hirsch"),
    ] {
        let tags = [
            ("album", "Summer Mix"),
            ("title", title),
            ("artist", artist),
        ];
        song(&root.join("Mix").join(file), 2, &tags);
    }
    // The same name by the same artist, years apart.
    for year in ["1994", "2001"] {
        let tags = [
            ("album", "Weezer"),
            ("artist", "Weezer"),
            ("title", "Opener"),
            ("date", year),
        ];
        song(&root.join(year).join("x.mp3"), 2, &tags);
    }
    song(&root.join("Some Band/Demos/03 - Untagged.wav"), 2, &[]);
    std::fs::write(root.join("Some Band/Demos/04 - Broken.mp3"), b"not music").unwrap();

    let vars = [
        ("PARLOUR_DATABASE_URL", db_url.as_str()),
        ("PARLOUR_ADMIN_USER", "jordan"),
        ("PARLOUR_ADMIN_PASSWORD", "admin-pass-123"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()));
    let cfg = parlour_server::config::Config::from_vars(&vars.into()).expect("config");
    parlour_server::auth::bootstrap_admin(&pool, &cfg)
        .await
        .expect("bootstrap");
    let state = parlour_server::http::AppState::new(pool.clone(), None, false);
    let router = parlour_server::http::router(state);
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = reqwest::Client::new();
    let login = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({"username": "jordan", "password": "admin-pass-123"}))
        .send()
        .await
        .unwrap();
    let cookie = login.headers()[SET_COOKIE].to_str().unwrap().to_string();
    let mut app = App {
        base,
        client,
        cookie,
        pool: pool.clone(),
        library: Uuid::nil(),
    };
    let profile = app.get("/profiles").await[0]["id"].clone();
    let profile_path = format!("/profiles/{}/select", profile.as_str().unwrap());
    app.post(&profile_path, json!({})).await;
    let library = app
        .post(
            "/admin/libraries",
            json!({"name": "Music", "kind": "music", "paths": [root]}),
        )
        .await["id"]
        .clone();
    app.library = library.as_str().unwrap().parse().unwrap();

    // --------------------------------------------------------------- scan
    let report = app.scan().await;
    assert_eq!((report.seen_files, report.probed_files), (11, 11));
    assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
    assert!(report.errors[0].contains("Broken"), "{:?}", report.errors);
    let again = app.scan().await;
    assert_eq!((again.unchanged_files, again.created_items), (11, 0));

    // Without a grant there is no music at all.
    assert_eq!(app.get("/music/albums").await, json!([]));
    let access = format!("/admin/libraries/{}/access", app.library);
    app.post(&access, json!({"profile_id": profile})).await;

    let albums = app.get("/music/albums?sort=artist").await;
    assert_eq!(
        names(&albums),
        ["Moon Safari", "Demos", "Summer Mix", "Weezer", "Weezer"]
    );
    let moon_id = named(&albums, "Moon Safari")["id"].as_str().unwrap();
    let album = app
        .get(&format!("/music/albums/{moon_id}?client=ios"))
        .await;
    assert_eq!(album["artists"][0]["name"], "Air");
    assert_eq!(album["year"], 1998);
    assert_eq!(album["genres"], json!(["Electronic", "Downtempo"]));
    assert_eq!(album["has_cover"], true);
    assert_eq!(album["track_count"], 3);
    let length = album["duration_ms"].as_i64().unwrap();
    assert!((8_900..9_400).contains(&length), "{length}");
    let order: Vec<_> = album["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["title"].as_str().unwrap(), t["disc"].as_i64()))
        .collect();
    // The FLAC says no disc, which is disc 1: another file of that song.
    assert_eq!(
        order,
        [
            ("La Femme", Some(1)),
            ("Sexy Boy", Some(1)),
            ("Remix", Some(2))
        ]
    );
    let guests = &album["tracks"][0]["artists"];
    assert_eq!(names(guests), ["Air", "Beth Hirsch"]);

    let demos = named(&albums, "Demos")["id"].as_str().unwrap().to_string();
    let demos = app.get(&format!("/music/albums/{demos}")).await;
    assert_eq!(demos["artists"][0]["name"], "Unknown Artist");
    assert_eq!(names(&demos["tracks"]), ["Untagged", "Broken"]);
    assert_eq!(demos["tracks"][0]["number"], 3);

    // ----------------------------------------------------------- browsing
    let years = app.get("/music/albums?sort=year&limit=2").await;
    assert_eq!(
        [&years[0]["year"], &years[1]["year"]],
        [&json!(2001), &json!(1998)]
    );
    let rest = app.get("/music/albums?sort=year&limit=2&offset=2").await;
    assert_eq!(rest[0]["year"], 1994);
    assert_eq!(
        names(&app.get("/music/albums?genre=Downtempo").await),
        ["Moon Safari"]
    );
    let artists = app.get("/music/artists").await;
    assert_eq!(
        names(&artists),
        ["Air", "Unknown Artist", "Various Artists", "Weezer"]
    );
    assert_eq!(named(&artists, "Weezer")["album_count"], 2);
    // An artist's songs come album by album, those they only guest on too.
    let air = named(&artists, "Air")["id"].as_str().unwrap();
    assert_eq!(
        names(&app.get(&format!("/music/tracks?artist_id={air}")).await),
        ["La Femme", "Sexy Boy", "Remix"]
    );
    let beth = &guests[1]["id"].as_str().unwrap();
    assert_eq!(
        names(&app.get(&format!("/music/tracks?artist_id={beth}")).await),
        ["La Femme", "Three"]
    );
    let of_genre = app
        .get("/music/tracks?genre=Downtempo&sort=random&limit=2")
        .await;
    assert_eq!(of_genre.as_array().unwrap().len(), 2);
    assert_eq!(app.get("/music/tracks?genre=Jazz").await, json!([]));
    let beth = app.get(&format!("/music/artists/{beth}")).await;
    assert_eq!(beth["albums"], json!([]));
    assert_eq!(names(&beth["appears_on"]), ["Moon Safari", "Summer Mix"]);
    assert_eq!(
        names(&app.get("/music/genres").await),
        ["Downtempo", "Electronic"]
    );
    for bad in ["albums?sort=x", "tracks?limit=0", "tracks?ids=x"] {
        let (status, _) = app
            .req(Method::GET, &format!("/music/{bad}"), Value::Null)
            .await;
        assert_eq!(status, 400, "{bad}");
    }

    // ---------------------------------------- what each player is handed
    let sexy = |client: &'static str| {
        let app = &app;
        async move {
            let album = app
                .get(&format!("/music/albums/{moon_id}?client={client}"))
                .await;
            named(&album["tracks"], "Sexy Boy").clone()
        }
    };
    // The larger file is the FLAC. A browser that didn't say it plays FLAC
    // gets the MP3, not a conversion.
    assert_eq!(sexy("ios").await["codec"], "flac");
    assert_eq!(sexy("web").await["codec"], "mp3");
    assert_eq!(sexy("web&plays=opus,flac").await["codec"], "flac");
    let mix = named(&albums, "Summer Mix")["id"].as_str().unwrap();
    let web = app.get(&format!("/music/albums/{mix}?client=web")).await;
    assert_eq!(web["artists"][0]["name"], "Various Artists");
    let one = named(&web["tracks"], "One");
    assert_eq!(one["content_type"], "audio/mp4");
    let url = format!("{}{}", app.base, one["stream_url"].as_str().unwrap());
    // Its token alone opens it, as in a player that sends no cookie.
    let mut copy = None;
    for _ in 0..60 {
        let resp = app.client.get(&url).send().await.unwrap();
        match resp.status().as_u16() {
            200 => {
                copy = Some(resp.bytes().await.unwrap());
                break;
            }
            503 => tokio::time::sleep(Duration::from_millis(250)).await,
            other => panic!("the copy answered {other}"),
        }
    }
    let copy = copy.expect("the copy was made");
    assert_eq!(&copy[4..8], b"ftyp");
    let direct = app
        .get(&format!("/music/albums/{mix}?client=web&plays=opus"))
        .await;
    let direct = named(&direct["tracks"], "One");
    let url = format!("{}{}", app.base, direct["stream_url"].as_str().unwrap());
    let sent = app.client.get(url).send().await.unwrap();
    assert_eq!(
        sent.bytes().await.unwrap(),
        std::fs::read(root.join("Mix/1.opus")).unwrap()
    );

    // --------------------------------------------------- kept on a phone
    let kept = app
        .get(&format!("/music/albums/{moon_id}/download?client=ios"))
        .await;
    assert_eq!(kept["downloadable"], true, "{kept}");
    let listed: Vec<_> = album["tracks"].as_array().unwrap().iter().collect();
    let files = kept["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    // Each song's own file, the one this player would be streamed.
    for (song, file) in listed.iter().zip(files) {
        assert_eq!(file["item_id"], song["id"]);
        assert_eq!(file["file_id"], song["file_id"]);
        let url = format!("{}{}", app.base, file["url"].as_str().unwrap());
        let bytes = app.client.get(url).send().await.unwrap();
        let bytes = bytes.bytes().await.unwrap();
        assert_eq!(file["size_bytes"], bytes.len());
        assert_eq!(
            file["sha256"].as_str().unwrap(),
            parlour_server::offline::hex(&<sha2::Sha256 as sha2::Digest>::digest(&bytes))
        );
    }
    let browser = app
        .get(&format!("/music/albums/{moon_id}/download?client=web"))
        .await;
    assert_ne!(browser["version"], kept["version"], "the MP3, not the FLAC");
    // Opus: as it is for a player that has it, else three copies are made first.
    let opus = app
        .get(&format!(
            "/music/albums/{mix}/download?client=web&plays=opus"
        ))
        .await;
    assert_eq!(opus["files"][0]["delivery"], "file");
    let mut copies = Value::Null;
    for i in 0..120 {
        copies = app
            .get(&format!("/music/albums/{mix}/download?client=web"))
            .await;
        if copies["downloadable"] == true {
            break;
        }
        assert_eq!(copies["reason"], "converting", "{i}: {copies}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let copies = copies["files"].as_array().unwrap();
    assert_eq!(copies.len(), 3);
    assert!(copies
        .iter()
        .all(|f| f["delivery"] == "aac" && f["name"].as_str().unwrap().ends_with(".m4a")));
    // A song isn't an album.
    let song_id = listed[0]["id"].as_str().unwrap();
    let missing = format!("/music/albums/{song_id}/download");
    assert_eq!(app.req(Method::GET, &missing, Value::Null).await.0, 404);

    // -------------------------------------------------------------- lyrics
    let lyrics = |id: &Value| format!("/music/tracks/{}/lyrics", id.as_str().unwrap());
    let sexy_id = &album["tracks"][1]["id"];
    assert_eq!(app.get(&lyrics(sexy_id)).await, json!({"passages": []}));
    // From the tags of one of its files, and from a file beside it first.
    let mut tags = sexy_tags(&common, "Sexy Boy");
    tags.push(("lyrics", "Where are you?\n\nWho are you?"));
    song(&root.join("Lossless/b.flac"), 4, &tags);
    app.scan().await;
    let said = app.get(&lyrics(sexy_id)).await;
    assert_eq!(
        said["passages"],
        json!([
            {"start_ms": null, "text": "Where are you?"},
            {"start_ms": null, "text": ""},
            {"start_ms": null, "text": "Who are you?"},
        ])
    );
    let lrc = root.join("Lossless/b.lrc");
    std::fs::write(&lrc, "[ti:Sexy Boy]\n[00:01.50]Where are you?\n").unwrap();
    assert_eq!(
        app.get(&lyrics(sexy_id)).await["passages"],
        json!([{"start_ms": 1500, "text": "Where are you?"}])
    );
    std::fs::remove_file(&lrc).unwrap();
    // An album isn't a song.
    let none = format!("/music/tracks/{moon_id}/lyrics");
    assert_eq!(app.req(Method::GET, &none, Value::Null).await.0, 404);

    // ------------------------------------------------------------ loudness
    // FFmpeg's test tone is at about -18.8 LUFS, below the level all songs
    // are played at. Two songs are louder, by 12 dB and by 4 dB.
    let loud = root.join("Loud");
    for (file, secs, louder, title) in [("1.flac", 6, 12, "Shouted"), ("2.flac", 2, 4, "Spoken")] {
        ffmpeg(&[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency=440:duration={secs},volume={louder}dB"),
            "-metadata",
            "album=Loud",
            "-metadata",
            "artist=Loud",
            "-metadata",
            &format!("title={title}"),
            &{
                std::fs::create_dir_all(&loud).unwrap();
                loud.join(file).to_str().unwrap().to_string()
            },
        ]);
    }
    app.scan().await;
    let loud_id = named(&app.get("/music/albums").await, "Loud")["id"].clone();
    let loud_path = format!("/music/albums/{}?client=ios", loud_id.as_str().unwrap());
    let gains = |album: &Value| -> Vec<(Option<f64>, Option<f64>)> {
        let tracks = album["tracks"].as_array().unwrap().iter();
        tracks
            .map(|t| (t["gain_db"].as_f64(), t["album_gain_db"].as_f64()))
            .collect()
    };
    assert_eq!(gains(&app.get(&loud_path).await), [(None, None); 2]);
    let report = measure(&pool).await.expect("a job");
    // The broken file; the others are Air's 4, Beck's mix and two Openers.
    assert_eq!(report, json!({"measured": 12, "failed": 1}));
    assert!(measure(&pool).await.is_none(), "not again within a day");
    let about = |got: Option<f64>, want: f64| {
        let got = got.expect("a gain");
        assert!((got - want).abs() < 0.4, "{got} dB, not {want}");
    };
    let measured = gains(&app.get(&loud_path).await);
    about(measured[0].0, -11.2);
    about(measured[1].0, -3.2);
    // The album's own level counts its 6 seconds at -6.8 LUFS for three
    // times its 2 seconds at -14.8: -7.8 LUFS, the same for both songs.
    about(measured[0].1, -10.2);
    assert_eq!(measured[0].1, measured[1].1);
    // A song below the level isn't turned up.
    let quiet = app.get(&format!("/music/albums/{moon_id}")).await;
    assert_eq!(gains(&quiet), [(Some(0.0), Some(0.0)); 3]);
    // Another file in the folder changes: only that one is measured again.
    let tags = [("album", "Loud"), ("artist", "Loud"), ("title", "Spoken")];
    song(&loud.join("2.flac"), 3, &tags);
    app.scan().await;
    let half = gains(&app.get(&loud_path).await);
    about(half[0].0, -11.2);
    assert_eq!((half[0].1, half[1]), (None, (None, None)));
    let report = measure(&pool).await.expect("a job");
    assert_eq!(report, json!({"measured": 1, "failed": 0}));
    assert_eq!(gains(&app.get(&loud_path).await)[1].0, Some(0.0));
    std::fs::remove_dir_all(&loud).unwrap();
    app.scan().await;

    // ----------------------------------------------------- plays and likes
    let track = sexy("ios").await;
    app.play(&track, 1_000, 4_000).await;
    assert_eq!(sexy("ios").await["play_count"], 0, "skipped early");
    app.play(&track, 2_000, 4_000).await;
    assert_eq!(
        sexy("ios").await["play_count"],
        1,
        "once, though told twice"
    );
    app.play(&track, 240_000, 3_000_000).await;
    assert_eq!(
        sexy("ios").await["play_count"],
        2,
        "4 minutes of a long one"
    );
    let id = track["id"].as_str().unwrap();
    app.post(&format!("/items/{id}/mark"), json!({"favorite": true}))
        .await;
    assert_eq!(
        names(&app.get("/music/tracks?liked=true").await),
        ["Sexy Boy"]
    );
    assert_eq!(
        names(&app.get("/music/tracks?sort=played").await),
        ["Sexy Boy"]
    );
    assert_eq!(
        names(&app.get("/music/albums?sort=played").await),
        ["Moon Safari"]
    );
    // A song isn't something to continue, nor an Activity line each time.
    let home = app.get("/home").await;
    assert_eq!(home["continue_watching"], json!([]));
    assert_eq!(home["recently_added"], json!([]));
    assert_eq!(home["latest"], json!([]));
    let (lines,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM activity WHERE kind LIKE 'playback.%'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(lines, 0);
    // While it plays, the admin sees who and what.
    app.post(
        "/playback/start",
        json!({"item_id": id, "file_id": track["file_id"], "duration_ms": 4000}),
    )
    .await;
    let playing = app.get("/admin/sessions").await;
    let playing = &playing[0];
    assert_eq!(playing["item_title"], "Sexy Boy");
    assert_eq!(playing["series_title"], "Air");
    assert_eq!(playing["episode_number"], Value::Null);
    assert_eq!(playing["poster_item_id"], moon_id);
    assert_eq!(playing["album_id"], moon_id);
    assert_eq!(playing["plan"]["audio"]["codec"], "flac");

    // A queue asks for its tracks again in its own order.
    let two = named(&web["tracks"], "Two")["id"].as_str().unwrap();
    let queue = app
        .get(&format!("/music/tracks?ids={id},{two}&client=ios"))
        .await;
    assert_eq!(names(&queue), ["Sexy Boy", "Two"]);
    let queue = app.get(&format!("/music/tracks?ids={two},{id}")).await;
    assert_eq!(names(&queue), ["Two", "Sexy Boy"]);

    // ---------------------------------------------------------- playlists
    let list = app
        .post(
            "/playlists",
            json!({"library_id": app.library, "name": "Evening"}),
        )
        .await;
    assert_eq!(list["library_kind"], "music");
    let evening = format!("/playlists/{}", list["id"].as_str().unwrap());
    let items = format!("{evening}/items");
    for song in [id, two] {
        app.post(&items, json!({"item_id": song})).await;
    }
    // An album's songs join in its order, without the one already here.
    let list = app.post(&items, json!({"album_id": moon_id})).await;
    let songs = |list: &Value| -> Vec<String> {
        let all = list["items"].as_array().unwrap();
        all.iter()
            .map(|e| e["track"]["title"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(songs(&list), ["Sexy Boy", "Two", "La Femme", "Remix"]);
    for again in [json!({"album_id": moon_id}), json!({"item_id": id})] {
        assert_eq!(app.req(Method::POST, &items, again).await.0, 409);
    }
    for (what, body, status) in [
        ("an album isn't an entry", json!({"item_id": moon_id}), 404),
        ("a song isn't an album", json!({"album_id": id}), 404),
        (
            "two at once",
            json!({"item_id": id, "album_id": moon_id}),
            400,
        ),
    ] {
        assert_eq!(
            app.req(Method::POST, &items, body).await.0,
            status,
            "{what}"
        );
    }
    // The song in two formats counts once: 4 + 2 + 3 + 2 s.
    let length = list["duration_ms"].as_i64().unwrap();
    assert!((10_900..11_500).contains(&length), "{length}");
    assert_eq!(
        list["covers"],
        json!([format!("/api/v1/items/{moon_id}/artwork/poster?v=w300")])
    );
    let ios = app.get(&format!("{evening}?client=ios")).await;
    assert_eq!(ios["items"][0]["kind"], "track");
    assert_eq!(ios["items"][0]["track"]["codec"], "flac");
    let web = app.get(&format!("{evening}?client=web")).await;
    assert_eq!(web["items"][0]["track"]["codec"], "mp3");
    let entries: Vec<_> = web["items"].as_array().unwrap().iter().rev().collect();
    let order: Vec<_> = entries.iter().map(|e| &e["id"]).collect();
    let (status, turned) = app.req(Method::PUT, &items, json!({"items": order})).await;
    assert_eq!(status, 200, "{turned}");
    assert_eq!(songs(&turned), ["Remix", "La Femme", "Two", "Sexy Boy"]);
    let holding = app.get(&format!("/playlists?item_id={two}")).await;
    assert_eq!(
        (&holding[0]["contains"], &holding[0]["item_count"]),
        (&json!(true), &json!(4))
    );
    // Sync trails the clock, so that it never misses a write under way.
    let settled = parlour_server::sync::SETTLE_MS as u64 + 200;
    tokio::time::sleep(Duration::from_millis(settled)).await;
    let synced = app.get("/sync").await;
    assert_eq!(synced["playlists"][0]["items"][3]["kind"], "track");
    assert_eq!(synced["playlists"][0]["items"][3]["item_id"], id);

    // ------------------------------------------------------------- search
    let found = app.get("/search?q=moon%20saf").await;
    assert_eq!(names(&found["music"]["albums"]), ["Moon Safari"]);
    assert_eq!(found["items"], json!([]));
    let found = app.get("/search?q=weezer").await;
    assert_eq!(names(&found["music"]["artists"]), ["Weezer"]);
    assert_eq!(found["people"], json!([]));
    let found = app.get("/search?q=sexy").await;
    assert_eq!(names(&found["music"]["tracks"]), ["Sexy Boy"]);
    assert_eq!(
        app.get("/search?q=%25%25").await["music"]["tracks"],
        json!([])
    );

    // ------------------------------------------ the like stays with the song
    let liked = |what: &'static str| {
        let app = &app;
        async move {
            let list = app.get("/music/tracks?liked=true").await;
            assert_eq!(list.as_array().unwrap().len(), 1, "{what}: {list}");
            assert_eq!(list[0]["play_count"], 2, "{what}");
            list[0].clone()
        }
    };
    let gone = root.join("Lossless");
    std::fs::rename(&gone, root.join("Moved")).unwrap();
    std::fs::rename(disc1.join("b.mp3"), disc1.join("02 Sexy Boy.mp3")).unwrap();
    app.scan().await;
    assert_eq!(liked("renamed").await["id"], id);
    // Retagged where it is: the song's name, and with it the album's year.
    std::fs::remove_dir_all(root.join("Moved")).unwrap();
    app.scan().await;
    let mut tags = sexy_tags(&common, "Sexy Boy (Live)");
    song(&disc1.join("02 Sexy Boy.mp3"), 5, &tags);
    let report = app.scan().await;
    assert_eq!(report.created_items, 0, "{:?}", report.errors);
    let after = liked("retagged").await;
    assert_eq!(
        (&after["id"], &after["title"]),
        (&track["id"], &json!("Sexy Boy (Live)"))
    );
    // The whole album renamed in its tags keeps its row too.
    for (file, title, n) in [
        ("CD 1/02 Sexy Boy.mp3", "Sexy Boy (Live)", "2"),
        ("CD 1/a.mp3", "La Femme", "1"),
        ("CD 2/a.mp3", "Remix", "1"),
    ] {
        tags = sexy_tags(&common, title);
        tags[0] = ("album", "Moon Safari (Deluxe)");
        tags.retain(|(k, _)| *k != "track");
        tags.push(("track", n));
        song(&moon.join(file), 2, &tags);
    }
    let report = app.scan().await;
    assert_eq!(report.created_items, 0, "{:?}", report.errors);
    let after = liked("album retagged").await;
    assert_eq!(
        (&after["id"], &after["album_id"]),
        (&track["id"], &json!(moon_id))
    );
    assert_eq!(after["album"], "Moon Safari (Deluxe)");

    // A song that goes missing isn't offered, and is itself again when back.
    let away = root.with_extension("away");
    std::fs::rename(&moon, &away).unwrap();
    app.scan().await;
    assert_eq!(app.get("/music/tracks?liked=true").await, json!([]));
    assert_eq!(app.get("/music/albums?q=moon").await, json!([]));
    let list = app.get(&evening).await;
    assert_eq!(
        (songs(&list), &list["item_count"]),
        (vec!["Two".into()], &json!(1))
    );
    std::fs::rename(&away, &moon).unwrap();
    app.scan().await;
    assert_eq!(liked("back").await["id"], id);
    assert_eq!(
        songs(&app.get(&evening).await).len(),
        4,
        "in its place again"
    );

    // An album split in two by a retag of one song leaves the other alone.
    let tags = [("album", "Elsewhere"), ("artist", "Beck"), ("title", "One")];
    song(&root.join("Mix/1.opus"), 2, &tags);
    app.scan().await;
    let albums = app.get("/music/albums").await;
    assert_eq!(named(&albums, "Elsewhere")["track_count"], 1);
    assert_eq!(named(&albums, "Summer Mix")["track_count"], 2);
    let (empty,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM media_items i WHERE i.kind IN ('album', 'track')
           AND NOT EXISTS (SELECT 1 FROM media_items t WHERE t.parent_id = i.id)
           AND NOT EXISTS (SELECT 1 FROM media_files f WHERE f.item_id = i.id)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(empty, 0, "nothing is left behind");

    let _ = std::fs::remove_dir_all(&root);
}

/// Queue and run a `measure_loudness` job as the server does each minute.
async fn measure(pool: &parlour_db::PgPool) -> Option<Value> {
    let id = parlour_server::music::tick_loudness(pool).await.unwrap()?;
    let job = parlour_jobs::claim_next(pool, parlour_jobs::JobKind::MeasureLoudness)
        .await
        .unwrap()
        .expect("a queued job");
    parlour_server::music::run_loudness_job_claimed(pool, job).await;
    let (status, result): (String, Value) =
        sqlx::query_as("SELECT status, result FROM jobs WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(status, "succeeded");
    Some(result)
}

fn sexy_tags(
    common: &[(&'static str, &'static str)],
    title: &'static str,
) -> Vec<(&'static str, &'static str)> {
    let own = [("title", title), ("artist", "Air"), ("track", "2/2")];
    [common, &own, &[("date", "1998")]].concat()
}

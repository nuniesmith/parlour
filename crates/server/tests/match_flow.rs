//! Which record a film or show is matched as, and what it keeps of it (D172):
//! a corrected match, ids in names and NFOs, a provider that refuses or
//! doesn't answer, and pictures. TMDB is a stub, and each job runs what it
//! queues, as the server's worker does.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh database)
//! and ffmpeg/ffprobe on PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test match_flow -- --ignored

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use parlour_jobs::JobKind;
use parlour_server::catalog::run_scan_job;
use parlour_server::metadata::{
    run_artwork_job_claimed, run_metadata_job_claimed, MetadataSettings,
};
use serde_json::{json, Value};
use uuid::Uuid;

/// Id, title, year and age rating.
type Record = (i64, &'static str, i32, Option<&'static str>);

const FILMS: [Record; 7] = [
    (700, "Halloween Fun", 2010, Some("G")),
    (701, "Halloween Fun", 2016, None),
    (800, "Twins", 1999, Some("G")),
    (801, "Twins", 2005, None),
    (900, "Lost Film", 2001, Some("G")),
    (901, "Lost Film", 2001, None),
    (902, "Found Film", 2001, Some("PG")),
];

const SHOWS: [Record; 5] = [
    (30001, "Night Desk", 2003, Some("TV-G")),
    (31911, "Night Desk: Late Shift", 2009, None),
    (2316, "The Branch", 2005, None),
    (2317, "The Branch", 2001, None),
    (500, "Slow Show", 2011, None),
];

/// What TMDB answers once instead of a record, by path.
type Refusals = Arc<Mutex<HashMap<&'static str, u16>>>;

async fn tmdb(
    State(refuse): State<Refusals>,
    Query(asked): Query<HashMap<String, String>>,
    uri: Uri,
) -> Response {
    if let Some(status) = refuse.lock().unwrap().remove(uri.path()) {
        return StatusCode::from_u16(status).unwrap().into_response();
    }
    let path: Vec<&str> = uri.path().trim_start_matches('/').split('/').collect();
    let id = |text: &str| text.parse::<i64>().unwrap();
    let (records, name, date) = match path.contains(&"movie") {
        true => (&FILMS[..], "title", "release_date"),
        false => (&SHOWS[..], "name", "first_air_date"),
    };
    let describe = |(id, title, year, rating): &Record| {
        let imdb = rating.map(|_| format!("tt{id:07}"));
        let sequels = rating.filter(|_| name == "title");
        json!({
            "id": id, name: title, date: format!("{year}-05-01"),
            "overview": format!("Record {id}."), "poster_path": format!("/{id}.jpg"),
            "genres": rating.map(|_| json!([{"name": "Family"}])).unwrap_or(json!([])),
            "external_ids": {"imdb_id": imdb},
            "release_dates": {"results": [
                {"iso_3166_1": "US", "release_dates": [{"certification": rating}]}]},
            "content_ratings": {"results": [{"iso_3166_1": "US", "rating": rating}]},
            "belongs_to_collection": sequels.map(|_| json!({"id": 7, "name": "Family Collection"})),
        })
    };
    match path[..] {
        ["search", _] => {
            let found = |r: &&Record| r.1.contains(&asked["query"]);
            let results: Vec<Value> = records.iter().filter(found).map(describe).collect();
            Json(json!({ "results": results })).into_response()
        }
        // The first show has the most episodes.
        [_, show, "season", season] => {
            let last = if show == "30001" { 9 } else { 3 };
            let episode = |n| {
                json!({"season_number": id(season), "episode_number": n,
                       "name": format!("{show} {season}x{n}")})
            };
            let episodes: Vec<Value> = (1..=last).map(episode).collect();
            Json(json!({ "episodes": episodes })).into_response()
        }
        ["images", ..] => b"JPEG".into_response(),
        [_, wanted] => match records.iter().find(|r| r.0 == id(wanted)) {
            Some(record) => Json(describe(record)).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Clone)]
struct Lab {
    pool: parlour_db::PgPool,
    root: PathBuf,
    settings: MetadataSettings,
    refuse: Refusals,
}

impl Lab {
    fn clip(&self, rel: &str) {
        let base = self.root.join("clip.mkv");
        if !base.exists() {
            fs::create_dir_all(&self.root).unwrap();
            let made = Command::new("ffmpeg")
                .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
                .arg("testsrc=duration=1:size=64x64:rate=5")
                .arg(&base)
                .status()
                .expect("ffmpeg");
            assert!(made.success());
        }
        let to = self.root.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(&base, &to).unwrap();
    }

    fn rename(&self, from: &str, to: &str) {
        fs::rename(self.root.join(from), self.root.join(to)).unwrap();
    }

    async fn library(&self, kind: &str, folder: &str) -> Uuid {
        sqlx::query_scalar(
            "WITH l AS (INSERT INTO libraries (name, kind) VALUES ($2, $1) RETURNING id)
             INSERT INTO library_paths (library_id, path) SELECT id, $3 FROM l
             RETURNING library_id",
        )
        .bind(kind)
        .bind(folder)
        .bind(self.root.join(folder).to_str().unwrap())
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// Run a job and those it queues. Returns their kinds, and what they
    /// complain of.
    async fn run(&self, first: JobKind, library: Uuid) -> (Vec<&'static str>, Vec<String>) {
        let pool = &self.pool;
        let why = json!({"trigger": "manual"});
        parlour_jobs::enqueue(pool, first, Some(library), why)
            .await
            .unwrap();
        let (mut kinds, mut errors) = (Vec::new(), Vec::new());
        loop {
            let mut next = None;
            for kind in [
                JobKind::ScanLibrary,
                JobKind::FetchMetadata,
                JobKind::DownloadArtwork,
            ] {
                let waiting: Option<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM jobs WHERE kind = $1 AND status = 'queued' LIMIT 1",
                )
                .bind(kind.as_str())
                .fetch_optional(pool)
                .await
                .unwrap();
                next = next.or(waiting.map(|id| (kind, id)));
            }
            let Some((kind, id)) = next else {
                return (kinds, errors);
            };
            if kind == JobKind::ScanLibrary {
                run_scan_job(pool.clone(), id, self.settings.clone()).await;
            } else {
                assert!(parlour_jobs::claim_by_id(pool, id).await.unwrap());
                let job = parlour_jobs::get(pool, id).await.unwrap().unwrap();
                match kind {
                    JobKind::FetchMetadata => {
                        run_metadata_job_claimed(pool.clone(), job, &self.settings).await
                    }
                    _ => run_artwork_job_claimed(pool.clone(), job, &self.settings).await,
                }
            }
            let job = parlour_jobs::get(pool, id).await.unwrap().unwrap();
            assert_eq!(job.status, "succeeded", "{job:?}");
            kinds.push(kind.as_str());
            for error in job.errors.as_array().unwrap() {
                let of = error["path"].as_str().unwrap_or("-");
                errors.push(format!("{of}: {}", error["message"].as_str().unwrap()));
            }
        }
    }

    /// The library's titles and episodes, one line each: what the provider
    /// said of them, and which of their pictures are here.
    async fn titles(&self, library: Uuid) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT concat_ws(' | ', concat_ws(' ', i.title, i.year), NULLIF(i.overview, ''),
                    i.content_rating, i.imdb_id, NULLIF(array_to_string(i.genres, ','), ''),
                    (SELECT c.name FROM film_collection_items f
                     JOIN film_collections c ON c.tmdb_id = f.collection_id WHERE f.item_id = i.id),
                    CASE WHEN i.kind <> 'episode' THEN i.metadata_status END,
                    (SELECT string_agg(p.variant, '+' ORDER BY p.variant) FROM images p
                     WHERE p.item_id = i.id AND p.path NOT LIKE 'pending:%'
                       AND p.source_url IS NOT NULL))
             FROM media_items i WHERE i.library_id = $1 AND i.kind <> 'season'
             ORDER BY i.stable_key",
        )
        .bind(library)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn id(&self, title: &str) -> Uuid {
        sqlx::query_scalar("SELECT id FROM media_items WHERE title = $1")
            .bind(title)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    /// As an admin does with **Fix match**.
    async fn fix(&self, title: &str, record: i64) {
        let tmdb = self.settings.provider().unwrap();
        parlour_catalog::apply_manual(&self.pool, &tmdb, self.id(title).await, record)
            .await
            .unwrap();
    }
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn match_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let refuse = Refusals::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new()
        .fallback(tmdb)
        .with_state(refuse.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let root = std::env::temp_dir().join(format!("parlour-match-{}", Uuid::new_v4().simple()));
    let settings = MetadataSettings {
        tmdb_api_key: Some("key".into()),
        tmdb_base: Some(base),
        artwork_dir: root.join("artwork"),
        picture_http: parlour_metadata::books::http_client(),
        ..Default::default()
    };
    let lab = Lab {
        pool,
        root,
        settings,
        refuse,
    };

    films(&lab).await;
    shows(&lab).await;
    silence(&lab).await;
    private(&lab).await;
    fs::remove_dir_all(&lab.root).ok();
}

async fn films(lab: &Lab) {
    const SCAN: &str = "scan_library";
    const MATCH: &str = "fetch_metadata";
    const ARTWORK: &str = "download_artwork";
    for film in [
        "Halloween Fun (2010)",
        "Lost Film (2001) {tmdb-404}",
        "Twins (1999)",
    ] {
        lab.clip(&format!("films/{film}.mkv"));
    }
    let library = lab.library("movies", "films").await;
    // The picture server refuses one picture, and TMDB no longer has 404.
    let sorry = ("/images/original/800.jpg", 503);
    lab.refuse.lock().unwrap().extend([sorry]);
    let (kinds, errors) = lab.run(JobKind::ScanLibrary, library).await;
    assert_eq!(kinds, [SCAN, MATCH, ARTWORK]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    let g = "G | tt0000700 | Family | Family Collection | matched | original+w300";
    let mut want = [
        format!("Halloween Fun 2010 | Record 700. | {g}"),
        "Lost Film 2001 | needs_review".to_string(),
        "Twins 1999 | Record 800. | G | tt0000800 | Family | Family Collection | matched | w300"
            .to_string(),
    ];
    assert_eq!(lab.titles(library).await, want);

    // The next scan asks for that picture again, and the one after has
    // nothing left to ask for.
    let (kinds, errors) = lab.run(JobKind::ScanLibrary, library).await;
    assert_eq!((kinds, errors), (vec![SCAN, ARTWORK], vec![]));
    want[2] = want[2].replace("w300", "original+w300");
    assert_eq!(lab.titles(library).await, want);
    let (kinds, _) = lab.run(JobKind::ScanLibrary, library).await;
    assert_eq!(kinds, [SCAN]);

    // It is another film, and nothing says who may see that one. Nothing of
    // the first stays, and a match of the whole library keeps it.
    lab.fix("Halloween Fun", 701).await;
    want[0] = "Halloween Fun 2010 | Record 701. | matched".to_string();
    assert_eq!(lab.titles(library).await, want);
    let child: bool = sqlx::query_scalar("SELECT parlour_rating_allows('PG', $1)")
        .bind(lab.id("Halloween Fun").await)
        .fetch_one(&lab.pool)
        .await
        .unwrap();
    assert!(!child);
    // TMDB has a new name for the collection, and took this film out of it.
    sqlx::raw_sql(
        "UPDATE film_collections SET name = 'Old Name';
         INSERT INTO film_collection_items (item_id, collection_id)
         SELECT i.id, c.tmdb_id FROM media_items i, film_collections c
         WHERE i.title = 'Halloween Fun'",
    )
    .execute(&lab.pool)
    .await
    .unwrap();
    let (kinds, _) = lab.run(JobKind::FetchMetadata, library).await;
    assert_eq!(kinds, [MATCH, ARTWORK]);
    want[0].push_str(" | original+w300");
    assert_eq!(lab.titles(library).await, want);
    // Every picture is here now, and a match takes none away.
    let (kinds, _) = lab.run(JobKind::FetchMetadata, library).await;
    assert_eq!(kinds, [MATCH]);
    assert_eq!(lab.titles(library).await, want);

    // An id says which film it is: one in the name of a film without a
    // match, and one in a new NFO of a film matched as another.
    lab.rename(
        "films/Lost Film (2001) {tmdb-404}.mkv",
        "films/Lost Film (2001) {tmdb-901}.mkv",
    );
    let nfo = "<movie><title>Twins</title><uniqueid type=\"tmdb\">801</uniqueid></movie>";
    fs::write(lab.root.join("films/Twins (1999).nfo"), nfo).unwrap();
    lab.run(JobKind::ScanLibrary, library).await;
    want[1] = "Lost Film 2001 | Record 901. | matched | original+w300".to_string();
    want[2] = "Twins 1999 | Record 801. | matched | original+w300".to_string();
    assert_eq!(lab.titles(library).await, want);

    // An id TMDB doesn't have says nothing, so the title is searched for. A
    // renamed film matched as another is looked up again.
    lab.clip("films/Found Film (2001) {tmdb-404}.mkv");
    lab.rename(
        "films/Lost Film (2001) {tmdb-901}.mkv",
        "films/Lost Film (2001) {tmdb-900}.mkv",
    );
    lab.run(JobKind::ScanLibrary, library).await;
    let now = lab.titles(library).await;
    let pg = "PG | tt0000902 | Family | Family Collection | matched | original+w300";
    assert_eq!(now[0], format!("Found Film 2001 | Record 902. | {pg}"));
    let g = "G | tt0000900 | Family | Family Collection | matched | original+w300";
    assert_eq!(now[2], format!("Lost Film 2001 | Record 900. | {g}"));

    // One renamed to a film TMDB doesn't know has nothing of its record left.
    lab.rename(
        "films/Found Film (2001) {tmdb-404}.mkv",
        "films/Our Film (2001) {tmdb-404}.mkv",
    );
    lab.run(JobKind::ScanLibrary, library).await;
    let now = lab.titles(library).await;
    assert_eq!(now[2], "Our Film 2001 | unmatched");
}

async fn shows(lab: &Lab) {
    for episode in [
        "Night Desk/Season 01/Night Desk - S01E01.mkv",
        "Night Desk/Season 01/Night Desk - S01E09.mkv",
        "Slow Show/Season 01/Slow Show - S01E01.mkv",
        "Slow Show/Season 02/Slow Show - S02E01.mkv",
        "Slow Show/Season 03/Slow Show - S03E01.mkv",
        "The Branch {tmdb-2316}/Season 01/The Branch - S01E01.mkv",
    ] {
        lab.clip(&format!("shows/{episode}"));
    }
    let library = lab.library("shows", "shows").await;
    let busy = ("/tv/500/season/2", 429);
    lab.refuse.lock().unwrap().extend([busy]);
    let (_, errors) = lab.run(JobKind::ScanLibrary, library).await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("Slow Show: "), "{errors:?}");
    let names = async |of: &str| -> Vec<String> {
        let all = lab.titles(library).await;
        let start = all.iter().position(|t| t.starts_with(of)).unwrap();
        let show = all[start..].iter().enumerate();
        let own = show.take_while(|(n, t)| *n == 0 || !t.contains("Record"));
        own.map(|(_, t)| t.replace(" | original+w300", ""))
            .collect()
    };
    let wrong = [
        "Night Desk 2003 | Record 30001. | TV-G | tt0030001 | Family | matched",
        "30001 1x1",
        "30001 1x9",
    ];
    assert_eq!(names("Night Desk").await, wrong);
    // The folder says which of two shows it is.
    assert_eq!(
        names("The Branch").await,
        ["The Branch 2005 | Record 2316. | matched", "2316 1x1"]
    );
    assert_eq!(
        names("Slow Show").await[1..],
        ["500 1x1", "Episode 1", "Episode 1"]
    );

    // The other show has no ninth episode. A new episode changes nothing
    // about the choice, and the show that was refused gets its titles.
    lab.fix("Night Desk", 31911).await;
    lab.clip("shows/Night Desk/Season 01/Night Desk - S01E02.mkv");
    lab.run(JobKind::ScanLibrary, library).await;
    assert_eq!(
        names("Night Desk").await,
        [
            "Night Desk 2009 | Record 31911. | matched",
            "31911 1x1",
            "31911 1x2",
            "Episode 9",
        ]
    );
    assert_eq!(
        names("Slow Show").await[1..],
        ["500 1x1", "500 2x1", "500 3x1"]
    );

    // The folder gets an id later.
    lab.rename("shows/Night Desk", "shows/Night Desk {tmdb-30001}");
    lab.run(JobKind::ScanLibrary, library).await;
    assert_eq!(
        names("Night Desk").await[1..],
        ["30001 1x1", "30001 1x2", "30001 1x9"]
    );
}

/// Nobody answers. The jobs stop asking, because the scans wait for them.
async fn silence(lab: &Lab) {
    let films = ["One", "Two", "Three", "Four", "Five"];
    for film in films {
        lab.clip(&format!("more/{film} (2001).mkv"));
    }
    let library = lab.library("movies", "more").await;
    let mut away = lab.clone();
    away.settings.tmdb_base = Some("http://127.0.0.1:1".to_string());
    let (_, errors) = away.run(JobKind::ScanLibrary, library).await;
    assert_eq!(errors.len(), 4, "{errors:?}");
    assert!(
        errors[3].starts_with("-: TMDB doesn't answer"),
        "{errors:?}"
    );

    sqlx::query(
        "INSERT INTO images (item_id, kind, variant, path, source_url)
         SELECT id, 'poster', 'original', 'pending:poster:original', 'http://127.0.0.1:1/1.jpg'
         FROM media_items WHERE library_id = $1",
    )
    .bind(library)
    .execute(&lab.pool)
    .await
    .unwrap();
    let (_, errors) = away.run(JobKind::DownloadArtwork, library).await;
    assert_eq!(errors.len(), 4, "{errors:?}");
}

/// The server's own client doesn't fetch a picture from a private address,
/// here the stub's (R25-35).
async fn private(lab: &Lab) {
    lab.clip("home/Found Film (2001).mkv");
    let library = lab.library("movies", "home").await;
    let mut server = lab.clone();
    server.settings.picture_http = MetadataSettings::default().picture_http;
    let (_, errors) = server.run(JobKind::ScanLibrary, library).await;
    assert_eq!(errors.len(), 1, "{errors:?}");
    let without =
        "Found Film 2001 | Record 902. | PG | tt0000902 | Family | Family Collection | matched";
    assert_eq!(lab.titles(library).await, [without]);
    let (_, errors) = lab.run(JobKind::ScanLibrary, library).await;
    assert!(errors.is_empty(), "{errors:?}");
    let with = format!("{without} | original+w300");
    assert_eq!(lab.titles(library).await, [with]);
}

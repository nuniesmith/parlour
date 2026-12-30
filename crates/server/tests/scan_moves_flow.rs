//! What people did with a title stays with it when its files are renamed,
//! moved, replaced, retagged or unreadable for a while (D171): films, shows,
//! their extras (D188), music and books.
//!
//! The ffprobe the scans run is a script (`PARLOUR_FFPROBE`): it fails for a
//! file with a `.unreadable` beside it, as when a network share is away, and
//! waits for one with a `.slow`.
//!
//! Ignored by default; needs PARLOUR_TEST_DATABASE_URL (a fresh database)
//! and ffmpeg/ffprobe on PATH.
//!
//! Run: PARLOUR_TEST_DATABASE_URL=postgres://... \
//!   cargo test -p parlour-server --test scan_moves_flow -- --ignored

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};

use uuid::Uuid;

fn ffmpeg(args: &[&str]) {
    let done = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .args(args)
        .status()
        .expect("ffmpeg");
    assert!(done.success(), "ffmpeg failed: {args:?}");
}

struct Lab {
    pool: parlour_db::PgPool,
    profile: Uuid,
    root: PathBuf,
    clips: std::cell::Cell<u64>,
}

impl Lab {
    fn path(&self, rel: &str) -> PathBuf {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }

    /// A short video, with a date of its own.
    fn clip(&self, rel: &str) {
        let base = self.path("clip.mkv");
        if !base.exists() {
            let test = "testsrc=duration=1:size=64x64:rate=5";
            ffmpeg(&[test, base.to_str().unwrap()]);
        }
        let to = self.path(rel);
        fs::copy(&base, &to).unwrap();
        self.clips.set(self.clips.get() + 1);
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + self.clips.get());
        let file = fs::File::options().write(true).open(&to).unwrap();
        file.set_modified(date).unwrap();
    }

    /// A tagged song or a book's track.
    fn song(&self, rel: &str, secs: u32, tags: &str) {
        let tone = format!("sine=frequency=440:duration={secs}");
        let to = self.path(rel);
        let mut args = vec![tone.as_str()];
        for tag in tags.split("; ").filter(|t| !t.is_empty()) {
            args.extend(["-metadata", tag]);
        }
        args.push(to.to_str().unwrap());
        ffmpeg(&args);
    }

    fn rename(&self, from: &str, to: &str) {
        fs::rename(self.path(from), self.path(to)).unwrap();
    }

    fn remove(&self, rel: &str) {
        fs::remove_file(self.path(rel)).unwrap();
    }

    fn mark(&self, rel: &str, how: &str, on: bool) {
        let mark = self.path(&format!("{rel}.{how}"));
        if on {
            fs::write(mark, "").unwrap();
        } else {
            fs::remove_file(mark).unwrap();
        }
    }

    async fn sql(&self, sql: &'static str) {
        sqlx::raw_sql(sql).execute(&self.pool).await.expect(sql);
    }

    /// What couldn't be read is tried again once a day.
    async fn a_day_later(&self) {
        self.sql("UPDATE media_files SET updated_at = updated_at - interval '1 day'")
            .await;
    }

    async fn library(&self, kind: &str, folders: &[&str]) -> Uuid {
        let id: Uuid =
            sqlx::query_scalar("INSERT INTO libraries (name, kind) VALUES ($1, $2) RETURNING id")
                .bind(folders[0])
                .bind(kind)
                .fetch_one(&self.pool)
                .await
                .unwrap();
        self.folders(id, folders).await;
        id
    }

    async fn folders(&self, library: Uuid, folders: &[&str]) {
        sqlx::query("DELETE FROM library_paths WHERE library_id = $1")
            .bind(library)
            .execute(&self.pool)
            .await
            .unwrap();
        for folder in folders {
            sqlx::query("INSERT INTO library_paths (library_id, path) VALUES ($1, $2)")
                .bind(library)
                .bind(self.root.join(folder).to_str().unwrap())
                .execute(&self.pool)
                .await
                .unwrap();
        }
    }

    async fn scan(&self, library: Uuid) -> parlour_catalog::ScanReport {
        parlour_catalog::scan_library(&self.pool, library, None)
            .await
            .expect("scan")
    }

    /// The library's titles in one line each: the name, `watched` or `liked`,
    /// `matched`, its place in a playlist, and how many files are there.
    async fn titles(&self, library: Uuid) -> Vec<(Uuid, String)> {
        sqlx::query_as(
            "SELECT i.id, concat_ws(' ', NULLIF(i.title, ''), i.year,
                    CASE WHEN u.played THEN 'watched' END,
                    CASE WHEN u.is_favorite THEN 'liked' END,
                    CASE WHEN i.metadata_status = 'matched' THEN 'matched' END,
                    (SELECT 'listed ' || l.position FROM playlist_items l WHERE l.item_id = i.id),
                    'x' || (SELECT count(*) FROM media_files f
                            WHERE f.available AND f.item_id = i.id
                               OR f.available AND f.item_id IN (SELECT c.id FROM media_items c
                                  WHERE c.parent_id = i.id
                                     OR c.parent_id IN (SELECT s.id FROM media_items s
                                                        WHERE s.parent_id = i.id))))
             FROM media_items i LEFT JOIN user_data u ON u.item_id = i.id AND u.profile_id = $2
             WHERE i.library_id = $1 AND i.kind <> 'season'
             ORDER BY i.stable_key COLLATE \"C\"",
        )
        .bind(library)
        .bind(self.profile)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    /// The one title whose line starts with this.
    async fn id(&self, library: Uuid, line: &str) -> Uuid {
        let all = self.titles(library).await;
        let found: Vec<_> = all.iter().filter(|(_, l)| l.starts_with(line)).collect();
        assert_eq!(found.len(), 1, "one {line} in {all:?}");
        found[0].0
    }

    async fn enjoy(&self, item: Uuid, played: bool, liked: bool) {
        sqlx::query(
            "INSERT INTO user_data (profile_id, item_id, played, is_favorite, play_count,
                                    last_played_at)
             VALUES ($1, $2, $3, $4, 7, now())",
        )
        .bind(self.profile)
        .bind(item)
        .bind(played)
        .bind(liked)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn list(&self, library: Uuid, items: &[Uuid]) {
        sqlx::query(
            "WITH list AS (INSERT INTO playlists (profile_id, library_id, name, updated_at)
                           VALUES ($1, $2, 'Evening', now() - interval '1 hour') RETURNING id)
             INSERT INTO playlist_items (playlist_id, item_id, position)
             SELECT list.id, o.item, o.n FROM list, unnest($3::uuid[]) WITH ORDINALITY o(item, n)",
        )
        .bind(self.profile)
        .bind(library)
        .bind(items)
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

fn lines(titles: &[(Uuid, String)]) -> Vec<&str> {
    titles.iter().map(|(_, line)| line.as_str()).collect()
}

#[tokio::test]
#[ignore = "needs PARLOUR_TEST_DATABASE_URL and ffmpeg"]
async fn scan_moves_flow() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("test database url");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");
    let profile = sqlx::query_scalar(
        "WITH u AS (INSERT INTO users (username, password_hash) VALUES ('ann', '-') RETURNING id)
         INSERT INTO profiles (user_id, name) SELECT id, 'Ann' FROM u RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let root = std::env::temp_dir().join(format!("parlour-moves-{}", Uuid::new_v4().simple()));
    let lab = Lab {
        pool,
        profile,
        root,
        clips: Default::default(),
    };
    let script = lab.path("ffprobe");
    fs::write(
        &script,
        "#!/bin/sh\nfor file; do :; done\n\
         if [ -e \"$file.unreadable\" ]; then echo 'Host is down' >&2; exit 1; fi\n\
         while [ -e \"$file.slow\" ]; do sleep 0.1; done\n\
         exec ffprobe \"$@\"\n",
    )
    .unwrap();
    let mut mode = fs::metadata(&script).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o755);
    fs::set_permissions(&script, mode).unwrap();
    std::env::set_var("PARLOUR_FFPROBE", &script);

    films(&lab).await;
    shows(&lab).await;
    unreadable_and_late(&lab).await;
    extras(&lab).await;
    music(&lab).await;
    books(&lab).await;
    fs::remove_dir_all(&lab.root).ok();
}

async fn films(lab: &Lab) {
    for name in [
        "Alien (1979).mkv",
        "Copy (2000)/Copy (2000).mkv",
        "Gone (2001).mkv",
        "Heat (1995)/Heat (1995).mkv",
        "Novecento (1976) part 1.mkv",
        "Ronin (1998)/Ronin (1998) WEBDL-1080p.mkv",
        "Solaris (1972)/Solaris (1972).mkv",
        "Thief (1981)/Thief (1981) WEBDL-1080p.mkv",
    ] {
        lab.clip(&format!("films/{name}"));
    }
    let library = lab.library("movies", &["films"]).await;
    lab.scan(library).await;
    let first = lab.titles(library).await;
    for (id, _) in &first {
        lab.enjoy(*id, true, false).await;
    }
    lab.list(library, &[lab.id(library, "Heat").await]).await;
    // Three are matched. One was scanned by the parser before this, which took
    // the quality for a part of the title.
    lab.sql(
        "UPDATE media_items SET metadata_status = 'matched', last_metadata_at = now(),
                tmdb_id = CASE title WHEN 'Heat' THEN 949 ELSE 593 END
         WHERE title IN ('Heat', 'Novecento part 1', 'Solaris');
         UPDATE media_files SET parse_version = 4 WHERE path LIKE '%/Ronin%';
         UPDATE media_items SET title = 'Ronin WEBDL-1080p',
                stable_key = 'movie:ronin-1998:ronin-webdl-1080p:1998' WHERE title = 'Ronin'",
    )
    .await;

    lab.rename("films/Heat (1995)", "films/Heat (1995) {tmdb-949}");
    lab.rename("films/Alien (1979).mkv", "films/Alien (1979)/Alien.mkv");
    // Better copies, as Radarr brings them.
    for film in ["Ronin (1998)", "Thief (1981)"] {
        lab.remove(&format!("films/{film}/{film} WEBDL-1080p.mkv"));
        lab.clip(&format!("films/{film}/{film} Bluray-1080p.mkv"));
    }
    // The other half of a film comes. Watching the first wasn't all of it.
    lab.clip("films/Novecento (1976) part 2.mkv");
    // It was the wrong film all along, so it is looked up again.
    lab.rename("films/Solaris (1972)", "films/Stalker (1979)");
    lab.rename(
        "films/Stalker (1979)/Solaris (1972).mkv",
        "films/Stalker (1979)/Stalker (1979).mkv",
    );
    // Copied with its date, to be deleted after a scan has seen both.
    let copied = lab.path("films/Copies/Copy (2000).mkv");
    let old = lab.path("films/Copy (2000)/Copy (2000).mkv");
    fs::copy(&old, &copied).unwrap();
    let date = fs::metadata(&old).unwrap().modified().unwrap();
    let file = fs::File::options().write(true).open(&copied).unwrap();
    file.set_modified(date).unwrap();

    let report = lab.scan(library).await;
    assert_eq!(report.moved_files, 3, "Heat, Alien and Stalker");
    let now = lab.titles(library).await;
    assert_eq!(
        lines(&now),
        [
            "Gone 2001 watched x1",
            "Novecento 1976 matched x2",
            "Alien 1979 watched x1",
            "Copy 2000 x1",
            "Copy 2000 watched x1",
            "Heat 1995 watched matched listed 1 x1",
            "Ronin 1998 watched x1",
            "Stalker 1979 watched x1",
            "Thief 1981 watched x1",
        ]
    );
    for film in ["Alien", "Heat", "Novecento", "Thief"] {
        let of = |all: &[(Uuid, String)]| all.iter().find(|t| t.1.starts_with(film)).map(|t| t.0);
        assert_eq!(of(&now), of(&first), "{film} is the same film");
    }
    let (untried,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM media_items WHERE title = 'Stalker' AND last_metadata_at IS NULL",
    )
    .fetch_one(&lab.pool)
    .await
    .unwrap();
    assert_eq!(untried, 1);

    // The library gets another folder, with all but one of its films.
    lab.remove("films/Copy (2000)/Copy (2000).mkv");
    lab.remove("films/Gone (2001).mkv");
    lab.rename("films", "movies");
    lab.folders(library, &["movies"]).await;
    lab.scan(library).await;
    let after = lab.titles(library).await;
    let mut want = now;
    want[0].1 = "Gone 2001 watched x0".into();
    want[3].1 = "Copy 2000 watched x1".into();
    want.remove(4);
    assert_eq!(after, want);
    let again = lab.scan(library).await;
    assert_eq!((again.moved_files, again.missing_files), (0, 0));
    assert_eq!(lab.titles(library).await, want);
}

async fn shows(lab: &Lab) {
    for name in [
        "Plain/Season 01/Plain - S01E01 - First.mkv",
        "Some Show/Season 01/Some Show - S01E01.mkv",
        "Some Show/Season 01/Some Show - S01E02 - Homecoming.mkv",
    ] {
        lab.clip(&format!("shows/{name}"));
    }
    let library = lab.library("shows", &["shows"]).await;
    lab.scan(library).await;
    let first = lab.titles(library).await;
    lab.enjoy(lab.id(library, "Some Show").await, false, true)
        .await;
    lab.enjoy(lab.id(library, "Homecoming").await, true, false)
        .await;
    lab.enjoy(lab.id(library, "Episode 1").await, true, false)
        .await;
    lab.sql(
        "UPDATE media_items SET metadata_status = 'matched' WHERE title = 'Some Show';
         UPDATE media_items SET title = 'The Vanishing' WHERE title = 'Episode 1'",
    )
    .await;

    // The folder gets its year, and both shows a better copy, as Sonarr
    // brings them. Only the show nothing is known of takes the new name.
    lab.rename("shows/Some Show", "shows/Some Show (2020)");
    for (from, to) in [
        (
            "Plain/Season 01/Plain - S01E01 - First.mkv",
            "Plain/Season 01/Plain - S01E01 - Premiere [Bluray-1080p].mkv",
        ),
        (
            "Some Show (2020)/Season 01/Some Show - S01E01.mkv",
            "Some Show (2020)/Season 01/Some Show - S01E01 [Bluray-1080p].mkv",
        ),
    ] {
        lab.remove(&format!("shows/{from}"));
        lab.clip(&format!("shows/{to}"));
    }
    let report = lab.scan(library).await;
    assert_eq!((report.moved_files, report.created_items), (1, 0));
    let now = lab.titles(library).await;
    assert_eq!(
        lines(&now),
        [
            "Plain x1",
            "Premiere x1",
            "Some Show 2020 liked matched x2",
            "The Vanishing 2020 watched x1",
            "Homecoming 2020 watched x1",
        ]
    );
    let ids = |all: &[(Uuid, String)]| all.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    assert_eq!(ids(&now), ids(&first));
}

/// A film that couldn't be read once is read by the next scan, and one that
/// comes while a scan runs is found by the next.
async fn unreadable_and_late(lab: &Lab) {
    let library: Uuid = sqlx::query_scalar("SELECT id FROM libraries WHERE kind = 'movies'")
        .fetch_one(&lab.pool)
        .await
        .unwrap();
    let shaky = "movies/Shaky (2003).mkv";
    lab.clip(shaky);
    lab.mark(shaky, "unreadable", true);
    let streams = || async {
        let known: (Option<i64>, i64) = sqlx::query_as(
            "SELECT f.duration_ms, (SELECT count(*) FROM media_streams s WHERE s.file_id = f.id)
             FROM media_files f WHERE f.path LIKE '%Shaky%'",
        )
        .fetch_one(&lab.pool)
        .await
        .unwrap();
        known
    };
    let report = lab.scan(library).await;
    assert_eq!((report.errors.len(), streams().await), (1, (None, 0)));
    lab.mark(shaky, "unreadable", false);
    lab.a_day_later().await;
    let report = lab.scan(library).await;
    assert_eq!((report.errors.len(), streams().await), (0, (Some(1000), 1)));

    let slow = "movies/Slow (2004).mkv";
    lab.clip(slow);
    lab.mark(slow, "slow", true);
    let first = lab.scan(library);
    let second = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        lab.clip("movies/Late (2005).mkv");
        lab.scan(library).await
    };
    let release = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        lab.mark(slow, "slow", false);
    };
    tokio::join!(first, second, release);
    lab.id(library, "Late 2005 x1").await;
}

/// D188: an extra is under the film or show whose it is, and follows it.
async fn extras(lab: &Lab) {
    for name in [
        "Alone (1990)/Alone (1990).mkv",
        "Alone (1990)/Alone (1990)-trailer.mkv",
        "Alone (1990)/Extras/Deleted Scenes/Alone - The Bank.mkv",
        "Apart (1990)/Apart (1990).mkv",
        "Apart (1990)/Extras/Rain.mkv",
        "Apart (1990)/Extras/Snow.mkv",
        "Loose (1999).mkv",
        "Loose.1999.Trailer.1080p.WEB-DL.mkv",
        "Pair/Left (2001).mkv",
        "Pair/Right (2002).mkv",
        "Pair/Right (2002)-trailer.mkv",
        // Of either film, and of none.
        "Pair/Extras/Whose.mkv",
        "Trailers/Coming soon.mkv",
        "Night Desk/Season 01/Night Desk - S01E01 - Pilot.mkv",
        "Night Desk/Season 01/Featurettes/Bloopers.mkv",
        "Night Desk/Specials/The Film.mkv",
        "Night Desk/Trailers/Season 2.mkv",
    ] {
        lab.clip(&format!("mixed/{name}"));
    }
    let words = lab.path("mixed/Night Desk/Trailers/Season 2.en.srt");
    fs::write(words, "1\n00:00:00,000 --> 00:00:01,000\nSoon.\n").unwrap();
    let library = lab.library("shows", &["mixed"]).await;
    let report = lab.scan(library).await;
    assert_eq!((report.skipped_extras, report.errors.len()), (2, 0));
    let read = || async {
        let lines: Vec<(String, Uuid)> = sqlx::query_as(
            "SELECT concat_ws(' ', p.title || ':', i.title, u.position_ms,
                    (SELECT t.language FROM subtitle_tracks t
                     JOIN media_files f ON f.id = t.file_id WHERE f.item_id = i.id),
                    CASE WHEN NOT i.available THEN 'gone' END), i.id
             FROM media_items i JOIN media_items p ON p.id = i.parent_id
             LEFT JOIN user_data u ON u.item_id = i.id
             WHERE i.library_id = $1 AND i.kind = 'extra' ORDER BY i.stable_key COLLATE \"C\"",
        )
        .bind(library)
        .fetch_all(&lab.pool)
        .await
        .unwrap();
        lines
    };
    let names = |lines: &[(String, Uuid)]| -> Vec<String> {
        lines.iter().map(|(line, _)| line.clone()).collect()
    };
    let first = read().await;
    let mut want = [
        "Alone: Trailer",
        "Alone: The Bank",
        "Apart: Rain",
        "Apart: Snow",
        "Loose: Trailer",
        "Night Desk: Bloopers",
        "Night Desk: Season 2 en",
        "Right: Trailer",
    ]
    .map(String::from);
    assert_eq!(names(&first), want);

    // The film's folder is renamed, with a better copy of it.
    sqlx::query(
        "INSERT INTO user_data (profile_id, item_id, position_ms)
         SELECT $1, unnest($2::uuid[]), 300",
    )
    .bind(lab.profile)
    .bind([first[1].1, first[2].1])
    .execute(&lab.pool)
    .await
    .unwrap();
    lab.rename("mixed/Alone (1990)", "mixed/Alone (1990) {tmdb-7}");
    lab.remove("mixed/Alone (1990) {tmdb-7}/Alone (1990).mkv");
    lab.clip("mixed/Alone (1990) {tmdb-7}/Alone (1990) Bluray-1080p.mkv");
    lab.scan(library).await;
    want[1] = "Alone: The Bank 300".into();
    want[2] = "Apart: Rain 300".into();
    let second = read().await;
    assert_eq!(names(&second), want);
    let report = lab.scan(library).await;
    assert_eq!((report.moved_files, report.created_items), (0, 0));
    assert_eq!(read().await, second);

    // Another film turns out to be a cut of it. One of its extras is left behind.
    lab.rename(
        "mixed/Apart (1990)/Apart (1990).mkv",
        "mixed/Alone (1990) {tmdb-7}/Alone (1990) {edition-Long}.mkv",
    );
    lab.rename(
        "mixed/Apart (1990)/Extras/Rain.mkv",
        "mixed/Alone (1990) {tmdb-7}/Extras/Rain.mkv",
    );
    assert_eq!(lab.scan(library).await.skipped_extras, 3);
    want[2] = "Alone: Rain 300".into();
    want[3] = "Alone: Snow gone".into();
    assert_eq!(names(&read().await), want);
    let films: Vec<String> = sqlx::query_scalar(
        "SELECT title FROM media_items WHERE library_id = $1 AND kind = 'movie'
         ORDER BY title COLLATE \"C\"",
    )
    .bind(library)
    .fetch_all(&lab.pool)
    .await
    .unwrap();
    // One Alone is gone: the copy that was replaced.
    assert_eq!(
        films,
        ["Alone", "Alone", "Left", "Loose", "Right", "The Film"]
    );

    // It was another film all along, and the names say more than its own.
    lab.remove("mixed/Alone (1990) {tmdb-7}/Alone (1990) Bluray-1080p.mkv");
    lab.remove("mixed/Alone (1990) {tmdb-7}/Alone (1990) {edition-Long}.mkv");
    lab.clip("mixed/Alone (1990) {tmdb-7}/Together (1991).mkv");
    // A show that is gone has its extras left behind.
    lab.remove("mixed/Night Desk/Season 01/Night Desk - S01E01 - Pilot.mkv");
    lab.remove("mixed/Night Desk/Specials/The Film.mkv");
    assert_eq!(lab.scan(library).await.skipped_extras, 5);
    for (at, line) in [
        (0, "Together: Alone 1990"),
        (1, "Together: Alone - The Bank 300"),
        (2, "Together: Rain 300"),
        (5, "Night Desk: Bloopers gone"),
        (6, "Night Desk: Season 2 en gone"),
    ] {
        want[at] = line.into();
    }
    assert_eq!(names(&read().await), want);
}

async fn music(lab: &Lab) {
    // One album in two formats, and two artists' albums of one name in one
    // folder, with a song that doesn't say whose.
    let moon = |year: &str| {
        for (folder, ending) in [("Lossless", "flac"), ("Phone", "mp3")] {
            for (n, title) in [(1, "La Femme"), (2, "Sexy Boy")] {
                let tags = format!(
                    "album=Moon Safari; album_artist=Air; artist=Air; title={title}; \
                     track={n}; date={year}"
                );
                lab.song(&format!("music/{folder}/{n}.{ending}"), 1, &tags);
            }
        }
    };
    moon("1997");
    let hits = |file: &str, artist: &str, title: &str| {
        let tags = format!("album=Greatest Hits; album_artist={artist}; title={title}");
        lab.song(&format!("music/All/{file}.mp3"), 1, &tags);
    };
    hits("a", "Queen", "Innuendo");
    hits("b", "ABBA", "SOS");
    hits("c", "Queen feat. Bowie", "Under Pressure");
    let library = lab.library("music", &["music"]).await;
    lab.scan(library).await;
    let song = lab.id(library, "Sexy Boy").await;
    lab.enjoy(song, false, true).await;
    lab.enjoy(lab.id(library, "Moon Safari").await, false, true)
        .await;
    lab.list(library, &[song]).await;
    let of_hits = [
        "Greatest Hits x1",
        "Greatest Hits x2",
        "SOS x1",
        "Innuendo x1",
        "Under Pressure x1",
    ];
    let mut all = lines(&lab.titles(library).await)
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
    all.sort();
    let mut want: Vec<&str> = of_hits.to_vec();
    want.extend([
        "La Femme 1997 x2",
        "Moon Safari 1997 liked x4",
        "Sexy Boy 1997 liked listed 1 x2",
    ]);
    want.sort();
    assert_eq!(all, want);

    // The year is put right in every file at once.
    moon("1998");
    // A song that can't be read just now, while another one comes.
    lab.mark("music/All/a.mp3", "unreadable", true);
    hits("d", "Queen", "One Vision");
    lab.mark("music/All/d.mp3", "unreadable", true);
    lab.scan(library).await;
    lab.id(library, "Sexy Boy 1998 liked listed 1 x2").await;
    let changed: bool = sqlx::query_scalar(
        "SELECT updated_at > now() - interval '30 minutes' FROM playlists WHERE library_id = $1",
    )
    .bind(library)
    .fetch_one(&lab.pool)
    .await
    .unwrap();
    assert!(changed, "the apps fetch the playlist again");
    lab.id(library, "Moon Safari 1998 liked x4").await;
    lab.id(library, "Innuendo x1").await;
    lab.id(library, "Greatest Hits x2").await;
    lab.id(library, "d x1").await;
    lab.mark("music/All/a.mp3", "unreadable", false);
    lab.mark("music/All/d.mp3", "unreadable", false);
    lab.a_day_later().await;
    let report = lab.scan(library).await;
    assert_eq!(report.errors, Vec::<String>::new());
    let mut all = lines(&lab.titles(library).await)
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
    all.sort();
    let mut want: Vec<&str> = of_hits
        .iter()
        .filter(|l| !l.ends_with("x2"))
        .copied()
        .collect();
    want.extend([
        "Greatest Hits x3",
        "La Femme 1998 x2",
        "Moon Safari 1998 liked x4",
        "One Vision x1",
        "Sexy Boy 1998 liked listed 1 x2",
    ]);
    want.sort();
    assert_eq!(all, want);
}

async fn books(lab: &Lab) {
    // The folders name the book and its series.
    lab.song("books/Ann Field/the dune saga/Dune/01.mp3", 2, "track=1");
    lab.song("books/Ann Field/the dune saga/Dune/02.mp3", 3, "track=2");
    let library = lab.library("audiobooks", &["books", "more"]).await;
    fs::create_dir_all(lab.root.join("more")).unwrap();
    lab.scan(library).await;
    let book = lab.id(library, "Dune").await;
    sqlx::query(
        "INSERT INTO book_progress (profile_id, item_id, position_ms) VALUES ($1, $2, 2500)",
    )
    .bind(lab.profile)
    .bind(book)
    .execute(&lab.pool)
    .await
    .unwrap();
    // The book, its place, its series, its overview and its tracks in order.
    let read = || async {
        let lines: Vec<String> = sqlx::query_scalar(
            "SELECT concat_ws(' ', i.title, i.year, p.position_ms, s.name, i.overview,
                    (SELECT string_agg(right(f.path, 6) || ' ' || round(f.duration_ms, -3), ' '
                                       ORDER BY f.track_index)
                     FROM media_files f WHERE f.item_id = i.id AND f.available),
                    (SELECT count(*) FROM book_chapters c WHERE c.item_id = i.id))
             FROM media_items i LEFT JOIN book_progress p ON p.item_id = i.id
             LEFT JOIN book_series b ON b.item_id = i.id LEFT JOIN series s ON s.id = b.series_id
             WHERE i.kind = 'audiobook' ORDER BY i.stable_key",
        )
        .fetch_all(&lab.pool)
        .await
        .unwrap();
        lines
    };
    let tracks = "01.mp3 2000 02.mp3 3000 2";
    assert_eq!(read().await, [format!("Dune 2500 the dune saga {tracks}")]);

    lab.rename(
        "books/Ann Field/the dune saga/Dune",
        "books/Ann Field/The Dune Saga/Dune Messiah",
    );
    lab.scan(library).await;
    let renamed = format!("Dune Messiah 2500 The Dune Saga {tracks}");
    assert_eq!(read().await, [renamed.as_str()]);

    // Its first track can't be read just now, while a description comes.
    let folder = "books/Ann Field/The Dune Saga/Dune Messiah";
    lab.mark(&format!("{folder}/01.mp3"), "unreadable", true);
    fs::write(lab.path(&format!("{folder}/desc.txt")), "Sand.").unwrap();
    assert_eq!(lab.scan(library).await.errors.len(), 1);
    assert_eq!(read().await, [renamed]);
    lab.mark(&format!("{folder}/01.mp3"), "unreadable", false);
    lab.scan(library).await;
    let described = format!("Dune Messiah 2500 The Dune Saga Sand. {tracks}");
    assert_eq!(read().await, [described.as_str()]);

    // On its way to another disk it is in both folders.
    for track in ["01.mp3", "02.mp3"] {
        let copy = lab.path(&format!(
            "more/Ann Field/The Dune Saga/Dune Messiah/{track}"
        ));
        fs::copy(lab.path(&format!("{folder}/{track}")), copy).unwrap();
    }
    lab.scan(library).await;
    assert_eq!(read().await, [described]);
}

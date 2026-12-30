//! The matcher + apply step (MD2).
//!
//! The first of these to name a record the provider has is fetched,
//! confidence 1.0:
//! 0. The item's sidecar (XFER4). Whatever a match applies, the
//!    sidecar's own fields are then put back over it: a sidecar is
//!    authoritative over automatic provider lookups (D14). An admin's
//!    manual fix (MD4) is not automatic, so it wins over the sidecar.
//!    0b. The item's `.nfo` (XFER6). An NFO is an input, not an authority:
//!    the provider's values then stand, and nothing of the NFO is put
//!    back (its title was already applied by the scanner, and the
//!    provider doesn't set a movie's or series' title).
//! 1. The match it has (D172). A new episode doesn't change that, and
//!    neither does **Match metadata**. An admin's fix does, and so does a
//!    sidecar, an NFO or a name with another id in it ([`follow_ids`]).
//!    1b. An id an *arr tool wrote into the names of its folders and files
//!    (`{tmdb-603}`, `[tvdbid=78804]`).
//!
//! Otherwise it searches by normalised title + year and scores every
//! candidate:
//! 2. Auto-apply only at >= 0.85 confidence with a clear margin over the
//!    runner-up.
//! 3. A plausible-but-uncertain best (>= 0.45) parks the item in
//!    `needs_review` with its candidates stored for the fix-match
//!    API. Below that, the item stays `unmatched`.
//!
//! The matcher never silently guesses: a wrong match is worse
//! than no match, because it poisons artwork, ratings and watch
//! state downstream.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use parlour_metadata::{
    extract_provider_ids, score_candidate, CastMember, Details, EpisodeInfo, MediaKind,
    MetadataProvider, ProviderError, AUTO_MATCH_MARGIN, AUTO_MATCH_THRESHOLD, REVIEW_THRESHOLD,
};

use crate::parse::sort_title;
use crate::scan::read_known_name;

#[derive(Debug, thiserror::Error)]
pub enum MatchError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("provider error: {0}")]
    Provider(#[from] ProviderError),
    #[error("no such item")]
    NotFound,
    #[error("item kind {0} does not take metadata directly")]
    Skipped(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchOutcome {
    pub status: String,
    pub provider: Option<String>,
    pub provider_id: Option<i64>,
    pub confidence: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct ItemRow {
    kind: String,
    title: String,
    year: Option<i32>,
    matched: bool,
    tmdb_id: Option<i64>,
    tvdb_id: Option<i64>,
}

/// The one of two ids that is this provider's.
fn id_of(provider: &str, tmdb: Option<i64>, tvdb: Option<i64>) -> Option<i64> {
    match provider {
        "tmdb" => tmdb,
        "tvdb" => tvdb,
        _ => None,
    }
}

async fn load_item(pool: &parlour_db::PgPool, item_id: Uuid) -> Result<ItemRow, MatchError> {
    sqlx::query_as(
        "SELECT kind, title, year, metadata_status = 'matched' AS matched, tmdb_id, tvdb_id
         FROM media_items WHERE id = $1",
    )
    .bind(item_id)
    .fetch_optional(pool)
    .await?
    .ok_or(MatchError::NotFound)
}

fn media_kind(kind: &str) -> Result<MediaKind, MatchError> {
    match kind {
        "movie" => Ok(MediaKind::Movie),
        "series" => Ok(MediaKind::Show),
        other => Err(MatchError::Skipped(other.to_string())),
    }
}

async fn set_status(
    pool: &parlour_db::PgPool,
    item_id: Uuid,
    status: &str,
    provider: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE media_items SET metadata_status = $2, metadata_provider = $3,
                last_metadata_at = now() WHERE id = $1",
    )
    .bind(item_id)
    .bind(status)
    .bind(provider)
    .execute(pool)
    .await?;
    Ok(())
}

/// Take back what a title got from the record it was matched as: it is
/// another film or show, and nothing of the wrong one may stay, least of all
/// its age rating (R25-37). The year and the episodes' titles are the file
/// names' again. Returns the title and those episodes.
pub(crate) async fn forget_record(
    conn: &mut sqlx::PgConnection,
    item_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let files: Vec<(Uuid, String, bool, bool)> = sqlx::query_as(
        "SELECT DISTINCT ON (f.item_id) f.item_id, f.relative_path, f.part_index IS NOT NULL,
                l.kind = 'shows'
         FROM media_files f JOIN libraries l ON l.id = f.library_id
         WHERE f.item_id IN (SELECT $1::uuid UNION ALL
                             SELECT e.id FROM media_items s JOIN media_items e ON e.parent_id = s.id
                             WHERE s.parent_id = $1)
         ORDER BY f.item_id, f.available DESC, f.relative_path, f.path",
    )
    .bind(item_id)
    .fetch_all(&mut *conn)
    .await?;
    let (mut ids, mut titles, mut sort_titles) = (Vec::new(), Vec::new(), Vec::new());
    let mut year = None;
    for (id, relative_path, part, shows) in files {
        let (name, _) = read_known_name(shows, &relative_path, part);
        year = year.or(name.year);
        ids.push(id);
        sort_titles.push(sort_title(&name.title));
        titles.push(name.title);
    }
    sqlx::query(
        "UPDATE media_items e SET title = n.title, sort_title = n.sort_title, overview = NULL,
                air_date = NULL, runtime_minutes = NULL, updated_at = now()
         FROM unnest($1::uuid[], $2::text[], $3::text[]) AS n(id, title, sort_title)
         WHERE e.id = n.id AND e.kind = 'episode'",
    )
    .bind(&ids)
    .bind(&titles)
    .bind(&sort_titles)
    .execute(&mut *conn)
    .await?;
    ids.push(item_id);
    sqlx::query("DELETE FROM images WHERE item_id = ANY($1) AND source_url IS NOT NULL")
        .bind(&ids)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM item_people WHERE item_id = $1 AND role = 'actor'")
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM film_collection_items WHERE item_id = $1")
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE media_items SET tmdb_id = NULL, tvdb_id = NULL, imdb_id = NULL,
                overview = NULL, content_rating = NULL, genres = '{}', vote_average = NULL,
                runtime_minutes = NULL, year = $2, metadata_status = 'unmatched',
                metadata_provider = NULL, last_metadata_at = NULL, updated_at = now()
         WHERE id = $1",
    )
    .bind(item_id)
    .bind(year)
    .execute(&mut *conn)
    .await?;
    Ok(ids)
}

/// A sidecar, an NFO or a name that is new or was changed has these ids. A
/// title that is matched as another record, or has no match, is looked up
/// again after the scan. What another record gave goes, so the titles added
/// to `touched` get what their own sidecars and NFOs say again.
///
/// Returns whether the title lost its match.
pub(crate) async fn follow_ids(
    conn: &mut sqlx::PgConnection,
    item_id: Uuid,
    tmdb: Option<i64>,
    tvdb: Option<i64>,
    touched: &mut HashSet<Uuid>,
) -> Result<bool, sqlx::Error> {
    if tmdb.or(tvdb).is_none() {
        return Ok(false);
    }
    let another: Option<bool> = sqlx::query_scalar(
        "UPDATE media_items SET last_metadata_at = NULL
         WHERE id = $1 AND kind IN ('movie', 'series')
           AND (metadata_status <> 'matched'
                OR CASE metadata_provider WHEN 'tmdb' THEN tmdb_id <> $2
                                          WHEN 'tvdb' THEN tvdb_id <> $3 END)
         RETURNING metadata_status = 'matched'",
    )
    .bind(item_id)
    .bind(tmdb)
    .bind(tvdb)
    .fetch_optional(&mut *conn)
    .await?;
    if another == Some(true) {
        touched.extend(forget_record(conn, item_id).await?);
    }
    Ok(another == Some(true))
}

/// Apply fetched details to an item (and, for a series, episode
/// data to its episode children). Also records provider artwork
/// as `images` rows for the artwork job to cache (MD3).
///
/// The item counts as looked up (`last_metadata_at`) only once everything
/// was fetched. A show whose seasons were refused is taken again after the
/// next scan (R25-39).
pub async fn apply_details<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    item_id: Uuid,
    details: &Details,
) -> Result<(), MatchError> {
    let item = load_item(pool, item_id).await?;
    let mut tx = pool.begin().await?;
    if id_of(&details.provider, item.tmdb_id, item.tvdb_id)
        .map_or(item.matched, |id| id != details.provider_id)
    {
        forget_record(&mut tx, item_id).await?;
    }
    sqlx::query(
        "UPDATE media_items SET
             tmdb_id = COALESCE($2, tmdb_id),
             tvdb_id = COALESCE($3, tvdb_id),
             imdb_id = COALESCE($4, imdb_id),
             overview = COALESCE($5, overview),
             content_rating = COALESCE($6, content_rating),
             genres = CASE WHEN $7::text[] = '{}' THEN genres ELSE $7 END,
             vote_average = COALESCE($8, vote_average),
             runtime_minutes = COALESCE($9, runtime_minutes),
             year = COALESCE(year, $10),
             metadata_status = 'matched', metadata_provider = $11,
             last_metadata_at = NULL, updated_at = now()
         WHERE id = $1",
    )
    .bind(item_id)
    .bind(details.tmdb_id)
    .bind(details.tvdb_id)
    .bind(&details.imdb_id)
    .bind(&details.overview)
    .bind(&details.content_rating)
    .bind(&details.genres)
    .bind(details.vote_average)
    .bind(details.runtime_minutes)
    .bind(details.year)
    .bind(&details.provider)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    crate::recommendations::cache_recommendations(pool, item_id, details).await?;
    sqlx::query("DELETE FROM metadata_candidates WHERE item_id = $1")
        .bind(item_id)
        .execute(pool)
        .await?;

    // Cast (people + item_people). Replaced wholesale per fetch.
    sqlx::query("DELETE FROM item_people WHERE item_id = $1 AND role = 'actor'")
        .bind(item_id)
        .execute(pool)
        .await?;
    for member in &details.cast {
        let person_id: (Uuid,) = sqlx::query_as(
            "INSERT INTO people (name, tmdb_id) VALUES ($1, $2)
             ON CONFLICT (name) DO UPDATE
                 SET tmdb_id = COALESCE(people.tmdb_id, EXCLUDED.tmdb_id)
             RETURNING id",
        )
        .bind(&member.name)
        .bind(if details.provider == "tmdb" {
            member.provider_person_id
        } else {
            None
        })
        .fetch_one(pool)
        .await?;
        sqlx::query(
            "INSERT INTO item_people (item_id, person_id, role, character_name, sort_order)
             VALUES ($1, $2, 'actor', $3, $4)
             ON CONFLICT (item_id, person_id, role)
             DO UPDATE SET character_name = EXCLUDED.character_name,
                           sort_order = EXCLUDED.sort_order",
        )
        .bind(item_id)
        .bind(person_id.0)
        .bind(&member.character)
        .bind(member.order)
        .execute(pool)
        .await?;
    }
    save_photos(pool, &details.cast).await?;
    save_collection(pool, item_id, details).await?;

    for (kind, variant, url) in [
        ("poster", "original", &details.poster_url),
        ("poster", "w300", &details.poster_url),
        ("backdrop", "original", &details.backdrop_url),
        ("logo", "original", &details.logo_url),
    ] {
        if let Some(url) = url {
            want_picture(pool, item_id, kind, variant, url).await?;
        }
    }

    // Series: pull each season's episodes and enrich the episode
    // items the scanner created.
    if item.kind == "series" {
        let seasons: Vec<(Uuid, i32)> = sqlx::query_as(
            "SELECT id, season_number FROM media_items
             WHERE parent_id = $1 AND kind = 'season' AND season_number IS NOT NULL
             ORDER BY season_number",
        )
        .bind(item_id)
        .fetch_all(pool)
        .await?;
        for (season_id, season_number) in seasons {
            let mut episodes = season_or_none(provider, details.provider_id, season_number).await?;
            let items: Vec<(Uuid, i32, Option<i32>)> = sqlx::query_as(
                "SELECT id, episode_number, episode_number_end FROM media_items
                 WHERE parent_id = $1 AND kind = 'episode' AND episode_number IS NOT NULL
                   AND aired_on IS NULL",
            )
            .bind(season_id)
            .fetch_all(pool)
            .await?;
            for &(_, first, last) in &items {
                if let Some(last) = last {
                    join_episodes(&mut episodes, first, last);
                }
            }
            for ep in &episodes {
                if let Some((id, ..)) = items.iter().find(|(_, n, _)| *n == ep.episode) {
                    save_episode(pool, *id, ep).await?;
                }
            }
        }
        match_dated_episodes(pool, provider, item_id, details.provider_id).await?;
    }
    sqlx::query("UPDATE media_items SET last_metadata_at = now() WHERE id = $1")
        .bind(item_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Remember where TMDB has the cast's pictures (D186). People are one row per
/// name, and a second actor of a name doesn't replace the first.
pub(crate) async fn save_photos(
    pool: &parlour_db::PgPool,
    cast: &[CastMember],
) -> Result<(), sqlx::Error> {
    let column = |c: &CastMember| (c.name.clone(), (c.provider_person_id, c.photo_url.clone()));
    let (names, (ids, photos)): (Vec<_>, (Vec<_>, Vec<_>)) = cast.iter().map(column).unzip();
    sqlx::query(
        "UPDATE people p SET tmdb_id = c.tmdb_id, photo_url = c.photo_url
         FROM unnest($1::text[], $2::bigint[], $3::text[]) AS c(name, tmdb_id, photo_url)
         WHERE p.name = c.name AND COALESCE(p.tmdb_id, c.tmdb_id) = c.tmdb_id
           AND p.photo_url IS DISTINCT FROM c.photo_url",
    )
    .bind(names)
    .bind(ids)
    .bind(photos)
    .execute(pool)
    .await?;
    Ok(())
}

/// Remember which of TMDB's collections a film is in, if any (D187).
pub(crate) async fn save_collection(
    pool: &parlour_db::PgPool,
    item_id: Uuid,
    details: &Details,
) -> Result<(), sqlx::Error> {
    let Some(c) = &details.collection else {
        sqlx::query("DELETE FROM film_collection_items WHERE item_id = $1")
            .bind(item_id)
            .execute(pool)
            .await?;
        return Ok(());
    };
    sqlx::query(
        "WITH known AS (
             INSERT INTO film_collections (tmdb_id, name, poster_url) VALUES ($2, $3, $4)
             ON CONFLICT (tmdb_id) DO UPDATE
                 SET name = EXCLUDED.name, poster_url = EXCLUDED.poster_url
             RETURNING tmdb_id)
         INSERT INTO film_collection_items (item_id, collection_id, released_on)
         SELECT $1, tmdb_id, $5 FROM known
         ON CONFLICT (item_id) DO UPDATE
             SET collection_id = EXCLUDED.collection_id, released_on = EXCLUDED.released_on",
    )
    .bind(item_id)
    .bind(c.id)
    .bind(&c.name)
    .bind(&c.poster_url)
    .bind(c.released_on.as_deref().and_then(date))
    .execute(pool)
    .await?;
    Ok(())
}

/// A provider's date, such as `1999-03-31`.
fn date(text: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

/// Have the artwork job fetch a picture, unless the item has it. The one it
/// replaces stays until then.
async fn want_picture(
    pool: &parlour_db::PgPool,
    item_id: Uuid,
    kind: &str,
    variant: &str,
    url: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO images (item_id, kind, variant, path, source_url)
         SELECT $1, $2, $3, 'pending:' || $2 || ':' || $3, $4
         WHERE NOT EXISTS (SELECT 1 FROM images WHERE item_id = $1 AND kind = $2
                                                  AND variant = $3 AND source_url = $4)
         ON CONFLICT (item_id, kind, path) DO UPDATE SET source_url = EXCLUDED.source_url",
    )
    .bind(item_id)
    .bind(kind)
    .bind(variant)
    .bind(url)
    .execute(pool)
    .await?;
    Ok(())
}

/// The most seasons asked for when looking for dated episodes.
const DATED_SEASONS: i32 = 80;

/// D157: find a show's dated episodes by the day they aired. Some shows
/// have a season for each year, so that is tried first; others count
/// theirs from 1. One that isn't found keeps the title its file gave.
async fn match_dated_episodes<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    show: Uuid,
    provider_id: i64,
) -> Result<(), MatchError> {
    let mut wanted: HashMap<String, Uuid> = sqlx::query_as::<_, (String, Uuid)>(
        "SELECT e.aired_on::text, e.id FROM media_items e
         JOIN media_items se ON se.id = e.parent_id
         WHERE se.parent_id = $1 AND e.kind = 'episode' AND e.aired_on IS NOT NULL",
    )
    .bind(show)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    let mut years: Vec<i32> = wanted.keys().filter_map(|d| d[..4].parse().ok()).collect();
    years.sort_unstable();
    years.dedup();
    for season in years.into_iter().chain(1..=DATED_SEASONS) {
        if wanted.is_empty() {
            break;
        }
        let episodes = season_or_none(provider, provider_id, season).await?;
        if episodes.is_empty() && season <= DATED_SEASONS {
            break;
        }
        for ep in &episodes {
            if let Some(id) = ep.air_date.as_ref().and_then(|d| wanted.remove(d)) {
                save_episode(pool, id, ep).await?;
            }
        }
    }
    Ok(())
}

/// A season's episodes: none when the provider has no such season, as with a
/// `Season 2024` folder of a show it counts from 1.
async fn season_or_none<P: MetadataProvider>(
    provider: &P,
    show: i64,
    season: i32,
) -> Result<Vec<EpisodeInfo>, ProviderError> {
    match provider.season_episodes(show, season).await {
        Err(ProviderError::Status(404)) => Ok(Vec::new()),
        found => found,
    }
}

/// Give an episode what the provider knows of it.
async fn save_episode(
    pool: &parlour_db::PgPool,
    id: Uuid,
    ep: &EpisodeInfo,
) -> Result<(), sqlx::Error> {
    let air_date = ep.air_date.as_deref().and_then(date);
    sqlx::query(
        "UPDATE media_items SET
             title = COALESCE($2, title), sort_title = COALESCE($3, sort_title),
             overview = COALESCE($4, overview),
             air_date = COALESCE($5, air_date),
             runtime_minutes = COALESCE($6, runtime_minutes),
             updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&ep.title)
    .bind(ep.title.as_deref().map(sort_title))
    .bind(&ep.overview)
    .bind(air_date)
    .bind(ep.runtime_minutes)
    .execute(pool)
    .await?;
    if let Some(still) = &ep.still_url {
        want_picture(pool, id, "still", "original", still).await?;
    }
    Ok(())
}

/// Make `first`'s record describe `first` to `last`, for a file that holds
/// them all (D134): their titles, overviews and running times together.
/// Without every title, the item keeps the one its file name gave.
fn join_episodes(episodes: &mut [EpisodeInfo], first: i32, last: i32) {
    let mut held: Vec<EpisodeInfo> = episodes
        .iter()
        .filter(|e| (first..=last).contains(&e.episode))
        .cloned()
        .collect();
    held.sort_by_key(|e| e.episode);
    held.dedup_by_key(|e| e.episode);
    let complete = held.len() as i32 == last - first + 1;
    let Some(record) = episodes.iter_mut().find(|e| e.episode == first) else {
        return;
    };
    let titles: Option<Vec<String>> = held.iter().map(|e| e.title.clone()).collect();
    record.title = titles.filter(|_| complete).map(|t| t.join(" / "));
    let overviews: Vec<String> = held.iter().filter_map(|e| e.overview.clone()).collect();
    record.overview = (!overviews.is_empty()).then(|| overviews.join("\n\n"));
    let minutes: Option<i32> = held.iter().map(|e| e.runtime_minutes).sum();
    record.runtime_minutes = minutes.filter(|_| complete);
}

/// The provider's id in the names of a title's files: for a show in those
/// of the folders its episodes are in (R25-40).
async fn id_in_names(
    pool: &parlour_db::PgPool,
    provider: &str,
    item_id: Uuid,
) -> Result<Option<i64>, sqlx::Error> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT relative_path FROM media_files WHERE item_id = $1
         UNION
         SELECT regexp_replace(f.relative_path, '[^/]*$', '')
         FROM media_items s JOIN media_items e ON e.parent_id = s.id
         JOIN media_files f ON f.item_id = e.id
         WHERE s.parent_id = $1
         ORDER BY 1",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await?;
    Ok(names.iter().find_map(|name| {
        let ids = extract_provider_ids(name);
        id_of(provider, ids.tmdb, ids.tvdb)
    }))
}

/// Match the item as this record, with the sidecar's fields over it.
async fn accept<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    item_id: Uuid,
    details: &Details,
    confidence: f64,
) -> Result<MatchOutcome, MatchError> {
    apply_details(pool, provider, item_id, details).await?;
    crate::sidecar::reapply_stored(pool, item_id).await?;
    Ok(MatchOutcome {
        status: "matched".into(),
        provider: Some(provider.name().into()),
        provider_id: Some(details.provider_id),
        confidence: Some(confidence),
    })
}

/// Match one top-level item (movie/series) against a provider.
pub async fn match_item<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    item_id: Uuid,
) -> Result<MatchOutcome, MatchError> {
    let item = load_item(pool, item_id).await?;
    let kind = media_kind(&item.kind)?;
    let name = provider.name();

    // What names the record, first the one that counts most. An id the
    // provider doesn't have (any more) says nothing.
    let sidecar = crate::sidecar::stored_document(pool, item_id).await?;
    let nfo = crate::sidecar::stored_nfo(pool, item_id).await?;
    let own = id_of(name, item.tmdb_id, item.tvdb_id).filter(|_| item.matched);
    let written = id_in_names(pool, name, item_id).await?;
    let named = [
        sidecar.and_then(|s| s.provider_id(name)),
        nfo.and_then(|n| n.provider_id(name)),
        own,
        written,
    ];
    for id in named.into_iter().flatten() {
        match provider.details(kind, id).await {
            Err(ProviderError::Status(404)) => {}
            details => return accept(pool, provider, item_id, &details?, 1.0).await,
        }
    }

    // Rule 2/3: scored search.
    let mut scored: Vec<(f64, parlour_metadata::Candidate)> = provider
        .search(kind, &item.title, item.year)
        .await?
        .into_iter()
        .map(|c| (score_candidate(&item.title, item.year, &c), c))
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let Some((best_score, best)) = scored.first().cloned() else {
        set_status(pool, item_id, "unmatched", Some(provider.name())).await?;
        return Ok(MatchOutcome {
            status: "unmatched".into(),
            provider: Some(provider.name().into()),
            provider_id: None,
            confidence: Some(0.0),
        });
    };
    let runner_up = scored.get(1).map(|(s, _)| *s).unwrap_or(0.0);

    if best_score >= AUTO_MATCH_THRESHOLD && best_score - runner_up >= AUTO_MATCH_MARGIN {
        let details = provider.details(kind, best.provider_id).await?;
        return accept(pool, provider, item_id, &details, best_score).await;
    }

    if best_score >= REVIEW_THRESHOLD {
        sqlx::query("DELETE FROM metadata_candidates WHERE item_id = $1")
            .bind(item_id)
            .execute(pool)
            .await?;
        for (score, cand) in scored.iter().take(5) {
            sqlx::query(
                "INSERT INTO metadata_candidates
                     (item_id, provider, provider_id, title, year, overview, poster_url, confidence)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 ON CONFLICT (item_id, provider, provider_id) DO NOTHING",
            )
            .bind(item_id)
            .bind(&cand.provider)
            .bind(cand.provider_id)
            .bind(&cand.title)
            .bind(cand.year)
            .bind(&cand.overview)
            .bind(&cand.poster_url)
            .bind(score)
            .execute(pool)
            .await?;
        }
        set_status(pool, item_id, "needs_review", Some(provider.name())).await?;
        return Ok(MatchOutcome {
            status: "needs_review".into(),
            provider: Some(provider.name().into()),
            provider_id: Some(best.provider_id),
            confidence: Some(best_score),
        });
    }

    set_status(pool, item_id, "unmatched", Some(provider.name())).await?;
    Ok(MatchOutcome {
        status: "unmatched".into(),
        provider: Some(provider.name().into()),
        provider_id: Some(best.provider_id),
        confidence: Some(best_score),
    })
}

/// Manual fix (MD4): fetch this exact provider record and apply.
/// The admin's choice wins over the item's sidecars (XFER4): they
/// are marked overridden until a sidecar file changes or the caller
/// rewrites them (`sidecar::write_item_sidecars`).
pub async fn apply_manual<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    item_id: Uuid,
    provider_id: i64,
) -> Result<(), MatchError> {
    let item = load_item(pool, item_id).await?;
    let kind = media_kind(&item.kind)?;
    let details = provider.details(kind, provider_id).await?;
    // First, so that the choice stands when a season is refused after this.
    crate::sidecar::mark_overridden(pool, item_id).await?;
    apply_details(pool, provider, item_id, &details).await
}

/// Match every top-level item in a library; summary JSON counts
/// by outcome. Per-item provider failures are counted, not fatal.
pub async fn match_library<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    library_id: Uuid,
    job_id: Option<Uuid>,
) -> Result<serde_json::Value, MatchError> {
    let items: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM media_items
         WHERE library_id = $1 AND parent_id IS NULL AND kind IN ('movie', 'series')
         ORDER BY sort_title",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    match_items(pool, provider, &items, job_id).await
}

/// The library's top-level items a scan brought that no match has
/// looked at yet: never tried (`last_metadata_at` unset), or a matched
/// series with an episode newer than its last match (so the new
/// episode gets its title and still).
pub async fn new_items_to_match(
    pool: &parlour_db::PgPool,
    library_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT i.id FROM media_items i
         WHERE i.library_id = $1 AND i.parent_id IS NULL AND i.kind IN ('movie', 'series')
           AND (i.last_metadata_at IS NULL
                OR (i.kind = 'series' AND i.metadata_status = 'matched' AND EXISTS (
                     SELECT 1 FROM media_items se
                     JOIN media_items ep ON ep.parent_id = se.id
                     WHERE se.parent_id = i.id AND ep.created_at > i.last_metadata_at)))
         ORDER BY i.sort_title",
    )
    .bind(library_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Sullivan finding C: the match a scan queues by itself — only
/// [`new_items_to_match`], so a nightly scan of an unchanged library asks
/// the provider nothing, and a manual fix is never redone behind the
/// admin's back.
pub async fn match_new_in_library<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    library_id: Uuid,
    job_id: Option<Uuid>,
) -> Result<serde_json::Value, MatchError> {
    let items: Vec<(Uuid,)> = new_items_to_match(pool, library_id)
        .await?
        .into_iter()
        .map(|id| (id,))
        .collect();
    match_items(pool, provider, &items, job_id).await
}

/// This many requests in a row without an answer, and a job stops asking.
pub(crate) const GIVE_UP_AFTER: i32 = 3;

async fn match_items<P: MetadataProvider>(
    pool: &parlour_db::PgPool,
    provider: &P,
    items: &[(Uuid,)],
    job_id: Option<Uuid>,
) -> Result<serde_json::Value, MatchError> {
    let total = items.len() as i32;
    if let Some(job) = job_id {
        let _ = parlour_jobs::set_progress(pool, job, 0, total).await;
    }
    let mut counts = serde_json::json!({
        "matched": 0, "needs_review": 0, "unmatched": 0, "failed": 0, "total": total,
        "sidecars_written": 0, "nfos_written": 0
    });
    // NFOs left alone because another program wrote them (XFER6), so
    // an admin can see why (capped, as the artwork job's copies are).
    let mut nfos_left_alone: Vec<String> = Vec::new();
    let mut unanswered = 0;
    let mut done = 0i32;
    for (item_id,) in items {
        done += 1;
        let outcome = match_item(pool, provider, *item_id).await;
        match &outcome {
            Err(MatchError::Provider(ProviderError::Http(_))) => unanswered += 1,
            _ => unanswered = 0,
        }
        match outcome {
            Ok(outcome) => {
                if let Some(n) = counts.get_mut(outcome.status.as_str()) {
                    *n = serde_json::json!(n.as_i64().unwrap_or(0) + 1);
                }
                // XFER4: rewrite the item's sidecars where the library
                // opted in (a no-op otherwise, and for unmatched items).
                let written = crate::sidecar::write_item_sidecars(pool, *item_id).await?;
                counts["sidecars_written"] = serde_json::json!(
                    counts["sidecars_written"].as_i64().unwrap_or(0) + written.written as i64
                );
                counts["nfos_written"] = serde_json::json!(
                    counts["nfos_written"].as_i64().unwrap_or(0) + written.nfos_written as i64
                );
                for note in written.nfos_left_alone {
                    if nfos_left_alone.len() < 100 {
                        nfos_left_alone.push(note);
                    }
                }
                if let Some(job) = job_id {
                    for e in &written.errors {
                        let _ = parlour_jobs::add_error(pool, job, None, e).await;
                    }
                }
            }
            Err(e) => {
                counts["failed"] = serde_json::json!(counts["failed"].as_i64().unwrap_or(0) + 1);
                if let Some(job) = job_id {
                    let title = load_item(pool, *item_id).await.ok().map(|i| i.title);
                    let message = e.to_string();
                    let _ = parlour_jobs::add_error(pool, job, title.as_deref(), &message).await;
                }
            }
        }
        if let Some(job) = job_id {
            let _ = parlour_jobs::set_progress(pool, job, done, total).await;
        }
        // The scans wait for this (R25-41).
        if unanswered == GIVE_UP_AFTER {
            if let Some(job) = job_id {
                let message = format!(
                    "{} doesn't answer. New titles are looked up after the next scan.",
                    provider.name().to_uppercase()
                );
                let _ = parlour_jobs::add_error(pool, job, None, &message).await;
            }
            break;
        }
    }
    counts["nfos_left_alone"] = serde_json::json!(nfos_left_alone);
    if let Some(job) = job_id {
        let _ = parlour_jobs::set_result(pool, job, counts.clone()).await;
    }
    Ok(counts)
}

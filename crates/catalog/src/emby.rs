//! Emby cutover (Milestone 1.7): a read-only Emby API client
//! (E1) and the watch-state importer (E2/E3).
//!
//! Matching rule (from the TODO's baked-in research): match by
//! **ProviderIds (TMDB/TVDB/IMDb), never by title**. Emby keys
//! watch state by provider id, so duplicates of one film share
//! state — the importer applies state to every Parlour item with
//! the matching id ("import by title, not by file").
//! Episodes match through their series' provider id plus
//! season/episode numbers.
//!
//! The importer adds to what the profile has here and takes nothing
//! away (D184). It is idempotent and always reports: matched,
//! unmatched (listed by name), ambiguous, and skipped (no state
//! worth carrying). A dry run computes the same report without
//! writing anything.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------
// Client (E1)

#[derive(Debug, Clone, Default)]
pub struct EmbySettings {
    pub base_url: Option<String>,
    pub api_key: Option<String>,
}

impl EmbySettings {
    pub fn configured(&self) -> bool {
        self.base_url.is_some() && self.api_key.is_some()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EmbyError {
    #[error("Emby is not configured (set PARLOUR_EMBY_URL and PARLOUR_EMBY_API_KEY)")]
    NotConfigured,
    #[error("Emby request failed: {0}")]
    Http(String),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EmbyUser {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmbyUserData {
    #[serde(rename = "Played", default)]
    pub played: bool,
    #[serde(rename = "PlaybackPositionTicks", default)]
    pub position_ticks: i64,
    #[serde(rename = "PlayCount", default)]
    pub play_count: i32,
    #[serde(rename = "LastPlayedDate")]
    pub last_played: Option<DateTime<Utc>>,
    #[serde(rename = "IsFavorite", default)]
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmbyItem {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    #[serde(rename = "ProductionYear")]
    pub year: Option<i32>,
    #[serde(rename = "ProviderIds", default)]
    pub provider_ids: HashMap<String, String>,
    #[serde(rename = "UserData", default)]
    pub user_data: EmbyUserData,
    #[serde(rename = "ParentIndexNumber")]
    pub season_number: Option<i32>,
    #[serde(rename = "IndexNumber")]
    pub episode_number: Option<i32>,
    #[serde(rename = "SeriesId")]
    pub series_id: Option<String>,
    #[serde(rename = "SeriesName")]
    pub series_name: Option<String>,
    #[serde(rename = "RunTimeTicks")]
    pub runtime_ticks: Option<i64>,
}

#[derive(Deserialize)]
struct ItemsPage {
    #[serde(rename = "Items", default)]
    items: Vec<EmbyItem>,
    #[serde(rename = "TotalRecordCount", default)]
    total: usize,
}

pub struct EmbyClient {
    base: String,
    api_key: String,
    http: reqwest::Client,
}

impl EmbyClient {
    pub fn new(settings: &EmbySettings) -> Result<Self, EmbyError> {
        let (Some(base), Some(key)) = (&settings.base_url, &settings.api_key) else {
            return Err(EmbyError::NotConfigured);
        };
        Ok(Self {
            base: base.trim_end_matches('/').to_string(),
            api_key: key.clone(),
            http: parlour_metadata::books::http_client(),
        })
    }

    /// Test hook: point the client at a stub server.
    pub fn with_base(base: &str, api_key: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            api_key: api_key.to_string(),
            http: parlour_metadata::books::http_client(),
        }
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T, EmbyError> {
        let resp = self
            .http
            .get(format!("{}{}", self.base, path))
            .header("X-Emby-Token", &self.api_key)
            .send()
            .await
            .map_err(|e| EmbyError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(EmbyError::Http(format!("GET {path} -> {}", resp.status())));
        }
        resp.json::<T>()
            .await
            .map_err(|e| EmbyError::Http(e.to_string()))
    }

    pub async fn list_users(&self) -> Result<Vec<EmbyUser>, EmbyError> {
        self.get_json("/emby/Users").await
    }

    /// Fetch one item by id (used to resolve an episode's series
    /// provider ids).
    pub async fn get_item(&self, user_id: &str, item_id: &str) -> Result<EmbyItem, EmbyError> {
        self.get_json(&format!(
            "/emby/Users/{user_id}/Items/{item_id}?Fields=ProviderIds"
        ))
        .await
    }

    /// Page through every movie/episode/series of one user, with
    /// ProviderIds and UserData attached. Since 4.8.1 Emby leaves the last
    /// date out of UserData, and says 0 plays, unless both are asked for.
    pub async fn list_items(&self, user_id: &str) -> Result<Vec<EmbyItem>, EmbyError> {
        let page_size = 200;
        let mut start = 0usize;
        let mut all = Vec::new();
        loop {
            let path = format!(
                "/emby/Users/{user_id}/Items?Recursive=true&IncludeItemTypes=Movie,Episode,Series\
                 &Fields=ProviderIds,ProductionYear,UserDataPlayCount,UserDataLastPlayedDate\
                 &StartIndex={start}&Limit={page_size}"
            );
            let page: ItemsPage = self.get_json(&path).await?;
            let got = page.items.len();
            all.extend(page.items);
            start += got;
            if got == 0 || start >= page.total {
                break;
            }
        }
        Ok(all)
    }
}

// ---------------------------------------------------------------------
// Importer (E2 + E3)

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportReport {
    pub dry_run: bool,
    pub emby_items_with_state: usize,
    pub matched: usize,
    pub applied: usize,
    pub unmatched: usize,
    pub ambiguous: usize,
    pub skipped_no_state: usize,
    pub unmatched_items: Vec<String>,
    pub ambiguous_items: Vec<String>,
}

fn provider_i64(ids: &HashMap<String, String>, key: &str) -> Option<i64> {
    ids.get(key).and_then(|v| v.parse::<i64>().ok())
}

fn has_state(data: &EmbyUserData) -> bool {
    data.played || data.position_ticks > 0 || data.is_favorite
}

/// Convert Emby ticks (100 ns) to milliseconds.
pub fn ticks_to_ms(ticks: i64) -> i64 {
    ticks / 10_000
}

/// What Parlour has for one Emby title. `ambiguous`: the id is on titles
/// that aren't the same one. Nothing is written then, because guessing
/// would corrupt someone's watch history.
#[derive(Clone, Default)]
struct Found {
    ids: Vec<Uuid>,
    ambiguous: bool,
}

/// Run one user's import into one Parlour profile.
pub async fn run_import(
    pool: &parlour_db::PgPool,
    client: &EmbyClient,
    emby_user_id: &str,
    profile_id: Uuid,
    dry_run: bool,
) -> Result<ImportReport, EmbyError> {
    let items = client.list_items(emby_user_id).await?;
    let mut report = ImportReport {
        dry_run,
        ..Default::default()
    };

    // An episode is found through its show.
    let mut shows: HashMap<&str, Found> = HashMap::new();
    for item in items.iter().filter(|i| i.kind == "Series") {
        shows.insert(&item.id, find(pool, "series", &item.provider_ids).await?);
    }

    let (mut unmatched, mut ambiguous) = (Vec::new(), Vec::new());
    for item in &items {
        // What was watched of a show is on its episodes. Its heart is its own.
        let show = item.kind == "Series";
        if show && !item.user_data.is_favorite {
            continue;
        }
        if !has_state(&item.user_data) {
            report.skipped_no_state += 1;
            continue;
        }
        report.emby_items_with_state += 1;

        let found = match item.kind.as_str() {
            "Series" => shows[item.id.as_str()].clone(),
            "Episode" => find_episode(pool, item, &shows).await?,
            _ => find(pool, "movie", &item.provider_ids).await?,
        };
        if found.ambiguous {
            report.ambiguous += 1;
            ambiguous.push(item);
        } else if found.ids.is_empty() {
            report.unmatched += 1;
            unmatched.push(item);
        } else {
            // Emby shares state across duplicate copies of one
            // title; apply to all of them.
            report.matched += 1;
            if !dry_run {
                for id in found.ids {
                    if show {
                        add_heart(pool, profile_id, id).await?;
                    } else {
                        add_state(pool, profile_id, id, item).await?;
                    }
                    report.applied += 1;
                }
            }
        }
    }
    report.unmatched_items = names(&unmatched);
    report.ambiguous_items = names(&ambiguous);
    Ok(report)
}

/// What the report calls the titles it left out: a film with its year, and
/// a show once, with its episodes.
fn names(left_out: &[&EmbyItem]) -> Vec<String> {
    const LISTED: usize = 10;
    let mut names = Vec::new();
    let mut shows: BTreeMap<&str, Vec<(i32, i32)>> = BTreeMap::new();
    for item in left_out {
        match (&item.series_name, item.season_number, item.episode_number) {
            (Some(show), Some(season), Some(episode)) => {
                shows.entry(show).or_default().push((season, episode));
            }
            (Some(show), ..) => names.push(format!("{show} ({})", item.name)),
            (None, ..) => names.push(match item.year {
                Some(year) => format!("{} ({year})", item.name),
                None => item.name.clone(),
            }),
        }
    }
    for (show, mut episodes) in shows {
        episodes.sort_unstable();
        let listed: Vec<_> = episodes
            .iter()
            .take(LISTED)
            .map(|(season, episode)| format!("S{season}:E{episode}"))
            .collect();
        let more = match episodes.len().saturating_sub(LISTED) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        names.push(format!("{show} ({}{more})", listed.join(", ")));
    }
    names
}

/// The films or shows here with one of these ids. A film and a show can
/// have the same number at TMDB and TVDB.
async fn find(
    pool: &parlour_db::PgPool,
    kind: &str,
    provider_ids: &HashMap<String, String>,
) -> Result<Found, EmbyError> {
    let rows: Vec<(Uuid, String, Option<i32>)> = sqlx::query_as(
        "SELECT id, title, year FROM media_items
         WHERE kind = $1 AND (tmdb_id = $2 OR tvdb_id = $3 OR imdb_id = $4)",
    )
    .bind(kind)
    .bind(provider_i64(provider_ids, "Tmdb"))
    .bind(provider_i64(provider_ids, "Tvdb"))
    .bind(provider_ids.get("Imdb"))
    .fetch_all(pool)
    .await?;
    let titles: HashSet<_> = rows
        .iter()
        .map(|(_, title, year)| (title.to_lowercase(), *year))
        .collect();
    Ok(Found {
        ambiguous: titles.len() > 1,
        ids: rows.into_iter().map(|(id, ..)| id).collect(),
    })
}

async fn find_episode(
    pool: &parlour_db::PgPool,
    item: &EmbyItem,
    shows: &HashMap<&str, Found>,
) -> Result<Found, EmbyError> {
    let Some(show) = item.series_id.as_deref().and_then(|id| shows.get(id)) else {
        return Ok(Found::default());
    };
    let ids = sqlx::query_scalar(
        "SELECT ep.id FROM media_items ep
         JOIN media_items sn ON sn.id = ep.parent_id
         WHERE ep.kind = 'episode' AND sn.parent_id = ANY($1)
           AND ep.season_number = $2 AND ep.episode_number = $3",
    )
    .bind(&show.ids)
    .bind(item.season_number)
    .bind(item.episode_number)
    .fetch_all(pool)
    .await?;
    Ok(Found {
        ids,
        ambiguous: show.ambiguous,
    })
}

/// A mark or a heart on either side stays. The place is that of whichever
/// was played last, here or in Emby; without a date from Emby, the one here.
async fn add_state(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    item_id: Uuid,
    item: &EmbyItem,
) -> Result<(), EmbyError> {
    let data = &item.user_data;
    sqlx::query(
        "INSERT INTO user_data AS here
             (profile_id, item_id, position_ms, duration_ms, played, is_favorite,
              play_count, last_played_at, position_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, now())
         ON CONFLICT (profile_id, item_id) DO UPDATE SET
             position_ms = CASE WHEN here.position_at IS NULL OR here.position_at < $8
                 THEN EXCLUDED.position_ms ELSE here.position_ms END,
             duration_ms = CASE WHEN here.position_at IS NULL OR here.position_at < $8
                 THEN COALESCE(EXCLUDED.duration_ms, here.duration_ms) ELSE here.duration_ms END,
             file_id = CASE WHEN here.position_at IS NULL OR here.position_at < $8
                 THEN NULL ELSE here.file_id END,
             position_at = GREATEST(here.position_at, EXCLUDED.position_at),
             played = here.played OR EXCLUDED.played,
             is_favorite = here.is_favorite OR EXCLUDED.is_favorite,
             play_count = GREATEST(here.play_count, EXCLUDED.play_count),
             last_played_at = GREATEST(here.last_played_at, EXCLUDED.last_played_at),
             updated_at = now()",
    )
    .bind(profile_id)
    .bind(item_id)
    .bind(ticks_to_ms(data.position_ticks))
    .bind(item.runtime_ticks.map(ticks_to_ms))
    .bind(data.played)
    .bind(data.is_favorite)
    .bind(data.play_count)
    .bind(data.last_played)
    .execute(pool)
    .await?;
    Ok(())
}

async fn add_heart(
    pool: &parlour_db::PgPool,
    profile_id: Uuid,
    item_id: Uuid,
) -> Result<(), EmbyError> {
    sqlx::query(
        "INSERT INTO user_data (profile_id, item_id, is_favorite, updated_at)
         VALUES ($1, $2, true, now())
         ON CONFLICT (profile_id, item_id) DO UPDATE SET
             is_favorite = true, updated_at = now()",
    )
    .bind(profile_id)
    .bind(item_id)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_convert() {
        assert_eq!(ticks_to_ms(36_000_000_000), 3_600_000); // 1 h
        assert_eq!(ticks_to_ms(0), 0);
    }

    #[test]
    fn user_data_parses_with_defaults() {
        let v: EmbyUserData = serde_json::from_value(serde_json::json!({
            "Played": true,
            "PlaybackPositionTicks": 123450000_i64
        }))
        .unwrap();
        assert!(v.played);
        assert_eq!(v.play_count, 0);
        assert!(!v.is_favorite);
    }
}

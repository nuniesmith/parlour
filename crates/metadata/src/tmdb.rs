//! TMDB API v3 client (MD1).
//!
//! Auth (review/fix loop, 2026-12-02): the configured credential is
//! sent as an `Authorization: Bearer` header whenever TMDB documents
//! that form — the account's **API Read Access Token** (a JWT,
//! `eyJ…`, which TMDB accepts on every v3 path). A classic 32-char
//! v3 **API key** has no documented header form (TMDB's docs pair
//! the bearer header with the read access token only), so it still
//! travels as the `api_key` query parameter; for it the client
//! strips the URL from every error it returns, so the key never
//! reaches job errors, API answers or logs through this client. The
//! read access token is the recommended value for `TMDB_API_KEY`.
//!
//! Search, movie/TV details (with credits, external ids,
//! certifications), artwork URLs, and per-season episode lists. JSON
//! mapping functions are separate from HTTP so they are
//! fixture-tested.

use serde_json::Value;

use crate::{
    Candidate, CastMember, Details, EpisodeInfo, MediaKind, MetadataProvider, ProviderError,
};

pub const DEFAULT_BASE: &str = "https://api.themoviedb.org/3";
pub const DEFAULT_IMAGE_BASE: &str = "https://image.tmdb.org/t/p/";

#[derive(Debug, Clone, PartialEq)]
pub struct Recommendations {
    pub keywords: Vec<String>,
    pub vote_count: Option<i64>,
    pub recommended: Vec<i64>,
    pub similar: Vec<i64>,
}

/// The films a film belongs with, such as its sequels (D187).
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub poster_url: Option<String>,
    /// When this film came out: its place among them.
    pub released_on: Option<String>,
}

fn collection(v: &Value, image_base: &str) -> Option<Collection> {
    let c = v.get("belongs_to_collection")?;
    Some(Collection {
        id: c.get("id")?.as_i64()?,
        name: c.get("name")?.as_str()?.to_string(),
        // Shown no larger than this anywhere.
        poster_url: image_path(c, "poster_path").map(|p| format!("{image_base}w300{p}")),
        released_on: v
            .get("release_date")
            .and_then(|d| d.as_str())
            .map(str::to_string),
    })
}

fn ranked_ids(v: &Value) -> Option<Vec<i64>> {
    let mut ids = Vec::new();
    for row in v.get("results")?.as_array()? {
        let id = row.get("id")?.as_i64().filter(|id| *id > 0)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Some(ids)
}

fn recommendations(v: &Value) -> Option<Recommendations> {
    let tags = v.get("keywords")?;
    let keywords = tags
        .get("keywords")
        .or_else(|| tags.get("results"))?
        .as_array()?
        .iter()
        .filter_map(|k| k.get("name")?.as_str().map(str::to_owned))
        .collect();
    Some(Recommendations {
        keywords,
        vote_count: v.get("vote_count").and_then(Value::as_i64),
        recommended: ranked_ids(v.get("recommendations")?)?,
        similar: ranked_ids(v.get("similar")?)?,
    })
}

#[derive(Clone)]
pub struct TmdbClient {
    http: reqwest::Client,
    api_key: String,
    base: String,
    image_base: String,
}

impl TmdbClient {
    pub async fn seasons(&self, id: i64) -> Result<Vec<i32>, ProviderError> {
        let show = self.get_json(&format!("/tv/{id}"), &[]).await?;
        Ok(show["seasons"]
            .as_array()
            .ok_or_else(|| ProviderError::Parse("missing seasons".into()))?
            .iter()
            .filter_map(|s| i32::try_from(s["season_number"].as_i64()?).ok())
            .filter(|n| *n > 0)
            .collect())
    }

    pub fn new(api_key: String) -> Self {
        Self::with_base(api_key, DEFAULT_BASE)
    }

    pub fn with_base(api_key: String, base: &str) -> Self {
        let base = base.trim_end_matches('/').to_string();
        let image_base = if base == DEFAULT_BASE {
            DEFAULT_IMAGE_BASE.to_string()
        } else {
            format!("{base}/images/")
        };
        Self {
            http: crate::books::http_client(),
            api_key,
            base,
            image_base,
        }
    }

    /// The request for one call: the read access token as a bearer
    /// header, or (a classic v3 key) the `api_key` query parameter.
    fn request(&self, path: &str, params: &[(&str, String)]) -> reqwest::RequestBuilder {
        let req = self.http.get(format!("{}{path}", self.base)).query(params);
        if is_read_access_token(&self.api_key) {
            req.bearer_auth(&self.api_key)
        } else {
            req.query(&[("api_key", self.api_key.as_str())])
        }
    }

    pub async fn discover(
        &self,
        kind: MediaKind,
    ) -> Result<Vec<(String, Vec<Candidate>)>, ProviderError> {
        let media = if kind == MediaKind::Movie {
            "movie"
        } else {
            "tv"
        };
        let mut rows = Vec::new();
        let mut seed = None;
        for (title, path) in [
            ("Trending this week", format!("/trending/{media}/week")),
            ("Popular worldwide", format!("/{media}/popular")),
        ] {
            let data = self.get_json(&path, &[]).await?;
            let items = parse_search_results(&data, kind, &self.image_base);
            if seed.is_none() {
                seed = items.first().map(|i| (i.provider_id, i.title.clone()));
            }
            rows.push((title.to_string(), items));
        }
        if let Some((id, title)) = seed {
            let data = self
                .get_json(&format!("/{media}/{id}/recommendations"), &[])
                .await?;
            rows.push((
                format!("More like {title}"),
                parse_search_results(&data, kind, &self.image_base),
            ));
        }
        Ok(rows)
    }

    pub async fn trending(&self, kind: MediaKind, weekly: bool) -> Result<Vec<i64>, ProviderError> {
        let media = match kind {
            MediaKind::Movie => "movie",
            MediaKind::Show => "tv",
        };
        let window = if weekly { "week" } else { "day" };
        let v = self
            .get_json(&format!("/trending/{media}/{window}"), &[])
            .await?;
        ranked_ids(&v).ok_or_else(|| ProviderError::Parse("invalid trending results".into()))
    }

    async fn get_json(
        &self,
        path: &str,
        params: &[(&str, String)],
    ) -> Result<Value, ProviderError> {
        // `without_url`: reqwest's error text includes the request
        // URL, which for a v3 key carries the key.
        let res = self
            .request(path, params)
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.without_url()))?;
        if !res.status().is_success() {
            return Err(ProviderError::Status(res.status().as_u16()));
        }
        res.json()
            .await
            .map_err(|e| ProviderError::Parse(e.without_url().to_string()))
    }
}

/// Whether a TMDB credential is an API Read Access Token (a JWT:
/// three base64url parts, the first `eyJ`) rather than a classic v3
/// API key (32 hex characters).
pub fn is_read_access_token(credential: &str) -> bool {
    credential.starts_with("eyJ") && credential.split('.').count() == 3
}

fn year_from(date: &Value) -> Option<i32> {
    date.as_str()
        .filter(|s| s.len() >= 4)
        .and_then(|s| s[..4].parse().ok())
}

fn image_path(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|p| p.as_str()).map(str::to_string)
}

pub fn parse_search_results(v: &Value, kind: MediaKind, image_base: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    let Some(results) = v.get("results").and_then(|r| r.as_array()) else {
        return out;
    };
    for r in results {
        let (title_key, date_key) = match kind {
            MediaKind::Movie => ("title", "release_date"),
            MediaKind::Show => ("name", "first_air_date"),
        };
        let Some(id) = r.get("id").and_then(|i| i.as_i64()) else {
            continue;
        };
        let Some(title) = r.get(title_key).and_then(|t| t.as_str()) else {
            continue;
        };
        out.push(Candidate {
            provider: "tmdb".to_string(),
            provider_id: id,
            title: title.to_string(),
            original_title: r
                .get(match kind {
                    MediaKind::Movie => "original_title",
                    MediaKind::Show => "original_name",
                })
                .and_then(|t| t.as_str())
                .map(str::to_string),
            year: year_from(&r.get(date_key).cloned().unwrap_or(Value::Null)),
            overview: r
                .get("overview")
                .and_then(|o| o.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            poster_url: image_path(r, "poster_path").map(|p| format!("{image_base}original{p}")),
            vote_average: r.get("vote_average").and_then(|x| x.as_f64()),
        });
    }
    out
}

fn content_rating(v: &Value, kind: &str) -> Option<String> {
    // Movies: release_dates (append) keyed by country; TV: content_ratings.
    let key = if kind == "movie" {
        "release_dates"
    } else {
        "content_ratings"
    };
    let results = v.get(key)?.get("results")?.as_array()?;
    let pick = results
        .iter()
        .find(|r| r.get("iso_3166_1").and_then(|c| c.as_str()) == Some("US"))
        .or_else(|| results.first())?;
    if kind == "movie" {
        pick.get("release_dates")?
            .as_array()?
            .iter()
            .filter_map(|d| d.get("certification").and_then(|c| c.as_str()))
            .find(|c| !c.is_empty())
            .map(str::to_string)
    } else {
        pick.get("rating")
            .and_then(|c| c.as_str())
            .filter(|c| !c.is_empty())
            .map(str::to_string)
    }
}

pub fn parse_details(
    v: &Value,
    kind: MediaKind,
    image_base: &str,
) -> Result<Details, ProviderError> {
    let id = v
        .get("id")
        .and_then(|i| i.as_i64())
        .ok_or_else(|| ProviderError::Parse("details without id".into()))?;
    let (title_key, date_key) = match kind {
        MediaKind::Movie => ("title", "release_date"),
        MediaKind::Show => ("name", "first_air_date"),
    };
    let title = v
        .get(title_key)
        .and_then(|t| t.as_str())
        .ok_or_else(|| ProviderError::Parse("details without title".into()))?
        .to_string();
    let external = v.get("external_ids");
    let cast = v
        .get("credits")
        .and_then(|c| c.get("cast"))
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .take(30)
                .filter_map(|p| {
                    Some(CastMember {
                        name: p.get("name")?.as_str()?.to_string(),
                        character: p
                            .get("character")
                            .and_then(|c| c.as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_string),
                        order: p.get("order").and_then(|o| o.as_i64()).unwrap_or(0) as i32,
                        provider_person_id: p.get("id").and_then(|i| i.as_i64()),
                        // Shown no larger than this anywhere (D186).
                        photo_url: image_path(p, "profile_path")
                            .map(|p| format!("{image_base}w300{p}")),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let logo = v
        .get("images")
        .and_then(|i| i.get("logos"))
        .and_then(|l| l.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|l| l.get("iso_639_1").and_then(|x| x.as_str()) == Some("en"))
                .or_else(|| arr.first())
        })
        .and_then(|l| l.get("file_path"))
        .and_then(|p| p.as_str())
        .map(str::to_string);
    Ok(Details {
        recommendations: recommendations(v),
        provider: "tmdb".to_string(),
        provider_id: id,
        tmdb_id: Some(id),
        tvdb_id: external
            .and_then(|e| e.get("tvdb_id"))
            .and_then(|i| i.as_i64()),
        imdb_id: external
            .and_then(|e| e.get("imdb_id"))
            .and_then(|s| s.as_str())
            .map(str::to_string),
        title,
        year: year_from(&v.get(date_key).cloned().unwrap_or(Value::Null)),
        overview: v
            .get("overview")
            .and_then(|o| o.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        content_rating: content_rating(v, kind.as_str()),
        genres: v
            .get("genres")
            .and_then(|g| g.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        runtime_minutes: match kind {
            MediaKind::Movie => v.get("runtime").and_then(|r| r.as_i64()).map(|r| r as i32),
            MediaKind::Show => v
                .get("episode_run_time")
                .and_then(|r| r.as_array())
                .and_then(|a| a.first())
                .and_then(|r| r.as_i64())
                .map(|r| r as i32),
        },
        vote_average: v.get("vote_average").and_then(|x| x.as_f64()),
        poster_url: image_path(v, "poster_path").map(|p| format!("{image_base}original{p}")),
        backdrop_url: image_path(v, "backdrop_path").map(|p| format!("{image_base}original{p}")),
        logo_url: logo.map(|p| format!("{image_base}original{p}")),
        cast,
        collection: collection(v, image_base),
    })
}

pub fn parse_episodes(v: &Value, image_base: &str) -> Vec<EpisodeInfo> {
    let Some(eps) = v.get("episodes").and_then(|e| e.as_array()) else {
        return Vec::new();
    };
    eps.iter()
        .filter_map(|e| {
            Some(EpisodeInfo {
                season: e.get("season_number")?.as_i64()? as i32,
                episode: e.get("episode_number")?.as_i64()? as i32,
                title: e
                    .get("name")
                    .and_then(|n| n.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                overview: e
                    .get("overview")
                    .and_then(|o| o.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                air_date: e
                    .get("air_date")
                    .and_then(|d| d.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                runtime_minutes: e.get("runtime").and_then(|r| r.as_i64()).map(|r| r as i32),
                still_url: image_path(e, "still_path").map(|p| format!("{image_base}original{p}")),
            })
        })
        .collect()
}

impl MetadataProvider for TmdbClient {
    fn name(&self) -> &'static str {
        "tmdb"
    }

    async fn search(
        &self,
        kind: MediaKind,
        title: &str,
        year: Option<i32>,
    ) -> Result<Vec<Candidate>, ProviderError> {
        let (path, year_param) = match kind {
            MediaKind::Movie => ("/search/movie", "year"),
            MediaKind::Show => ("/search/tv", "first_air_date_year"),
        };
        let mut params = vec![("query", title.to_string())];
        if let Some(y) = year {
            params.push((year_param, y.to_string()));
        }
        let v = self.get_json(path, &params).await?;
        Ok(parse_search_results(&v, kind, &self.image_base))
    }

    async fn details(&self, kind: MediaKind, id: i64) -> Result<Details, ProviderError> {
        let path = match kind {
            MediaKind::Movie => format!("/movie/{id}"),
            MediaKind::Show => format!("/tv/{id}"),
        };
        let v = self
            .get_json(
                &path,
                &[(
                    "append_to_response",
                    "credits,external_ids,release_dates,content_ratings,images,keywords,recommendations,similar".to_string(),
                )],
            )
            .await?;
        parse_details(&v, kind, &self.image_base)
    }

    async fn season_episodes(
        &self,
        show_id: i64,
        season: i32,
    ) -> Result<Vec<EpisodeInfo>, ProviderError> {
        let v = self
            .get_json(&format!("/tv/{show_id}/season/{season}"), &[])
            .await?;
        Ok(parse_episodes(&v, &self.image_base))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recommendation_pages_preserve_rank_and_handle_both_keyword_shapes() {
        for tags in [
            json!({"results":[{"name":"sea"}]}),
            json!({"keywords":[{"name":"sea"}]}),
        ] {
            let mut v = json!({"keywords":tags,"vote_count":45,"recommendations":{"results":[{"id":9},{"id":2},{"id":9}]},"similar":{"results":[]}});
            let r = recommendations(&v).unwrap();
            assert_eq!(r.keywords, ["sea"]);
            assert_eq!(r.recommended, [9, 2]);
            assert_eq!(r.vote_count, Some(45));
            assert!(r.similar.is_empty());
            v["similar"] = json!({"success":false});
            assert!(recommendations(&v).is_none());
        }
    }

    #[test]
    fn parses_movie_search() {
        let v = json!({"results": [
            {"id": 603, "title": "The Matrix", "original_title": "The Matrix",
             "release_date": "1999-03-31", "overview": "A hacker learns.",
             "poster_path": "/abc.jpg", "vote_average": 8.2}
        ]});
        let out = parse_search_results(&v, MediaKind::Movie, DEFAULT_IMAGE_BASE);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].provider_id, 603);
        assert_eq!(out[0].year, Some(1999));
        assert_eq!(
            out[0].poster_url.as_deref(),
            Some("https://image.tmdb.org/t/p/original/abc.jpg")
        );
    }

    #[test]
    fn parses_movie_details_with_rating_and_cast() {
        let v = json!({
            "id": 603, "title": "The Matrix", "release_date": "1999-03-31",
            "overview": "A hacker learns.", "runtime": 136, "vote_average": 8.2,
            "poster_path": "/abc.jpg", "backdrop_path": "/def.jpg",
            "genres": [{"name": "Science Fiction"}],
            "external_ids": {"imdb_id": "tt0133093", "tvdb_id": null},
            "release_dates": {"results": [
                {"iso_3166_1": "CA", "release_dates": [{"certification": "14A"}]},
                {"iso_3166_1": "US", "release_dates": [{"certification": "R"}]}
            ]},
            "credits": {"cast": [
                {"name": "Keanu Reeves", "character": "Neo", "order": 0, "id": 6384,
                 "profile_path": "/neo.jpg"}
            ]},
            "belongs_to_collection": {"id": 2344, "name": "The Matrix Collection",
                "poster_path": "/trilogy.jpg", "backdrop_path": null}
        });
        let d = parse_details(&v, MediaKind::Movie, DEFAULT_IMAGE_BASE).unwrap();
        assert_eq!(d.content_rating.as_deref(), Some("R"));
        assert_eq!(d.genres, vec!["Science Fiction"]);
        assert_eq!(d.imdb_id.as_deref(), Some("tt0133093"));
        assert_eq!(d.cast.len(), 1);
        assert_eq!(d.cast[0].character.as_deref(), Some("Neo"));
        assert_eq!(
            d.cast[0].photo_url.as_deref(),
            Some("https://image.tmdb.org/t/p/w300/neo.jpg")
        );
        assert_eq!(d.runtime_minutes, Some(136));
        assert_eq!(
            d.collection,
            Some(Collection {
                id: 2344,
                name: "The Matrix Collection".into(),
                poster_url: Some("https://image.tmdb.org/t/p/w300/trilogy.jpg".into()),
                released_on: Some("1999-03-31".into()),
            })
        );
    }

    #[test]
    fn parses_episodes() {
        let v = json!({"episodes": [
            {"season_number": 1, "episode_number": 2, "name": "Second",
             "overview": "It continues.", "air_date": "2020-01-08", "runtime": 42,
             "still_path": "/s.jpg"}
        ]});
        let eps = parse_episodes(&v, DEFAULT_IMAGE_BASE);
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].episode, 2);
        assert_eq!(eps[0].title.as_deref(), Some("Second"));
    }

    /// A fixture read access token: JWT-shaped (built from parts so
    /// no token-like literal sits in the source), not a real one.
    fn fixture_token() -> String {
        ["eyJ", "fixture", ".", "fixture", ".", "fake-feed-token"].concat()
    }
    /// A fixture v3 key (the 32-hex shape, not a real one).
    const FIXTURE_V3_KEY: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn read_access_token_travels_as_a_bearer_header_not_in_the_url() {
        let token = fixture_token();
        assert!(is_read_access_token(&token));
        let c = TmdbClient::with_base(token.clone(), "http://tmdb.example.test/3");
        let req = c
            .request("/search/movie", &[("query", "Alien".into())])
            .build()
            .unwrap();
        assert!(!req.url().as_str().contains(&token));
        assert!(!req.url().as_str().contains("api_key"));
        assert_eq!(req.url().query(), Some("query=Alien"));
        assert_eq!(
            req.headers()
                .get(reqwest::header::AUTHORIZATION)
                .and_then(|h| h.to_str().ok()),
            Some(format!("Bearer {token}").as_str())
        );
    }

    #[test]
    fn v3_key_keeps_the_query_form_with_no_header() {
        assert!(!is_read_access_token(FIXTURE_V3_KEY));
        let c = TmdbClient::with_base(FIXTURE_V3_KEY.into(), "http://tmdb.example.test/3");
        let req = c.request("/movie/1", &[]).build().unwrap();
        assert!(req.headers().get(reqwest::header::AUTHORIZATION).is_none());
        assert!(req.url().as_str().contains(FIXTURE_V3_KEY));
    }

    #[tokio::test]
    async fn a_failed_request_never_shows_the_key() {
        // Nothing listens on port 9 of the loopback: the send fails,
        // and reqwest's error would name the URL (with the key).
        let c = TmdbClient::with_base(FIXTURE_V3_KEY.into(), "http://127.0.0.1:9/3");
        let err = c
            .search(MediaKind::Movie, "Alien", Some(1979))
            .await
            .unwrap_err();
        let text = format!("{err} {err:?}");
        assert!(!text.contains(FIXTURE_V3_KEY), "{text}");
        assert!(!text.contains("api_key"), "{text}");
    }
}

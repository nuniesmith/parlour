use crate::{
    error::AppError,
    integrations::{upstream, Connection},
};
use parlour_db::PgPool;
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Job {
    id: Uuid,
    tmdb_id: i64,
    tvdb_id: Option<i64>,
    season: i32,
    status: String,
    queue_id: Option<i64>,
}
impl Job {
    fn target(&self) -> (&'static str, &'static str, &'static str, i64) {
        match self.tvdb_id {
            Some(id) => ("sonarr", "series", "tvdbId", id),
            None => ("radarr", "movie", "tmdbId", self.tmdb_id),
        }
    }
    fn matches_queue(&self, row: &Value, id: i64) -> bool {
        if self.season == 0 {
            row["movieId"] == id
        } else {
            row["seriesId"] == id
                && (row["episode"]["seasonNumber"] == self.season
                    || row["seasonNumber"] == self.season)
        }
    }
    fn complete(&self, item: &Value) -> bool {
        if self.season == 0 {
            return item["hasFile"] == true;
        }
        item["seasons"].as_array().is_some_and(|seasons| {
            seasons.iter().any(|s| {
                let stats = &s["statistics"];
                s["seasonNumber"] == self.season
                    && stats["totalEpisodeCount"].as_u64().is_some_and(|n| {
                        n > 0 && stats["episodeFileCount"].as_u64().unwrap_or(0) >= n
                    })
            })
        })
    }
    fn monitor(&self, item: &mut Value, new: bool) -> Result<(), AppError> {
        item["monitored"] = json!(true);
        if self.season > 0 {
            let mut matched = false;
            for s in item["seasons"].as_array_mut().ok_or_else(upstream)? {
                let selected = s["seasonNumber"] == self.season;
                matched |= selected;
                if selected || new {
                    s["monitored"] = json!(selected);
                }
            }
            if !matched {
                return Err(upstream());
            }
        }
        Ok(())
    }
}
struct Outcome {
    status: &'static str,
    reason: Option<String>,
    queue: Option<i64>,
}
impl Outcome {
    fn new(status: &'static str) -> Self {
        Self {
            status,
            reason: None,
            queue: None,
        }
    }
}

async fn write(
    c: &Connection,
    method: Method,
    path: &str,
    body: &Value,
    add: bool,
) -> Result<(), AppError> {
    let response = c
        .request(method, path)
        .json(body)
        .send()
        .await
        .map_err(|_| upstream())?;
    if response.status().is_success() {
        return Ok(());
    }
    if add && matches!(response.status().as_u16(), 400 | 422) {
        let text = response
            .text()
            .await
            .map_err(|_| upstream())?
            .to_ascii_lowercase();
        if [
            "already added",
            "already been added",
            "already exists",
            "alreadyadded",
            "alreadyexists",
        ]
        .iter()
        .any(|phrase| text.contains(phrase))
        {
            return Ok(());
        }
    }
    Err(upstream())
}
async fn queue(c: &Connection, job: &Job, id: i64) -> Result<Option<Value>, AppError> {
    let mut page = 1;
    loop {
        let result = c
            .read(&format!(
                "/api/v3/queue?page={page}&pageSize=100&includeEpisode=true"
            ))
            .await?;
        let rows = result["records"].as_array().ok_or_else(upstream)?;
        if let Some(row) = rows
            .iter()
            .find(|row| job.matches_queue(row, id) && job.queue_id.is_none_or(|q| row["id"] == q))
        {
            return Ok(Some(row.clone()));
        }
        if rows.is_empty() || page * 100 >= result["totalRecords"].as_u64().ok_or_else(upstream)? {
            return Ok(None);
        }
        page += 1;
    }
}
fn warning(row: &Value) -> Result<Option<(i64, String)>, AppError> {
    let status = row["trackedDownloadStatus"].as_str().unwrap_or_default();
    if !status.eq_ignore_ascii_case("warning")
        && !status.eq_ignore_ascii_case("error")
        && row["status"] != "failed"
    {
        return Ok(None);
    }
    let reason = row["statusMessages"][0]["title"]
        .as_str()
        .or_else(|| row["errorMessage"].as_str())
        .unwrap_or("Download blocked");
    Ok(Some((
        row["id"].as_i64().ok_or_else(upstream)?,
        reason.chars().take(240).collect(),
    )))
}
async fn run(
    mapping: (Connection, String, i64),
    job: &Job,
    remove: bool,
) -> Result<Outcome, AppError> {
    let (_, resource, field, external) = job.target();
    let (c, root, quality) = mapping;
    let path = format!("/api/v3/{resource}");
    let existing = c.read(&format!("{path}?{field}={external}")).await?;
    let mut processing = Outcome::new("processing");
    let Some(mut item) = existing
        .as_array()
        .ok_or_else(upstream)?
        .iter()
        .find(|v| v[field] == external)
        .cloned()
    else {
        if remove || job.status == "processing" {
            return Err(upstream());
        }
        let prefix = if job.season == 0 { "tmdb" } else { "tvdb" };
        let found = c
            .read(&format!("{path}/lookup?term={prefix}:{external}"))
            .await?;
        let mut item = found
            .as_array()
            .ok_or_else(upstream)?
            .iter()
            .find(|v| v[field] == external)
            .cloned()
            .ok_or_else(upstream)?;
        if job.complete(&item) {
            return Ok(Outcome::new("available"));
        }
        job.monitor(&mut item, true)?;
        item["rootFolderPath"] = json!(root);
        item["qualityProfileId"] = json!(quality);
        // Never turn a requester name or a lookup response into a tag.
        item["tags"] = json!([]);
        item["addOptions"] = if job.season == 0 {
            json!({"searchForMovie":true})
        } else {
            json!({"searchForMissingEpisodes":true})
        };
        write(&c, Method::POST, &path, &item, true).await?;
        return Ok(processing);
    };
    if job.complete(&item) {
        return Ok(Outcome::new("available"));
    }
    let id = item["id"].as_i64().ok_or_else(upstream)?;
    if remove || job.status == "processing" {
        if let Some(row) = queue(&c, job, id).await? {
            if let Some((q, reason)) = warning(&row)? {
                if remove {
                    write(
                        &c,
                        Method::DELETE,
                        &format!("/api/v3/queue/{q}?removeFromClient=true&blocklist=true"),
                        &Value::Null,
                        false,
                    )
                    .await?;
                } else {
                    processing.queue = Some(q);
                    processing.reason = Some(reason);
                }
            } else if remove {
                return Err(AppError::Conflict("Download is no longer blocked.".into()));
            }
            if !remove {
                return Ok(processing);
            }
        } else if remove {
            return Err(AppError::Conflict(
                "Queue entry changed. Refresh requests.".into(),
            ));
        } else {
            return Ok(Outcome::new("no-releases"));
        }
    }
    job.monitor(&mut item, false)?;
    write(&c, Method::PUT, &format!("{path}/{id}"), &item, false).await?;
    let command = if job.season == 0 {
        json!({"name":"MoviesSearch","movieIds":[id]})
    } else {
        json!({"name":"SeasonSearch","seriesId":id,"seasonNumber":job.season})
    };
    write(&c, Method::POST, "/api/v3/command", &command, false).await?;
    Ok(processing)
}

// Claim one row at a time. An interrupted transaction leaves it eligible for a fresh existence check.
async fn tick(pool: &PgPool, remove: Option<Uuid>) -> Result<bool, AppError> {
    let mut tx = pool.begin().await?;
    let job:Option<Job>=sqlx::query_as("SELECT id,tmdb_id,tvdb_id,season,status,queue_id FROM media_requests WHERE
        ($1::uuid IS NULL AND book_kind IS NULL AND status IN ('approved','processing','no-releases') AND next_check<=now()) OR
        (id=$1 AND status='processing' AND queue_id IS NOT NULL) ORDER BY next_check LIMIT 1 FOR UPDATE SKIP LOCKED")
        .bind(remove).fetch_optional(&mut *tx).await?;
    let Some(mut job) = job else { return Ok(false) };
    if remove.is_none() {
        job.queue_id = None;
    }
    let attempt = async {
        let mapping = Connection::mapped(&mut tx, job.target().0).await?;
        run(mapping, &job, remove.is_some()).await
    };
    let outcome = match attempt.await {
        Ok(result) => result,
        Err(e) if remove.is_some() => return Err(e),
        Err(_) => Outcome {
            status: "failed",
            reason: Some("Check the connection and service logs, then retry.".into()),
            queue: None,
        },
    };
    sqlx::query("UPDATE media_requests SET status=$2,reason=$3,queue_id=$4,next_check=now()+CASE WHEN $2='no-releases' THEN interval '1 day' ELSE interval '15 minutes' END WHERE id=$1").bind(job.id).bind(outcome.status).bind(outcome.reason).bind(outcome.queue).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}
pub(super) async fn blocklist(pool: &PgPool, id: Uuid) -> Result<(), AppError> {
    if !tick(pool, Some(id)).await? {
        return Err(AppError::Conflict("Queue entry changed.".into()));
    }
    Ok(())
}
// Recovery is read-only upstream. Never repeat an add or search just because we restarted.
async fn recover(pool: &PgPool, job: &Job) -> Result<(), AppError> {
    let (service, resource, field, external) = job.target();
    let (c, _, _) = Connection::mapped(&mut *pool.acquire().await?, service).await?;
    let items = c
        .read(&format!("/api/v3/{resource}?{field}={external}"))
        .await?;
    let Some(item) = items
        .as_array()
        .ok_or_else(upstream)?
        .iter()
        .find(|v| v[field] == external)
    else {
        return Ok(());
    };
    let id = item["id"].as_i64().ok_or_else(upstream)?;
    let status = if job.complete(item) {
        "available"
    } else if let Some(row) = queue(&c, job, id).await? {
        let (queue_id, reason) = warning(&row)?.unzip();
        sqlx::query("UPDATE media_requests SET status='processing',queue_id=$3,reason=$4,
            next_check=CASE WHEN status='processing' THEN next_check ELSE now()+interval '15 minutes' END
            WHERE id=$1 AND status=$2 AND (status<>'processing' OR queue_id IS DISTINCT FROM $3 OR reason IS DISTINCT FROM $4)")
            .bind(job.id).bind(&job.status).bind(queue_id).bind(reason).execute(pool).await?;
        return Ok(());
    } else {
        let history=c.read(&format!("/api/v3/history?{resource}Id={id}&includeEpisode=true&pageSize=100&sortKey=date&sortDirection=descending")).await?;
        let latest = history["records"]
            .as_array()
            .ok_or_else(upstream)?
            .iter()
            .find(|r| job.matches_queue(r, id));
        let Some(row) = latest else { return Ok(()) };
        let date = row["date"]
            .as_str()
            .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
            .ok_or_else(upstream)?;
        if !sqlx::query_scalar::<_, bool>("SELECT created_at<=$2 FROM media_requests WHERE id=$1")
            .bind(job.id)
            .bind(date.with_timezone(&chrono::Utc))
            .fetch_one(pool)
            .await?
        {
            return Ok(());
        }
        match row["eventType"].as_str() {
            Some("downloadFailed") => "failed",
            Some("downloadFolderImported") => "available",
            Some("grabbed") if job.status == "approved" => "processing",
            _ => return Ok(()),
        }
    };
    sqlx::query("UPDATE media_requests SET status=$2,reason=NULL,queue_id=NULL,next_check=now() WHERE id=$1 AND status=$3 AND status<>$2").bind(job.id).bind(status).bind(&job.status).execute(pool).await?;
    Ok(())
}
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        let mut next_poll = tokio::time::Instant::now();
        loop {
            if tokio::time::Instant::now() >= next_poll {
                let active = sqlx::query_as::<_, Job>("SELECT id,tmdb_id,tvdb_id,season,status,NULL::bigint AS queue_id FROM media_requests WHERE book_kind IS NULL AND status IN ('approved','processing','no-releases')").fetch_all(&pool).await;
                match active {
                    Ok(jobs) => {
                        for job in jobs {
                            if let Err(e) = recover(&pool, &job).await {
                                tracing::warn!(%e,"request reconciliation failed");
                            }
                        }
                    }
                    Err(e) => tracing::warn!(%e,"could not load active requests"),
                }
                next_poll = tokio::time::Instant::now() + Duration::from_secs(300);
            }
            match tick(&pool, None).await {
                Ok(true) => continue,
                Err(e) => tracing::warn!(%e,"request worker failed"),
                Ok(false) => {}
            }
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::StatusCode, routing::get, Json, Router};

    #[test]
    fn queue_warning_clears_when_tracking_recovers() {
        let mut row = json!({"id":42,"trackedDownloadStatus":"Warning","statusMessages":[{"title":"Import pending"}]});
        assert_eq!(warning(&row).unwrap(), Some((42, "Import pending".into())));
        row["trackedDownloadStatus"] = json!("ok");
        assert_eq!(warning(&row).unwrap(), None);
    }

    #[tokio::test]
    async fn dispatch_checks_existing_files_and_selects_only_requested_seasons() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app=Router::new()
            .route("/api/v3/movie",get(||async{Json(json!([{"tmdbId":44,"hasFile":true}]))}))
            .route("/api/v3/series",get(||async{Json(json!([]))}).post(|Json(item):Json<Value>|async move{
                assert_eq!(item["qualityProfileId"],7);
                assert_eq!(item["rootFolderPath"],"/shows");
                assert_eq!(item["seasons"][0]["monitored"],false);
                assert_eq!(item["seasons"][1]["monitored"],true);
                assert_eq!(item["addOptions"]["searchForMissingEpisodes"],true);
                (StatusCode::UNPROCESSABLE_ENTITY,"Series has already been added")
            }))
            .route("/api/v3/series/lookup",get(|uri:axum::http::Uri|async move{
                assert_eq!(uri.query(),Some("term=tvdb:77"));
                Json(json!([{"tvdbId":77,"seasons":[{"seasonNumber":1,"monitored":true},{"seasonNumber":2}]}]))
            }));
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mapping = || {
            (
                Connection::new(&base, "fixture".into()).unwrap(),
                "/shows".into(),
                7,
            )
        };
        let mut job = Job {
            id: Uuid::new_v4(),
            tmdb_id: 44,
            tvdb_id: None,
            season: 0,
            status: "approved".into(),
            queue_id: None,
        };
        assert_eq!(
            run(mapping(), &job, false).await.unwrap().status,
            "available"
        );
        job.tvdb_id = Some(77);
        job.season = 2;
        assert_eq!(
            run(mapping(), &job, false).await.unwrap().status,
            "processing"
        );
        assert!(!job.matches_queue(&json!({"seriesId":9,"seasonNumber":1}), 9));
        assert!(job.matches_queue(&json!({"seriesId":9,"episode":{"seasonNumber":2}}), 9));
        server.abort();
    }
}

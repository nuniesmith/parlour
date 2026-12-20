//! Manual release selection. Only a book info hash and an existing library path cross into qBittorrent.
use super::*;
use crate::integrations::{saved, upstream};
use parlour_db::PgPool;
use reqwest::{multipart::Form, Method};
use std::time::Duration;

#[derive(Deserialize)]
pub(super) struct Book {
    pub(super) kind: String,
    pub(super) title: String,
}

pub(super) async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Json(book): Json<Book>,
) -> Result<StatusCode, AppError> {
    submit(&s, viewer(&user)?, book).await
}

pub(super) async fn submit(
    s: &AppState,
    user: Requester,
    book: Book,
) -> Result<StatusCode, AppError> {
    let profile = user.profile;
    let title = book.title.trim();
    if !matches!(book.kind.as_str(), "ebooks" | "audiobooks")
        || title.is_empty()
        || title.len() > 200
        || title.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let mut tx = s.pool.begin().await?;
    let allowed:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM library_access a JOIN libraries l ON a.library_id=l.id JOIN library_paths p ON p.library_id=l.id WHERE a.profile_id=$1 AND a.max_rating IS NULL AND l.kind=$2)").bind(profile).bind(&book.kind).fetch_one(&mut *tx).await?;
    if !allowed {
        return Err(AppError::NotFound(
            "No unrestricted library for this book format.".into(),
        ));
    }
    sqlx::query("INSERT INTO request_limits(user_id) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(user.user_id)
        .execute(&mut *tx)
        .await?;
    let (limit, days): (i32, i32) =
        sqlx::query_as("SELECT movies,days FROM request_limits WHERE user_id=$1 FOR UPDATE")
            .bind(user.user_id)
            .fetch_one(&mut *tx)
            .await?;
    let inserted=sqlx::query("INSERT INTO media_requests(user_id,profile_id,title,book_kind,season,status)
        SELECT $1,$2,$3,$4,0,'pending' WHERE (SELECT count(*) FROM media_requests WHERE user_id=$1 AND season=0 AND status<>'declined' AND created_at>=now()-make_interval(days=>$5))<$6::int ON CONFLICT DO NOTHING")
        .bind(user.user_id).bind(profile).bind(title).bind(book.kind).bind(days).bind(limit).execute(&mut *tx).await?;
    if inserted.rows_affected() == 0 {
        return Err(AppError::Conflict(
            "Already requested or movie and book limit reached.".into(),
        ));
    }
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

fn release(row: &Value, category: i64) -> Option<Value> {
    if row["protocol"] != "torrent"
        || !row["categories"]
            .as_array()?
            .iter()
            .any(|c| c["id"] == category)
    {
        return None;
    }
    let hash = row["infoHash"].as_str()?;
    if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        json!({"hash":hash.to_ascii_lowercase(),"title":row["title"].as_str()?,"size":row["size"].as_u64(),"seeders":row["seeders"].as_u64()}),
    )
}

async fn choices(pool: &PgPool, id: Uuid) -> Result<Value, AppError> {
    let (title,kind,profile):(String,String,Uuid)=sqlx::query_as("SELECT title,book_kind,profile_id FROM media_requests WHERE id=$1 AND book_kind IS NOT NULL AND status IN ('pending','failed')").bind(id).fetch_optional(pool).await?.ok_or_else(invalid)?;
    let paths:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',p.id,'path',p.path) FROM library_paths p JOIN libraries l ON l.id=p.library_id JOIN library_access a ON a.library_id=l.id WHERE a.profile_id=$1 AND a.max_rating IS NULL AND l.kind=$2 ORDER BY p.path").bind(profile).bind(&kind).fetch_all(pool).await?;
    if paths.is_empty() {
        return Err(invalid());
    }
    let category = if kind == "ebooks" { 7020 } else { 3030 };
    let (c, _) = saved(pool, "prowlarr").await?;
    let rows: Vec<Value> = c
        .request(Method::GET, "/api/v1/search")
        .query(&[
            ("query", title),
            ("categories", category.to_string()),
            ("type", "search".into()),
        ])
        .send()
        .await
        .map_err(|_| upstream())?
        .error_for_status()
        .map_err(|_| upstream())?
        .json()
        .await
        .map_err(|_| upstream())?;
    let releases: Vec<_> = rows
        .iter()
        .filter_map(|r| release(r, category))
        .take(50)
        .collect();
    Ok(json!({"paths":paths,"releases":releases}))
}
pub(super) async fn search(
    State(s): State<AppState>,
    _: AdminUser,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    Ok(Json(choices(&s.pool, id).await?))
}

#[derive(Deserialize)]
pub(super) struct Selection {
    hash: String,
    path: Uuid,
}
pub(super) async fn approve(
    State(s): State<AppState>,
    _: AdminUser,
    Path(id): Path<Uuid>,
    Json(input): Json<Selection>,
) -> Result<StatusCode, AppError> {
    let options = choices(&s.pool, id).await?;
    if !options["releases"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["hash"] == input.hash)
    {
        return Err(AppError::Conflict("Release changed. Search again.".into()));
    }
    let (c, user) = saved(&s.pool, "qbittorrent").await?;
    let cookie = c.qb_login(user.as_deref()).await?;
    let mut tx = s.pool.begin().await?;
    let path:String=sqlx::query_scalar("UPDATE media_requests r SET book_path=p.id,book_hash=$3,status='processing',reason=NULL,next_check=now()+interval '10 minutes'
        FROM library_paths p JOIN libraries l ON p.library_id=l.id JOIN library_access a ON a.library_id=l.id
        WHERE r.id=$1 AND p.id=$2 AND a.profile_id=r.profile_id AND a.max_rating IS NULL AND l.kind=r.book_kind AND r.status IN ('pending','failed') RETURNING p.path")
        .bind(id).bind(input.path).bind(&input.hash).fetch_optional(&mut *tx).await?.ok_or_else(invalid)?;
    let form = Form::new()
        .text("urls", format!("magnet:?xt=urn:btih:{}", input.hash))
        .text("savepath", path)
        .text("autoTMM", "false");
    let reply = c
        .qb(Method::POST, "torrents/add", &cookie)
        .multipart(form)
        .send()
        .await
        .map_err(|_| upstream())?
        .error_for_status()
        .map_err(|_| upstream())?
        .text()
        .await
        .map_err(|_| upstream())?;
    if reply.trim() != "Ok." {
        return Err(upstream());
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn poll(pool: &PgPool) -> Result<(), AppError> {
    let jobs:Vec<(Uuid,String,Option<String>,bool)>=sqlx::query_as("SELECT r.id,r.book_hash,p.path,r.next_check<=now() FROM media_requests r LEFT JOIN library_paths p ON r.book_path=p.id WHERE r.book_kind IS NOT NULL AND r.status='processing'").fetch_all(pool).await?;
    if jobs.is_empty() {
        return Ok(());
    }
    let (c, user) = saved(pool, "qbittorrent").await?;
    let cookie = c.qb_login(user.as_deref()).await?;
    for chunk in jobs.chunks(50) {
        let hashes = chunk
            .iter()
            .map(|j| j.1.as_str())
            .collect::<Vec<_>>()
            .join("|");
        let rows: Vec<Value> = c
            .qb(Method::GET, "torrents/info", &cookie)
            .query(&[("hashes", hashes)])
            .send()
            .await
            .map_err(|_| upstream())?
            .error_for_status()
            .map_err(|_| upstream())?
            .json()
            .await
            .map_err(|_| upstream())?;
        for (id, hash, path, expired) in chunk {
            let row = rows.iter().find(|r| r["hash"] == *hash);
            let status = match row {
                None if !expired => continue,
                None => "failed",
                Some(r) if matches!(r["state"].as_str(), Some("error" | "missingFiles")) => {
                    "failed"
                }
                Some(r)
                    if r["progress"].as_f64() != Some(1.0)
                        || matches!(
                            r["state"].as_str(),
                            Some("moving" | "checkingUP" | "checkingDL")
                        ) =>
                {
                    continue
                }
                Some(r)
                    if path.as_ref().is_some_and(|p| {
                        r["save_path"]
                            .as_str()
                            .is_some_and(|v| std::path::Path::new(v) == std::path::Path::new(p))
                    }) =>
                {
                    "available"
                }
                _ => "failed",
            };
            sqlx::query("UPDATE media_requests SET status=$2,reason=CASE WHEN $2='failed' THEN 'Check the torrent and destination before selecting another release.' END WHERE id=$1 AND status='processing' AND book_hash=$3").bind(id).bind(status).bind(hash).execute(pool).await?;
        }
    }
    Ok(())
}
pub(super) fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        loop {
            if let Err(e) = poll(&pool).await {
                tracing::warn!(%e,"book status check failed");
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_matching_book_hashes_leave_search() {
        let mut r = json!({"protocol":"torrent","title":"Example","infoHash":"A".repeat(40),"categories":[{"id":7020}],"downloadUrl":"private"});
        let safe = release(&r, 7020).unwrap();
        assert_eq!(safe["hash"], "a".repeat(40));
        assert!(safe.get("downloadUrl").is_none());
        assert!(release(&r, 3030).is_none());
        r["infoHash"] = json!("&".repeat(40));
        assert!(release(&r, 7020).is_none());
    }
}

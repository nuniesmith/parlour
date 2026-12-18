//! REC1: refresh only derived metadata. Never reapply a match or overwrite sidecars.
use parlour_db::PgPool;
use parlour_metadata::{tmdb::TmdbClient, Details, MediaKind, MetadataProvider};
use uuid::Uuid;

pub fn spawn(pool: PgPool, client: Option<TmdbClient>) {
    use tokio::time::{sleep, Duration};
    if let Some(client) = client {
        let pool = pool.clone();
        tokio::spawn(async move {
            loop {
                if let Err(error) = refresh(&pool, &client).await {
                    tracing::warn!(%error, "recommendation refresh failed");
                }
                sleep(Duration::from_secs(3600)).await;
            }
        });
    }
    tokio::spawn(async move {
        let mut last_day = None;
        loop {
            let today = chrono::Utc::now().date_naive();
            match recompute(&pool, last_day != Some(today)).await {
                Ok(()) => last_day = Some(today),
                Err(error) => tracing::warn!(%error, "affinity refresh failed"),
            }
            sleep(Duration::from_secs(30)).await;
        }
    });
}

/// Claim and replace a profile atomically. A concurrent watch queues the next pass.
pub async fn recompute(pool: &PgPool, nightly: bool) -> Result<(), sqlx::Error> {
    if nightly {
        sqlx::query("INSERT INTO affinity_pending SELECT id FROM profiles ON CONFLICT DO NOTHING")
            .execute(pool)
            .await?;
    }
    let profiles: Vec<Uuid> = sqlx::query_scalar("SELECT profile_id FROM affinity_pending")
        .fetch_all(pool)
        .await?;
    for profile in profiles {
        let mut tx = pool.begin().await?;
        sqlx::query("DELETE FROM affinity_pending WHERE profile_id=$1")
            .bind(profile)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM profile_affinity WHERE profile_id=$1")
            .bind(profile)
            .execute(&mut *tx)
            .await?;
        sqlx::query(include_str!("affinity.sql"))
            .bind(profile)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM recommendation_scores WHERE profile_id=$1")
            .bind(profile)
            .execute(&mut *tx)
            .await?;
        sqlx::query(include_str!("ranking.sql"))
            .bind(profile)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

pub(crate) async fn cache_recommendations(
    pool: &PgPool,
    id: Uuid,
    details: &Details,
) -> Result<(), sqlx::Error> {
    let Some(rec) = &details.recommendations else {
        return Ok(());
    };
    sqlx::query("INSERT INTO tmdb_recommendations(item_id,tmdb_id,keywords,vote_count,recommended,similar_ids)
        SELECT id,tmdb_id,$3,$4,$5,$6 FROM media_items WHERE id=$1 AND tmdb_id=$2
        ON CONFLICT(item_id) DO UPDATE SET tmdb_id=excluded.tmdb_id, keywords=excluded.keywords,
        vote_count=excluded.vote_count,recommended=excluded.recommended,similar_ids=excluded.similar_ids,fetched_at=now()")
        .bind(id).bind(details.tmdb_id).bind(&rec.keywords).bind(rec.vote_count)
        .bind(&rec.recommended).bind(&rec.similar).execute(pool).await?;
    Ok(())
}

pub async fn refresh(pool: &PgPool, client: &TmdbClient) -> Result<(), sqlx::Error> {
    for (kind, media) in [("movie", MediaKind::Movie), ("series", MediaKind::Show)] {
        for weekly in [false, true] {
            let fresh: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM tmdb_trending WHERE kind=$1 AND weekly=$2 AND fetched_at > now()-interval '1 day')")
                .bind(kind).bind(weekly).fetch_one(pool).await?;
            if fresh {
                continue;
            }
            match client.trending(media, weekly).await {
                Ok(ids) => {
                    sqlx::query(
                        "INSERT INTO tmdb_trending(kind,weekly,ids) VALUES($1,$2,$3)
                        ON CONFLICT(kind,weekly) DO UPDATE SET ids=excluded.ids,fetched_at=now()",
                    )
                    .bind(kind)
                    .bind(weekly)
                    .bind(ids)
                    .execute(pool)
                    .await?;
                }
                Err(error) => tracing::warn!(%error, kind, weekly, "TMDB trending refresh failed"),
            }
        }
    }
    let rows: Vec<(Uuid,String,i64)> = sqlx::query_as("SELECT i.id,i.kind,i.tmdb_id FROM media_items i
        LEFT JOIN tmdb_recommendations r ON r.item_id=i.id AND r.tmdb_id=i.tmdb_id
        WHERE i.kind IN ('movie','series') AND i.tmdb_id IS NOT NULL AND i.available
        AND (r.item_id IS NULL OR r.fetched_at <= now()-interval '7 days') ORDER BY r.fetched_at NULLS FIRST,i.id")
        .fetch_all(pool).await?;
    for (id, kind, tmdb) in rows {
        let media = if kind == "movie" {
            MediaKind::Movie
        } else {
            MediaKind::Show
        };
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        match client.details(media, tmdb).await {
            Ok(details) if details.provider_id == tmdb => {
                cache_recommendations(pool, id, &details).await?
            }
            Err(parlour_metadata::ProviderError::Status(401 | 403 | 429)) => {
                tracing::warn!("TMDB rejected recommendation requests; pausing refresh");
                break;
            }
            _ => tracing::warn!(tmdb, "TMDB recommendation refresh failed"),
        }
    }
    Ok(())
}

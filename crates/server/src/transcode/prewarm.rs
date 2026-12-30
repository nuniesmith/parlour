//! T14: one queued batch per UTC window. Background runs share the
//! viewer registry and cache, but never create playback sessions.
use super::*;
use crate::cache;
use chrono::{DateTime, Timelike, Utc};
use parlour_core::ladder::LadderPlan;
use parlour_jobs::{self as jobs, JobKind, JobKind::Pretranscode};
use parlour_playback::{self as play, DeviceCaps, FileFacts};
use parlour_transcode::{budget, hls};
use serde_json::json;

fn hours(value: &str) -> Option<(u32, u32)> {
    let (a, b) = value.split_once('-')?;
    let (a, b) = (a.parse().ok()?, b.parse().ok()?);
    (a < 24 && b < 24 && a != b).then_some((a, b))
}

fn bounds(now: DateTime<Utc>, (a, b): (u32, u32)) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let elapsed = (now.hour() + 24 - a) % 24;
    let length = (b + 24 - a) % 24;
    let start = now.date_naive().and_hms_opt(now.hour(), 0, 0)?.and_utc()
        - chrono::Duration::hours(elapsed.into());
    (elapsed < length).then_some((start, start + chrono::Duration::hours(length.into())))
}

pub fn spawn(app: AppState) {
    let Ok(value) = std::env::var("PARLOUR_PRETRANSCODE_UTC") else {
        return;
    };
    if value.is_empty() {
        return;
    }
    let Some(window) = hours(&value) else {
        tracing::warn!("invalid PARLOUR_PRETRANSCODE_UTC, expected distinct UTC hours like 23-05");
        return;
    };
    tokio::spawn(async move {
        loop {
            if let Some((start, end)) = bounds(Utc::now(), window) {
                if let Err(error) = tick(&app, start, end).await {
                    tracing::warn!(%error,"pre-transcode job failed");
                }
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });
}

pub async fn tick(
    app: &AppState,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let pool = &app.pool;
    if app.transcoding.preferred().is_none() || !(start..end).contains(&Utc::now()) {
        return Ok(());
    }
    for kind in [Pretranscode, JobKind::Trickplay] {
        if !jobs::exists_since(pool, kind, None, start, "off_peak").await? {
            jobs::enqueue(pool, kind, None, json!({"trigger":"off_peak"})).await?;
        }
    }
    if let Some(job) = jobs::claim_next(pool, Pretranscode).await? {
        report(pool, job.id, batch(app, end).await).await?;
    }
    // T28 (D90): then the scrub thumbnails.
    if let Some(job) = jobs::claim_next(pool, JobKind::Trickplay).await? {
        report(pool, job.id, crate::trickplay::batch(app, end).await).await?;
    }
    Ok(())
}

/// A batch's outcome on its job row: what it made and what failed.
async fn report(
    pool: &parlour_db::PgPool,
    job: Uuid,
    outcome: Result<(usize, usize), sqlx::Error>,
) -> Result<(), sqlx::Error> {
    match outcome {
        Ok((completed, failed)) => {
            jobs::set_result(pool, job, json!({"completed":completed,"failed":failed})).await?;
            if failed > 0 {
                jobs::fail(pool, job, "Some items did not finish").await
            } else {
                jobs::complete(pool, job).await
            }
        }
        Err(e) => {
            jobs::fail(pool, job, "Could not prepare the video cache").await?;
            Err(e)
        }
    }
}

// Keep the first (highest-priority) occurrence across profiles.
fn choose(mut rows: Vec<(Uuid, i32, DateTime<Utc>)>) -> Vec<Uuid> {
    rows.sort_by_key(|&(id, priority, date)| (priority, std::cmp::Reverse(date), id));
    let mut seen = HashSet::new();
    rows.into_iter()
        .map(|r| r.0)
        .filter(|id| seen.insert(*id))
        .take(48)
        .collect()
}

async fn batch(app: &AppState, end: DateTime<Utc>) -> Result<(usize, usize), sqlx::Error> {
    let rows=sqlx::query_as("WITH latest AS (
        SELECT DISTINCT ON (u.profile_id,s.parent_id) u.profile_id,s.parent_id AS series,e.season_number,COALESCE(e.episode_number_end,e.episode_number) AS episode_number,COALESCE(u.last_played_at,u.updated_at) AS watched_at
        FROM user_data u JOIN media_items e ON e.id=u.item_id JOIN media_items s ON s.id=e.parent_id
        WHERE u.played AND e.kind='episode'
        ORDER BY u.profile_id,s.parent_id,e.season_number DESC,e.episode_number DESC
    ) SELECT i.id,0,COALESCE(u.last_played_at,u.updated_at) FROM continue_watching u JOIN media_items i ON i.id=u.item_id
      WHERE i.available
    UNION ALL SELECT n.id,1,l.watched_at FROM latest l CROSS JOIN LATERAL (
        SELECT e.id FROM media_items e JOIN media_items s ON s.id=e.parent_id
        WHERE s.parent_id=l.series AND e.available AND e.kind='episode'
        AND (e.season_number,e.episode_number)>(l.season_number,l.episode_number)
        ORDER BY e.season_number,e.episode_number LIMIT 1) n
    UNION ALL SELECT id,2,created_at FROM media_items WHERE available AND kind IN ('movie','episode') AND created_at>now()-interval '7 days'").fetch_all(&app.pool).await?;
    let (mut completed, mut failed) = (0, 0);
    for item in choose(rows) {
        if Utc::now() >= end {
            break;
        }
        let Some((file, ladder)) = recipe(app, item).await? else {
            continue;
        };
        let dir = ladder_dir(app, file, &ladder.stamp, &ladder.out, ladder.backend);
        let _claim = cache::claim(app, &dir);
        if dir.join(cache::LADDER_COMPLETE).exists() {
            continue;
        }
        let at = next_segment(&ladder.out, &dir, 0);
        if at >= hls::segment_count(ladder.out.duration_ms) {
            continue;
        }
        let root = app.playback.cache_dir.clone();
        let Some((free, total)) = app.playback.cache.disk(&root) else {
            break;
        };
        let Ok(used) = tokio::task::spawn_blocking(move || {
            cache::scan(&root).iter().map(|f| f.bytes).sum::<u64>()
        })
        .await
        else {
            break;
        };
        let out = &ladder.out;
        let rate = out.rungs.iter().map(|r| u64::from(r.max_kbps)).sum::<u64>()
            + out.audio.map_or(0, |(a, _)| u64::from(a.kbps));
        let reserve = rate.saturating_mul(out.duration_ms) / 8;
        if used.saturating_add(reserve) > cache::max_bytes(&app.pool).await? / 10 * 9
            || free.saturating_sub(reserve) < cache::floor_of(total).max(cache::HEADROOM)
        {
            continue;
        }
        let Some(limit) = app.transcoding.budget(ladder.backend) else {
            continue;
        };
        if budget::admit(limit, 0, &costs(out)) != budget::Admission::Whole {
            continue;
        }
        let id = {
            let mut reg = app.transcodes.registry.lock().unwrap();
            if !reg.ladders.is_empty() || Utc::now() >= end {
                break;
            }
            let l = reg.ladders.entry(dir.clone()).or_insert(ladder);
            let id = spawn_run(app, &dir, l, at);
            l.runs[0].background = true;
            id
        };
        loop {
            tokio::time::sleep(RUN_TICK).await;
            let mut reg = app.transcodes.registry.lock().unwrap();
            let stop = Utc::now() >= end || !reg.sessions.is_empty();
            let Some(run) = reg
                .ladders
                .get_mut(&dir)
                .and_then(|l| l.runs.iter_mut().find(|r| r.id == id))
            else {
                break;
            };
            if stop {
                run.background = false;
                prune(&mut reg, &dir);
                return Ok((completed, failed));
            }
        }
        if dir.join(cache::LADDER_COMPLETE).exists() {
            completed += 1
        } else {
            failed += 1
        }
    }
    Ok((completed, failed))
}

#[derive(sqlx::FromRow)]
struct Source {
    id: Uuid,
    path: String,
    size_bytes: i64,
    mtime: DateTime<Utc>,
    duration_ms: i64,
    codec: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    frame_rate: Option<f64>,
    rotation: Option<i32>,
    bit_depth: Option<i32>,
    hdr_format: Option<String>,
    dv_compat: Option<i32>,
    audio: Option<i64>,
}

async fn recipe(app: &AppState, item: Uuid) -> Result<Option<(Uuid, Ladder)>, sqlx::Error> {
    let Some(backend) = app.transcoding.preferred() else {
        return Ok(None);
    };
    let Some(f)=sqlx::query_as::<_,Source>("SELECT f.id,f.path,f.size_bytes,f.mtime,f.duration_ms,v.codec,v.width,v.height,v.frame_rate,v.rotation,v.bit_depth,v.hdr_format,v.dv_compat,
        (SELECT n FROM (SELECT row_number() OVER (ORDER BY stream_index)-1 AS n,is_default FROM media_streams WHERE file_id=f.id AND kind='audio') a ORDER BY is_default DESC,n LIMIT 1) AS audio
        FROM media_files f CROSS JOIN LATERAL (SELECT * FROM media_streams WHERE file_id=f.id AND kind='video' ORDER BY stream_index LIMIT 1) v
        WHERE f.id=parlour_main_file($1) AND f.duration_ms>0").bind(item).fetch_optional(&app.pool).await? else {return Ok(None)};
    let facts = FileFacts {
        video_codec: f.codec.clone(),
        width: f.width,
        height: f.height,
        rotation: f.rotation,
        frame_rate: f.frame_rate,
        bit_depth: f.bit_depth,
        hdr_format: f.hdr_format,
        dv_compat: f.dv_compat,
        duration_ms: Some(f.duration_ms),
        bitrate_kbps: Some(f.size_bytes * 8 / f.duration_ms),
        ..Default::default()
    };
    let mut caps = DeviceCaps::table(parlour_core::ClientKind::Web);
    caps.hls_video = vec!["h264".into()];
    caps.ten_bit.clear();
    let mapper = app.transcoding.tonemapper(backend);
    // HEVC from a card that makes it (D191): most devices play it, and its
    // five sizes take the room two in H.264 did.
    let encoder = app.transcoding.encoder(backend, true);
    let Some(Ok(video)) =
        play::plan(&facts, &caps, Some(encoder), None, false, mapper.is_some()).video
    else {
        return Ok(None);
    };
    let made = |ladder: &LadderPlan| Output {
        rungs: hls::rungs_out(ladder, f.frame_rate),
        start: ladder.start,
        audio: f.audio.map(|i| (ladder.audio, i as usize)),
        duration_ms: f.duration_ms as u64,
        burn: None,
        tonemap: play::hdr_transfer(&facts)
            .zip(mapper)
            .map(|(transfer, mapper)| hls::ToneMap { transfer, mapper }),
    };
    let mut out = made(&video.ladder);
    // The sizes a viewer alone gets from a card (D191), so that one
    // finds them made.
    if let Some(limit @ budget::Budget::Sessions(_)) = app.transcoding.budget(backend) {
        if let budget::Admission::Fewer(n) = budget::admit(limit, 0, &costs(&out)) {
            out = made(&play::cut_ladder(video.ladder, n));
        }
    }
    Ok(Some((
        f.id,
        Ladder {
            src: f.path,
            stamp: format!("{}:{}", f.size_bytes, f.mtime.timestamp_micros()),
            out,
            spare: None,
            backend,
            source: SourceFacts {
                codec: f.codec,
                rotation: f.rotation,
                bit_depth: f.bit_depth,
            },
            runs: vec![],
        },
    )))
}

#[test]
fn overnight_and_priority() {
    let now = "2026-12-16T01:30:00Z".parse::<DateTime<Utc>>().unwrap();
    let (start, end) = bounds(now, hours("23-02").unwrap()).unwrap();
    assert_eq!(start.day(), 15);
    assert!(bounds(end, (23, 2)).is_none());
    assert!(hours("24-04").is_none());
    let [a, b, c] = [1, 2, 3].map(Uuid::from_u128);
    assert_eq!(
        choose(vec![(a, 2, now), (b, 1, now), (c, 0, start), (c, 2, now)]),
        vec![c, b, a]
    );
    use chrono::Datelike;
}

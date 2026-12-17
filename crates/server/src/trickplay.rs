//! T28 (D90): scrub thumbnails. Off peak, inside T14's window, a
//! `trickplay` job makes each video file's sheets
//! (`parlour_transcode::trickplay`) into the cache, under
//! `trickplay/<file id>/<key>/`. The key hashes the source's stamp, the
//! recipe's version and the tone map, so a changed file gets new sheets.
//! `index.json` is written last: a folder without it isn't finished.
//!
//! Playback-info names the sheets when they are there (`trickplay`), and
//! the web player's scrub bar shows the one under the pointer.
//!
//! - `GET /api/v1/trickplay/{file_id}/{key}/{name}?token=` — a sheet or
//!   the index, with the stream token or the web session.

use std::path::PathBuf;
use std::time::Duration;

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use parlour_transcode::trickplay::{self as tp, Index};

use crate::error::AppError;
use crate::http::AppState;
use crate::playback::MaybeUser;

/// What a file's sheets are made from.
#[derive(sqlx::FromRow)]
struct Source {
    id: Uuid,
    path: String,
    size_bytes: i64,
    mtime: DateTime<Utc>,
    duration_ms: Option<i64>,
    width: Option<i32>,
    height: Option<i32>,
    rotation: Option<i32>,
    hdr_format: Option<String>,
    dv_compat: Option<i32>,
}

const SOURCE: &str = "SELECT f.id, f.path, f.size_bytes, f.mtime, f.duration_ms,
        v.width, v.height, v.rotation, v.hdr_format, v.dv_compat
     FROM media_files f
     JOIN LATERAL (SELECT * FROM media_streams s WHERE s.file_id = f.id AND s.kind = 'video'
                   ORDER BY s.stream_index LIMIT 1) v ON true
     WHERE f.id = $1 AND f.available";

/// Where `src`'s sheets go, its index and the tone map they need: `None`
/// when it has none to make (no size or length, or HDR no mapper here
/// can map, which would come out washed out).
fn plan(app: &AppState, src: &Source) -> Option<(PathBuf, Index, Option<String>)> {
    let (w, h) = (
        u32::try_from(src.width?).ok()?,
        u32::try_from(src.height?).ok()?,
    );
    let (w, h) = match src.rotation {
        Some(90 | -90) => (h, w),
        _ => (w, h),
    };
    let index = Index::new(w, h, u64::try_from(src.duration_ms?).ok()?)?;
    let map = match &src.hdr_format {
        None => None,
        Some(_) => {
            let facts = parlour_playback::FileFacts {
                hdr_format: src.hdr_format.clone(),
                dv_compat: src.dv_compat,
                ..Default::default()
            };
            // On the CPU, with no device beside it: zscale only.
            let (transfer, mapper) =
                parlour_playback::hdr_transfer(&facts).zip(app.transcoding.cpu_tonemapper())?;
            Some(parlour_transcode::tonemap_filter(
                &parlour_transcode::hls::ToneMap { transfer, mapper },
            ))
        }
    };
    let stamp = format!("{}:{}", src.size_bytes, src.mtime.timestamp_micros());
    let mut hash = Sha256::new();
    hash.update(format!("{stamp}|v{}|{map:?}", tp::VERSION));
    let key: String = hash.finalize()[..crate::cache::LADDER_KEY_LEN / 2]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let dir = app
        .playback
        .cache_dir
        .join(crate::cache::TRICKPLAY_DIR)
        .join(src.id.to_string())
        .join(key);
    Some((dir, index, map))
}

/// The sheets of `file_id` for playback-info, if they are made.
#[derive(Debug, Serialize)]
pub struct Sheets {
    #[serde(flatten)]
    pub index: Index,
    /// Each sheet's address, in order, with the stream token.
    pub sheets: Vec<String>,
}

pub(crate) async fn sheets(
    app: &AppState,
    file_id: Uuid,
    token: &str,
) -> Result<Option<Sheets>, sqlx::Error> {
    let Some(src) = sqlx::query_as::<_, Source>(SOURCE)
        .bind(file_id)
        .fetch_optional(&app.pool)
        .await?
    else {
        return Ok(None);
    };
    let Some((dir, index, _)) = plan(app, &src) else {
        return Ok(None);
    };
    let Ok(text) = tokio::fs::read(dir.join(tp::INDEX)).await else {
        return Ok(None);
    };
    if serde_json::from_slice::<Index>(&text).ok() != Some(index) {
        return Ok(None);
    }
    let key = dir.file_name().unwrap().to_string_lossy().into_owned();
    Ok(Some(Sheets {
        sheets: (0..index.sheets())
            .map(|n| {
                format!(
                    "/api/v1/trickplay/{file_id}/{key}/{}?token={token}",
                    tp::sheet_name(n)
                )
            })
            .collect(),
        index,
    }))
}

/// Make `file_id`'s sheets unless they are there. True when it made them.
pub async fn make(app: &AppState, file_id: Uuid) -> Result<bool, String> {
    let src = sqlx::query_as::<_, Source>(SOURCE)
        .bind(file_id)
        .fetch_optional(&app.pool)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("the file is gone")?;
    let Some((dir, index, map)) = plan(app, &src) else {
        return Ok(false);
    };
    let _claim = crate::cache::claim(app, &dir);
    if dir.join(tp::INDEX).exists() {
        return Ok(false);
    }
    // A sheet of 100 thumbnails is a few hundred KB.
    let bytes = u64::from(index.sheets()) * 512 * 1024;
    if !crate::cache::make_room(app, &dir, bytes, true).await {
        return Err("there isn't room in the cache".into());
    }
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let args = tp::args(&src.path, map.as_deref(), &dir.to_string_lossy());
    // Keyframes only: far faster than real time, so half the film's
    // length is a generous limit.
    let limit = Duration::from_millis(src.duration_ms.unwrap_or(0).max(0) as u64 / 2)
        .max(Duration::from_secs(120));
    let bin = std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
    let run = parlour_transcode::ffmpeg::run(&bin, &args, limit)
        .await
        .map_err(|e| format!("ffmpeg {e}"))?;
    if !run.status.success() {
        let err = String::from_utf8_lossy(&run.stderr);
        return Err(format!(
            "ffmpeg exited {}: {}",
            run.status,
            err.lines().last().unwrap_or("")
        ));
    }
    for n in 0..index.sheets() {
        if !dir.join(tp::sheet_name(n)).is_file() {
            return Err(format!("missing thumbnail sheet {n}"));
        }
    }
    let text = serde_json::to_vec(&index).expect("an index");
    let temp = dir.join("index.part");
    tokio::fs::write(&temp, text)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::rename(temp, dir.join(tp::INDEX))
        .await
        .map_err(|e| e.to_string())?;
    crate::cache::touch(app, &dir);
    crate::cache::wake(app);
    Ok(true)
}

/// T14's window: every available video file without sheets, newest
/// first, until `end` or until someone starts converting a video. The
/// files made and those that failed.
pub async fn batch(app: &AppState, end: DateTime<Utc>) -> Result<(usize, usize), sqlx::Error> {
    let files: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT f.id FROM media_files f
         WHERE f.available AND f.duration_ms > 0
           AND EXISTS (SELECT 1 FROM media_streams s WHERE s.file_id = f.id AND s.kind = 'video')
         ORDER BY f.created_at DESC, f.id",
    )
    .fetch_all(&app.pool)
    .await?;
    let (mut made, mut failed) = (0, 0);
    for (file,) in files {
        if Utc::now() >= end || !app.transcodes.is_empty() {
            break;
        }
        let Ok(remaining) = (end - Utc::now()).to_std() else {
            break;
        };
        let Ok(result) = tokio::time::timeout(remaining, make(app, file)).await else {
            break;
        };
        match result {
            Ok(true) => made += 1,
            Ok(false) => {}
            Err(why) => {
                tracing::warn!(%file, %why, "scrub thumbnails failed");
                failed += 1;
            }
        }
    }
    Ok((made, failed))
}

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

async fn serve(
    State(app): State<AppState>,
    user: MaybeUser,
    UrlPath((file_id, key, name)): UrlPath<(Uuid, String, String)>,
    Query(q): Query<TokenQuery>,
) -> Result<Response, AppError> {
    crate::playback::authorise_media(&app, file_id, q.token.as_deref(), user.0.as_ref()).await?;
    let sheet = name
        .strip_prefix("sheet-")
        .and_then(|n| n.strip_suffix(".jpg"))
        .is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()));
    let kind = match () {
        _ if sheet => "image/jpeg",
        _ if name == tp::INDEX => "application/json",
        _ => return Err(AppError::NotFound("thumbnails".into())),
    };
    if !crate::cache::is_ladder_key(&key) {
        return Err(AppError::NotFound("thumbnails".into()));
    }
    let dir = app
        .playback
        .cache_dir
        .join(crate::cache::TRICKPLAY_DIR)
        .join(file_id.to_string())
        .join(&key);
    let _claim = crate::cache::claim(&app, &dir);
    let body = tokio::fs::read(dir.join(&name))
        .await
        .map_err(|_| AppError::NotFound("thumbnails".into()))?;
    crate::cache::touch(&app, &dir);
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            // The key changes with the file, so a sheet never does.
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        body,
    )
        .into_response())
}

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/v1/trickplay/{file_id}/{key}/{name}", get(serve))
}

//! How loud each song is (D152; `docs/MUSIC.md`).
//!
//! FFmpeg measures every song file once, by EBU R 128, one file at a
//! time. Loudness tags in the files aren't read: they come in two scales
//! that can't be told apart, and most files have none.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use uuid::Uuid;

use crate::probe::run_tool;

/// The longest one file may take. A day-long mix decodes in minutes.
pub const MEASURE_LIMIT: Duration = Duration::from_secs(15 * 60);

/// What a `measure_loudness` job did, for its result.
#[derive(Debug, Default, Serialize)]
pub struct LoudnessReport {
    pub measured: i32,
    pub failed: i32,
}

/// Songs not measured since their file last changed. One that failed is
/// tried again after a day.
const PENDING: &str = "
    SELECT f.id, f.path FROM media_files f JOIN media_items i ON i.id = f.item_id
    WHERE i.kind = 'track' AND f.available AND f.loudness IS NULL
      AND (f.loudness_tried_at IS NULL OR f.loudness_tried_at < now() - interval '1 day')
    ORDER BY i.parent_id, f.path LIMIT $1";

/// Whether there is a song to measure.
pub async fn any_pending(pool: &parlour_db::PgPool) -> Result<bool, sqlx::Error> {
    let next: Option<(Uuid, String)> = sqlx::query_as(PENDING)
        .bind(1i64)
        .fetch_optional(pool)
        .await?;
    Ok(next.is_some())
}

/// Measure up to `limit` songs, album by album.
pub async fn measure_songs(
    pool: &parlour_db::PgPool,
    limit: i64,
    job_id: Option<Uuid>,
) -> Result<LoudnessReport, sqlx::Error> {
    let files: Vec<(Uuid, String)> = sqlx::query_as(PENDING).bind(limit).fetch_all(pool).await?;
    let mut report = LoudnessReport::default();
    let total = files.len() as i32;
    for (done, (id, path)) in files.into_iter().enumerate() {
        if let Some(job) = job_id {
            let _ = parlour_jobs::set_progress(pool, job, done as i32, total).await;
        }
        let measured = measure(Path::new(&path), MEASURE_LIMIT).await;
        // Not when a scan found another file there meanwhile.
        sqlx::query(
            "UPDATE media_files SET loudness = $2, loudness_tried_at = now()
             WHERE id = $1 AND path = $3",
        )
        .bind(id)
        .bind(measured.as_ref().ok())
        .bind(&path)
        .execute(pool)
        .await?;
        match measured {
            Ok(_) => report.measured += 1,
            Err(e) => {
                report.failed += 1;
                if let Some(job) = job_id {
                    let _ = parlour_jobs::add_error(pool, job, Some(&path), &e).await;
                }
            }
        }
    }
    if let Some(job) = job_id {
        let _ = parlour_jobs::set_progress(pool, job, total, total).await;
    }
    Ok(report)
}

/// The integrated loudness of a file's first audio stream, in LUFS. A
/// mono song counts as it is heard, from both speakers.
async fn measure(path: &Path, limit: Duration) -> Result<f32, String> {
    let bin = std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string());
    let args = [
        "-nostdin".as_ref(),
        "-hide_banner".as_ref(),
        "-nostats".as_ref(),
        "-i".as_ref(),
        path.as_os_str(),
        "-map".as_ref(),
        "0:a:0".as_ref(),
        "-af".as_ref(),
        "ebur128=framelog=quiet:dualmono=true".as_ref(),
        "-f".as_ref(),
        "null".as_ref(),
        "-".as_ref(),
    ];
    let out = run_tool(&bin, args, limit)
        .await
        .map_err(|e| e.describe("ffmpeg", &bin))?;
    let said = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let last = said.lines().rev().find(|l| !l.trim().is_empty());
        return Err(format!("ffmpeg: {}", last.unwrap_or("failed").trim()));
    }
    integrated(&said).ok_or_else(|| "ffmpeg gave no loudness".to_string())
}

/// The `I:` of the summary the filter ends with. FFmpeg prints the
/// file's tags above it, so the last summary is the one that counts.
fn integrated(said: &str) -> Option<f32> {
    let (_, summary) = said.rsplit_once("Integrated loudness:")?;
    let (_, value) = summary.split_once("I:")?;
    let value: f32 = value.split_whitespace().next()?.parse().ok()?;
    value.is_finite().then(|| value.max(-70.0))
}

#[cfg(test)]
mod tests {
    use super::integrated;

    #[test]
    fn the_summary_counts_and_not_the_tags() {
        let said = "    title : I: 5 Integrated loudness: I: 3\n\
                    [Parsed_ebur128_0 @ 0x1] Summary:\n\n  Integrated loudness:\n    \
                    I:         -21.8 LUFS\n    Threshold: -31.8 LUFS\n";
        assert_eq!(integrated(said), Some(-21.8));
        assert_eq!(integrated("Integrated loudness:\n I: -inf LUFS"), None);
        assert_eq!(integrated("Conversion failed!"), None);
    }
}

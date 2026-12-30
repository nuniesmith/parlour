//! Artwork caching (MD3).
//!
//! Provider artwork URLs land on `images` rows at match time;
//! this module downloads them into the local cache at two sizes
//! (the provider's original, plus a w300 variant for grids — TMDB
//! serves sized variants from the same CDN path, so no image
//! processing happens here). Items with no poster at all get a
//! generated SVG tile (title + initial), so the UI never shows a
//! broken image.
//!
//! Every other smaller size is made from the cached picture the first
//! time a page asks for it ([`shrunk`], D166).
//!
//! After caching, the item's poster and backdrop are copied next to
//! its media as `poster.jpg` / `backdrop.jpg` where its library has
//! opted into writing sidecars (XFER5, `sidecar::artwork`); with the
//! opt-in off that step touches nothing.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::metadata_sync::GIVE_UP_AFTER;
use crate::probe::run_tool;

#[derive(Debug, Default, Serialize)]
pub struct ArtworkReport {
    pub downloaded: i32,
    pub skipped: i32,
    pub generated: i32,
    /// `poster.jpg` / `backdrop.jpg` written beside the media (XFER5).
    pub copied: i32,
    /// Copies deliberately not written, `path: reason` (XFER5).
    pub copies_left_alone: Vec<String>,
    pub errors: Vec<String>,
    /// A picture's server didn't answer, so the item's others weren't asked
    /// for.
    #[serde(skip)]
    pub unanswered: bool,
}

fn sized_url(source: &str, variant: &str) -> String {
    if variant == "original" {
        return source.to_string();
    }
    // TMDB CDN: /t/p/original/<file> -> /t/p/<variant>/<file>.
    // Other providers: the same URL at every variant.
    source.replace("/original/", &format!("/{variant}/"))
}

fn extension_of(url: &str) -> String {
    let clean = url.split('?').next().unwrap_or(url);
    match clean.rsplit('.').next() {
        Some(e) if e.len() <= 4 && e.chars().all(|c| c.is_ascii_alphanumeric()) => e.to_lowercase(),
        _ => "jpg".to_string(),
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The generated placeholder tile for an item without a poster.
pub fn generated_tile_svg(title: &str) -> String {
    // A stable pleasant colour from the title hash.
    let digest = sha256_hex(title.as_bytes());
    let hue = u32::from_str_radix(&digest[..4], 16).unwrap_or(210) % 360;
    let initial = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"500\" height=\"750\" viewBox=\"0 0 500 750\">\
         <rect width=\"500\" height=\"750\" fill=\"hsl({hue},35%,32%)\"/>\
         <text x=\"250\" y=\"360\" font-family=\"sans-serif\" font-size=\"220\" fill=\"#ffffff\" \
         text-anchor=\"middle\" dominant-baseline=\"middle\">{}</text>\
         <text x=\"250\" y=\"690\" font-family=\"sans-serif\" font-size=\"30\" fill=\"#dddddd\" \
         text-anchor=\"middle\">{}</text></svg>",
        xml_escape(&initial),
        xml_escape(title)
    )
}

/// How many pixels across `variant` is, by TMDB's names (`w300`), rounded
/// up to a size that is made here. `None` asks for the picture as it is.
pub fn width_of(variant: &str) -> Option<u32> {
    let asked: u32 = variant.strip_prefix('w')?.parse().ok()?;
    [300, 780, 1280].into_iter().find(|made| *made >= asked)
}

/// Names what is at `path` now: another file there, or another path, has
/// another key.
pub async fn picture_key(path: &Path) -> std::io::Result<String> {
    let file = tokio::fs::metadata(path).await?;
    let changed = file.modified()?.duration_since(UNIX_EPOCH);
    let changed = changed.unwrap_or_default().as_nanos();
    let what = format!("{}|{changed}|{}", path.display(), file.len());
    Ok(sha256_hex(what.as_bytes())[..16].to_string())
}

/// `picture` at no more than `width` pixels across (D166): a JPEG made the
/// first time it is asked for and kept in `dir` as `name`'s, never beside
/// the picture, which can lie among the media. The picture itself when it
/// can't be made smaller.
pub async fn shrunk(picture: &Path, dir: &Path, name: &str, width: u32) -> PathBuf {
    // The generated tile: any size, and FFmpeg can't read it.
    if picture.extension().is_some_and(|e| e == "svg") {
        return picture.to_path_buf();
    }
    let made = shrink(picture, None, dir, name, width).await;
    made.unwrap_or_else(|e| {
        tracing::warn!(picture = %picture.display(), error = %e, "could not make a picture smaller");
        picture.to_path_buf()
    })
}

/// A frame of `video`, a fifth of the way into its `length_ms`, made and kept
/// as [`shrunk`] does with a picture (D188).
pub async fn frame(
    video: &Path,
    length_ms: i64,
    dir: &Path,
    width: u32,
) -> Result<PathBuf, String> {
    shrink(video, Some(length_ms / 5), dir, "frame", width).await
}

/// `at_ms`: `picture` is a video, and this is where to look in it.
async fn shrink(
    picture: &Path,
    at_ms: Option<i64>,
    dir: &Path,
    name: &str,
    width: u32,
) -> Result<PathBuf, String> {
    /// A page asks for all of its pictures at once.
    static TURNS: Semaphore = Semaphore::const_new(4);
    let failed = |e: std::io::Error| format!("{}: {e}", dir.display());
    let prefix = format!("small-{name}-w{width}-");
    let key = picture_key(picture).await.map_err(|e| e.to_string())?;
    let copy = dir.join(format!("{prefix}{key}.jpg"));
    if copy.is_file() {
        return Ok(copy);
    }
    let _turn = TURNS.acquire().await.map_err(|e| e.to_string())?;
    if copy.is_file() {
        return Ok(copy);
    }
    tokio::fs::create_dir_all(dir).await.map_err(failed)?;
    let part = dir.join(format!(".{prefix}{}.part", Uuid::new_v4().simple()));
    let bin = std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string());
    let scale = match at_ms {
        None => format!("scale='min({width},iw)':-2:flags=lanczos"),
        // The clearest of 50 frames, in the shape it is shown in.
        Some(_) => format!(
            "thumbnail=50,scale='min({width},iw*sar)':'trunc(ow/dar/2)*2':flags=lanczos,setsar=1"
        ),
    };
    let at = at_ms.map(|at| format!("{at}ms"));
    let seek = at.iter().flat_map(|at| ["-ss".as_ref(), at.as_ref()]);
    let args: [&OsStr; 16] = [
        "-nostdin".as_ref(),
        "-v".as_ref(),
        "error".as_ref(),
        // Publishers' pictures come through here too.
        "-max_pixels".as_ref(),
        "64000000".as_ref(),
        "-i".as_ref(),
        picture.as_os_str(),
        "-frames:v".as_ref(),
        "1".as_ref(),
        "-vf".as_ref(),
        scale.as_ref(),
        "-q:v".as_ref(),
        "3".as_ref(),
        "-f".as_ref(),
        "mjpeg".as_ref(),
        part.as_os_str(),
    ];
    let made = match run_tool(&bin, seek.chain(args), Duration::from_secs(20)).await {
        Ok(out) if out.status.success() => tokio::fs::rename(&part, &copy).await.map_err(failed),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.describe("ffmpeg", &bin)),
    };
    if let Err(e) = made {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    // Copies of a picture this one replaced.
    let mut files = tokio::fs::read_dir(dir).await.map_err(failed)?;
    while let Some(file) = files.next_entry().await.map_err(failed)? {
        let old = file.file_name().to_string_lossy().starts_with(&prefix);
        if old && file.path() != copy {
            let _ = tokio::fs::remove_file(file.path()).await;
        }
    }
    Ok(copy)
}

/// The client titles' pictures are fetched with. It reaches public
/// addresses only, because an import can name any address (R25-35).
pub fn http_client() -> reqwest::Client {
    parlour_metadata::books::client_builder()
        .connector_layer(crate::fetch_guard::GuardLayer)
        .build()
        // Never fall back to an unguarded client.
        .expect("the guarded HTTP client builds")
}

/// Download (or generate) artwork for one item.
pub async fn download_item_artwork(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    cache_dir: &Path,
    item_id: Uuid,
) -> Result<ArtworkReport, sqlx::Error> {
    let mut report = ArtworkReport::default();
    let rows: Vec<(Uuid, String, String, String, String)> = sqlx::query_as(
        "SELECT id, kind, variant, source_url, path FROM images
         WHERE item_id = $1 AND source_url IS NOT NULL
         ORDER BY kind, variant, path NOT LIKE 'pending:%'",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await?;

    for (image_id, kind, variant, source_url, path) in &rows {
        if !path.is_empty() && Path::new(path).exists() {
            report.skipped += 1;
            continue;
        }
        let url = sized_url(source_url, variant);
        let bytes = match http.get(&url).send().await {
            Ok(res) if res.status().is_success() => match res.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    report.errors.push(format!("{url}: {e}"));
                    continue;
                }
            },
            Ok(res) => {
                report
                    .errors
                    .push(format!("{url}: HTTP {}", res.status().as_u16()));
                continue;
            }
            Err(e) => {
                report.errors.push(format!("{url}: {e}"));
                report.unanswered = true;
                break;
            }
        };
        let dir: PathBuf = cache_dir.join(item_id.to_string());
        if let Err(e) = tokio::fs::create_dir_all(&dir).await {
            report.errors.push(format!("cache dir: {e}"));
            continue;
        }
        let dest = dir.join(format!("{kind}-{variant}.{}", extension_of(&url)));
        if let Err(e) = tokio::fs::write(&dest, &bytes).await {
            report.errors.push(format!("{}: {e}", dest.display()));
            continue;
        }
        // A new match adds a pending row beside an episode's cached still.
        // The new picture replaces the old one, whose row usually holds
        // this very path. Pending rows come first, above, for that.
        let mut tx = pool.begin().await?;
        sqlx::query(
            "DELETE FROM images WHERE item_id = $1 AND kind = $2 AND variant = $3 AND id <> $4
               AND source_url IS NOT NULL AND path NOT LIKE 'pending:%'",
        )
        .bind(item_id)
        .bind(kind)
        .bind(variant)
        .bind(image_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE images SET path = $2, hash = $3 WHERE id = $1")
            .bind(image_id)
            .bind(dest.to_string_lossy().to_string())
            .bind(sha256_hex(&bytes))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        report.downloaded += 1;
    }

    // No poster on disk at all -> generated tile.
    let poster_on_disk: (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM images WHERE item_id = $1 AND kind = 'poster' AND path <> '' AND path NOT LIKE 'pending:%')",
    )
    .bind(item_id)
    .fetch_one(pool)
    .await?;
    if !poster_on_disk.0 {
        let item: Option<(String,)> = sqlx::query_as("SELECT title FROM media_items WHERE id = $1")
            .bind(item_id)
            .fetch_optional(pool)
            .await?;
        if let Some((title,)) = item {
            let dir = cache_dir.join(item_id.to_string());
            tokio::fs::create_dir_all(&dir)
                .await
                .map_err(sqlx::Error::Io)?;
            let dest = dir.join("poster-generated.svg");
            let svg = generated_tile_svg(&title);
            tokio::fs::write(&dest, svg.as_bytes())
                .await
                .map_err(sqlx::Error::Io)?;
            sqlx::query(
                "INSERT INTO images (item_id, kind, variant, path, hash)
                 VALUES ($1, 'poster', 'generated', $2, $3)
                 ON CONFLICT (item_id, kind, path) DO NOTHING",
            )
            .bind(item_id)
            .bind(dest.to_string_lossy().to_string())
            .bind(sha256_hex(svg.as_bytes()))
            .execute(pool)
            .await?;
            report.generated += 1;
        }
    }

    // XFER5: copy the poster / backdrop beside the media where the
    // library opted in (a no-op otherwise). A failed copy is reported
    // with the other errors; it never fails the download.
    let copies = crate::sidecar::copy_item_artwork(pool, item_id).await?;
    report.copied += copies.copied;
    report.copies_left_alone.extend(copies.left_alone);
    report.errors.extend(copies.errors);
    Ok(report)
}

/// Artwork for every item in a library (top-level items carry the
/// posters/backdrops; episode stills follow their episodes).
pub async fn download_library_artwork(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    cache_dir: &Path,
    library_id: Uuid,
    job_id: Option<Uuid>,
) -> Result<serde_json::Value, sqlx::Error> {
    let items: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM media_items WHERE library_id = $1 ORDER BY sort_title")
            .bind(library_id)
            .fetch_all(pool)
            .await?;
    let total = items.len() as i32;
    if let Some(job) = job_id {
        let _ = parlour_jobs::set_progress(pool, job, 0, total).await;
    }
    let (mut downloaded, mut skipped, mut generated, mut failed) = (0, 0, 0, 0);
    let mut copied = 0;
    // Which copies were left alone, so an admin can see why (capped).
    let mut left_alone: Vec<String> = Vec::new();
    let mut unanswered = 0;
    let mut done = 0i32;
    for (item_id,) in &items {
        done += 1;
        match download_item_artwork(pool, http, cache_dir, *item_id).await {
            Ok(r) => {
                downloaded += r.downloaded;
                skipped += r.skipped;
                generated += r.generated;
                if r.unanswered {
                    unanswered += 1;
                } else if r.downloaded > 0 {
                    unanswered = 0;
                }
                copied += r.copied;
                for note in r.copies_left_alone {
                    if left_alone.len() < 100 {
                        left_alone.push(note);
                    }
                }
                if !r.errors.is_empty() {
                    failed += 1;
                    if let Some(job) = job_id {
                        for e in &r.errors {
                            let _ = parlour_jobs::add_error(pool, job, None, e).await;
                        }
                    }
                }
            }
            Err(e) => {
                failed += 1;
                if let Some(job) = job_id {
                    let _ = parlour_jobs::add_error(pool, job, None, &e.to_string()).await;
                }
            }
        }
        if let Some(job) = job_id {
            let _ = parlour_jobs::set_progress(pool, job, done, total).await;
        }
        // The scans wait for this (R25-41).
        if unanswered == GIVE_UP_AFTER {
            if let Some(job) = job_id {
                let message = "The pictures' server doesn't answer. \
                               The rest are fetched after the next scan.";
                let _ = parlour_jobs::add_error(pool, job, None, message).await;
            }
            break;
        }
    }
    let summary = serde_json::json!({
        "downloaded": downloaded, "skipped": skipped,
        "generated": generated, "failed_items": failed, "total_items": total,
        "copied": copied, "copies_left_alone": left_alone
    });
    if let Some(job) = job_id {
        let _ = parlour_jobs::set_result(pool, job, summary.clone()).await;
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sized_urls_rewrite_tmdb_variants() {
        let src = "https://image.tmdb.org/t/p/original/abc.jpg";
        assert_eq!(sized_url(src, "original"), src);
        assert_eq!(
            sized_url(src, "w300"),
            "https://image.tmdb.org/t/p/w300/abc.jpg"
        );
        let other = "https://img.example/poster.jpg";
        assert_eq!(sized_url(other, "w300"), other);
    }

    #[test]
    fn a_size_is_rounded_up_to_one_that_is_made() {
        assert_eq!(width_of("w300"), Some(300));
        assert_eq!(width_of("w301"), Some(780));
        assert_eq!(width_of("w1280"), Some(1280));
        for whole in ["original", "w1281", "w", "300", "w-1"] {
            assert_eq!(width_of(whole), None, "{whole}");
        }
    }

    #[test]
    fn generated_tile_contains_title_and_initial() {
        let svg = generated_tile_svg("Test Movie");
        assert!(svg.contains(">T<"), "{svg}");
        assert!(svg.contains("Test Movie"));
        assert!(generated_tile_svg("A & B").contains("A &amp; B"));
    }
}

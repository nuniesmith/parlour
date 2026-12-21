//! T18: jobs a restart interrupted are failed at boot.
//!
//! Only the worker that claimed a job moves it out of `running`, so a
//! job that a stop cut short stayed `running` for good, and automatic
//! scans of its library stopped (review 2026-12-03 H1, 2026-12-11 H3).
//! The server now runs `parlour_jobs::fail_interrupted` at boot, before
//! any worker starts. It fails exactly those jobs and leaves the rest
//! alone.
//!
//! Ignored by default: set PARLOUR_TEST_DATABASE_URL to a throwaway
//! database and run `cargo test -- --ignored`.

use parlour_jobs::JobKind;
use serde_json::{json, Value};
use uuid::Uuid;

async fn row(pool: &parlour_db::PgPool, id: Uuid) -> parlour_jobs::Job {
    parlour_jobs::get(pool, id)
        .await
        .expect("get job")
        .expect("job exists")
}

async fn scan_gate_closed(pool: &parlour_db::PgPool, library_id: Uuid) -> bool {
    // The same test `catalog::scan_already_active` makes before the
    // watcher or the nightly tick may queue a scan.
    let (active,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind = 'scan_library'
                        AND library_id = $1 AND status IN ('queued', 'running'))",
    )
    .bind(library_id)
    .fetch_one(pool)
    .await
    .expect("scan gate");
    active
}

#[tokio::test]
#[ignore]
async fn a_restart_fails_running_jobs_and_leaves_the_rest_alone() {
    let url = std::env::var("PARLOUR_TEST_DATABASE_URL").expect("PARLOUR_TEST_DATABASE_URL");
    let pool = parlour_db::connect(&url).await.expect("connect");
    parlour_db::migrate(&pool).await.expect("migrate");

    let (library_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO libraries (name, kind) VALUES ('Films', 'movies') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("library");

    // A scan the last stop cut short: claimed, 40 of 100 files done, and
    // one file error recorded on the way.
    let scan = parlour_jobs::enqueue(&pool, JobKind::ScanLibrary, Some(library_id), json!({}))
        .await
        .expect("enqueue scan");
    assert!(parlour_jobs::claim_by_id(&pool, scan)
        .await
        .expect("claim scan"));
    parlour_jobs::set_progress(&pool, scan, 40, 100)
        .await
        .expect("progress");
    parlour_jobs::add_error(
        &pool,
        scan,
        Some("/media/films/Broken (2001)/Broken.mkv"),
        "ffprobe could not read the file",
    )
    .await
    .expect("file error");
    // A second interrupted job, of another kind and with no library.
    let export = parlour_jobs::enqueue(&pool, JobKind::ExportBundle, None, json!({}))
        .await
        .expect("enqueue export");
    assert!(parlour_jobs::claim_by_id(&pool, export)
        .await
        .expect("claim export"));
    assert!(
        scan_gate_closed(&pool, library_id).await,
        "a running scan holds back automatic scans"
    );

    // Jobs in every other state.
    let queued = parlour_jobs::enqueue(&pool, JobKind::FetchMetadata, Some(library_id), json!({}))
        .await
        .expect("enqueue queued");
    let succeeded = parlour_jobs::enqueue(&pool, JobKind::DownloadArtwork, None, json!({}))
        .await
        .expect("enqueue succeeded");
    assert!(parlour_jobs::claim_by_id(&pool, succeeded)
        .await
        .expect("claim"));
    parlour_jobs::complete(&pool, succeeded)
        .await
        .expect("complete");
    let failed = parlour_jobs::enqueue(&pool, JobKind::RefreshPodcasts, None, json!({}))
        .await
        .expect("enqueue failed");
    assert!(parlour_jobs::claim_by_id(&pool, failed)
        .await
        .expect("claim"));
    parlour_jobs::fail(&pool, failed, "the feed answered 500")
        .await
        .expect("fail");
    let mut others = Vec::new();
    for id in [queued, succeeded, failed] {
        let before = serde_json::to_value(row(&pool, id).await).expect("json");
        others.push((id, before));
    }

    let recovered = parlour_jobs::fail_interrupted(&pool)
        .await
        .expect("fail interrupted");
    assert_eq!(recovered, 2, "both running jobs, and only those");

    let job = row(&pool, scan).await;
    assert_eq!(job.status, "failed");
    assert!(job.finished_at.is_some(), "a failed job has a finish time");
    assert!(job.started_at.is_some(), "the start time stays");
    assert_eq!(
        (job.progress_done, job.progress_total),
        (40, 100),
        "the progress shows how far it got"
    );
    assert_eq!(
        job.errors,
        json!([
            {
                "path": "/media/films/Broken (2001)/Broken.mkv",
                "message": "ffprobe could not read the file"
            },
            { "path": null, "message": "interrupted by a server restart" }
        ]),
        "earlier errors stay, and the restart is added after them"
    );
    assert_eq!(parlour_jobs::INTERRUPTED, "interrupted by a server restart");
    let job = row(&pool, export).await;
    assert_eq!(job.status, "failed");
    assert_eq!(
        job.errors,
        json!([{ "path": null, "message": "interrupted by a server restart" }])
    );
    assert!(
        !scan_gate_closed(&pool, library_id).await,
        "automatic scans of the library may run again"
    );

    for (id, before) in &others {
        let after: Value = serde_json::to_value(row(&pool, *id).await).expect("json");
        assert_eq!(&after, before, "job {id} is untouched");
    }

    // A second boot finds nothing more to fail.
    assert_eq!(
        parlour_jobs::fail_interrupted(&pool)
            .await
            .expect("second run"),
        0
    );
    // The queued job is still there for its worker to claim.
    let next = parlour_jobs::claim_next(&pool, JobKind::FetchMetadata)
        .await
        .expect("claim next");
    assert_eq!(next.map(|job| job.id), Some(queued));

    // Review L6: a job keeps its first errors and always its latest.
    let noisy = parlour_jobs::enqueue(&pool, JobKind::ScanLibrary, Some(library_id), json!({}))
        .await
        .expect("enqueue noisy");
    for n in 0..150 {
        parlour_jobs::add_error(&pool, noisy, None, &format!("error {n}"))
            .await
            .expect("add error");
    }
    parlour_jobs::fail(&pool, noisy, "the last straw")
        .await
        .expect("fail");
    let errors = row(&pool, noisy).await.errors;
    let errors = errors.as_array().expect("array");
    assert_eq!(errors.len(), parlour_jobs::MAX_ERRORS as usize);
    assert_eq!(errors[0]["message"], "error 0");
    assert_eq!(errors[98]["message"], "error 98");
    assert_eq!(errors[99]["message"], "the last straw");

    // Review L6: finished jobs go after 30 days; others stay however old.
    sqlx::query("UPDATE jobs SET created_at = now() - interval '40 days', finished_at = now() - interval '31 days' WHERE id IN ($1, $2)")
        .bind(succeeded)
        .bind(failed)
        .execute(&pool)
        .await
        .expect("age finished jobs");
    sqlx::query("UPDATE jobs SET created_at = now() - interval '40 days' WHERE id = $1")
        .bind(queued)
        .execute(&pool)
        .await
        .expect("age queued job");
    let deleted = parlour_jobs::purge_finished_older_than(&pool, parlour_jobs::RETENTION_DAYS)
        .await
        .expect("purge");
    assert_eq!(deleted, 2, "the two finished jobs older than 30 days");
    let left: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM jobs ORDER BY created_at")
        .fetch_all(&pool)
        .await
        .expect("ids");
    assert!(left.contains(&queued) && left.contains(&noisy) && left.contains(&export));
    assert!(!left.contains(&succeeded) && !left.contains(&failed));
}

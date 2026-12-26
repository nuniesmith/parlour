use std::future::IntoFuture;
use std::net::SocketAddr;
use std::time::Duration;

use parlour_server::config::Config;
use parlour_server::http::AppState;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let config = match Config::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("configuration error: {e}");
            std::process::exit(2);
        }
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(&config.log_level)),
        )
        .init();

    // Compose starts the app and the DB together; wait for Postgres
    // instead of crashing on the first connection attempt.
    let pool = {
        let mut attempt = 0;
        loop {
            attempt += 1;
            match parlour_db::connect(&config.database_url).await {
                Ok(pool) => break pool,
                Err(e) if attempt < 15 => {
                    tracing::warn!(attempt, error = %e, "database not ready, retrying");
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
                Err(e) => {
                    tracing::error!(error = %e, "could not connect to the database");
                    std::process::exit(1);
                }
            }
        }
    };

    if let Err(e) = parlour_db::migrate(&pool).await {
        tracing::error!(error = %e, "database migration failed");
        std::process::exit(1);
    }

    // A3: one-time first-admin bootstrap from the environment.
    if let Err(e) = parlour_server::auth::bootstrap_admin(&pool, &config).await {
        tracing::error!(error = %e, "admin bootstrap failed");
        std::process::exit(1);
    }

    // T18: a job still `running` now was cut short when the server last
    // stopped, since only the worker that claimed it ever moves it on.
    // Fail those before any worker starts, so they don't hold back the next
    // of their kind and the jobs page tells the truth. This relies on
    // one server per database (docs/ARCHITECTURE.md). If it fails, the
    // server still runs, just as it did before this step existed.
    match parlour_jobs::fail_interrupted(&pool).await {
        Ok(0) => {}
        Ok(jobs) => tracing::warn!(jobs, "marked jobs a restart interrupted as failed"),
        Err(e) => tracing::error!(error = %e, "could not fail the jobs a restart interrupted"),
    }

    // C6/C7: background scan worker, filesystem watcher, and the
    // nightly full-scan safety net. Clone the pool before it moves
    // into the app state.
    let metadata = parlour_server::metadata::MetadataSettings::from_config(&config);
    let emby = parlour_catalog::EmbySettings {
        base_url: config.emby_url.clone(),
        api_key: config.emby_api_key.clone(),
    };
    // XFER7: nightly backups — the nightly tick queues them, the
    // export worker writes them. D39: the setting lives in the web UI
    // (Server → Import/Export); PARLOUR_BACKUP_DIR / _KEEP are only the
    // default until an admin saves one, so this is read fresh each
    // time rather than fixed here.
    let backup = parlour_server::backup::BackupSettings::from_config(&config);
    match parlour_server::backup::effective(&pool, backup.as_ref()).await {
        Ok(Some(b)) => {
            tracing::info!(folder = %b.dir.display(), keep = b.keep, "nightly backups on")
        }
        Ok(None) => tracing::info!("nightly backups off (no backup folder is set)"),
        Err(e) => tracing::warn!(error = %e, "could not read the backup setting"),
    }
    parlour_server::catalog::spawn_background(
        pool.clone(),
        metadata.clone(),
        emby.clone(),
        backup.clone(),
    );
    // XFER2: export bundles have a worker of their own, so a long
    // export with artwork never holds up scans or metadata.
    let export_dir = parlour_server::export::export_dir(&config.cache_dir);
    parlour_server::export::spawn_worker(pool.clone(), export_dir.clone(), backup.clone());
    // XFER3: so do imports, applied from uploads under the cache.
    let import_dir = parlour_server::import::import_dir(&config.cache_dir);
    parlour_server::import::spawn_worker(
        pool.clone(),
        parlour_server::import::ImportDirs {
            import_dir: import_dir.clone(),
            artwork_dir: metadata.artwork_dir.clone(),
        },
    );
    // POD2: podcast feed checks on their schedule (D32), with a
    // worker of their own so a slow feed never holds up a scan.
    // POD6: the same checks keep each show's artwork cached.
    // LTV3: the same tick queues Live TV playlist refreshes (D43);
    // they have a worker of their own too.
    parlour_server::podcasts::spawn(pool.clone(), metadata.artwork_dir.clone());
    parlour_server::music::spawn(pool.clone());
    // LTV4: the same worker keeps channel logos in the artwork cache.
    parlour_server::livetv::spawn_worker(pool.clone(), metadata.artwork_dir.clone());
    parlour_server::livetv_guide::spawn_worker(pool.clone());
    // LTV7: programme icons are cached as viewers need them; the copies
    // no programme names any more are pruned hourly.
    parlour_server::livetv_viewer::spawn_icon_prune(pool.clone(), metadata.artwork_dir.clone());
    // UI5: keep the Dashboard's notices in line with reality.
    parlour_server::notices::spawn(
        pool.clone(),
        parlour_server::notices::NoticeSettings::from_config(&config),
    );

    let mut state = AppState::new(pool, config.web_dir.clone(), config.cookie_secure);
    // T19 (D59): whose X-Forwarded-For to believe.
    if config.trusted_proxies.is_empty() {
        tracing::info!("no trusted proxies: each request's peer is its client");
    } else {
        tracing::info!(
            ranges = config.trusted_proxies.len(),
            "client addresses come from X-Forwarded-For through trusted proxies"
        );
    }
    state.trusted_proxies = std::sync::Arc::new(config.trusted_proxies.clone());
    // T9 (review L3): an admin's add-by-URL, OPML import and chapter
    // fetches reach public addresses only. (`AppState::new` keeps the
    // unguarded client so tests can serve feeds from loopback.)
    state.podcast_http = parlour_catalog::podcasts::public_http_client();
    state.metadata = metadata;
    state.emby = emby;
    state.server = parlour_server::dashboard::ServerSettings::from_config(&config);
    state.export_dir = export_dir;
    state.import_dir = import_dir;
    state.backup = backup;
    if let Some(base) = config.apple_search_base.clone() {
        state.apple_search_base = base;
    }
    state.radio_browser =
        parlour_catalog::radio::RadioBrowser::new(config.radio_browser_base.clone());
    std::sync::Arc::get_mut(&mut state.playback)
        .expect("fresh playback state")
        .configure(config.cache_dir.clone(), config.stream_secret.clone());
    // T21 (D58): keep the streaming cache within its size and the disk's
    // free-space floor.
    parlour_server::cache::spawn(state.clone());
    parlour_server::requests::spawn(state.pool.clone());
    #[cfg(feature = "discord")]
    parlour_server::requests::discord::spawn(state.clone());
    parlour_server::transcode::start_reaper(state.clone()).await;
    // T1 (D67): test what can encode here: FFmpeg's version and
    // encoders, and a real 1 s test encode per backend.
    parlour_server::transcoding::spawn(state.clone());
    parlour_server::transcode::prewarm::spawn(state.clone());
    let app = parlour_server::http::router(state);
    let addr = config.bind_addr;
    tracing::info!(%addr, version = env!("CARGO_PKG_VERSION"), "parlour listening");

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(error = %e, %addr, "could not bind");
            std::process::exit(1);
        }
    };

    // T18: stop on Ctrl-C or SIGTERM (what `docker stop` sends), and
    // give open requests SHUTDOWN_GRACE to finish before stopping anyway.
    let (signalled, on_signal) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        let _ = signalled.send(());
    });
    let grace_over = async move {
        match on_signal.await {
            Ok(()) => tokio::time::sleep(SHUTDOWN_GRACE).await,
            // The server ended without a signal; its own branch wins.
            Err(_) => std::future::pending().await,
        }
    };
    let result = tokio::select! {
        result = server.into_future() => result,
        () = grace_over => {
            tracing::warn!(
                grace_secs = SHUTDOWN_GRACE.as_secs(),
                "requests still open after the grace period; stopping anyway"
            );
            Ok(())
        }
    };
    if let Err(e) = result {
        tracing::error!(error = %e, "server error");
        std::process::exit(1);
    }
    tracing::info!("parlour stopped");
}

/// How long open requests get to finish once a stop signal arrives. A
/// player mid-stream never finishes on its own, so without a bound the
/// server would sit out Docker's whole stop timeout (10 s unless
/// `stop_grace_period` says otherwise) and then be killed. This stays
/// well under it.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

/// Resolves on Ctrl-C (SIGINT) or SIGTERM. `docker stop` sends SIGTERM.
/// Before T18 only Ctrl-C counted, so as PID 1 in its container the
/// server ignored SIGTERM, and every stop ended in Docker's SIGKILL.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %e, "could not listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut sigterm) => {
                sigterm.recv().await;
            }
            Err(e) => {
                tracing::error!(error = %e, "could not listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => tracing::info!("Ctrl-C received; shutting down"),
        () = terminate => tracing::info!("SIGTERM received; shutting down"),
    }
}

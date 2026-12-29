//! T1 (D67): what can encode here, tested at start and when an admin
//! asks.
//!
//! [`spawn`] runs `parlour_transcode::probe::probe` once the server
//! starts. It asks FFmpeg (`PARLOUR_FFMPEG`, or `ffmpeg` from the
//! `PATH`) for its version and encoders, then runs each backend's real
//! 1-second test encode. The last result is kept in memory: every start
//! tests again, which is also when a new image brings a new FFmpeg, or a
//! new driver is mounted. Server → Streaming shows it, and an admin can
//! test again from there.
//!
//! - `GET /api/v1/admin/transcoding` — the last result, and whether a
//!   test is running.
//! - `POST /api/v1/admin/transcoding/probe` — test now and answer with
//!   the result.
//!
//! Video sessions use the first backend whose test passed: NVENC, then
//! Quick Sync, then VA-API, then software (T26).
//!
//! T27 (D78): a backend that failed [`STRIKES`] sessions in a row, each
//! of which the next backend then converted, counts as failed until the
//! next test. A session it makes clears its count.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Serialize;

use parlour_playback::Encoder;
use parlour_transcode::budget::{self, Budget};
use parlour_transcode::probe::{ProbeReport, Status, Timeouts};
use parlour_transcode::BackendKind;

use crate::auth::AdminUser;
use crate::http::AppState;

/// T27: how many sessions in a row a backend fails before it counts
/// as failed until the next test.
pub const STRIKES: u32 = 3;

/// NVENC's encoder sessions: `PARLOUR_NVENC_SESSIONS`, else the
/// GeForce's 12.
pub fn card_budget() -> Budget {
    let sessions = std::env::var("PARLOUR_NVENC_SESSIONS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(budget::NVENC_SESSIONS);
    Budget::Sessions(sessions)
}

/// The last test's result, and one test at a time.
pub struct TranscodeState {
    probing: tokio::sync::Mutex<()>,
    last: Mutex<Option<ProbeView>>,
    /// T27: each backend's sessions failed in a row since the last test.
    strikes: Mutex<HashMap<BackendKind, u32>>,
}

impl TranscodeState {
    pub fn new() -> Self {
        Self {
            probing: tokio::sync::Mutex::new(()),
            last: Mutex::new(None),
            strikes: Mutex::new(HashMap::new()),
        }
    }

    /// The last test's result; `None` until one has finished.
    pub fn last(&self) -> Option<ProbeView> {
        self.last.lock().unwrap().clone()
    }

    /// Whether the last test's software encode passed. False until a
    /// test has finished.
    pub fn software_works(&self) -> bool {
        self.works(BackendKind::Software)
    }

    /// Whether the last test's encode through `kind` passed, and it
    /// hasn't failed [`STRIKES`] sessions in a row since (T27).
    pub fn works(&self, kind: BackendKind) -> bool {
        self.last
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|v| v.report.works(kind))
            && self
                .strikes
                .lock()
                .unwrap()
                .get(&kind)
                .copied()
                .unwrap_or(0)
                < STRIKES
    }

    /// D91, D191: whether `kind` makes HEVC too, as the last test found.
    pub fn hevc(&self, kind: BackendKind) -> bool {
        self.last
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|v| v.report.hevc(kind))
    }

    /// What `kind` makes for one viewer (T26). A card that can makes HEVC
    /// for a device whose `chip` plays it (D191).
    pub fn encoder(&self, kind: BackendKind, chip: bool) -> Encoder {
        match kind {
            BackendKind::Nvenc if chip && self.hevc(kind) => parlour_playback::NVENC_HEVC,
            BackendKind::Nvenc => parlour_playback::NVENC,
            BackendKind::QuickSync => parlour_playback::QSV,
            BackendKind::Vaapi => parlour_playback::VAAPI,
            _ => parlour_playback::SOFTWARE,
        }
    }

    /// T27: a session `kind` failed was converted by the next backend.
    pub fn strike(&self, kind: BackendKind) {
        let mut strikes = self.strikes.lock().unwrap();
        let n = strikes.entry(kind).or_insert(0);
        *n += 1;
        if *n == STRIKES {
            tracing::warn!(
                backend = kind.name(),
                "failed {STRIKES} sessions in a row; not used until the next test"
            );
        }
    }

    /// T27: `kind` made a session's first segment.
    pub fn made(&self, kind: BackendKind) {
        self.strikes.lock().unwrap().remove(&kind);
    }

    /// T11 (D81): what `kind` can convert at once: NVENC's
    /// [`card_budget`]; the others' measured pixels a second. `None`
    /// when not measured: no limit but T3's run slots.
    pub fn budget(&self, kind: BackendKind) -> Option<Budget> {
        if kind == BackendKind::Nvenc {
            return Some(card_budget());
        }
        self.last
            .lock()
            .unwrap()
            .as_ref()?
            .report
            .backends
            .iter()
            .find(|b| b.kind == kind)?
            .pixels_per_sec
            .map(Budget::Pixels)
    }

    /// Tests: set `kind`'s measured speed, as a timed encode would.
    pub fn fake_rate(&self, kind: BackendKind, pixels_per_sec: Option<u64>) {
        if let Some(view) = self.last.lock().unwrap().as_mut() {
            if let Some(b) = view.report.backends.iter_mut().find(|b| b.kind == kind) {
                b.pixels_per_sec = pixels_per_sec;
            }
        }
    }

    /// Tests: count `kind`'s test encode as passed, as on a host with
    /// its card.
    pub fn fake_works(&self, kind: BackendKind) {
        if let Some(view) = self.last.lock().unwrap().as_mut() {
            let backends = &mut view.report.backends;
            match backends.iter_mut().find(|b| b.kind == kind) {
                Some(b) => b.status = Status::Works,
                None => tracing::warn!(backend = kind.name(), "no test to fake"),
            }
        }
    }

    /// Tests: set how `kind`'s HEVC test went.
    pub fn fake_hevc(&self, kind: BackendKind, works: bool) {
        if let Some(view) = self.last.lock().unwrap().as_mut() {
            let backends = &mut view.report.backends;
            if let Some(b) = backends.iter_mut().find(|b| b.kind == kind) {
                b.hevc = works;
            }
        }
    }

    /// T4 (D88): the first tone mapper whose test passed, if any.
    pub fn tonemapper(&self, backend: BackendKind) -> Option<parlour_transcode::Mapper> {
        let last = self.last.lock().unwrap();
        let report = &last.as_ref()?.report;
        if matches!(backend, BackendKind::Vaapi | BackendKind::QuickSync) {
            drop(last);
            return self.cpu_tonemapper();
        }
        report.tonemapper()
    }

    /// zscale, if its test passed: the mapper for a graph with no device
    /// of its own beside it (VA-API, QSV, and T28's thumbnails).
    pub fn cpu_tonemapper(&self) -> Option<parlour_transcode::Mapper> {
        let last = self.last.lock().unwrap();
        last.as_ref()?
            .report
            .tonemappers
            .iter()
            .find(|t| t.mapper == parlour_transcode::Mapper::Zscale && t.status == Status::Works)
            .map(|t| t.mapper)
    }

    /// Tests: only `mappers` count as passed, as on a host where only
    /// they work.
    pub fn fake_tonemappers(&self, mappers: &[parlour_transcode::Mapper]) {
        if let Some(view) = self.last.lock().unwrap().as_mut() {
            for t in &mut view.report.tonemappers {
                t.status = if mappers.contains(&t.mapper) {
                    Status::Works
                } else {
                    Status::Failed
                };
            }
        }
    }

    /// The backend a video transcode uses (T26): the first in the
    /// runtime preference whose test passed: NVENC, QSV, VA-API, software.
    pub fn preferred(&self) -> Option<BackendKind> {
        parlour_transcode::backends()
            .iter()
            .map(|b| b.kind())
            .find(|k| self.works(*k))
    }

    fn probing(&self) -> bool {
        self.probing.try_lock().is_err()
    }

    /// Test `command` now, and keep the result. Tests run one at a
    /// time: a call that waited for another test gets that test's
    /// result if it started after the call, and runs its own otherwise.
    pub async fn probe(&self, command: &str, reason: &'static str) -> ProbeView {
        let asked = Utc::now();
        let _one = self.probing.lock().await;
        if let Some(fresh) = self.last().filter(|v| v.at >= asked) {
            return fresh;
        }
        let at = Utc::now();
        let report = parlour_transcode::probe::probe(
            command,
            &parlour_transcode::backends(),
            Timeouts::default(),
        )
        .await;
        log(&report, reason);
        let view = ProbeView { at, reason, report };
        *self.last.lock().unwrap() = Some(view.clone());
        self.strikes.lock().unwrap().clear();
        view
    }
}

impl Default for TranscodeState {
    fn default() -> Self {
        Self::new()
    }
}

/// One test's result.
#[derive(Debug, Clone, Serialize)]
pub struct ProbeView {
    /// When the test started.
    pub at: DateTime<Utc>,
    /// What started it: `start` or `admin`.
    pub reason: &'static str,
    #[serde(flatten)]
    pub report: ProbeReport,
}

/// The FFmpeg command, as for remuxing: `PARLOUR_FFMPEG`, or `ffmpeg`
/// from the `PATH`.
fn ffmpeg_command() -> String {
    std::env::var("PARLOUR_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string())
}

/// Test once the server starts.
pub fn spawn(app: AppState) {
    tokio::spawn(async move {
        probe_now(&app, "start").await;
    });
}

/// Test FFmpeg now, and keep the result ([`TranscodeState::probe`]).
pub async fn probe_now(app: &AppState, reason: &'static str) -> ProbeView {
    app.transcoding.probe(&ffmpeg_command(), reason).await
}

fn log(report: &ProbeReport, reason: &'static str) {
    let ffmpeg = &report.ffmpeg;
    let version = ffmpeg.version.as_deref().unwrap_or("unknown");
    if let Some(error) = &ffmpeg.error {
        tracing::warn!(command = %ffmpeg.command, %error, reason, "FFmpeg did not answer in full");
    }
    for backend in &report.backends {
        let name = backend.kind.name();
        match backend.status {
            Status::Works => tracing::info!(
                backend = name,
                ms = backend.elapsed_ms,
                ffmpeg = version,
                reason,
                "test encode passed"
            ),
            Status::Failed | Status::Missing => tracing::warn!(
                backend = name,
                status = ?backend.status,
                error = backend.error.as_deref().unwrap_or(""),
                ffmpeg = version,
                reason,
                "test encode did not pass; this backend won't be used"
            ),
        }
    }
    for t in &report.tonemappers {
        match t.status {
            Status::Works => {
                tracing::info!(mapper = t.mapper.name(), reason, "tone map test passed")
            }
            _ => tracing::info!(
                mapper = t.mapper.name(),
                error = t.error.as_deref().unwrap_or(""),
                reason,
                "tone map test did not pass; this tone mapper won't be used"
            ),
        }
    }
    if !ffmpeg.hw_encoders.is_empty() {
        tracing::info!(
            encoders = %ffmpeg.hw_encoders.join(", "),
            "FFmpeg lists hardware encoders; Parlour tests them from Stage C"
        );
    }
}

/// `GET /api/v1/admin/transcoding` and the probe's answer.
#[derive(Debug, Serialize)]
pub struct TranscodingView {
    /// A test is running now.
    pub probing: bool,
    /// The last test's result; `null` until one has finished.
    pub last: Option<ProbeView>,
}

async fn get_transcoding(State(app): State<AppState>, _admin: AdminUser) -> Json<TranscodingView> {
    Json(TranscodingView {
        probing: app.transcoding.probing(),
        last: app.transcoding.last(),
    })
}

/// `POST /api/v1/admin/transcoding/probe`: test now.
async fn probe_again(State(app): State<AppState>, _admin: AdminUser) -> Json<TranscodingView> {
    let view = probe_now(&app, "admin").await;
    Json(TranscodingView {
        probing: app.transcoding.probing(),
        last: Some(view),
    })
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/transcoding", get(get_transcoding))
        .route("/api/v1/admin/transcoding/probe", post(probe_again))
}

#[cfg(test)]
mod tests {
    use super::*;
    use parlour_transcode::probe::{BackendReport, FfmpegReport};

    fn view(status: Status) -> ProbeView {
        ProbeView {
            at: Utc::now(),
            reason: "start",
            report: ProbeReport {
                ffmpeg: FfmpegReport {
                    command: "ffmpeg".into(),
                    version: Some("7.1.6-0+deb13u1".into()),
                    error: None,
                    hw_encoders: vec!["h264_nvenc".into()],
                    hwaccels: vec!["cuda".into()],
                },
                backends: vec![BackendReport {
                    kind: BackendKind::Software,
                    status,
                    encoders: vec!["libx264".into(), "aac".into()],
                    elapsed_ms: (status == Status::Works).then_some(310),
                    error: None,
                    device: None,
                    pixels_per_sec: None,
                    hevc: false,
                }],
                tonemappers: Vec::new(),
            },
        }
    }

    #[test]
    fn software_works_only_after_a_passing_test() {
        let state = TranscodeState::new();
        assert!(!state.software_works());
        *state.last.lock().unwrap() = Some(view(Status::Failed));
        assert!(!state.software_works());
        *state.last.lock().unwrap() = Some(view(Status::Works));
        assert!(state.software_works());
        assert_eq!(state.preferred(), Some(BackendKind::Software));
    }

    /// T26: the card first when its test passed, the CPU otherwise.
    #[test]
    fn nvenc_is_preferred_when_its_test_passed() {
        let state = TranscodeState::new();
        assert_eq!(state.preferred(), None);
        let mut v = view(Status::Works);
        let mut card = v.report.backends[0].clone();
        card.kind = BackendKind::Nvenc;
        card.status = Status::Failed;
        v.report.backends.insert(0, card);
        *state.last.lock().unwrap() = Some(v.clone());
        assert_eq!(state.preferred(), Some(BackendKind::Software));
        v.report.backends[0].status = Status::Works;
        *state.last.lock().unwrap() = Some(v);
        assert_eq!(state.preferred(), Some(BackendKind::Nvenc));
    }

    /// T11: NVENC's budget is its sessions; the CPU's, its measured
    /// speed, once there is one.
    #[test]
    fn each_backend_has_its_budget() {
        let state = TranscodeState::new();
        assert_eq!(state.budget(BackendKind::Software), None);
        *state.last.lock().unwrap() = Some(view(Status::Works));
        assert_eq!(state.budget(BackendKind::Software), None);
        state.fake_rate(BackendKind::Software, Some(50_000_000));
        assert_eq!(
            state.budget(BackendKind::Software),
            Some(Budget::Pixels(50_000_000))
        );
        assert_eq!(
            state.budget(BackendKind::Nvenc),
            Some(Budget::Sessions(budget::NVENC_SESSIONS))
        );
    }

    /// T27: three sessions failed in a row put the card aside until the
    /// next test; one it makes in between starts the count again.
    #[tokio::test]
    async fn a_backend_failing_three_sessions_in_a_row_is_put_aside() {
        let state = TranscodeState::new();
        let mut v = view(Status::Works);
        let mut card = v.report.backends[0].clone();
        card.kind = BackendKind::Nvenc;
        v.report.backends.insert(0, card);
        *state.last.lock().unwrap() = Some(v);
        state.strike(BackendKind::Nvenc);
        state.strike(BackendKind::Nvenc);
        state.made(BackendKind::Nvenc);
        state.strike(BackendKind::Nvenc);
        state.strike(BackendKind::Nvenc);
        assert_eq!(state.preferred(), Some(BackendKind::Nvenc));
        state.strike(BackendKind::Nvenc);
        assert_eq!(state.preferred(), Some(BackendKind::Software));
        assert!(state.software_works());
        // The next test starts every count again.
        state
            .probe("/nonexistent/parlour-t27/ffmpeg", "admin")
            .await;
        assert!(state.strikes.lock().unwrap().is_empty());
    }

    #[test]
    fn the_view_puts_the_report_beside_when_and_why() {
        let json = serde_json::to_value(TranscodingView {
            probing: false,
            last: Some(view(Status::Works)),
        })
        .unwrap();
        let last = &json["last"];
        assert_eq!(last["reason"], "start");
        assert!(last["at"].is_string());
        assert_eq!(last["ffmpeg"]["version"], "7.1.6-0+deb13u1");
        assert_eq!(last["backends"][0]["kind"], "software");
        assert_eq!(last["backends"][0]["status"], "works");
        assert_eq!(last["backends"][0]["elapsed_ms"], 310);
    }

    /// Two calls that wait for the same test share its result; a call
    /// after it runs a test of its own.
    #[tokio::test]
    async fn calls_waiting_together_share_one_test() {
        let state = TranscodeState::new();
        let gone = "/nonexistent/parlour-t1/ffmpeg";
        let held = state.probing.lock().await;
        let (a, b, ()) = tokio::join!(
            state.probe(gone, "start"),
            state.probe(gone, "admin"),
            async move {
                tokio::task::yield_now().await;
                drop(held);
            }
        );
        assert_eq!(a.at, b.at, "one test for both");
        assert_eq!((a.reason, b.reason), ("start", "start"));
        assert_eq!(a.report.backends[0].status, Status::Failed);
        assert!(!state.software_works());
        let c = state.probe(gone, "admin").await;
        assert!(c.at > a.at, "a later call tests again");
        assert_eq!(state.last().unwrap().reason, "admin");
    }

    #[tokio::test]
    async fn probing_shows_while_a_test_holds_the_lock() {
        let state = TranscodeState::new();
        assert!(!state.probing());
        let held = state.probing.lock().await;
        assert!(state.probing());
        drop(held);
        assert!(!state.probing());
    }
}

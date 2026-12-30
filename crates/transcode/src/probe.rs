//! The test of what encodes here (T1).
//!
//! FFmpeg is asked what it is (`-version`), which encoders it was
//! built with (`-encoders`) and which hardware decoding methods it
//! knows (`-hwaccels`). Then each backend runs its test encode, unless
//! the build lacks an encoder it needs. Only a test encode that
//! finishes without an error counts.

use std::process::Output;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::ffmpeg::{self, Encoder};
use crate::{BackendKind, HwBackend, Mapper};

/// How long each step may take before FFmpeg is stopped.
#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    /// `-version`, `-encoders` and `-hwaccels`, which answer at once.
    pub info: Duration,
    /// One backend's test encode. A CPU needs a few seconds at most;
    /// the limit is for a driver that hangs.
    pub test: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            info: Duration::from_secs(10),
            test: Duration::from_secs(30),
        }
    }
}

/// What the test found.
#[derive(Debug, Clone, Serialize)]
pub struct ProbeReport {
    pub ffmpeg: FfmpegReport,
    pub backends: Vec<BackendReport>,
    /// T4 (D88): each tone mapper's test, in the order tried.
    pub tonemappers: Vec<ToneMapReport>,
}

/// One tone mapper's test (T4).
#[derive(Debug, Clone, Serialize)]
pub struct ToneMapReport {
    pub mapper: Mapper,
    /// `works` or `failed`: its filter is in Debian's FFmpeg, so a
    /// missing one fails its test like a missing device.
    pub status: Status,
    pub error: Option<String>,
}

impl ProbeReport {
    /// The first tone mapper whose test passed (T4).
    pub fn tonemapper(&self) -> Option<Mapper> {
        self.tonemappers
            .iter()
            .find(|t| t.status == Status::Works)
            .map(|t| t.mapper)
    }

    /// Whether `kind`'s test encode passed.
    pub fn works(&self, kind: BackendKind) -> bool {
        self.backends
            .iter()
            .any(|b| b.kind == kind && b.status == Status::Works)
    }

    /// Whether `kind`'s HEVC test passed too.
    pub fn hevc(&self, kind: BackendKind) -> bool {
        self.backends.iter().any(|b| b.kind == kind && b.hevc)
    }
}

/// What FFmpeg says about itself.
#[derive(Debug, Clone, Serialize)]
pub struct FfmpegReport {
    /// The command run: `PARLOUR_FFMPEG`, or `ffmpeg` from the `PATH`.
    pub command: String,
    /// From `-version`: `7.1.6-0+deb13u1` in the image.
    pub version: Option<String>,
    /// The first thing FFmpeg couldn't answer, if any.
    pub error: Option<String>,
    /// The build's hardware video encoders, such as `h264_nvenc`.
    /// Listed by FFmpeg, not tested: hardware is tested from Stage C.
    pub hw_encoders: Vec<String>,
    /// The hardware decoding methods `-hwaccels` lists.
    pub hwaccels: Vec<String>,
}

/// One backend's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Its test encode finished without an error.
    Works,
    /// Its test encode failed, or FFmpeg didn't run.
    Failed,
    /// This FFmpeg build lacks an encoder it needs, so it wasn't tried.
    Missing,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackendReport {
    pub kind: BackendKind,
    pub status: Status,
    /// The encoders it needs, which its test encode used.
    pub encoders: Vec<String>,
    /// How long a passing test encode took, start to finish.
    pub elapsed_ms: Option<u64>,
    /// Why it failed or is missing.
    pub error: Option<String>,
    /// The card it ran on and its driver (`NVIDIA GeForce RTX 3060,
    /// driver 550.120`), when the backend has a card and its tool
    /// answered (T26); `None` for software.
    pub device: Option<String>,
    /// T11: the pixels a second its timed encode converted, after its
    /// test passed; `None` for NVENC, whose budget is its sessions, and
    /// when the timed encode didn't finish.
    pub pixels_per_sec: Option<u64>,
    /// Whether it makes HEVC as well, for a device whose chip plays that
    /// (D91, D191): a test of its own, after the first one passed.
    pub hevc: bool,
}

/// `nvidia-smi --query-gpu=name,driver_version --format=csv,noheader`'s
/// answer, one line per card, as "<name>, driver <version>"; several
/// cards joined with "; ". `None` when it names none.
pub fn parse_nvidia_smi(stdout: &str) -> Option<String> {
    let cards: Vec<String> = stdout
        .lines()
        .filter_map(|l| {
            let (name, driver) = l.trim().rsplit_once(',')?;
            let (name, driver) = (name.trim(), driver.trim());
            (!name.is_empty() && !driver.is_empty()).then(|| format!("{name}, driver {driver}"))
        })
        .collect();
    (!cards.is_empty()).then(|| cards.join("; "))
}

/// `vainfo --display drm --device <node>`'s driver line (T26, D79), and
/// the node: `Intel iHD driver for Intel(R) Gen Graphics - 24.1.0
/// (/dev/dri/renderD128)`. `None` when it names no driver.
pub fn parse_vainfo(stdout: &str, node: &str) -> Option<String> {
    let driver = stdout
        .lines()
        .find_map(|l| l.split_once("Driver version:"))?
        .1
        .trim();
    // iHD ends its line with an empty build note: `24.1.0 ()`.
    let driver = driver.strip_suffix("()").unwrap_or(driver).trim();
    (!driver.is_empty()).then(|| format!("{driver} ({node})"))
}

/// The card and driver for `kind`, asked of the vendor's tool, within
/// `limit`. `None` for a backend without a card, or when the tool
/// doesn't answer.
async fn device(kind: BackendKind, limit: Duration) -> Option<String> {
    let node = crate::vaapi_device();
    let (tool, args): (&str, Vec<&str>) = match kind {
        BackendKind::Nvenc => (
            "nvidia-smi",
            vec!["--query-gpu=name,driver_version", "--format=csv,noheader"],
        ),
        // Quick Sync runs on the same GPU, through VA-API.
        BackendKind::Vaapi | BackendKind::QuickSync => {
            ("vainfo", vec!["--display", "drm", "--device", &node])
        }
        _ => return None,
    };
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    match ffmpeg::run(tool, &args, limit).await {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            match kind {
                BackendKind::Vaapi | BackendKind::QuickSync => parse_vainfo(&stdout, &node),
                _ => parse_nvidia_smi(&stdout),
            }
        }
        _ => None,
    }
}

/// Ask FFmpeg at `command` what it is and can do, then run each
/// backend's test encode, one at a time.
pub async fn probe(
    command: &str,
    backends: &[Box<dyn HwBackend>],
    limits: Timeouts,
) -> ProbeReport {
    let mut report = FfmpegReport {
        command: command.to_string(),
        version: None,
        error: None,
        hw_encoders: Vec::new(),
        hwaccels: Vec::new(),
    };

    // An FFmpeg that can't say its version can't encode either: every
    // backend fails with the same reason, and nothing more is run.
    let version = info(command, "-version", limits).await;
    match version {
        Ok(stdout) => report.version = ffmpeg::parse_version(&stdout),
        Err(reason) => {
            let backends = backends
                .iter()
                .map(|b| row(b.as_ref(), Status::Failed, None, Some(reason.clone())))
                .collect();
            report.error = Some(reason);
            return ProbeReport {
                ffmpeg: report,
                backends,
                tonemappers: Vec::new(),
            };
        }
    }

    // Without a readable list, nothing is called missing: the test
    // encodes still run, and decide.
    let listed: Option<Vec<Encoder>> = match info(command, "-encoders", limits).await {
        Ok(stdout) => {
            let encoders = ffmpeg::parse_encoders(&stdout);
            if encoders.is_empty() {
                report.error = Some(format!("{command} -encoders listed no encoders"));
                None
            } else {
                report.hw_encoders = ffmpeg::hardware_encoders(&encoders);
                Some(encoders)
            }
        }
        Err(reason) => {
            report.error = Some(reason);
            None
        }
    };

    match info(command, "-hwaccels", limits).await {
        Ok(stdout) => report.hwaccels = ffmpeg::parse_hwaccels(&stdout),
        Err(reason) => {
            report.error.get_or_insert(reason);
        }
    }

    let mut results = Vec::with_capacity(backends.len());
    for backend in backends {
        let backend = backend.as_ref();
        let missing: Vec<&str> = match &listed {
            Some(listed) => backend
                .encoders()
                .iter()
                .copied()
                .filter(|needed| !listed.iter().any(|e| e.name == *needed))
                .collect(),
            None => Vec::new(),
        };
        let result = if missing.is_empty() {
            let mut result = test_encode(command, backend, limits.test).await;
            result.device = device(backend.kind(), limits.info).await;
            if result.status == Status::Works && backend.kind() != BackendKind::Nvenc {
                result.pixels_per_sec = timed_encode(command, backend, limits.test).await;
            }
            if let Some(args) = backend.hevc_test_args() {
                result.hevc = result.status == Status::Works
                    && ffmpeg::run(command, &args, limits.test)
                        .await
                        .is_ok_and(|out| out.status.success());
            }
            result
        } else {
            let reason = format!("This FFmpeg build has no {} encoder", missing.join(" or "));
            row(backend, Status::Missing, None, Some(reason))
        };
        results.push(result);
    }
    let mut tonemappers = Vec::new();
    for mapper in Mapper::ALL {
        let (status, error) = match ffmpeg::run(command, &mapper.test_args(), limits.test).await {
            Ok(out) if out.status.success() => (Status::Works, None),
            Ok(out) => (
                Status::Failed,
                Some(format!("The test failed: {}", failure(&out))),
            ),
            Err(e) => (Status::Failed, Some(format!("The test {e}"))),
        };
        tonemappers.push(ToneMapReport {
            mapper,
            status,
            error,
        });
    }
    ProbeReport {
        ffmpeg: report,
        backends: results,
        tonemappers,
    }
}

/// `command -hide_banner <flag>`'s standard output, or why there was
/// none, as a sentence that names the command.
async fn info(command: &str, flag: &str, limits: Timeouts) -> Result<String, String> {
    let args = vec!["-hide_banner".to_string(), flag.to_string()];
    match ffmpeg::run(command, &args, limits.info).await {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        Ok(out) => Err(format!("{command} {flag} failed: {}", failure(&out))),
        // Not started at all: the command, not the flag, is the problem.
        Err(e @ ffmpeg::RunError::Spawn(_)) => Err(format!("{command} {e}")),
        Err(e) => Err(format!("{command} {flag} {e}")),
    }
}

async fn test_encode(command: &str, backend: &dyn HwBackend, limit: Duration) -> BackendReport {
    let started = Instant::now();
    let (status, elapsed, error) = match ffmpeg::run(command, &backend.test_args(), limit).await {
        Ok(out) if out.status.success() => {
            let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            (Status::Works, Some(ms), None)
        }
        Ok(out) => {
            let reason = format!("The test encode failed: {}", failure(&out));
            (Status::Failed, None, Some(reason))
        }
        Err(e) => (Status::Failed, None, Some(format!("The test encode {e}"))),
    };
    row(backend, status, elapsed, error)
}

/// T11: how fast `backend` converts, from [`budget::TIMED_SECS`] of the
/// test picture, encoded within `limit`.
async fn timed_encode(command: &str, backend: &dyn HwBackend, limit: Duration) -> Option<u64> {
    let secs = crate::budget::TIMED_SECS;
    let started = Instant::now();
    match ffmpeg::run(command, &backend.timed_args(secs), limit).await {
        Ok(out) if out.status.success() => {
            let (w, h) = backend.test_size();
            crate::budget::pixel_rate(w, h, crate::TEST_FPS, secs, started.elapsed())
        }
        _ => None,
    }
}

fn row(
    backend: &dyn HwBackend,
    status: Status,
    elapsed_ms: Option<u64>,
    error: Option<String>,
) -> BackendReport {
    BackendReport {
        kind: backend.kind(),
        status,
        encoders: backend.encoders().iter().map(|e| e.to_string()).collect(),
        elapsed_ms,
        error,
        device: None,
        pixels_per_sec: None,
        hevc: false,
    }
}

/// FFmpeg's own words on stderr, from the first, or how it ended when
/// it said nothing.
fn failure(out: &Output) -> String {
    let said = ffmpeg::stderr_head(&out.stderr);
    if said.is_empty() {
        format!("it ended with {}", out.status)
    } else {
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Software;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    /// The fake FFmpegs, written once before any test runs one. A
    /// script still open for writing in one test while another test
    /// starts a process can't be run ("Text file busy").
    fn fakes() -> &'static PathBuf {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            use std::os::unix::fs::PermissionsExt;
            let dir = std::env::temp_dir().join(format!("parlour-t1-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            for (name, encoders, encode) in [
                ("good", FULL_LIST, "exit 0"),
                (
                    "no-x264",
                    NO_X264_LIST,
                    "echo 'Device creation failed: -5.' >&2; exit 1",
                ),
                (
                    "broken",
                    FULL_LIST,
                    "echo '[libx264 @ 0x55d0] Error setting profile high.' >&2\n\
                     echo '[vost#0:0/libx264 @ 0x55d1] Error while opening encoder' >&2\n\
                     echo 'Conversion failed!' >&2\nexit 1",
                ),
                ("silent", FULL_LIST, "exit 3"),
                ("slow", FULL_LIST, "exec sleep 10"),
                (
                    "half",
                    FULL_LIST,
                    "case \"$*\" in *hevc_nvenc*|*libx264*) exit 1 ;; esac",
                ),
                ("no-list", "echo 'Unrecognized option' >&2; exit 1", "exit 0"),
                ("empty-list", "echo 'Encoders:'", "exit 0"),
            ] {
                let script = format!(
                    "#!/bin/sh\ncase \"$2\" in\n\
                     -version) echo 'ffmpeg version 7.1.6-0+deb13u1 Copyright (c) 2000-2026 the FFmpeg developers' ;;\n\
                     -encoders) {encoders} ;;\n\
                     -hwaccels) printf 'Hardware acceleration methods:\\ncuda\\nvaapi\\n\\n' ;;\n\
                     *) {encode} ;;\nesac\n"
                );
                let path = dir.join(name);
                std::fs::write(&path, script).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            dir
        })
    }

    const FULL_LIST: &str = "printf 'Encoders:\\n V..... = Video\\n ------\\n\
                              V....D libx264  libx264 H.264\\n\
                              V....D h264_nvenc  NVIDIA NVENC H.264 encoder (codec h264)\\n\
                              A....D aac  AAC (Advanced Audio Coding)\\n'";
    const NO_X264_LIST: &str = "printf 'Encoders:\\n ------\\n\
                                 V....D h264_vaapi  H.264/AVC (VAAPI) (codec h264)\\n\
                                 A....D aac  AAC (Advanced Audio Coding)\\n'";

    async fn run_fake(name: &str, limits: Timeouts) -> ProbeReport {
        let command = fakes().join(name);
        probe(command.to_str().unwrap(), &crate::backends(), limits).await
    }

    fn quick() -> Timeouts {
        Timeouts {
            info: Duration::from_secs(5),
            test: Duration::from_secs(5),
        }
    }

    #[tokio::test]
    async fn a_build_that_encodes_works() {
        let report = run_fake("good", quick()).await;
        assert_eq!(report.ffmpeg.version.as_deref(), Some("7.1.6-0+deb13u1"));
        assert_eq!(report.ffmpeg.error, None);
        assert_eq!(report.ffmpeg.hw_encoders, ["h264_nvenc"]);
        assert_eq!(report.ffmpeg.hwaccels, ["cuda", "vaapi"]);
        // The fake encodes whatever it is asked to, the card too.
        assert_eq!(report.backends[0].kind, BackendKind::Nvenc);
        assert_eq!(report.backends[0].status, Status::Works);
        let software = &report.backends[3];
        assert_eq!(software.kind, BackendKind::Software);
        assert_eq!(software.status, Status::Works);
        assert_eq!(software.device, None);
        assert_eq!(software.encoders, ["libx264", "aac"]);
        assert!(software.elapsed_ms.is_some());
        // T4: both tone mappers were tried, libplacebo first.
        let mappers: Vec<_> = report
            .tonemappers
            .iter()
            .map(|t| (t.mapper, t.status))
            .collect();
        assert_eq!(
            mappers,
            [
                (Mapper::Placebo, Status::Works),
                (Mapper::Zscale, Status::Works)
            ]
        );
        // D91, D191: HEVC has a test of its own, where there is any.
        let hevc: Vec<_> = report
            .backends
            .iter()
            .map(|b| (b.kind, report.hevc(b.kind)))
            .collect();
        assert_eq!(
            hevc,
            [
                (BackendKind::Nvenc, true),
                (BackendKind::QuickSync, false),
                (BackendKind::Vaapi, false),
                (BackendKind::Software, true)
            ]
        );
        // T11: timed after it passed; NVENC's budget is its sessions.
        assert!(software.pixels_per_sec.is_some_and(|p| p > 0));
        assert_eq!(report.backends[0].pixels_per_sec, None);
        assert_eq!(software.error, None);
        assert!(report.works(BackendKind::Software));
        assert!(report.works(BackendKind::Nvenc));
        assert!(!report.works(BackendKind::Vaapi));
    }

    /// D191: a card without HEVC goes on in H.264, and a backend whose
    /// first test failed makes neither.
    #[tokio::test]
    async fn hevc_counts_when_both_tests_passed() {
        let report = run_fake("half", quick()).await;
        let (card, cpu) = (BackendKind::Nvenc, BackendKind::Software);
        assert_eq!((report.works(card), report.hevc(card)), (true, false));
        assert_eq!((report.works(cpu), report.hevc(cpu)), (false, false));
    }

    #[tokio::test]
    async fn a_build_without_the_encoder_is_missing_and_not_tried() {
        let report = run_fake("no-x264", quick()).await;
        assert_eq!(report.backends[0].status, Status::Missing);
        assert_eq!(
            report.backends[0].error.as_deref(),
            Some("This FFmpeg build has no h264_nvenc encoder")
        );
        let software = &report.backends[3];
        assert_eq!(software.status, Status::Missing);
        assert_eq!(
            software.error.as_deref(),
            Some("This FFmpeg build has no libx264 encoder")
        );
        assert_eq!(report.ffmpeg.hw_encoders, ["h264_vaapi"]);
        assert!(!report.works(BackendKind::Software));
        // T26: no h264_qsv either.
        assert_eq!(report.backends[1].kind, BackendKind::QuickSync);
        assert_eq!(report.backends[1].status, Status::Missing);
        // The build has VA-API's encoder, so its test ran.
        assert_eq!(report.backends[2].kind, BackendKind::Vaapi);
        assert_eq!(report.backends[2].status, Status::Failed);
        assert_eq!(
            report.backends[2].error.as_deref(),
            Some("The test encode failed: Device creation failed: -5.")
        );
    }

    #[tokio::test]
    async fn a_failed_encode_keeps_ffmpegs_reason() {
        let report = run_fake("broken", quick()).await;
        let software = &report.backends[3];
        assert_eq!(software.status, Status::Failed);
        assert_eq!(
            software.error.as_deref(),
            Some(
                "The test encode failed: [libx264 @ 0x55d0] Error setting profile high. / \
                 [vost#0:0/libx264 @ 0x55d1] Error while opening encoder / Conversion failed!"
            )
        );
        assert_eq!(software.elapsed_ms, None);

        // Nothing on stderr: how it ended is the reason.
        let report = run_fake("silent", quick()).await;
        assert_eq!(
            report.backends[3].error.as_deref(),
            Some("The test encode failed: it ended with exit status: 3")
        );
    }

    #[tokio::test]
    async fn a_hung_encode_is_stopped() {
        let started = Instant::now();
        let report = run_fake(
            "slow",
            Timeouts {
                info: Duration::from_secs(5),
                test: Duration::from_millis(300),
            },
        )
        .await;
        assert!(started.elapsed() < Duration::from_secs(5), "not stopped");
        let software = &report.backends[3];
        assert_eq!(software.status, Status::Failed);
        assert_eq!(
            software.error.as_deref(),
            Some("The test encode took more than 300 ms and was stopped")
        );
    }

    #[tokio::test]
    async fn no_ffmpeg_fails_every_backend_with_the_reason() {
        let command = fakes().join("not-there");
        let command = command.to_str().unwrap();
        let report = probe(command, &crate::backends(), quick()).await;
        let reason = report.ffmpeg.error.clone().expect("an error");
        assert!(
            reason.starts_with(&format!("{command} could not be started: ")),
            "{reason}"
        );
        assert_eq!(report.ffmpeg.version, None);
        assert!(report.ffmpeg.hw_encoders.is_empty());
        assert_eq!(report.backends.len(), 4);
        for b in &report.backends {
            assert_eq!(b.status, Status::Failed);
            assert_eq!(b.error.as_deref(), Some(reason.as_str()));
        }
    }

    #[tokio::test]
    async fn without_a_list_the_test_encode_still_decides() {
        let report = run_fake("no-list", quick()).await;
        let error = report.ffmpeg.error.clone().expect("an error");
        assert!(
            error.ends_with("no-list -encoders failed: Unrecognized option"),
            "{error}"
        );
        assert_eq!(report.backends[0].status, Status::Works);
        // The later steps still ran.
        assert_eq!(report.ffmpeg.hwaccels, ["cuda", "vaapi"]);

        let report = run_fake("empty-list", quick()).await;
        let error = report.ffmpeg.error.clone().expect("an error");
        assert!(
            error.ends_with("empty-list -encoders listed no encoders"),
            "{error}"
        );
        assert_eq!(report.backends[0].status, Status::Works);
    }

    /// T26: `vainfo`'s driver line, for Intel's and AMD's drivers.
    #[test]
    fn vainfo_names_the_driver_and_the_node() {
        let intel = "Trying display: drm\n\
            vainfo: VA-API version: 1.22 (libva 2.22.0)\n\
            vainfo: Driver version: Intel iHD driver for Intel(R) Gen Graphics - 25.2.3 ()\n\
            vainfo: Supported profile and entrypoints\n";
        assert_eq!(
            parse_vainfo(intel, "/dev/dri/renderD128").as_deref(),
            Some("Intel iHD driver for Intel(R) Gen Graphics - 25.2.3 (/dev/dri/renderD128)")
        );
        let amd = "vainfo: Driver version: Mesa Gallium driver 25.0.7-2 for AMD Radeon RX 6600 \
            (radeonsi, navi23, LLVM 19.1.7, DRM 3.61, 6.12.33)\n";
        assert_eq!(
            parse_vainfo(amd, "/dev/dri/renderD129").as_deref(),
            Some(
                "Mesa Gallium driver 25.0.7-2 for AMD Radeon RX 6600 \
                 (radeonsi, navi23, LLVM 19.1.7, DRM 3.61, 6.12.33) (/dev/dri/renderD129)"
            )
        );
        assert_eq!(parse_vainfo("vainfo: Driver version: \n", "/d"), None);
        assert_eq!(
            parse_vainfo("error: can't connect to X server!\n", "/d"),
            None
        );
    }

    /// T1's hardware part: `nvidia-smi`'s answer, as captured.
    #[test]
    fn nvidia_smi_names_each_card_and_its_driver() {
        assert_eq!(
            parse_nvidia_smi("NVIDIA GeForce RTX 3060, 550.120\n").as_deref(),
            Some("NVIDIA GeForce RTX 3060, driver 550.120")
        );
        assert_eq!(
            parse_nvidia_smi("NVIDIA GeForce GTX 1660 SUPER, 535.183.01\nTesla T4, 535.183.01\n")
                .as_deref(),
            Some("NVIDIA GeForce GTX 1660 SUPER, driver 535.183.01; Tesla T4, driver 535.183.01")
        );
        assert_eq!(parse_nvidia_smi(""), None);
        assert_eq!(
            parse_nvidia_smi("No devices were found\n"),
            None,
            "not a card line"
        );
    }

    #[test]
    fn the_report_is_written_for_the_admin_page() {
        let report = ProbeReport {
            ffmpeg: FfmpegReport {
                command: "ffmpeg".into(),
                version: Some("7.1.6-0+deb13u1".into()),
                error: None,
                hw_encoders: vec!["h264_nvenc".into()],
                hwaccels: vec!["cuda".into()],
            },
            backends: vec![row(
                &Software,
                Status::Missing,
                None,
                Some("This FFmpeg build has no libx264 encoder".into()),
            )],
            tonemappers: vec![ToneMapReport {
                mapper: Mapper::Zscale,
                status: Status::Works,
                error: None,
            }],
        };
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["ffmpeg"]["version"], "7.1.6-0+deb13u1");
        assert_eq!(json["backends"][0]["kind"], "software");
        assert_eq!(json["backends"][0]["status"], "missing");
        assert_eq!(json["backends"][0]["encoders"][0], "libx264");
        assert!(json["backends"][0]["elapsed_ms"].is_null());
        assert_eq!(json["tonemappers"][0]["mapper"], "zscale");
        assert_eq!(report.tonemapper(), Some(Mapper::Zscale));
    }
}

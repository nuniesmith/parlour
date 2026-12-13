//! Parlour transcoding.
//!
//! FFmpeg and ffprobe run as **subprocesses**. Parlour does not build a
//! transcoding engine and does not bind libav*.
//!
//! Every backend implements [`HwBackend`]. A backend works only when a
//! real 1-second test encode through it succeeds ([`probe::probe`], T1):
//! an encoder in FFmpeg's list, or a driver on the machine, does not
//! count on its own. The server tests at every start and when an admin
//! asks, and keeps the last result in memory (D67).
//!
//! Stage B has the software backend. The hardware ones come in Stage C
//! (T26), NVENC first, then VA-API, then Quick Sync (D48); each
//! implements the same trait and passes the same test.

pub mod ffmpeg;
pub mod probe;

use serde::{Serialize, Serializer};

/// A hardware (or software) encoding backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    Nvenc,
    QuickSync,
    Vaapi,
    Amf,
    VideoToolbox,
    Software,
}

impl BackendKind {
    /// Stable short name used in logs, settings, and the UI.
    pub fn name(&self) -> &'static str {
        match self {
            BackendKind::Nvenc => "nvenc",
            BackendKind::QuickSync => "qsv",
            BackendKind::Vaapi => "vaapi",
            BackendKind::Amf => "amf",
            BackendKind::VideoToolbox => "videotoolbox",
            BackendKind::Software => "software",
        }
    }
}

/// Written as its [`name`](BackendKind::name).
impl Serialize for BackendKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// A way to encode: the CPU, or a GPU's encoder.
///
/// T3 adds the arguments for a real transcode plan; T26 adds the
/// hardware backends.
pub trait HwBackend: Send + Sync {
    fn kind(&self) -> BackendKind;
    /// The FFmpeg encoders it needs. A build without one of them
    /// can't use this backend, and isn't asked to try.
    fn encoders(&self) -> &'static [&'static str];
    /// The test encode's arguments: one second of a generated 1080p
    /// picture and tone, encoded as a stream would be and thrown away.
    /// Arguments only, never a shell string.
    fn test_args(&self) -> Vec<String>;
}

/// Software encoding on the CPU: H.264 through libx264, and AAC
/// through FFmpeg's own encoder. Every build Parlour supports has both.
#[derive(Debug, Clone, Copy, Default)]
pub struct Software;

impl HwBackend for Software {
    fn kind(&self) -> BackendKind {
        BackendKind::Software
    }

    fn encoders(&self) -> &'static [&'static str] {
        &["libx264", "aac"]
    }

    /// 24 frames of `testsrc2` at 1920×1080 and a 440 Hz tone, encoded
    /// as T3 will: H.264 High in 8-bit 4:2:0, a 2 s GOP with no scene
    /// cuts (T3's rule), and the stereo AAC playback already makes.
    fn test_args(&self) -> Vec<String> {
        [
            "-hide_banner",
            "-nostdin",
            "-nostats",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1920x1080:rate=24:duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-profile:v",
            "high",
            "-pix_fmt",
            "yuv420p",
            "-g",
            "48",
            "-keyint_min",
            "48",
            "-sc_threshold",
            "0",
            "-c:a",
            "aac",
            "-ac",
            "2",
            "-ar",
            "48000",
            "-b:a",
            "192k",
            "-f",
            "null",
            "-",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }
}

/// The backends this build knows, in the order they are tried.
pub fn backends() -> Vec<Box<dyn HwBackend>> {
    vec![Box::new(Software)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_names_are_stable() {
        assert_eq!(BackendKind::Nvenc.name(), "nvenc");
        assert_eq!(BackendKind::QuickSync.name(), "qsv");
        assert_eq!(BackendKind::Vaapi.name(), "vaapi");
        assert_eq!(BackendKind::Software.name(), "software");
    }

    #[test]
    fn a_kind_is_written_as_its_name() {
        let json = serde_json::to_string(&[BackendKind::Software, BackendKind::QuickSync]).unwrap();
        assert_eq!(json, r#"["software","qsv"]"#);
    }

    #[test]
    fn the_software_test_uses_the_encoders_it_names() {
        let args = Software.test_args();
        for encoder in Software.encoders() {
            assert!(args.iter().any(|a| a == encoder), "{encoder} not used");
        }
        // A real encode of one second, thrown away.
        assert!(args.iter().any(|a| a.contains("duration=1")));
        assert_eq!(args[args.len() - 3..], ["-f", "null", "-"]);
    }

    #[test]
    fn this_build_has_the_software_backend() {
        let kinds: Vec<BackendKind> = backends().iter().map(|b| b.kind()).collect();
        assert_eq!(kinds, [BackendKind::Software]);
    }
}

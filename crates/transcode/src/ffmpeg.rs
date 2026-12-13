//! Running FFmpeg, and reading what it says about itself (T1).
//!
//! Every call is a subprocess with arguments, never a shell string,
//! and every call has a time limit: a broken driver can hang FFmpeg,
//! and the process is killed when its time is up.

use std::process::{Output, Stdio};
use std::time::Duration;

/// Why FFmpeg gave no answer.
#[derive(Debug)]
pub enum RunError {
    /// It couldn't be started: not installed, or not where
    /// `PARLOUR_FFMPEG` says.
    Spawn(std::io::Error),
    /// It ran past its time and was killed.
    Timeout(Duration),
}

/// Says what happened to the command, so callers put its name first:
/// "`ffmpeg` could not be started: No such file or directory".
impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Spawn(e) => write!(f, "could not be started: {e}"),
            RunError::Timeout(limit) => {
                write!(f, "took more than {} and was stopped", duration(*limit))
            }
        }
    }
}

/// `30 s`, or `300 ms` for a limit under a whole second.
fn duration(d: Duration) -> String {
    if d.subsec_millis() == 0 {
        format!("{} s", d.as_secs())
    } else {
        format!("{} ms", d.as_millis())
    }
}

/// Run `bin` with `args` and wait for it, for at most `limit`. Its
/// stdin is closed, and it is killed if the wait ends early.
pub async fn run(bin: &str, args: &[String], limit: Duration) -> Result<Output, RunError> {
    let child = tokio::process::Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(RunError::Spawn)?;
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(e)) => Err(RunError::Spawn(e)),
        Err(_) => Err(RunError::Timeout(limit)),
    }
}

/// The version from `ffmpeg -version`'s first line,
/// `ffmpeg version 7.1.6-0+deb13u1 Copyright (c) …`: here
/// `7.1.6-0+deb13u1`. A build from git says something like
/// `N-118000-g1234abcd` instead, which is kept as it is.
pub fn parse_version(stdout: &str) -> Option<String> {
    let first = stdout.lines().find(|l| !l.trim().is_empty())?;
    let rest = first.trim().strip_prefix("ffmpeg version ")?;
    let version = rest.split_whitespace().next()?;
    Some(version.to_string())
}

/// One encoder from `ffmpeg -encoders`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoder {
    pub name: String,
    /// `V` (video), `A` (audio) or `S` (subtitles).
    pub kind: char,
}

/// The encoders `ffmpeg -encoders` lists. Its legend ends with a line
/// of dashes; each line after it is the flags (`V....D`), the name and
/// a description.
pub fn parse_encoders(stdout: &str) -> Vec<Encoder> {
    let mut lines = stdout.lines();
    if !lines.any(|l| l.trim().starts_with("---")) {
        return Vec::new();
    }
    lines
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let flags = words.next()?;
            let name = words.next()?;
            let kind = flags.chars().next()?;
            let is_flags =
                flags.len() >= 6 && flags.chars().all(|c| c == '.' || c.is_ascii_uppercase());
            (is_flags && matches!(kind, 'V' | 'A' | 'S')).then(|| Encoder {
                name: name.to_string(),
                kind,
            })
        })
        .collect()
}

/// The methods `ffmpeg -hwaccels` lists, one per line after its
/// `Hardware acceleration methods:` heading.
pub fn parse_hwaccels(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .skip_while(|l| !l.starts_with("Hardware acceleration methods"))
        .skip(1)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// The video encoders of `encoders` that drive hardware: NVIDIA's
/// NVENC, Intel's Quick Sync, VA-API, AMD's AMF, Apple's VideoToolbox,
/// Vulkan, Windows' Media Foundation and V4L2's memory-to-memory
/// devices.
pub fn hardware_encoders(encoders: &[Encoder]) -> Vec<String> {
    const SUFFIXES: [&str; 8] = [
        "_nvenc",
        "_qsv",
        "_vaapi",
        "_amf",
        "_videotoolbox",
        "_vulkan",
        "_mf",
        "_v4l2m2m",
    ];
    encoders
        .iter()
        .filter(|e| e.kind == 'V' && SUFFIXES.iter().any(|s| e.name.ends_with(s)))
        .map(|e| e.name.clone())
        .collect()
}

/// The first few non-empty lines of FFmpeg's stderr, joined into one
/// line and cut to 300 characters. FFmpeg says the cause first and its
/// consequences after: given a profile libx264 doesn't have, it says
///
/// ```text
/// x264 [error]: invalid profile: nonsense
/// [libx264 @ 0x55c2bca09c00] Error setting profile nonsense.
/// [vost#0:0/libx264 @ 0x55c2bca09800] Error while opening encoder - maybe incorrect parameters …
/// Error while filtering: Invalid argument
/// [out#0/null @ 0x55c2bca08500] Nothing was written into output file, …
/// ```
pub fn stderr_head(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let head = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" / ");
    match head.char_indices().nth(300) {
        Some((cut, _)) => format!("{}…", &head[..cut]),
        None => head,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_from_a_release_and_from_git() {
        let debian =
            "ffmpeg version 7.1.6-0+deb13u1 Copyright (c) 2000-2026 the FFmpeg developers\n\
                      built with gcc 14 (Debian 14.2.0-19)\n";
        assert_eq!(parse_version(debian).as_deref(), Some("7.1.6-0+deb13u1"));
        let ubuntu =
            "ffmpeg version 6.1.1-3ubuntu5 Copyright (c) 2000-2023 the FFmpeg developers\n";
        assert_eq!(parse_version(ubuntu).as_deref(), Some("6.1.1-3ubuntu5"));
        let git = "\nffmpeg version N-118000-g1234abcd Copyright (c) 2000-2026\n";
        assert_eq!(parse_version(git).as_deref(), Some("N-118000-g1234abcd"));
        assert_eq!(parse_version("ffprobe version 7.1 Copyright"), None);
        assert_eq!(parse_version(""), None);
    }

    /// The start of FFmpeg 7.1's `-encoders`, and a few of its lines.
    const ENCODERS: &str = "Encoders:
 V..... = Video
 A..... = Audio
 S..... = Subtitle
 .F.... = Frame-level multithreading
 ..S... = Slice-level multithreading
 ...X.. = Codec is experimental
 ....B. = Supports draw_horiz_band
 .....D = Supports direct rendering method 1
 ------
 V....D a64multi             Multicolor charset for Commodore 64 (codec a64_multi)
 V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)
 V....D h264_nvenc           NVIDIA NVENC H.264 encoder (codec h264)
 V..... h264_qsv             H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (Intel Quick Sync Video acceleration) (codec h264)
 V....D h264_vaapi           H.264/AVC (VAAPI) (codec h264)
 V....D hevc_vulkan          H.265/HEVC (Vulkan) (codec hevc)
 V..... h264_v4l2m2m         V4L2 mem2mem H.264 encoder wrapper (codec h264)
 A....D aac                  AAC (Advanced Audio Coding)
 A....D libopus              libopus Opus (codec opus)
 S..... webvtt               WebVTT subtitle
";

    #[test]
    fn encoders_after_the_legend() {
        let all = parse_encoders(ENCODERS);
        let names: Vec<&str> = all.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "a64multi",
                "libx264",
                "h264_nvenc",
                "h264_qsv",
                "h264_vaapi",
                "hevc_vulkan",
                "h264_v4l2m2m",
                "aac",
                "libopus",
                "webvtt"
            ]
        );
        assert_eq!(all[1].kind, 'V');
        assert_eq!(all[7].kind, 'A');
        assert_eq!(all[9].kind, 'S');
        // The legend's own lines (" V..... = Video") are not encoders.
        assert!(!names.contains(&"="));
        // No legend, no list: whatever else came out isn't trusted.
        assert!(parse_encoders(" V....D libx264  libx264 H.264\n").is_empty());
    }

    #[test]
    fn hardware_encoders_by_their_suffix() {
        assert_eq!(
            hardware_encoders(&parse_encoders(ENCODERS)),
            [
                "h264_nvenc",
                "h264_qsv",
                "h264_vaapi",
                "hevc_vulkan",
                "h264_v4l2m2m"
            ]
        );
    }

    #[test]
    fn hwaccels_after_the_heading() {
        let out =
            "Hardware acceleration methods:\nvdpau\ncuda\nvaapi\nqsv\ndrm\nopencl\nvulkan\n\n";
        assert_eq!(
            parse_hwaccels(out),
            ["vdpau", "cuda", "vaapi", "qsv", "drm", "opencl", "vulkan"]
        );
        assert!(parse_hwaccels("Hardware acceleration methods:\n\n").is_empty());
        assert!(parse_hwaccels("").is_empty());
    }

    #[test]
    fn run_errors_read_after_the_command() {
        let gone = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert!(RunError::Spawn(gone)
            .to_string()
            .starts_with("could not be started: "));
        assert_eq!(
            RunError::Timeout(Duration::from_secs(30)).to_string(),
            "took more than 30 s and was stopped"
        );
        assert_eq!(
            RunError::Timeout(Duration::from_millis(300)).to_string(),
            "took more than 300 ms and was stopped"
        );
    }

    #[test]
    fn stderr_head_keeps_the_cause_and_cuts_long_lines() {
        // What FFmpeg 6.1 says to `-profile:v nonsense` with `-v error`.
        let err = b"x264 [error]: invalid profile: nonsense\n\
            [libx264 @ 0x55c2bca09c00] Error setting profile nonsense.\n\
            [vost#0:0/libx264 @ 0x55c2bca09800] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.\n\
            Error while filtering: Invalid argument\n\
            [out#0/null @ 0x55c2bca08500] Nothing was written into output file, because at least one of its streams received no packets.\n";
        assert_eq!(
            stderr_head(err),
            "x264 [error]: invalid profile: nonsense / \
             [libx264 @ 0x55c2bca09c00] Error setting profile nonsense. / \
             [vost#0:0/libx264 @ 0x55c2bca09800] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height."
        );
        assert_eq!(
            stderr_head(b"\n  Unknown encoder 'libx264'  \n\n"),
            "Unknown encoder 'libx264'"
        );
        assert_eq!(stderr_head(b""), "");
        let long = "é".repeat(400);
        let cut = stderr_head(long.as_bytes());
        assert_eq!(cut.chars().count(), 301);
        assert!(cut.ends_with('…'));
    }
}

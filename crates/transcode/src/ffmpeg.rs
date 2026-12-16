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
/// "ffmpeg could not be started: No such file or directory".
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

/// The arguments that make FFmpeg report its progress on stdout as
/// `key=value` blocks, and stop its stats line on stderr (T30). They
/// are global options, so they go first.
pub const PROGRESS_ARGS: [&str; 3] = ["-progress", "pipe:1", "-nostats"];

/// One block of FFmpeg's `-progress` report. A value FFmpeg gives as
/// `N/A`, or doesn't give, is `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// How far the output has got, in microseconds.
    pub out_time_us: Option<i64>,
    /// The bytes written so far.
    pub total_size: Option<u64>,
    /// How fast it goes against real time (`1.5x` is 1.5).
    pub speed: Option<f64>,
    /// `progress=end`: FFmpeg's last block.
    pub end: bool,
}

/// Reads `-progress` output line by line. FFmpeg ends each block with
/// `progress=continue`, or `progress=end` for the last.
#[derive(Debug, Default)]
pub struct ProgressReader {
    block: Progress,
}

impl ProgressReader {
    /// Take one line; a whole block once its `progress=` line arrives.
    pub fn line(&mut self, line: &str) -> Option<Progress> {
        let (key, value) = line.trim().split_once('=')?;
        let value = value.trim();
        match key {
            "out_time_us" => self.block.out_time_us = value.parse().ok(),
            "total_size" => self.block.total_size = value.parse().ok(),
            "speed" => self.block.speed = value.trim_end_matches('x').trim().parse().ok(),
            "progress" => {
                let mut block = std::mem::take(&mut self.block);
                block.end = value == "end";
                return Some(block);
            }
            _ => {}
        }
        None
    }
}

/// The stall rule (T30): FFmpeg is stalled once no block has moved
/// `out_time_us` or `total_size` past where they have been for the
/// limit. The clock starts when FFmpeg starts, so one that never
/// reports, such as one whose input never opens, stalls too.
#[derive(Debug)]
pub struct StallWatch {
    moved: tokio::time::Instant,
    time: Option<i64>,
    size: Option<u64>,
}

impl StallWatch {
    pub fn new(start: tokio::time::Instant) -> Self {
        Self {
            moved: start,
            time: None,
            size: None,
        }
    }

    /// Take a block that arrived at `at`. The last block counts as
    /// movement: FFmpeg is finishing.
    pub fn note(&mut self, p: &Progress, at: tokio::time::Instant) {
        let time = p
            .out_time_us
            .filter(|t| self.time.is_none_or(|was| *t > was));
        let size = p
            .total_size
            .filter(|s| self.size.is_none_or(|was| *s > was));
        if time.is_some() || size.is_some() || p.end {
            self.moved = at;
        }
        self.time = time.or(self.time);
        self.size = size.or(self.size);
    }

    /// When FFmpeg counts as stalled if nothing moves before then.
    pub fn deadline(&self, limit: Duration) -> tokio::time::Instant {
        self.moved + limit
    }

    pub fn stalled(&self, now: tokio::time::Instant, limit: Duration) -> bool {
        now >= self.deadline(limit)
    }
}

/// How a watched run ended.
#[derive(Debug)]
pub enum Watched {
    /// FFmpeg exited by itself.
    Exited(std::process::ExitStatus),
    /// No progress for the limit; FFmpeg was killed.
    Stalled(Duration),
}

/// What a watched run left: how it ended, and the last three
/// non-empty lines of stderr, joined as [`stderr_head`] joins them.
#[derive(Debug)]
pub struct WatchedRun {
    pub end: Watched,
    pub stderr_tail: String,
}

/// T30: run `bin` with `args` in `dir`, reading the progress it reports
/// on stdout (`args` start with [`PROGRESS_ARGS`]), and kill it once it
/// stalls for `stall` ([`StallWatch`]). Its stdin is closed, and it is
/// killed if the wait ends early, as [`run`] does.
pub async fn run_watched(
    bin: &str,
    args: &[String],
    dir: &std::path::Path,
    stall: Duration,
    mut progress: impl FnMut(&Progress),
) -> Result<WatchedRun, RunError> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    let mut child = tokio::process::Command::new(bin)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(RunError::Spawn)?;
    let mut stdout = BufReader::new(child.stdout.take().expect("piped")).lines();
    let tail = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
    let stderr = {
        let tail = tail.clone();
        let mut lines = BufReader::new(child.stderr.take().expect("piped")).lines();
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let mut tail = tail.lock().unwrap();
                if tail.len() == 3 {
                    tail.pop_front();
                }
                tail.push_back(line.chars().take(300).collect::<String>());
            }
        })
    };
    let mut reader = ProgressReader::default();
    let mut watch = StallWatch::new(tokio::time::Instant::now());
    let mut reading = true;
    let end = loop {
        tokio::select! {
            line = stdout.next_line(), if reading => match line {
                Ok(Some(line)) => {
                    if let Some(p) = reader.line(&line) {
                        watch.note(&p, tokio::time::Instant::now());
                        progress(&p);
                    }
                }
                _ => reading = false,
            },
            status = child.wait() => match status {
                Ok(status) => break Watched::Exited(status),
                Err(e) => return Err(RunError::Spawn(e)),
            },
            () = tokio::time::sleep_until(watch.deadline(stall)) => {
                // Not waited for: a read stuck on a dead mount may hold
                // the process a while yet, and the slot is freed now.
                // `kill_on_drop` stands behind this.
                let _ = child.start_kill();
                break Watched::Stalled(stall);
            }
        }
    };
    // Its last words, if they come soon. A stalled FFmpeg's child, if it
    // had one, may hold stderr open.
    let _ = tokio::time::timeout(Duration::from_secs(2), stderr).await;
    let stderr_tail = tail
        .lock()
        .unwrap()
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join(" / ");
    Ok(WatchedRun { end, stderr_tail })
}

/// `no progress for 120 s`, as a stalled run's failure begins.
pub fn stall_message(limit: Duration) -> String {
    format!("no progress for {}", duration(limit))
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

    /// Two blocks as FFmpeg 7.1 writes them for a remux to HLS: the
    /// first of a run slowed with `-re`, then a last one. The HLS muxer
    /// gives no size, and a fast copy's speed comes as `1.1e+03x`.
    const PROGRESS: &str = "frame=25\nfps=0.00\nstream_0_0_q=-1.0\nbitrate=N/A\n\
        total_size=N/A\nout_time_us=975034\nout_time_ms=975034\nout_time=00:00:00.975034\n\
        dup_frames=0\ndrop_frames=0\nspeed=1.95x\nprogress=continue\n\
        frame=350\nfps=0.00\nstream_0_0_q=-1.0\nbitrate=N/A\n\
        total_size=N/A\nout_time_us=14023000\nout_time_ms=14023000\nout_time=00:00:14.023000\n\
        dup_frames=0\ndrop_frames=0\nspeed=1.1e+03x\nprogress=end\n";

    fn blocks(reader: &mut ProgressReader, text: &str) -> Vec<Progress> {
        text.lines().filter_map(|l| reader.line(l)).collect()
    }

    #[test]
    fn progress_blocks_whole_and_cut_in_two() {
        let mut reader = ProgressReader::default();
        let all = blocks(&mut reader, PROGRESS);
        assert_eq!(
            all,
            [
                Progress {
                    out_time_us: Some(975_034),
                    total_size: None,
                    speed: Some(1.95),
                    end: false
                },
                Progress {
                    out_time_us: Some(14_023_000),
                    total_size: None,
                    speed: Some(1100.0),
                    end: true
                },
            ]
        );
        // The second block arrives in two reads: nothing until its end,
        // and nothing of the first block's values carried into it.
        let (first, second) = PROGRESS.split_at(PROGRESS.find("frame=350").unwrap());
        let mut reader = ProgressReader::default();
        assert_eq!(blocks(&mut reader, first).len(), 1);
        let (a, b) = second.split_at(second.find("speed=1.1e").unwrap());
        assert!(blocks(&mut reader, a).is_empty());
        assert_eq!(blocks(&mut reader, b), all[1..]);
        // At the start FFmpeg says N/A, and speed may be N/A too.
        let mut reader = ProgressReader::default();
        let start = blocks(
            &mut reader,
            "out_time_us=N/A\nspeed=N/A\nprogress=continue\n",
        );
        assert_eq!(start, [Progress::default()]);
        // A file output's size, as the MP4 muxer reports it.
        let sized = blocks(&mut reader, "total_size=1048576\nprogress=continue\n");
        assert_eq!(sized[0].total_size, Some(1_048_576));
    }

    #[test]
    fn the_stall_rule() {
        let limit = Duration::from_secs(120);
        let t0 = tokio::time::Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let block = |time: Option<i64>, size: Option<u64>| Progress {
            out_time_us: time,
            total_size: size,
            ..Progress::default()
        };
        // Never a block: stalled once the limit has passed since start.
        let watch = StallWatch::new(t0);
        assert!(!watch.stalled(at(119), limit));
        assert!(watch.stalled(at(120), limit));

        let mut watch = StallWatch::new(t0);
        watch.note(&block(Some(1_000), None), at(100));
        assert!(!watch.stalled(at(219), limit));
        // The same time again, or N/A, isn't movement…
        watch.note(&block(Some(1_000), None), at(150));
        watch.note(&block(None, None), at(160));
        assert!(watch.stalled(at(220), limit));
        // …and nor is a time that goes back.
        watch.note(&block(Some(500), None), at(200));
        assert!(watch.stalled(at(220), limit));
        // The size alone moving is: the muxer still writes.
        watch.note(&block(Some(1_000), Some(10)), at(210));
        assert!(!watch.stalled(at(329), limit));
        assert!(watch.stalled(at(330), limit));
        // The last block counts, though nothing in it moved.
        watch.note(
            &Progress {
                end: true,
                ..block(Some(1_000), Some(10))
            },
            at(300),
        );
        assert!(!watch.stalled(at(419), limit));
    }

    /// A stand-in FFmpeg, as `sh -c`: no file to write, run or leave.
    async fn watched(script: &str, stall: Duration) -> WatchedRun {
        let args = ["-c".to_string(), script.to_string()];
        run_watched("sh", &args, &std::env::temp_dir(), stall, |_| {})
            .await
            .expect("sh runs")
    }

    #[tokio::test]
    async fn a_run_that_stops_moving_is_killed_and_says_why() {
        let started = std::time::Instant::now();
        let run = watched(
            "echo 'Opening input' >&2; echo 'out_time_us=1000'; echo 'progress=continue'; \
             echo 'read stuck' >&2; exec sleep 30",
            Duration::from_millis(400),
        )
        .await;
        assert!(matches!(run.end, Watched::Stalled(_)), "{run:?}");
        assert!(started.elapsed() < Duration::from_secs(5), "{run:?}");
        assert_eq!(run.stderr_tail, "Opening input / read stuck");
    }

    #[tokio::test]
    async fn a_run_that_keeps_moving_is_left_to_finish() {
        // Each block lands well inside the limit; the whole run doesn't.
        let run = watched(
            "for t in 1 2 3 4 5 6; do echo \"out_time_us=$t\"; echo progress=continue; \
             sleep 0.15; done; echo progress=end; \
             for l in one two three four; do echo $l >&2; done; exit 2",
            Duration::from_millis(400),
        )
        .await;
        match run.end {
            Watched::Exited(status) => assert_eq!(status.code(), Some(2)),
            other => panic!("{other:?}"),
        }
        // The last three lines: FFmpeg's reason comes at the end.
        assert_eq!(run.stderr_tail, "two / three / four");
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

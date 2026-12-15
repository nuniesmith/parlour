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
pub mod hls;
pub mod probe;

use serde::{Serialize, Serializer};

/// A hardware (or software) encoding backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// A transcode's arguments (T3), after [`ffmpeg::PROGRESS_ARGS`]:
    /// one FFmpeg that decodes once and writes every rung, and the
    /// sound, as fMP4 HLS into the current folder. Arguments only.
    fn build_args(&self, job: &Job) -> Vec<String>;
}

/// One run of a transcode (T3): the file, what to make of it, the
/// segment the run starts at, and the run's number, which names its init
/// segments (T13: runs share a ladder's folder).
#[derive(Debug, Clone)]
pub struct Job<'a> {
    pub src: &'a str,
    pub out: &'a hls::Output,
    pub start_segment: u32,
    pub run: u64,
    /// What the scan recorded of the source's picture: a hardware
    /// backend decodes on the card only what the card can (T26).
    pub source: &'a SourceFacts,
}

/// The source picture as the scan recorded it (T29): its codec (as
/// ffprobe names it), bits per sample and rotation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceFacts {
    pub codec: Option<String>,
    pub bit_depth: Option<i32>,
    pub rotation: Option<i32>,
}

/// Whether NVDEC decodes `source` (T26), a pure choice from the scan's
/// facts. Otherwise the CPU decodes and the card encodes. Unknown is a
/// no: a run whose decoder fails fails the session, a CPU decode only
/// costs time.
/// - A rotated picture: FFmpeg turns it upright on the CPU, which can't
///   take frames held on the card.
/// - H.264 at 8 bits (NVDEC has no 10-bit H.264); HEVC and VP9 at 8 or
///   10; MPEG-2 and VC-1 at 8.
/// - AV1 only from the RTX 30 series on, which the card's name doesn't
///   reliably say: the CPU, until a test decode settles it.
pub fn card_decodes(source: &SourceFacts) -> bool {
    if source.rotation.is_some_and(|r| r.rem_euclid(360) != 0) {
        return false;
    }
    let Some(depth) = source.bit_depth else {
        return false;
    };
    match source.codec.as_deref() {
        Some("h264" | "mpeg2video" | "vc1") => depth == 8,
        Some("hevc" | "vp9") => depth == 8 || depth == 10,
        _ => false,
    }
}

/// How a run's picture is decoded, scaled and encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pipeline {
    /// All on the CPU: libx264.
    Cpu,
    /// NVENC, with NVDEC decoding when `card_decodes`; otherwise the
    /// CPU decodes and the frames are uploaded once, before the split.
    Nvenc { card_decodes: bool },
}

/// The version of [`Software::build_args`]'s recipe. T13's ladder key
/// includes it: bump it whenever the arguments change what is encoded,
/// so cached segments of the old recipe are never mixed with the new.
pub const RECIPE_VERSION: u32 = 1;

/// x264's settings for every rung, the test encode's included (R9:
/// the test runs what streams run): High, 8-bit 4:2:0, `veryfast`, and
/// capped quality (CRF 23 under each rung's `-maxrate`).
const X264: [&str; 10] = [
    "-c:v",
    "libx264",
    "-preset",
    "veryfast",
    "-profile:v",
    "high",
    "-pix_fmt",
    "yuv420p",
    "-crf",
    "23",
];

/// Keyframes every [`hls::KEYFRAME_SECS`] at fixed times, never at a
/// scene cut, each an IDR: so every rung, and every run, cuts at the
/// same instants.
fn keyframe_args() -> Vec<String> {
    vec![
        "-force_key_frames".into(),
        format!("expr:gte(t,n_forced*{})", hls::KEYFRAME_SECS),
        "-forced-idr".into(),
        "1".into(),
        "-sc_threshold".into(),
        "0".into(),
    ]
}

/// The ladder's sound (D68): AAC-LC, stereo.
fn sound_args(audio: &parlour_core::ladder::AudioSpec) -> Vec<String> {
    vec![
        "-c:a".into(),
        "aac".into(),
        "-ac".into(),
        audio.channels.to_string(),
        "-ar".into(),
        audio.sample_rate.to_string(),
        "-b:a".into(),
        format!("{}k", audio.kbps),
    ]
}

/// NVENC's settings for every rung, the test encode's included (R9):
/// High, the default speed (`p4`) tuned for quality, and capped
/// quality as for x264 (constant quality 23 under each rung's
/// `-maxrate`, §5 item 8). The frames arrive on the card as 8-bit NV12.
const NVENC: [&str; 14] = [
    "-c:v",
    "h264_nvenc",
    "-preset",
    "p4",
    "-tune",
    "hq",
    "-profile:v",
    "high",
    "-rc",
    "vbr",
    "-cq",
    "23",
    "-b:v",
    "0",
];

/// The test encodes' input: 24 frames of `testsrc2` at 1920×1080 and a
/// 440 Hz tone.
const TEST_INPUT: [&str; 17] = [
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
];

/// NVIDIA's encoder on the card (T26, D77): H.264 through `h264_nvenc`,
/// scaled with `scale_cuda`, decoded with NVDEC when [`card_decodes`].
/// The sound is encoded on the CPU as for software.
#[derive(Debug, Clone, Copy, Default)]
pub struct Nvenc;

impl HwBackend for Nvenc {
    fn kind(&self) -> BackendKind {
        BackendKind::Nvenc
    }

    fn encoders(&self) -> &'static [&'static str] {
        &["h264_nvenc", "aac"]
    }

    /// The software test's input, uploaded to the card, scaled there to
    /// 720p, and encoded with the same NVENC settings, keyframes and
    /// sound as [`Nvenc::build_args`] (R9). It tests the driver, the
    /// upload, `scale_cuda` and the encoder; not NVDEC, which a real
    /// run tries first.
    fn test_args(&self) -> Vec<String> {
        let mut args: Vec<String> = TEST_INPUT.iter().map(|s| s.to_string()).collect();
        args.extend([
            "-vf".into(),
            "format=nv12,hwupload_cuda,scale_cuda=1280:720:format=nv12".into(),
        ]);
        args.extend(NVENC.iter().map(|s| s.to_string()));
        args.extend(keyframe_args());
        args.extend(sound_args(&parlour_core::ladder::H264_V1.audio));
        args.extend(["-f", "null", "-"].map(String::from));
        args
    }

    /// As [`Software::build_args`], on the card: NVDEC decodes when it
    /// can (`-hwaccel cuda`, frames kept on the card); otherwise the CPU
    /// decodes and `hwupload_cuda` moves each frame to the card once,
    /// before the split. `scale_cuda` sizes each rung as 8-bit NV12.
    fn build_args(&self, job: &Job) -> Vec<String> {
        transcode_args(
            job,
            Pipeline::Nvenc {
                card_decodes: card_decodes(job.source),
            },
        )
    }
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
    /// as T3 does: the same x264 settings, keyframes and sound as
    /// [`Software::build_args`] (R9).
    fn test_args(&self) -> Vec<String> {
        let mut args: Vec<String> = TEST_INPUT.iter().map(|s| s.to_string()).collect();
        args.extend(X264.iter().map(|s| s.to_string()));
        args.extend(keyframe_args());
        args.extend(sound_args(&parlour_core::ladder::H264_V1.audio));
        args.extend(["-f", "null", "-"].map(String::from));
        args
    }

    /// - Seek the input to the start segment. Keep the init's offset
    ///   constant across runs; [`hls::align_fragment`] adds the seek.
    /// - The video is decoded once and `split` to the rungs. Each is
    ///   scaled to its size; a halved rung keeps every second frame
    ///   (`framestep`, D74). FFmpeg turns a rotated picture upright as
    ///   it decodes, so the sizes are the upright ones.
    /// - Each rung has its `-maxrate` (`-bufsize` twice it) and level.
    /// - fMP4 HLS, 6 s segments numbered from the start segment, written
    ///   under a temporary name and renamed once whole, one folder per
    ///   rendition (`540p/seg-00007.m4s`). Each run writes its own init
    ///   segments ([`hls::run_init_name`]), which the server publishes
    ///   as `init.mp4` once whole. FFmpeg's own playlists
    ///   (`ffmpeg.m3u8`) aren't served: the server writes its own
    ///   ([`hls`]).
    fn build_args(&self, job: &Job) -> Vec<String> {
        transcode_args(job, Pipeline::Cpu)
    }
}

fn transcode_args(job: &Job, pipe: Pipeline) -> Vec<String> {
    let out = job.out;
    let start_secs = job.start_segment * hls::SEGMENT_SECS;
    let mut args: Vec<String> = ["-hide_banner", "-v", "error"].map(String::from).to_vec();
    if start_secs > 0 {
        args.extend(["-ss".into(), start_secs.to_string()]);
    }
    if pipe == (Pipeline::Nvenc { card_decodes: true }) {
        // NVDEC, and the frames stay on the card.
        args.extend(["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"].map(String::from));
    }
    args.extend(["-i".into(), job.src.to_string()]);
    let n = out.rungs.len();
    // Decoded on the CPU for NVENC: to the card once, before the split.
    let head = match pipe {
        Pipeline::Nvenc {
            card_decodes: false,
        } => "[0:v:0]format=nv12,hwupload_cuda",
        _ => "[0:v:0]",
    };
    let mut graph = if n == 1 {
        if head.ends_with(']') {
            head.to_string()
        } else {
            format!("{head},")
        }
    } else {
        let outs: String = (0..n).map(|i| format!("[s{i}]")).collect();
        let sep = if head.ends_with(']') { "" } else { "," };
        format!("{head}{sep}split={n}{outs};")
    };
    for (i, r) in out.rungs.iter().enumerate() {
        if n > 1 {
            graph.push_str(&format!("[s{i}]"));
        }
        if r.halved {
            graph.push_str("framestep=2,");
        }
        let scale = match pipe {
            Pipeline::Cpu => format!("scale={}:{}", r.width, r.height),
            Pipeline::Nvenc { .. } => format!("scale_cuda={}:{}:format=nv12", r.width, r.height),
        };
        graph.push_str(&format!("{scale}[o{i}]"));
        if i + 1 < n {
            graph.push(';');
        }
    }
    args.extend(["-filter_complex".into(), graph]);
    for i in 0..n {
        args.extend(["-map".into(), format!("[o{i}]")]);
    }
    if let Some((_, stream)) = out.audio {
        args.extend(["-map".into(), format!("0:a:{stream}")]);
    }
    let encoder: &[&str] = match pipe {
        Pipeline::Cpu => &X264,
        Pipeline::Nvenc { .. } => &NVENC,
    };
    args.extend(encoder.iter().map(|s| s.to_string()));
    for (i, r) in out.rungs.iter().enumerate() {
        if let Some(fps) = r.fps {
            // Round up for fractional rates: never force an early cut.
            let gop = (fps * f64::from(hls::KEYFRAME_SECS)).ceil().to_string();
            args.extend([
                format!("-g:v:{i}"),
                gop.clone(),
                format!("-keyint_min:v:{i}"),
                gop,
            ]);
        }
        args.extend([
            format!("-maxrate:v:{i}"),
            format!("{}k", r.max_kbps),
            format!("-bufsize:v:{i}"),
            format!("{}k", r.max_kbps * 2),
            format!("-level:v:{i}"),
            r.level_name(),
        ]);
    }
    args.extend(keyframe_args());
    if let Some((audio, _)) = &out.audio {
        args.extend(sound_args(audio));
    }
    let group = if out.audio.is_some() {
        ",agroup:aud"
    } else {
        ""
    };
    let mut map: Vec<String> = out
        .rungs
        .iter()
        .enumerate()
        .map(|(i, r)| format!("v:{i}{group},name:{}", r.name))
        .collect();
    if out.audio.is_some() {
        map.push(format!("a:0{group},name:{}", hls::AUDIO_FOLDER));
    }
    args.extend([
        // B-frame decode times and AAC priming can be negative. Do
        // not shift the first displayed frame away from time zero.
        "-avoid_negative_ts".into(),
        "disabled".into(),
        "-f".into(),
        "hls".into(),
        "-hls_time".into(),
        hls::SEGMENT_SECS.to_string(),
        "-hls_segment_type".into(),
        "fmp4".into(),
        "-hls_playlist_type".into(),
        "vod".into(),
        "-hls_flags".into(),
        "temp_file+independent_segments".into(),
        "-start_number".into(),
        job.start_segment.to_string(),
        "-hls_fmp4_init_filename".into(),
        hls::run_init_pattern(out, job.run),
        "-hls_segment_filename".into(),
        "%v/seg-%05d.m4s".into(),
        "-var_stream_map".into(),
        map.join(" "),
        "%v/ffmpeg.m3u8".into(),
    ]);
    args
}

/// The backends this build knows, in the order they are tried.
/// NVENC first: the runtime preference (ARCHITECTURE §5) is the card,
/// then the CPU as the last resort.
pub fn backends() -> Vec<Box<dyn HwBackend>> {
    vec![Box::new(Nvenc), Box::new(Software)]
}

/// This build's backend of `kind`, if it has one.
pub fn backend(kind: BackendKind) -> Option<Box<dyn HwBackend>> {
    backends().into_iter().find(|b| b.kind() == kind)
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

    fn two_rungs(fps: f64) -> hls::Output {
        use parlour_core::ladder::{SourceVideo, H264_V1};
        let plan = H264_V1
            .plan(&SourceVideo {
                width: 1920,
                height: 1080,
                kbps: None,
            })
            .unwrap();
        let rungs = hls::rungs_out(&plan, Some(fps));
        hls::Output {
            rungs: vec![rungs[2].clone(), rungs[4].clone()],
            start: 0,
            audio: Some((H264_V1.audio, 1)),
            duration_ms: 60_000,
        }
    }

    /// T3: the whole command for two rungs from the start, with the
    /// second audio stream.
    #[test]
    fn a_two_rung_transcode_from_the_start() {
        let out = two_rungs(24.0);
        let job = Job {
            src: "/media/a b.mkv",
            out: &out,
            start_segment: 0,
            run: 3,
            source: &SourceFacts::default(),
        };
        let golden = "-hide_banner -v error -i /media/a b.mkv \
            -filter_complex [0:v:0]split=2[s0][s1];[s0]scale=960:540[o0];[s1]scale=1920:1080[o1] \
            -map [o0] -map [o1] -map 0:a:1 \
            -c:v libx264 -preset veryfast -profile:v high -pix_fmt yuv420p -crf 23 \
            -g:v:0 48 -keyint_min:v:0 48 -maxrate:v:0 2000k -bufsize:v:0 4000k -level:v:0 3.1 \
            -g:v:1 48 -keyint_min:v:1 48 -maxrate:v:1 8000k -bufsize:v:1 16000k -level:v:1 4.0 \
            -force_key_frames expr:gte(t,n_forced*2) -forced-idr 1 -sc_threshold 0 \
            -c:a aac -ac 2 -ar 48000 -b:a 128k \
            -avoid_negative_ts disabled -f hls -hls_time 6 -hls_segment_type fmp4 -hls_playlist_type vod \
            -hls_flags temp_file+independent_segments -start_number 0 \
            -hls_fmp4_init_filename init-r3_%v.mp4 -hls_segment_filename %v/seg-%05d.m4s \
            -var_stream_map";
        let args = Software.build_args(&job);
        // `/media/a b.mkv` is one argument: never a shell string.
        let want: Vec<String> = golden
            .replace("/media/a b.mkv", "SRC")
            .split_whitespace()
            .map(|a| {
                if a == "SRC" {
                    "/media/a b.mkv".to_string()
                } else {
                    a.to_string()
                }
            })
            .collect();
        assert_eq!(args[..want.len()], want[..]);
        assert_eq!(
            args[want.len()..],
            [
                "v:0,agroup:aud,name:540p v:1,agroup:aud,name:1080p a:0,agroup:aud,name:audio",
                "%v/ffmpeg.m3u8"
            ]
        );
    }

    /// T3: a run restarted at segment 7, of one halved rung and no sound.
    #[test]
    fn a_restart_part_way_seeks_and_offsets() {
        let mut out = two_rungs(60.0);
        out.rungs.remove(1);
        out.audio = None;
        let args = Software.build_args(&Job {
            src: "/m.mkv",
            out: &out,
            start_segment: 7,
            run: 9,
            source: &SourceFacts::default(),
        });
        let at = |flag: &str| args.iter().position(|a| a == flag).unwrap();
        let after = |flag: &str| args[at(flag) + 1].as_str();
        // Seek to 42 s; the player keeps the same init segment.
        assert_eq!(after("-ss"), "42");
        assert!(at("-ss") < at("-i"));
        assert_eq!(after("-avoid_negative_ts"), "disabled");
        // One rendition: FFmpeg leaves `%v` out of the init's name.
        assert_eq!(after("-hls_fmp4_init_filename"), "init-r9.mp4");
        assert_eq!(hls::run_init_name(&out, 9, "540p"), "init-r9.mp4");
        assert_eq!(
            hls::run_init_name(&two_rungs(24.0), 9, "540p"),
            "init-r9_540p.mp4"
        );
        assert_eq!(after("-start_number"), "7");
        assert_eq!(
            after("-filter_complex"),
            "[0:v:0]framestep=2,scale=960:540[o0]"
        );
        assert_eq!(after("-level:v:0"), "3.1");
        assert_eq!(after("-var_stream_map"), "v:0,name:540p");
        assert!(
            !args.iter().any(|a| a == "-c:a" || a.starts_with("0:a")),
            "{args:?}"
        );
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
    fn this_build_prefers_the_card_then_the_cpu() {
        let kinds: Vec<BackendKind> = backends().iter().map(|b| b.kind()).collect();
        assert_eq!(kinds, [BackendKind::Nvenc, BackendKind::Software]);
        assert_eq!(
            backend(BackendKind::Nvenc).unwrap().kind(),
            BackendKind::Nvenc
        );
        assert!(backend(BackendKind::Vaapi).is_none());
    }

    fn facts(codec: &str, depth: Option<i32>, rotation: Option<i32>) -> SourceFacts {
        SourceFacts {
            codec: Some(codec.into()),
            bit_depth: depth,
            rotation,
        }
    }

    /// T26: what NVDEC decodes, from the scan's facts alone.
    #[test]
    fn the_card_decodes_what_nvdec_can() {
        for (codec, depth, rotation, want) in [
            ("h264", Some(8), None, true),
            ("h264", Some(10), None, false),
            ("hevc", Some(10), None, true),
            ("hevc", Some(12), None, false),
            ("vp9", Some(10), Some(0), true),
            ("mpeg2video", Some(8), None, true),
            ("vc1", Some(8), None, true),
            ("av1", Some(8), None, false),
            ("mpeg4", Some(8), None, false),
            // Unknown depth: the CPU.
            ("h264", None, None, false),
            // Turned upright on the CPU, so decoded there.
            ("h264", Some(8), Some(90), false),
            ("hevc", Some(8), Some(-90), false),
            ("hevc", Some(8), Some(360), true),
        ] {
            assert_eq!(
                card_decodes(&facts(codec, depth, rotation)),
                want,
                "{codec} {depth:?} {rotation:?}"
            );
        }
        assert!(!card_decodes(&SourceFacts::default()));
    }

    /// T26: two rungs on the card, decoded there.
    #[test]
    fn nvenc_with_nvdec_keeps_frames_on_the_card() {
        let out = two_rungs(24.0);
        let args = Nvenc.build_args(&Job {
            src: "/m.mkv",
            out: &out,
            start_segment: 7,
            run: 2,
            source: &facts("hevc", Some(10), None),
        });
        let golden =
            "-hide_banner -v error -ss 42 -hwaccel cuda -hwaccel_output_format cuda -i /m.mkv \
            -filter_complex [0:v:0]split=2[s0][s1];[s0]scale_cuda=960:540:format=nv12[o0];\
            [s1]scale_cuda=1920:1080:format=nv12[o1] \
            -map [o0] -map [o1] -map 0:a:1 \
            -c:v h264_nvenc -preset p4 -tune hq -profile:v high -rc vbr -cq 23 -b:v 0 \
            -g:v:0 48 -keyint_min:v:0 48 -maxrate:v:0 2000k -bufsize:v:0 4000k -level:v:0 3.1 \
            -g:v:1 48 -keyint_min:v:1 48 -maxrate:v:1 8000k -bufsize:v:1 16000k -level:v:1 4.0 \
            -force_key_frames expr:gte(t,n_forced*2) -forced-idr 1 -sc_threshold 0 \
            -c:a aac -ac 2 -ar 48000 -b:a 128k \
            -avoid_negative_ts disabled -f hls";
        let want: Vec<&str> = golden.split_whitespace().collect();
        assert_eq!(args[..want.len()], want[..]);
        assert!(
            !args.iter().any(|a| a == "-pix_fmt" || a == "libx264"),
            "{args:?}"
        );
    }

    /// T26: decoded on the CPU, uploaded once before the split; one
    /// halved rung alone.
    #[test]
    fn nvenc_with_a_cpu_decode_uploads_once() {
        let out = two_rungs(24.0);
        let args = Nvenc.build_args(&Job {
            src: "/m.mkv",
            out: &out,
            start_segment: 0,
            run: 1,
            source: &facts("h264", Some(10), None),
        });
        let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].as_str();
        assert!(!args.iter().any(|a| a == "-hwaccel"));
        assert_eq!(
            after("-filter_complex"),
            "[0:v:0]format=nv12,hwupload_cuda,split=2[s0][s1];\
             [s0]scale_cuda=960:540:format=nv12[o0];[s1]scale_cuda=1920:1080:format=nv12[o1]"
        );
        let mut one = two_rungs(60.0);
        one.rungs.truncate(1);
        let args = Nvenc.build_args(&Job {
            src: "/m.mkv",
            out: &one,
            start_segment: 0,
            run: 1,
            source: &facts("h264", Some(8), Some(90)),
        });
        let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].as_str();
        assert_eq!(
            after("-filter_complex"),
            "[0:v:0]format=nv12,hwupload_cuda,framestep=2,scale_cuda=960:540:format=nv12[o0]"
        );
    }

    #[test]
    fn the_nvenc_test_runs_the_card_path() {
        let args = Nvenc.test_args();
        for encoder in Nvenc.encoders() {
            assert!(args.iter().any(|a| a == encoder), "{encoder} not used");
        }
        assert!(args.iter().any(|a| a.contains("hwupload_cuda,scale_cuda")));
        assert_eq!(args[args.len() - 3..], ["-f", "null", "-"]);
    }
}

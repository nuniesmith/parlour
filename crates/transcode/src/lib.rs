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

pub mod budget;
pub mod ffmpeg;
pub mod hls;
pub mod live;
pub mod probe;
pub mod trickplay;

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
    fn test_args(&self) -> Vec<String> {
        self.timed_args(1)
    }
    /// The same encode, `secs` long (T11): timed, it says how fast this
    /// backend converts ([`budget::pixel_rate`]).
    fn timed_args(&self, secs: u32) -> Vec<String>;
    /// A test encode to HEVC, when it can make that too for a device
    /// whose chip plays it (D91, D191).
    fn hevc_test_args(&self) -> Option<Vec<String>> {
        None
    }
    /// The picture its test writes, at [`TEST_FPS`]: what a timed
    /// encode's speed is counted in.
    fn test_size(&self) -> (u32, u32) {
        (1280, 720)
    }
    /// Where `job`'s picture is decoded, scaled and encoded.
    fn pipeline(&self, job: &Job) -> Pipeline<'_>;
    /// A transcode's arguments (T3), after [`ffmpeg::PROGRESS_ARGS`]:
    /// one FFmpeg that decodes once and writes every rung, and the
    /// sound, as fMP4 HLS into the current folder. Arguments only.
    fn build_args(&self, job: &Job) -> Vec<String> {
        let mut args = encode_args(job, self.pipeline(job));
        args.extend(hls_args(job));
        args
    }
    /// The same encode of `job`'s one rung, as one MP4 file named `name`
    /// in the current folder (D146). Its index stays at the end, as in
    /// every download's copy (D141).
    fn file_args(&self, job: &Job, name: &str) -> Vec<String> {
        let mut args = encode_args(job, self.pipeline(job));
        // A source's chapters would become a text track of their own.
        args.extend(["-map_chapters", "-1", "-y", "-f", "mp4", name].map(String::from));
        args
    }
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
    let Some(depth) = upright_depth(source) else {
        return false;
    };
    match source.codec.as_deref() {
        Some("h264" | "mpeg2video" | "vc1") => depth == 8,
        Some("hevc" | "vp9") => depth == 8 || depth == 10,
        _ => false,
    }
}

/// Whether the VA-API device decodes `source` (T26, D79), a pure choice
/// from the scan's facts, as [`card_decodes`] is for NVDEC. What every
/// Intel GPU from Kaby Lake and every AMD one VA-API drives decodes:
/// H.264 and MPEG-2 at 8 bits, HEVC and VP9 at 8 or 10. Not VC-1, which
/// newer Intel GPUs dropped, nor AV1, which older ones lack. A file the
/// GPU can't decode after all fails its run before the first segment,
/// and the session moves to the CPU (T27).
pub fn vaapi_decodes(source: &SourceFacts) -> bool {
    let Some(depth) = upright_depth(source) else {
        return false;
    };
    match source.codec.as_deref() {
        Some("h264" | "mpeg2video") => depth == 8,
        Some("hevc" | "vp9") => depth == 8 || depth == 10,
        _ => false,
    }
}

/// The source's bit depth, when it is known and the picture needs no
/// turning: FFmpeg turns a rotated picture upright on the CPU, which
/// can't take frames held on a card.
fn upright_depth(source: &SourceFacts) -> Option<i32> {
    if source.rotation.is_some_and(|r| r.rem_euclid(360) != 0) {
        return None;
    }
    source.bit_depth
}

/// The VA-API device (T26, D79): `PARLOUR_VAAPI_DEVICE`, or the first
/// GPU's render node.
pub fn vaapi_device() -> String {
    std::env::var("PARLOUR_VAAPI_DEVICE").unwrap_or_else(|_| "/dev/dri/renderD128".to_string())
}

/// How a run's picture is decoded, scaled and encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pipeline<'a> {
    /// All on the CPU: libx264.
    Cpu,
    /// NVENC, with NVDEC decoding when `card_decodes`; otherwise the
    /// CPU decodes and the frames are uploaded once, before the split.
    Nvenc { card_decodes: bool },
    /// VA-API on the render node `device`, decoding there when
    /// `card_decodes`; otherwise the CPU decodes and `hwupload` moves
    /// the frames, once, before the split.
    Vaapi { device: &'a str, card_decodes: bool },
    /// Quick Sync on the render node `device`: VA-API decodes when
    /// `card_decodes` and the frames are mapped to QSV; otherwise the
    /// CPU decodes and they are uploaded, once, before the split.
    Qsv { device: &'a str, card_decodes: bool },
}

/// The version of [`Software::build_args`]'s recipe. T13's ladder key
/// includes it: bump it whenever the arguments change what is encoded,
/// so cached segments of the old recipe are never mixed with the new.
pub const RECIPE_VERSION: u32 = 2;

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
///
/// `idr` names the encoder's option making each forced keyframe an
/// IDR: `-forced-idr` for x264 and NVENC, `-forced_idr` for QSV. VA-API
/// has none: every keyframe it is asked for is an IDR (`idr_interval`
/// 0).
fn keyframe_args(idr: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "-force_key_frames".into(),
        format!("expr:gte(t,n_forced*{})", hls::KEYFRAME_SECS),
    ];
    if let Some(idr) = idr {
        args.extend([idr.into(), "1".into()]);
    }
    args.extend(["-sc_threshold".into(), "0".into()]);
    args
}

/// The ladder's sound (D68): AAC-LC, stereo.
pub fn sound_args(audio: &parlour_core::ladder::AudioSpec) -> Vec<String> {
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

/// The same for HEVC (D191): Main, at the same constant quality, and
/// tagged `hvc1`, the only tag Apple's players take. The level is left to
/// the encoder: 4.1, which the playlist names, is enough up to 60 fps.
const NVENC_HEVC: [&str; 16] = [
    "-c:v",
    "hevc_nvenc",
    "-preset",
    "p4",
    "-tune",
    "hq",
    "-profile:v",
    "main",
    "-tag:v",
    "hvc1",
    "-rc",
    "vbr",
    "-cq",
    "23",
    "-b:v",
    "0",
];

/// VA-API's settings for every rung, the test encode's included (R9):
/// High, and variable bitrate under each rung's `-maxrate` (D79). The
/// average asked for is set per rung ([`vaapi_average`]). Explicit
/// rather than the driver's choice, which differs between Intel and AMD.
/// The frames arrive on the GPU as 8-bit NV12.
const VAAPI: [&str; 6] = [
    "-c:v",
    "h264_vaapi",
    "-profile:v",
    "high",
    "-rc_mode",
    "VBR",
];

/// The average bitrate VA-API aims at under a rung's cap: three
/// quarters of it.
fn vaapi_average(max_kbps: u32) -> u32 {
    max_kbps / 4 * 3
}

/// The arguments naming the VA-API device `va` at `device`, for the
/// filters (`hwupload`) and, with `-hwaccel_device va`, the decoder.
fn vaapi_device_args(device: &str) -> Vec<String> {
    vec![
        "-init_hw_device".into(),
        format!("vaapi=va:{device}"),
        "-filter_hw_device".into(),
        "va".into(),
    ]
}

/// Quick Sync's settings for every rung, the test encode's included
/// (R9): High, the default speed (`medium`), variable bitrate under each
/// rung's `-maxrate` at three quarters of it, as for VA-API (D80), and
/// no look-ahead, which delays every segment. The frames arrive on the
/// GPU as 8-bit NV12.
const QSV: [&str; 8] = [
    "-c:v",
    "h264_qsv",
    "-preset",
    "medium",
    "-profile:v",
    "high",
    "-look_ahead",
    "0",
];

/// The arguments naming the GPU at `device` for Quick Sync: a VA-API
/// device `va` (for the decoder) and the QSV device `qs` made from it
/// (for the upload, the scaler and the encoder). On Linux, oneVPL runs
/// over VA-API, so both are the one GPU.
fn qsv_device_args(device: &str) -> Vec<String> {
    vec![
        "-init_hw_device".into(),
        format!("vaapi=va:{device}"),
        "-init_hw_device".into(),
        "qsv=qs@va".into(),
        "-filter_hw_device".into(),
        "qs".into(),
    ]
}

/// The test encodes' input: 24 frames of `testsrc2` at 1920×1080 and a
/// 440 Hz tone.
fn test_input(secs: u32) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-nostats".into(),
        "-v".into(),
        "error".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("testsrc2=size=1920x1080:rate={TEST_FPS}:duration={secs}"),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        format!("sine=frequency=440:sample_rate=48000:duration={secs}"),
        "-map".into(),
        "0:v".into(),
        "-map".into(),
        "1:a".into(),
    ]
}

/// The test picture's frame rate.
pub const TEST_FPS: u32 = 24;

/// NVIDIA's encoder on the card (T26, D77): H.264 through `h264_nvenc`,
/// scaled with `scale_cuda`, decoded with NVDEC when [`card_decodes`].
/// The sound is encoded on the CPU as for software.
#[derive(Debug, Clone, Copy, Default)]
pub struct Nvenc;

impl Nvenc {
    /// The software test's input, uploaded to the card, scaled there to
    /// 720p, and encoded with `encoder`, keyframes and sound as
    /// [`Nvenc::build_args`] does (R9).
    fn trial(encoder: &[&str], secs: u32) -> Vec<String> {
        let mut args = test_input(secs);
        args.extend([
            "-vf".into(),
            "format=nv12,hwupload_cuda,scale_cuda=1280:720:format=nv12".into(),
        ]);
        args.extend(encoder.iter().map(|s| s.to_string()));
        args.extend(keyframe_args(Some("-forced-idr")));
        args.extend(sound_args(&parlour_core::ladder::H264_V1.audio));
        args.extend(["-f", "null", "-"].map(String::from));
        args
    }
}

impl HwBackend for Nvenc {
    fn kind(&self) -> BackendKind {
        BackendKind::Nvenc
    }

    fn encoders(&self) -> &'static [&'static str] {
        &["h264_nvenc", "aac"]
    }

    /// It tests the driver, the upload, `scale_cuda` and the encoder; not
    /// NVDEC, which a real run tries first.
    fn timed_args(&self, secs: u32) -> Vec<String> {
        Self::trial(&NVENC, secs)
    }

    fn hevc_test_args(&self) -> Option<Vec<String>> {
        Some(Self::trial(&NVENC_HEVC, 1))
    }

    /// As [`Software::build_args`], on the card: NVDEC decodes when it
    /// can (`-hwaccel cuda`, frames kept on the card); otherwise the CPU
    /// decodes and `hwupload_cuda` moves each frame to the card once,
    /// before the split. `scale_cuda` sizes each rung as 8-bit NV12.
    fn pipeline(&self, job: &Job) -> Pipeline<'_> {
        Pipeline::Nvenc {
            card_decodes: card_decodes(job.source)
                && job.out.burn.is_none()
                && job.out.tonemap.is_none(),
        }
    }
}

/// VA-API on an Intel or AMD GPU (T26, D79): H.264 through
/// `h264_vaapi`, scaled with `scale_vaapi`, decoded on the GPU when
/// [`vaapi_decodes`]. The sound is encoded on the CPU as for software.
#[derive(Debug, Clone, Default)]
pub struct Vaapi {
    /// The render node, such as `/dev/dri/renderD128` ([`vaapi_device`]).
    pub device: String,
}

impl HwBackend for Vaapi {
    fn kind(&self) -> BackendKind {
        BackendKind::Vaapi
    }

    fn encoders(&self) -> &'static [&'static str] {
        &["h264_vaapi", "aac"]
    }

    /// The software test's input, uploaded to the GPU, scaled there to
    /// 720p, and encoded with the same VA-API settings, keyframes and
    /// sound as [`Vaapi::build_args`] (R9). It tests the device, the
    /// driver, the upload, `scale_vaapi` and the encoder; not the GPU's
    /// decoder, which a real run tries first.
    fn timed_args(&self, secs: u32) -> Vec<String> {
        let mut args = vaapi_device_args(&self.device);
        args.extend(test_input(secs));
        args.extend([
            "-vf".into(),
            "format=nv12,hwupload,scale_vaapi=1280:720:format=nv12".into(),
        ]);
        args.extend(VAAPI.iter().map(|s| s.to_string()));
        args.extend([
            "-b:v".into(),
            format!("{}k", vaapi_average(4000)),
            "-maxrate".into(),
            "4000k".into(),
            "-bufsize".into(),
            "8000k".into(),
        ]);
        args.extend(keyframe_args(None));
        args.extend(sound_args(&parlour_core::ladder::H264_V1.audio));
        args.extend(["-f", "null", "-"].map(String::from));
        args
    }

    /// As [`Software::build_args`], on the GPU: it decodes when it can
    /// (`-hwaccel vaapi`, frames kept there); otherwise the CPU decodes
    /// and `hwupload` moves each frame to the GPU once, before the split.
    /// `scale_vaapi` sizes each rung as 8-bit NV12.
    fn pipeline(&self, job: &Job) -> Pipeline<'_> {
        Pipeline::Vaapi {
            device: &self.device,
            card_decodes: vaapi_decodes(job.source)
                && job.out.burn.is_none()
                && job.out.tonemap.is_none(),
        }
    }
}

/// Intel Quick Sync through oneVPL (T26, D80): H.264 through
/// `h264_qsv`, scaled with `scale_qsv`. The GPU decodes through VA-API
/// when [`vaapi_decodes`], and the frames are mapped to QSV. The sound
/// is encoded on the CPU as for software. oneVPL needs Tiger Lake or
/// newer: an older Intel GPU fails the test, and VA-API is used.
#[derive(Debug, Clone, Default)]
pub struct Qsv {
    /// The render node, as for VA-API ([`vaapi_device`]).
    pub device: String,
}

impl HwBackend for Qsv {
    fn kind(&self) -> BackendKind {
        BackendKind::QuickSync
    }

    fn encoders(&self) -> &'static [&'static str] {
        &["h264_qsv", "aac"]
    }

    /// The software test's input, uploaded to the GPU, scaled there to
    /// 720p, and encoded with the same QSV settings, keyframes and sound
    /// as [`Qsv::build_args`] (R9). Not the decoder, which a real run
    /// tries first.
    fn timed_args(&self, secs: u32) -> Vec<String> {
        let mut args = qsv_device_args(&self.device);
        args.extend(test_input(secs));
        args.extend([
            "-vf".into(),
            format!("{QSV_UPLOAD},scale_qsv=1280:720:format=nv12"),
        ]);
        args.extend(QSV.iter().map(|s| s.to_string()));
        args.extend([
            "-b:v".into(),
            format!("{}k", vaapi_average(4000)),
            "-maxrate".into(),
            "4000k".into(),
            "-bufsize".into(),
            "8000k".into(),
        ]);
        args.extend(keyframe_args(Some("-forced_idr")));
        args.extend(sound_args(&parlour_core::ladder::H264_V1.audio));
        args.extend(["-f", "null", "-"].map(String::from));
        args
    }

    /// As [`Software::build_args`], on the GPU: VA-API decodes when it
    /// can and `hwmap` hands the frames to QSV without a copy; otherwise
    /// the CPU decodes and they are uploaded once, before the split.
    /// `scale_qsv` sizes each rung as 8-bit NV12.
    fn pipeline(&self, job: &Job) -> Pipeline<'_> {
        Pipeline::Qsv {
            device: &self.device,
            card_decodes: vaapi_decodes(job.source)
                && job.out.burn.is_none()
                && job.out.tonemap.is_none(),
        }
    }
}

/// T4 (D88): what maps an HDR picture to SDR, in the order tried:
/// libplacebo on a Vulkan device, then zscale and `tonemap` on the CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mapper {
    Placebo,
    Zscale,
}

impl Mapper {
    pub const ALL: [Mapper; 2] = [Mapper::Placebo, Mapper::Zscale];

    pub fn name(&self) -> &'static str {
        match self {
            Mapper::Placebo => "libplacebo",
            Mapper::Zscale => "zscale",
        }
    }

    /// Its test (T1): one second of a generated picture marked as PQ,
    /// mapped and thrown away.
    pub fn test_args(&self) -> Vec<String> {
        let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-nostats", "-v", "error"]
            .map(String::from)
            .to_vec();
        if *self == Mapper::Placebo {
            args.extend(PLACEBO_DEVICE.map(String::from));
        }
        let map = tonemap_filter(&hls::ToneMap {
            transfer: "smpte2084",
            mapper: *self,
        });
        args.extend([
            "-f".into(),
            "lavfi".into(),
            "-i".into(),
            format!("testsrc2=size=1280x720:rate={TEST_FPS}:duration=1"),
            "-vf".into(),
            format!("format=yuv420p10le,{map}"),
            "-f".into(),
            "null".into(),
            "-".into(),
        ]);
        args
    }
}

impl Serialize for Mapper {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// libplacebo's Vulkan device, named so a card's own device stays the
/// one its filters use.
const PLACEBO_DEVICE: [&str; 2] = ["-init_hw_device", "vulkan=pl"];

/// T4 (D88): the filters mapping `t`'s picture to 8-bit SDR BT.709. The
/// source's colour is marked on the frames first (`setparams`): a file
/// that doesn't tag it would otherwise be read as BT.709. zscale goes
/// through linear light, maps with `mobius` (which keeps SDR-range
/// colours as they are and rolls off the highlights), and converts the
/// primaries and matrix.
pub fn tonemap_filter(t: &hls::ToneMap) -> String {
    let marked = format!(
        "setparams=color_primaries=bt2020:color_trc={}:colorspace=bt2020nc:range=tv",
        t.transfer
    );
    let map = match t.mapper {
        Mapper::Placebo => {
            "libplacebo=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv:\
             format=yuv420p"
        }
        Mapper::Zscale => {
            "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,\
             tonemap=tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p"
        }
    };
    format!("{marked},{map}")
}

/// CPU frames to QSV: NV12, uploaded with room for the encoder's
/// lookahead of frames.
const QSV_UPLOAD: &str = "format=nv12,hwupload=extra_hw_frames=64,format=qsv";

/// Software encoding on the CPU: H.264 through libx264, and AAC
/// through FFmpeg's own encoder. Every build Parlour supports has both.
#[derive(Debug, Clone, Copy, Default)]
pub struct Software;

impl HwBackend for Software {
    fn kind(&self) -> BackendKind {
        BackendKind::Software
    }

    /// The CPU encodes the 1080p test picture as it is.
    fn test_size(&self) -> (u32, u32) {
        (1920, 1080)
    }

    fn encoders(&self) -> &'static [&'static str] {
        &["libx264", "aac"]
    }

    /// 24 frames of `testsrc2` at 1920×1080 and a 440 Hz tone, encoded
    /// as T3 does: the same x264 settings, keyframes and sound as
    /// [`Software::build_args`] (R9).
    fn timed_args(&self, secs: u32) -> Vec<String> {
        let mut args = test_input(secs);
        args.extend(X264.iter().map(|s| s.to_string()));
        args.extend(keyframe_args(Some("-forced-idr")));
        args.extend(sound_args(&parlour_core::ladder::H264_V1.audio));
        args.extend(["-f", "null", "-"].map(String::from));
        args
    }

    fn hevc_test_args(&self) -> Option<Vec<String>> {
        let args = "-v error -f lavfi -i testsrc2=s=320x180:d=0.2 -c:v libx265 \
                    -x265-params pools=2:log-level=error -f null -";
        Some(args.split_whitespace().map(String::from).collect())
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
    fn pipeline(&self, _: &Job) -> Pipeline<'_> {
        Pipeline::Cpu
    }
}

/// What every output shares: the input, the filters, the encoder and the
/// sound.
fn encode_args(job: &Job, pipe: Pipeline) -> Vec<String> {
    let out = job.out;
    let start_secs = job.start_segment * hls::SEGMENT_SECS;
    let mut args: Vec<String> = ["-hide_banner", "-v", "error"].map(String::from).to_vec();
    if start_secs > 0 {
        // To the keyframe before it; `whole` cuts at the time itself.
        args.extend([
            "-noaccurate_seek".into(),
            "-ss".into(),
            start_secs.to_string(),
        ]);
    }
    match pipe {
        Pipeline::Nvenc { card_decodes: true } => {
            // NVDEC, and the frames stay on the card.
            args.extend(["-hwaccel", "cuda", "-hwaccel_output_format", "cuda"].map(String::from));
        }
        Pipeline::Vaapi {
            device,
            card_decodes,
        }
        | Pipeline::Qsv {
            device,
            card_decodes,
        } => {
            args.extend(match pipe {
                Pipeline::Qsv { .. } => qsv_device_args(device),
                _ => vaapi_device_args(device),
            });
            if card_decodes {
                // The GPU's decoder, and the frames stay there.
                args.extend(
                    [
                        "-hwaccel",
                        "vaapi",
                        "-hwaccel_device",
                        "va",
                        "-hwaccel_output_format",
                        "vaapi",
                    ]
                    .map(String::from),
                );
            }
        }
        _ => {}
    }
    if matches!(pipe, Pipeline::Cpu | Pipeline::Nvenc { .. })
        && out.tonemap.is_some_and(|t| t.mapper == Mapper::Placebo)
    {
        args.extend(PLACEBO_DEVICE.map(String::from));
    }
    args.extend(["-i".into(), job.src.to_string()]);
    let n = out.rungs.len();
    // R25-15: the picture and the sound of a file rarely end together, and
    // both are listed to the film's end. The shorter one holds its last
    // picture, or is silent, until then. The start is cut after that: a run
    // starting past the end of the picture has nothing else to hold.
    let left_ms = out.duration_ms.saturating_sub(u64::from(start_secs) * 1000);
    let whole = |pad: &str, trim: &str| {
        let start = if start_secs > 0 { "start=0:" } else { "" };
        let end = format!("{}.{:03}", left_ms / 1000, left_ms % 1000);
        format!("{pad}{trim}={start}end={end}")
    };
    // Without a frame rate there is no telling how many pictures to hold.
    let hold = match out.rungs.iter().any(|r| r.fps.is_some()) {
        true => "tpad=stop=-1:stop_mode=clone,",
        false => "",
    };
    let mut picture = whole(hold, "trim");
    // T5 (D87): a picture subtitle is drawn in on the CPU, its canvas
    // scaled to the video's size, before any upload to a card (whose
    // decoder isn't used then: the frames must be on the CPU).
    // T4 (D88): an HDR picture is mapped to SDR first, on the CPU too, at
    // the largest rung's size: at 4K it doesn't keep up (R25-54).
    // libplacebo isn't used beside a VA-API or QSV filter device.
    let tonemap = out.tonemap.map(|t| match pipe {
        Pipeline::Vaapi { .. } | Pipeline::Qsv { .. } => hls::ToneMap {
            mapper: Mapper::Zscale,
            ..t
        },
        _ => t,
    });
    let top = out.rungs.iter().max_by_key(|r| r.height);
    let mapped = tonemap.zip(top).map(|(t, r)| (t, r.width, r.height));
    if let Some((t, width, height)) = &mapped {
        picture.push_str(&format!(",scale={width}:{height},{}", tonemap_filter(t)));
    }
    let mut graph = match out.burn {
        Some(b) => {
            let (width, height) = mapped.map_or((b.width, b.height), |(_, w, h)| (w, h));
            format!(
                "[0:{}]scale={width}:{height}[sub];[0:v:0]{picture}[pic];\
                 [pic][sub]overlay=eof_action=pass,",
                b.stream
            )
        }
        None => format!("[0:v:0]{picture},"),
    };
    // Decoded on the CPU for a card: to the card once, before the split.
    let upload = match pipe {
        Pipeline::Nvenc {
            card_decodes: false,
        } => Some("format=nv12,hwupload_cuda"),
        Pipeline::Vaapi {
            card_decodes: false,
            ..
        } => Some("format=nv12,hwupload"),
        // Decoded by VA-API: mapped to QSV, not copied.
        Pipeline::Qsv {
            card_decodes: true, ..
        } => Some("hwmap=derive_device=qsv,format=qsv"),
        Pipeline::Qsv { .. } => Some(QSV_UPLOAD),
        _ => None,
    };
    if let Some(upload) = upload {
        graph.push_str(&format!("{upload},"));
    }
    if n > 1 {
        let outs: String = (0..n).map(|i| format!("[s{i}]")).collect();
        graph.push_str(&format!("split={n}{outs};"));
    }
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
            Pipeline::Vaapi { .. } => {
                format!("scale_vaapi={}:{}:format=nv12", r.width, r.height)
            }
            Pipeline::Qsv { .. } => format!("scale_qsv={}:{}:format=nv12", r.width, r.height),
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
        // All of a card's rungs are in one codec.
        Pipeline::Nvenc { .. } if out.rungs[0].hevc() => &NVENC_HEVC,
        Pipeline::Nvenc { .. } => &NVENC,
        Pipeline::Vaapi { .. } => &VAAPI,
        Pipeline::Qsv { .. } => &QSV,
    };
    let vaapi = matches!(pipe, Pipeline::Vaapi { .. });
    let qsv = matches!(pipe, Pipeline::Qsv { .. });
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
        if vaapi || qsv {
            args.extend([
                format!("-b:v:{i}"),
                format!("{}k", vaapi_average(r.max_kbps)),
            ]);
        }
        if r.hevc() && pipe == Pipeline::Cpu {
            for (option, value) in [
                ("c", "libx265"),
                ("profile", "main"),
                ("tag", "hvc1"),
                ("preset", "ultrafast"),
                ("crf", "27"),
                (
                    "x265-params",
                    "level-idc=4.1:high-tier=0:open-gop=0:scenecut=0:pools=2:log-level=error",
                ),
            ] {
                args.extend([format!("-{option}:v:{i}"), value.to_owned()]);
            }
        }
        args.extend([
            format!("-maxrate:v:{i}"),
            format!("{}k", r.max_kbps),
            format!("-bufsize:v:{i}"),
            format!("{}k", r.max_kbps * 2),
        ]);
        if r.hevc() {
            continue;
        }
        // `h264_vaapi` names level 4 `4`, where the others take `4.0`;
        // `4.0` would be read there as level_idc 4.
        // `h264_qsv` has no level names: it takes the level_idc (`40`).
        let level = match r.level_name() {
            l if vaapi => l.strip_suffix(".0").map_or(l.clone(), str::to_string),
            _ if qsv => r.level.to_string(),
            l => l,
        };
        args.extend([format!("-level:v:{i}"), level]);
    }
    args.extend(keyframe_args(match pipe {
        Pipeline::Vaapi { .. } => None,
        Pipeline::Qsv { .. } => Some("-forced_idr"),
        _ => Some("-forced-idr"),
    }));
    if let Some((audio, _)) = &out.audio {
        args.extend(["-af".into(), whole("apad,", "atrim")]);
        args.extend(sound_args(audio));
    }
    args
}

/// fMP4 HLS, one folder per rendition.
fn hls_args(job: &Job) -> Vec<String> {
    let out = job.out;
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
    vec![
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
    ]
}

/// The backends this build knows, in the order they are tried: the
/// runtime preference (ARCHITECTURE §5). NVENC, then Quick Sync and
/// VA-API on the device [`vaapi_device`] names, then the CPU as the last
/// resort.
pub fn backends() -> Vec<Box<dyn HwBackend>> {
    vec![
        Box::new(Nvenc),
        Box::new(Qsv {
            device: vaapi_device(),
        }),
        Box::new(Vaapi {
            device: vaapi_device(),
        }),
        Box::new(Software),
    ]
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
            burn: None,
            tonemap: None,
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
            -filter_complex [0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,split=2[s0][s1];[s0]scale=960:540[o0];[s1]scale=1920:1080[o1] \
            -map [o0] -map [o1] -map 0:a:1 \
            -c:v libx264 -preset veryfast -profile:v high -pix_fmt yuv420p -crf 23 \
            -g:v:0 48 -keyint_min:v:0 48 -maxrate:v:0 2000k -bufsize:v:0 4000k -level:v:0 3.1 \
            -g:v:1 48 -keyint_min:v:1 48 -maxrate:v:1 8000k -bufsize:v:1 16000k -level:v:1 4.0 \
            -force_key_frames expr:gte(t,n_forced*2) -forced-idr 1 -sc_threshold 0 \
            -af apad,atrim=end=60.000 -c:a aac -ac 2 -ar 48000 -b:a 128k \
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
            "[0:v:0]tpad=stop=-1:stop_mode=clone,trim=start=0:end=18.000,framestep=2,scale=960:540[o0]"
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
        assert_eq!(
            kinds,
            [
                BackendKind::Nvenc,
                BackendKind::QuickSync,
                BackendKind::Vaapi,
                BackendKind::Software
            ]
        );
        assert_eq!(
            backend(BackendKind::QuickSync).unwrap().kind(),
            BackendKind::QuickSync
        );
        assert!(backend(BackendKind::Amf).is_none());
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
            "-hide_banner -v error -noaccurate_seek -ss 42 -hwaccel cuda -hwaccel_output_format cuda -i /m.mkv \
            -filter_complex [0:v:0]tpad=stop=-1:stop_mode=clone,trim=start=0:end=18.000,split=2[s0][s1];[s0]scale_cuda=960:540:format=nv12[o0];\
            [s1]scale_cuda=1920:1080:format=nv12[o1] \
            -map [o0] -map [o1] -map 0:a:1 \
            -c:v h264_nvenc -preset p4 -tune hq -profile:v high -rc vbr -cq 23 -b:v 0 \
            -g:v:0 48 -keyint_min:v:0 48 -maxrate:v:0 2000k -bufsize:v:0 4000k -level:v:0 3.1 \
            -g:v:1 48 -keyint_min:v:1 48 -maxrate:v:1 8000k -bufsize:v:1 16000k -level:v:1 4.0 \
            -force_key_frames expr:gte(t,n_forced*2) -forced-idr 1 -sc_threshold 0 \
            -af apad,atrim=start=0:end=18.000 -c:a aac -ac 2 -ar 48000 -b:a 128k \
            -avoid_negative_ts disabled -f hls";
        let want: Vec<&str> = golden.split_whitespace().collect();
        assert_eq!(args[..want.len()], want[..]);
        assert!(
            !args.iter().any(|a| a == "-pix_fmt" || a == "libx264"),
            "{args:?}"
        );
    }

    /// D191: the same in HEVC. Only the encoder's settings differ.
    #[test]
    fn nvenc_makes_hevc_for_an_hevc_ladder() {
        let mut out = two_rungs(24.0);
        let args = |out: &hls::Output| {
            Nvenc
                .build_args(&Job {
                    src: "/m.mkv",
                    out,
                    start_segment: 7,
                    run: 2,
                    source: &facts("hevc", Some(10), None),
                })
                .join(" ")
        };
        let avc = args(&out);
        for (rung, name) in out.rungs.iter_mut().zip(["hevc-540p", "hevc-1080p"]) {
            rung.name = name;
        }
        let want = avc
            .replace("h264_nvenc", "hevc_nvenc")
            .replace("-profile:v high", "-profile:v main -tag:v hvc1")
            .replace(" -level:v:0 3.1", "")
            .replace(" -level:v:1 4.0", "")
            .replace("name:", "name:hevc-")
            .replace("name:hevc-audio", "name:audio");
        assert_eq!(args(&out), want);
        let test = Nvenc.hevc_test_args().unwrap().join(" ");
        let same = Nvenc.test_args().join(" ");
        assert_eq!(
            test,
            same.replace("h264_nvenc", "hevc_nvenc")
                .replace("-profile:v high", "-profile:v main -tag:v hvc1")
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
            "[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,format=nv12,hwupload_cuda,split=2[s0][s1];\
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
            "[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,format=nv12,hwupload_cuda,framestep=2,scale_cuda=960:540:format=nv12[o0]"
        );
    }

    /// T26: what VA-API decodes, from the scan's facts alone: less than
    /// NVDEC (no VC-1).
    #[test]
    fn the_gpu_decodes_what_every_vaapi_gpu_can() {
        for (codec, depth, rotation, want) in [
            ("h264", Some(8), None, true),
            ("h264", Some(10), None, false),
            ("hevc", Some(10), None, true),
            ("vp9", Some(8), None, true),
            ("mpeg2video", Some(8), None, true),
            ("vc1", Some(8), None, false),
            ("av1", Some(8), None, false),
            ("hevc", None, None, false),
            ("hevc", Some(8), Some(270), false),
        ] {
            assert_eq!(
                vaapi_decodes(&facts(codec, depth, rotation)),
                want,
                "{codec} {depth:?} {rotation:?}"
            );
        }
    }

    fn vaapi() -> Vaapi {
        Vaapi {
            device: "/dev/dri/renderD129".into(),
        }
    }

    /// T26: two rungs on the GPU, decoded there; levels as h264_vaapi
    /// names them, and no `-forced-idr`, which it lacks.
    #[test]
    fn vaapi_decoding_on_the_gpu_keeps_frames_there() {
        let out = two_rungs(24.0);
        let args = vaapi().build_args(&Job {
            src: "/m.mkv",
            out: &out,
            start_segment: 7,
            run: 2,
            source: &facts("hevc", Some(10), None),
        });
        let golden = "-hide_banner -v error -noaccurate_seek -ss 42 \
            -init_hw_device vaapi=va:/dev/dri/renderD129 -filter_hw_device va \
            -hwaccel vaapi -hwaccel_device va -hwaccel_output_format vaapi -i /m.mkv \
            -filter_complex [0:v:0]tpad=stop=-1:stop_mode=clone,trim=start=0:end=18.000,split=2[s0][s1];[s0]scale_vaapi=960:540:format=nv12[o0];\
            [s1]scale_vaapi=1920:1080:format=nv12[o1] \
            -map [o0] -map [o1] -map 0:a:1 \
            -c:v h264_vaapi -profile:v high -rc_mode VBR \
            -g:v:0 48 -keyint_min:v:0 48 -b:v:0 1500k -maxrate:v:0 2000k -bufsize:v:0 4000k -level:v:0 3.1 \
            -g:v:1 48 -keyint_min:v:1 48 -b:v:1 6000k -maxrate:v:1 8000k -bufsize:v:1 16000k -level:v:1 4 \
            -force_key_frames expr:gte(t,n_forced*2) -sc_threshold 0 \
            -af apad,atrim=start=0:end=18.000 -c:a aac -ac 2 -ar 48000 -b:a 128k \
            -avoid_negative_ts disabled -f hls";
        let want: Vec<&str> = golden.split_whitespace().collect();
        assert_eq!(args[..want.len()], want[..]);
        assert!(
            !args.iter().any(|a| a == "-forced-idr" || a == "-pix_fmt"),
            "{args:?}"
        );
    }

    /// T26: decoded on the CPU, uploaded once before the split.
    #[test]
    fn vaapi_with_a_cpu_decode_uploads_once() {
        let out = two_rungs(24.0);
        let args = vaapi().build_args(&Job {
            src: "/m.mkv",
            out: &out,
            start_segment: 0,
            run: 1,
            source: &facts("vc1", Some(8), None),
        });
        let at = |flag: &str| args.iter().position(|a| a == flag);
        let after = |flag: &str| args[at(flag).unwrap() + 1].as_str();
        assert_eq!(at("-hwaccel"), None);
        assert_eq!(after("-init_hw_device"), "vaapi=va:/dev/dri/renderD129");
        assert!(at("-filter_hw_device").unwrap() < at("-i").unwrap());
        assert_eq!(
            after("-filter_complex"),
            "[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,format=nv12,hwupload,split=2[s0][s1];\
             [s0]scale_vaapi=960:540:format=nv12[o0];[s1]scale_vaapi=1920:1080:format=nv12[o1]"
        );
    }

    #[test]
    fn the_vaapi_test_runs_the_gpu_path_on_its_device() {
        let args = vaapi().test_args();
        for encoder in vaapi().encoders() {
            assert!(args.iter().any(|a| a == encoder), "{encoder} not used");
        }
        assert_eq!(
            args[..4],
            [
                "-init_hw_device",
                "vaapi=va:/dev/dri/renderD129",
                "-filter_hw_device",
                "va"
            ]
        );
        assert!(args.iter().any(|a| a.contains("hwupload,scale_vaapi")));
        assert!(!args.iter().any(|a| a == "-forced-idr"));
        assert_eq!(args[args.len() - 3..], ["-f", "null", "-"]);
    }

    fn qsv() -> Qsv {
        Qsv {
            device: "/dev/dri/renderD129".into(),
        }
    }

    /// T26: two rungs on the GPU, decoded by VA-API and mapped to QSV;
    /// levels as level_idc, and QSV's own `-forced_idr`.
    #[test]
    fn qsv_decoding_on_the_gpu_maps_the_frames() {
        let out = two_rungs(24.0);
        let args = qsv().build_args(&Job {
            src: "/m.mkv",
            out: &out,
            start_segment: 7,
            run: 2,
            source: &facts("h264", Some(8), None),
        });
        let golden = "-hide_banner -v error -noaccurate_seek -ss 42 \
            -init_hw_device vaapi=va:/dev/dri/renderD129 -init_hw_device qsv=qs@va -filter_hw_device qs \
            -hwaccel vaapi -hwaccel_device va -hwaccel_output_format vaapi -i /m.mkv \
            -filter_complex [0:v:0]tpad=stop=-1:stop_mode=clone,trim=start=0:end=18.000,hwmap=derive_device=qsv,format=qsv,split=2[s0][s1];\
            [s0]scale_qsv=960:540:format=nv12[o0];[s1]scale_qsv=1920:1080:format=nv12[o1] \
            -map [o0] -map [o1] -map 0:a:1 \
            -c:v h264_qsv -preset medium -profile:v high -look_ahead 0 \
            -g:v:0 48 -keyint_min:v:0 48 -b:v:0 1500k -maxrate:v:0 2000k -bufsize:v:0 4000k -level:v:0 31 \
            -g:v:1 48 -keyint_min:v:1 48 -b:v:1 6000k -maxrate:v:1 8000k -bufsize:v:1 16000k -level:v:1 40 \
            -force_key_frames expr:gte(t,n_forced*2) -forced_idr 1 -sc_threshold 0 \
            -af apad,atrim=start=0:end=18.000 -c:a aac -ac 2 -ar 48000 -b:a 128k \
            -avoid_negative_ts disabled -f hls";
        let want: Vec<&str> = golden.split_whitespace().collect();
        assert_eq!(args[..want.len()], want[..]);
    }

    /// T26: decoded on the CPU, uploaded to QSV once before the split.
    #[test]
    fn qsv_with_a_cpu_decode_uploads_once() {
        let mut one = two_rungs(60.0);
        one.rungs.truncate(1);
        let args = qsv().build_args(&Job {
            src: "/m.mkv",
            out: &one,
            start_segment: 0,
            run: 1,
            source: &facts("vc1", Some(8), None),
        });
        let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].as_str();
        assert!(!args.iter().any(|a| a == "-hwaccel"));
        assert_eq!(
            after("-filter_complex"),
            "[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,format=nv12,hwupload=extra_hw_frames=64,format=qsv,\
             framestep=2,scale_qsv=960:540:format=nv12[o0]"
        );
    }

    #[test]
    fn the_qsv_test_runs_the_gpu_path_on_its_device() {
        let args = qsv().test_args();
        for encoder in qsv().encoders() {
            assert!(args.iter().any(|a| a == encoder), "{encoder} not used");
        }
        assert_eq!(args[3], "qsv=qs@va");
        assert!(args.iter().any(|a| a.contains("format=qsv,scale_qsv")));
        assert!(args.iter().any(|a| a == "-forced_idr"));
        assert_eq!(args[args.len() - 3..], ["-f", "null", "-"]);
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

    /// T5 (D87): a burned subtitle is scaled to the video's size and
    /// drawn in before the split, on the CPU. On a card, the CPU decodes
    /// (even a source NVDEC could) and uploads after the overlay.
    #[test]
    fn a_burned_subtitle_is_drawn_in_before_the_split() {
        let mut out = two_rungs(24.0);
        out.burn = Some(hls::Burn {
            stream: 3,
            width: 1920,
            height: 800,
        });
        let source = facts("h264", Some(8), None);
        fn job<'a>(out: &'a hls::Output, source: &'a SourceFacts) -> Job<'a> {
            Job {
                src: "/m.mkv",
                out,
                start_segment: 0,
                run: 1,
                source,
            }
        }
        let graph = |args: &[String]| {
            args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1].clone()
        };
        let sw = Software.build_args(&job(&out, &source));
        assert_eq!(
            graph(&sw),
            "[0:3]scale=1920:800[sub];[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000[pic];[pic][sub]overlay=eof_action=pass,split=2[s0][s1];\
             [s0]scale=960:540[o0];[s1]scale=1920:1080[o1]"
        );
        let nv = Nvenc.build_args(&job(&out, &source));
        assert!(!nv.iter().any(|a| a == "-hwaccel"), "{nv:?}");
        assert_eq!(
            graph(&nv),
            "[0:3]scale=1920:800[sub];[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000[pic];[pic][sub]overlay=eof_action=pass,\
             format=nv12,hwupload_cuda,split=2[s0][s1];\
             [s0]scale_cuda=960:540:format=nv12[o0];[s1]scale_cuda=1920:1080:format=nv12[o1]"
        );
        // One rung: the overlay feeds the scale straight.
        out.rungs.truncate(1);
        assert_eq!(
            graph(&Software.build_args(&job(&out, &source))),
            "[0:3]scale=1920:800[sub];[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000[pic];[pic][sub]overlay=eof_action=pass,scale=960:540[o0]"
        );
        // Without a burn the card still decodes what it can.
        out.burn = None;
        assert!(Nvenc
            .build_args(&job(&out, &source))
            .iter()
            .any(|a| a == "-hwaccel"));
    }

    /// T4 (D88): an HDR picture is mapped before the split, on the CPU
    /// (a card's decoder isn't used); libplacebo gets its Vulkan device,
    /// except beside VA-API, which maps with zscale. With a burn, the
    /// subtitle is drawn on the mapped picture.
    #[test]
    fn an_hdr_picture_is_mapped_before_the_split() {
        let source = facts("hevc", Some(10), None);
        fn job<'a>(out: &'a hls::Output, source: &'a SourceFacts) -> Job<'a> {
            Job {
                src: "/m.mkv",
                out,
                start_segment: 0,
                run: 1,
                source,
            }
        }
        let graph = |args: &[String]| {
            args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1].clone()
        };
        let mut out = two_rungs(24.0);
        out.rungs.truncate(1);
        out.tonemap = Some(hls::ToneMap {
            transfer: "arib-std-b67",
            mapper: Mapper::Zscale,
        });
        let zs = "setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc:\
                  range=tv,zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,\
                  tonemap=tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p";
        let sw = Software.build_args(&job(&out, &source));
        assert_eq!(graph(&sw), format!("[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,scale=960:540,{zs},scale=960:540[o0]"));
        assert!(!sw.iter().any(|a| a == "-init_hw_device"));
        let nv = Nvenc.build_args(&job(&out, &source));
        assert!(!nv.iter().any(|a| a == "-hwaccel"), "{nv:?}");
        assert_eq!(
            graph(&nv),
            format!("[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,scale=960:540,{zs},format=nv12,hwupload_cuda,scale_cuda=960:540:format=nv12[o0]")
        );

        out.tonemap = Some(hls::ToneMap {
            transfer: "smpte2084",
            mapper: Mapper::Placebo,
        });
        out.burn = Some(hls::Burn {
            stream: 2,
            width: 1920,
            height: 1080,
        });
        let pl = Software.build_args(&job(&out, &source));
        let at = pl.iter().position(|a| a == "-init_hw_device").unwrap();
        assert_eq!(pl[at + 1], "vulkan=pl");
        assert!(at < pl.iter().position(|a| a == "-i").unwrap());
        assert_eq!(
            graph(&pl),
            "[0:2]scale=960:540[sub];[0:v:0]tpad=stop=-1:stop_mode=clone,trim=end=60.000,\
             scale=960:540,setparams=color_primaries=bt2020:\
             color_trc=smpte2084:colorspace=bt2020nc:range=tv,libplacebo=colorspace=bt709:\
             color_primaries=bt709:color_trc=bt709:range=tv:format=yuv420p[pic];\
             [pic][sub]overlay=eof_action=pass,scale=960:540[o0]"
        );
        // VA-API keeps its own filter device: zscale there.
        let va = vaapi().build_args(&job(&out, &source));
        assert!(!va.iter().any(|a| a == "vulkan=pl"));
        assert!(graph(&va).contains("tonemap=tonemap=mobius"), "{va:?}");
        assert!(!va.iter().any(|a| a == "-hwaccel"));
    }
}

//! ffprobe ingest (C4).
//!
//! ffprobe runs as a subprocess (the runtime image ships ffmpeg) —
//! no libav bindings, no transcoding engine here. Only the JSON
//! parse is interesting, and it is a pure function
//! (`parse_probe_json`) so the HDR/codec/stream logic is
//! fixture-tested without real media files.
//!
//! T29 reads what planning and transcoding need from a video stream:
//! its bit depth, its Dolby Vision profile and base layer, its frame
//! rate and its rotation. The fixtures in `tests/fixtures/ffprobe` are
//! ffprobe's own output for generated clips; their README says how
//! each was made.
//!
//! R8 (review 2026-12-13): ffprobe runs through `tokio::process`, as
//! T1's runner does, with its stdin closed and a time limit
//! ([`PROBE_LIMIT`]). A scan no longer blocks a runtime thread on it,
//! and a probe that hangs is stopped and counted as a failed one.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

/// The probe's version, kept on each video file it reads
/// (`media_files.probe_version`). A scan reads a file again, changed or
/// not, while its version is below this one, so a fact the probe learns
/// to read reaches the files already in the catalog (T29). A change to
/// what the probe stores bumps it.
///
/// - 1: T29's bit depth, Dolby Vision profile and base layer, frame rate
///   and rotation.
pub const PROBE_VERSION: i32 = 1;

/// How long one ffprobe may run (R8). One that runs longer (a network
/// mount that stopped answering, a file that hangs the demuxer) is
/// stopped, and the file gets a probe error, as for a failed probe. The
/// audiobook cover extraction has the same limit.
pub const PROBE_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq)]
pub struct StreamProbe {
    pub index: i32,
    pub kind: String, // "video" | "audio"
    pub codec: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub hdr_format: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub channels: Option<i32>,
    pub bit_rate: Option<i64>,
    pub is_default: bool,
    /// T29, video only: bits per sample (8, 10, 12), when ffprobe says.
    pub bit_depth: Option<i32>,
    /// T29, Dolby Vision only: the profile (5, 7, 8, …).
    pub dv_profile: Option<i32>,
    /// T29, Dolby Vision only: what its base layer is to a player without
    /// Dolby Vision ([`dolby_vision`]).
    pub dv_compat: Option<i32>,
    /// T29, video only: frames per second, to three places.
    pub frame_rate: Option<f64>,
    /// T29, video only: the turn that shows the picture upright, in
    /// degrees counter-clockwise as ffprobe gives it, in (-180, 180]. 0
    /// when the file says nothing.
    pub rotation: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleProbe {
    pub index: i32,
    pub format: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub is_forced: bool,
    pub is_default: bool,
    pub is_sdh: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProbeResult {
    pub container: Option<String>,
    pub duration_ms: Option<i64>,
    pub streams: Vec<StreamProbe>,
    pub subtitles: Vec<SubtitleProbe>,
}

#[derive(Deserialize)]
struct FfprobeOutput {
    streams: Option<Vec<FfStream>>,
    format: Option<FfFormat>,
}

#[derive(Deserialize)]
struct FfFormat {
    format_name: Option<String>,
    duration: Option<String>,
}

/// T29's fields are read as any JSON value, then as a number or text, so
/// that an ffprobe printing one differently loses that fact, not the
/// whole probe of a file that read well before.
#[derive(Deserialize)]
struct FfStream {
    index: i32,
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    channels: Option<i32>,
    bit_rate: Option<String>,
    color_transfer: Option<String>,
    /// Text in ffprobe's JSON (`"10"`). It gives one for H.264, but none
    /// for HEVC.
    bits_per_raw_sample: Option<Value>,
    pix_fmt: Option<Value>,
    avg_frame_rate: Option<Value>,
    r_frame_rate: Option<Value>,
    side_data_list: Option<Vec<FfSideData>>,
    tags: Option<FfTags>,
    disposition: Option<FfDisposition>,
}

#[derive(Deserialize)]
struct FfSideData {
    side_data_type: Option<String>,
    /// The Dolby Vision configuration record's.
    dv_profile: Option<Value>,
    dv_bl_signal_compatibility_id: Option<Value>,
    /// The display matrix's.
    rotation: Option<Value>,
}

#[derive(Deserialize)]
struct FfTags {
    language: Option<String>,
    title: Option<String>,
    /// The rotation an older ffprobe gives (FFmpeg 4), clockwise, where a
    /// newer one gives the display matrix.
    rotate: Option<String>,
}

#[derive(Deserialize)]
struct FfDisposition {
    default: Option<i32>,
    forced: Option<i32>,
}

fn tag(stream: &FfStream, pick: impl Fn(&FfTags) -> Option<String>) -> Option<String> {
    stream.tags.as_ref().and_then(pick)
}

/// A number ffprobe printed as a number or as text.
fn number(value: &Option<Value>) -> Option<f64> {
    match value.as_ref()? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn text(value: &Option<Value>) -> Option<&str> {
    value.as_ref()?.as_str()
}

/// A whole number from 0 to `max`.
fn whole(value: &Option<Value>, max: f64) -> Option<i32> {
    number(value)
        .filter(|n| n.fract() == 0.0 && (0.0..=max).contains(n))
        .map(|n| n as i32)
}

/// The stream's side data whose type names `kind` (lower case).
fn side_data<'a>(stream: &'a FfStream, kind: &str) -> Option<&'a FfSideData> {
    stream.side_data_list.as_ref()?.iter().find(|s| {
        s.side_data_type
            .as_deref()
            .is_some_and(|t| t.to_lowercase().contains(kind))
    })
}

/// HDR flavour of a video stream, when any: Dolby Vision wins over the
/// transfer function, then HDR10 (PQ), then HLG.
///
/// A Dolby Vision stream doesn't always carry an HDR10 base layer: its
/// profile says what a player without Dolby Vision gets
/// ([`dolby_vision`]). The label stays `Dolby Vision` whatever the base.
fn hdr_format(stream: &FfStream) -> Option<String> {
    if side_data(stream, "dovi").is_some() {
        return Some("Dolby Vision".to_string());
    }
    match stream.color_transfer.as_deref() {
        Some("smpte2084") => Some("HDR10".to_string()),
        Some("arib-std-b67") => Some("HLG".to_string()),
        _ => None,
    }
}

/// The Dolby Vision profile and its base layer's compatibility id, from
/// the configuration record (T29). The base layer is what a player
/// without Dolby Vision shows:
///
/// | Profile | Base layer | Compatibility id |
/// |---|---|---|
/// | 5 | none: only Dolby Vision shows it right | 0 |
/// | 7 | HDR10 (Ultra HD Blu-ray) | 6 |
/// | 8.1 | HDR10 | 1 |
/// | 8.2 | SDR | 2 |
/// | 8.4 | HLG | 4 |
///
/// The profile is 7 bits and the id 4 in the record, so anything outside
/// those is unknown.
fn dolby_vision(stream: &FfStream) -> (Option<i32>, Option<i32>) {
    match side_data(stream, "dovi") {
        Some(record) => (
            whole(&record.dv_profile, 127.0),
            whole(&record.dv_bl_signal_compatibility_id, 15.0),
        ),
        None => (None, None),
    }
}

/// The video's bits per sample: `bits_per_raw_sample` when ffprobe gives
/// one above 0, otherwise the pixel format's ([`depth_of_pix_fmt`]).
fn bit_depth(stream: &FfStream) -> Option<i32> {
    number(&stream.bits_per_raw_sample)
        .filter(|d| d.fract() == 0.0 && *d > 0.0 && *d <= 32.0)
        .map(|d| d as i32)
        .or_else(|| text(&stream.pix_fmt).and_then(depth_of_pix_fmt))
}

/// The bits per sample a pixel format names. The plain 8-bit formats
/// are 8; `yuv420p10le` and `gray10le` are 10 and `yuv444p12le` is 12;
/// `p010le` is 10 (its last two digits). Any other is unknown.
pub fn depth_of_pix_fmt(fmt: &str) -> Option<i32> {
    const EIGHT_BIT: &[&str] = &[
        "yuv420p", "yuvj420p", "yuv422p", "yuvj422p", "yuv444p", "yuvj444p", "yuv440p", "yuvj440p",
        "yuv411p", "yuv410p", "yuva420p", "yuva422p", "yuva444p", "nv12", "nv21", "nv16", "nv24",
        "gray", "gbrp", "gbrap", "rgb24", "bgr24", "rgba", "bgra", "argb", "abgr", "rgb0", "bgr0",
        "0rgb", "0bgr", "pal8",
    ];
    if EIGHT_BIT.contains(&fmt) {
        return Some(8);
    }
    let body = fmt.strip_suffix("le").or_else(|| fmt.strip_suffix("be"))?;
    let stem = body.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &body[stem.len()..];
    let depth: i32 = match stem {
        // p010, p210, p410: the chroma layout, then the depth.
        "p" if digits.len() == 3 => digits[1..].parse().ok()?,
        "gray" | "ya" => digits.parse().ok()?,
        _ if stem.ends_with('p') && !digits.is_empty() => digits.parse().ok()?,
        _ => return None,
    };
    (9..=16).contains(&depth).then_some(depth)
}

/// Frames per second from ffprobe's fraction (`24000/1001`), to three
/// places. `0/0`, which ffprobe gives a still picture or a rate it can't
/// tell, is none, as is a rate outside what the column takes: above 0
/// once rounded, and up to 1000.
fn frame_rate_of(fraction: &str) -> Option<f64> {
    let (num, den) = fraction.split_once('/').unwrap_or((fraction, "1"));
    let num: f64 = num.trim().parse().ok()?;
    let den: f64 = den.trim().parse().ok()?;
    // Rounded before the check, so a rate that rounds to 0 is none.
    // NaN and the infinities fail the check too.
    let fps = (num / den * 1000.0).round() / 1000.0;
    (fps > 0.0 && fps <= 1000.0).then_some(fps)
}

/// The average frame rate, or the base rate when ffprobe gives no
/// average.
fn frame_rate(stream: &FfStream) -> Option<f64> {
    text(&stream.avg_frame_rate)
        .and_then(frame_rate_of)
        .or_else(|| text(&stream.r_frame_rate).and_then(frame_rate_of))
}

/// The display matrix's turn, as [`StreamProbe::rotation`] keeps it. An
/// older ffprobe's `rotate` tag is clockwise, so it is turned round.
fn rotation(stream: &FfStream) -> i32 {
    let degrees = side_data(stream, "display matrix")
        .and_then(|m| number(&m.rotation))
        .or_else(|| {
            tag(stream, |t| t.rotate.clone())
                .and_then(|r| r.trim().parse::<f64>().ok())
                .map(|clockwise| -clockwise)
        })
        .filter(|d| d.is_finite())
        .unwrap_or(0.0);
    let turn = (degrees.round() as i64).rem_euclid(360);
    (if turn > 180 { turn - 360 } else { turn }) as i32
}

/// Parse `ffprobe -print_format json -show_format -show_streams`
/// output. Pure: unit-tested with fixture JSON.
pub fn parse_probe_json(json: &str) -> Result<ProbeResult, String> {
    let out: FfprobeOutput =
        serde_json::from_str(json).map_err(|e| format!("ffprobe output did not parse: {e}"))?;
    let mut result = ProbeResult::default();
    if let Some(fmt) = &out.format {
        result.container = fmt
            .format_name
            .as_ref()
            .map(|n| n.split(',').next().unwrap_or(n).to_string());
        result.duration_ms = fmt
            .duration
            .as_ref()
            .and_then(|d| d.parse::<f64>().ok())
            .map(|secs| (secs * 1000.0) as i64);
    }
    for stream in out.streams.unwrap_or_default() {
        let kind = stream.codec_type.as_deref().unwrap_or("");
        let is_default = stream
            .disposition
            .as_ref()
            .and_then(|d| d.default)
            .unwrap_or(0)
            == 1;
        match kind {
            "video" | "audio" => {
                let video = kind == "video";
                let (dv_profile, dv_compat) = if video {
                    dolby_vision(&stream)
                } else {
                    (None, None)
                };
                result.streams.push(StreamProbe {
                    index: stream.index,
                    kind: kind.to_string(),
                    codec: stream.codec_name.clone(),
                    width: stream.width,
                    height: stream.height,
                    hdr_format: if video { hdr_format(&stream) } else { None },
                    language: tag(&stream, |t| t.language.clone()),
                    title: tag(&stream, |t| t.title.clone()),
                    channels: stream.channels,
                    bit_rate: stream.bit_rate.as_ref().and_then(|b| b.parse().ok()),
                    is_default,
                    bit_depth: if video { bit_depth(&stream) } else { None },
                    dv_profile,
                    dv_compat,
                    frame_rate: if video { frame_rate(&stream) } else { None },
                    rotation: video.then(|| rotation(&stream)),
                })
            }
            "subtitle" => {
                let title = tag(&stream, |t| t.title.clone());
                let is_sdh = title
                    .as_deref()
                    .map(|t| {
                        let lower = t.to_lowercase();
                        lower.contains("sdh") || lower.contains("hearing impaired")
                    })
                    .unwrap_or(false);
                result.subtitles.push(SubtitleProbe {
                    index: stream.index,
                    format: stream.codec_name.clone(),
                    language: tag(&stream, |t| t.language.clone()),
                    title,
                    is_forced: stream
                        .disposition
                        .as_ref()
                        .and_then(|d| d.forced)
                        .unwrap_or(0)
                        == 1,
                    is_default,
                    is_sdh,
                });
            }
            _ => {} // data/attachment streams are not catalogued
        }
    }
    Ok(result)
}

/// Why a tool gave no answer (R8).
#[derive(Debug)]
pub(crate) enum RunError {
    /// It couldn't be started, or its output couldn't be read.
    Spawn(std::io::Error),
    /// It ran past its limit and was stopped.
    Timeout(Duration),
}

impl RunError {
    /// `could not run ffprobe (ffprobe): No such file or directory`, or
    /// `ffprobe took more than 60 s and was stopped`.
    pub(crate) fn describe(&self, tool: &str, bin: &str) -> String {
        match self {
            RunError::Spawn(e) => format!("could not run {tool} ({bin}): {e}"),
            RunError::Timeout(limit) => {
                let limit = if limit.subsec_millis() == 0 {
                    format!("{} s", limit.as_secs())
                } else {
                    format!("{} ms", limit.as_millis())
                };
                format!("{tool} took more than {limit} and was stopped")
            }
        }
    }
}

/// Run a tool as T1's runner does (`parlour_transcode::ffmpeg::run`):
/// stdin closed, its output read, and killed when it outlasts `limit`
/// or the caller stops waiting.
pub(crate) async fn run_tool<I, S>(
    bin: &str,
    args: I,
    limit: Duration,
) -> Result<std::process::Output, RunError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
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

/// Run ffprobe on one file (`PARLOUR_FFPROBE` overrides the binary
/// name/path; the Docker runtime image installs ffmpeg on PATH), for at
/// most `limit` ([`PROBE_LIMIT`] outside tests).
pub async fn probe_file(path: &Path, limit: Duration) -> Result<ProbeResult, String> {
    let bin = std::env::var("PARLOUR_FFPROBE").unwrap_or_else(|_| "ffprobe".to_string());
    let mut args: Vec<std::ffi::OsString> = [
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ]
    .iter()
    .map(Into::into)
    .collect();
    args.push(path.into());
    let output = run_tool(&bin, &args, limit)
        .await
        .map_err(|e| e.describe("ffprobe", &bin))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffprobe failed: {}", stderr.trim()));
    }
    parse_probe_json(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
      "streams": [
        {"index": 0, "codec_name": "hevc", "codec_type": "video", "width": 3840,
         "height": 2160, "color_transfer": "smpte2084", "bit_rate": "20000000",
         "tags": {"language": "eng"}, "disposition": {"default": 1, "forced": 0}},
        {"index": 1, "codec_name": "truehd", "codec_type": "audio", "channels": 8,
         "tags": {"language": "eng", "title": "English TrueHD"},
         "disposition": {"default": 1, "forced": 0}},
        {"index": 2, "codec_name": "subrip", "codec_type": "subtitle",
         "tags": {"language": "eng", "title": "English"},
         "disposition": {"default": 0, "forced": 0}},
        {"index": 3, "codec_name": "hdmv_pgs_subtitle", "codec_type": "subtitle",
         "tags": {"language": "eng", "title": "English SDH"},
         "disposition": {"default": 0, "forced": 1}}
      ],
      "format": {"format_name": "matroska,webm", "duration": "7320.500000"}
    }"#;

    #[test]
    fn parses_streams_hdr_and_subtitles() {
        let r = parse_probe_json(FIXTURE).unwrap();
        assert_eq!(r.container.as_deref(), Some("matroska"));
        assert_eq!(r.duration_ms, Some(7_320_500));
        assert_eq!(r.streams.len(), 2);
        assert_eq!(r.streams[0].codec.as_deref(), Some("hevc"));
        assert_eq!(r.streams[0].hdr_format.as_deref(), Some("HDR10"));
        assert_eq!(r.streams[1].channels, Some(8));
        assert_eq!(r.subtitles.len(), 2);
        assert_eq!(r.subtitles[0].format.as_deref(), Some("subrip"));
        assert!(r.subtitles[1].is_forced);
        assert!(r.subtitles[1].is_sdh);
        // T29: a stream that says nothing of its depth, rate or turn.
        let v = &r.streams[0];
        assert_eq!(
            (v.bit_depth, v.dv_profile, v.frame_rate, v.rotation),
            (None, None, None, Some(0))
        );
        let a = &r.streams[1];
        assert_eq!(
            (a.bit_depth, a.dv_profile, a.frame_rate, a.rotation),
            (None, None, None, None),
            "audio has none of the video facts"
        );
    }

    #[test]
    fn dolby_vision_wins_over_pq() {
        let json = r#"{"streams": [{"index": 0, "codec_name": "hevc",
          "codec_type": "video", "color_transfer": "smpte2084",
          "side_data_list": [{"side_data_type": "DOVI configuration record"}]}],
          "format": {}}"#;
        let r = parse_probe_json(json).unwrap();
        assert_eq!(r.streams[0].hdr_format.as_deref(), Some("Dolby Vision"));
        // A record without its fields: the profile is unknown.
        assert_eq!(
            (r.streams[0].dv_profile, r.streams[0].dv_compat),
            (None, None)
        );
    }

    #[test]
    fn bad_json_is_an_error_not_a_panic() {
        assert!(parse_probe_json("not json").is_err());
    }

    /// ffprobe's own output for each clip in `tests/fixtures/ffprobe`.
    fn fixture(name: &str) -> StreamProbe {
        let json = match name {
            "h264-8bit-23.976" => include_str!("../tests/fixtures/ffprobe/h264-8bit-23.976.json"),
            "h264-10bit" => include_str!("../tests/fixtures/ffprobe/h264-10bit.json"),
            "hevc-hdr10" => include_str!("../tests/fixtures/ffprobe/hevc-hdr10.json"),
            "hevc-hlg" => include_str!("../tests/fixtures/ffprobe/hevc-hlg.json"),
            "dv-profile5" => include_str!("../tests/fixtures/ffprobe/dv-profile5.json"),
            "dv-profile7" => include_str!("../tests/fixtures/ffprobe/dv-profile7.json"),
            "dv-profile8.1" => include_str!("../tests/fixtures/ffprobe/dv-profile8.1.json"),
            "phone-rotated-59.94" => {
                include_str!("../tests/fixtures/ffprobe/phone-rotated-59.94.json")
            }
            other => panic!("no fixture {other}"),
        };
        let probe = parse_probe_json(json).unwrap();
        probe
            .streams
            .into_iter()
            .find(|s| s.kind == "video")
            .expect("a video stream")
    }

    /// T29: each fixture's facts, as the scan stores them.
    #[test]
    fn the_video_facts_of_real_ffprobe_output() {
        type Facts = (
            &'static str,
            Option<&'static str>,
            Option<i32>,
            Option<i32>,
            Option<i32>,
            Option<f64>,
            Option<i32>,
        );
        // codec, HDR, depth, Dolby Vision profile and base, rate, turn.
        let expected: [(&str, Facts); 8] = [
            (
                "h264-8bit-23.976",
                ("h264", None, Some(8), None, None, Some(23.976), Some(0)),
            ),
            (
                "h264-10bit",
                ("h264", None, Some(10), None, None, Some(23.976), Some(0)),
            ),
            (
                "hevc-hdr10",
                (
                    "hevc",
                    Some("HDR10"),
                    Some(10),
                    None,
                    None,
                    Some(23.976),
                    Some(0),
                ),
            ),
            (
                "hevc-hlg",
                (
                    "hevc",
                    Some("HLG"),
                    Some(10),
                    None,
                    None,
                    Some(50.0),
                    Some(0),
                ),
            ),
            (
                "dv-profile5",
                (
                    "hevc",
                    Some("Dolby Vision"),
                    Some(10),
                    Some(5),
                    Some(0),
                    Some(23.976),
                    Some(0),
                ),
            ),
            (
                "dv-profile7",
                (
                    "hevc",
                    Some("Dolby Vision"),
                    Some(10),
                    Some(7),
                    Some(6),
                    Some(23.976),
                    Some(0),
                ),
            ),
            (
                "dv-profile8.1",
                (
                    "hevc",
                    Some("Dolby Vision"),
                    Some(10),
                    Some(8),
                    Some(1),
                    Some(23.976),
                    Some(0),
                ),
            ),
            (
                "phone-rotated-59.94",
                ("h264", None, Some(8), None, None, Some(59.94), Some(90)),
            ),
        ];
        for (name, (codec, hdr, depth, profile, compat, rate, turn)) in expected {
            let v = fixture(name);
            assert_eq!(v.codec.as_deref(), Some(codec), "{name}");
            assert_eq!(v.hdr_format.as_deref(), hdr, "{name}");
            assert_eq!(v.bit_depth, depth, "{name}");
            assert_eq!((v.dv_profile, v.dv_compat), (profile, compat), "{name}");
            assert_eq!(v.frame_rate, rate, "{name}");
            assert_eq!(v.rotation, turn, "{name}");
        }
    }

    /// HEVC's depth comes from its pixel format: ffprobe gives no
    /// `bits_per_raw_sample` for it.
    #[test]
    fn hevc_has_no_raw_depth_so_the_pixel_format_tells() {
        let hdr10 = include_str!("../tests/fixtures/ffprobe/hevc-hdr10.json");
        assert!(!hdr10.contains("bits_per_raw_sample"));
        assert!(hdr10.contains("\"pix_fmt\": \"yuv420p10le\""));
        assert_eq!(fixture("hevc-hdr10").bit_depth, Some(10));
    }

    #[test]
    fn pixel_formats_name_their_depth() {
        for (fmt, depth) in [
            ("yuv420p", Some(8)),
            ("yuvj420p", Some(8)),
            ("nv12", Some(8)),
            ("gbrp", Some(8)),
            ("yuv420p10le", Some(10)),
            ("yuv420p10be", Some(10)),
            ("yuv422p10le", Some(10)),
            ("yuv444p12le", Some(12)),
            ("yuva444p12le", Some(12)),
            ("gbrp10le", Some(10)),
            ("gray10le", Some(10)),
            ("p010le", Some(10)),
            ("p016le", Some(16)),
            ("rgb48le", None),
            ("nv20le", None),
            ("something", None),
            ("le", None),
        ] {
            assert_eq!(depth_of_pix_fmt(fmt), depth, "{fmt}");
        }
    }

    /// The raw depth, when given, wins over the pixel format, and is read
    /// as a number or as text.
    #[test]
    fn the_raw_depth_wins_and_reads_as_number_or_text() {
        let stream = |raw: &str| {
            let json = format!(
                r#"{{"streams": [{{"index": 0, "codec_type": "video", "codec_name": "h264",
                  "pix_fmt": "yuv420p" {raw}}}], "format": {{}}}}"#
            );
            parse_probe_json(&json).unwrap().streams[0].bit_depth
        };
        assert_eq!(stream(r#", "bits_per_raw_sample": "10""#), Some(10));
        assert_eq!(stream(r#", "bits_per_raw_sample": 10"#), Some(10));
        assert_eq!(stream(r#", "bits_per_raw_sample": "0""#), Some(8));
        assert_eq!(stream(r#", "bits_per_raw_sample": "N/A""#), Some(8));
        assert_eq!(stream(""), Some(8));
        // Odd values lose the fact, never the probe.
        assert_eq!(stream(r#", "bits_per_raw_sample": [10]"#), Some(8));
    }

    #[test]
    fn frame_rates_read_from_the_fraction() {
        assert_eq!(frame_rate_of("24000/1001"), Some(23.976));
        assert_eq!(frame_rate_of("30000/1001"), Some(29.97));
        assert_eq!(frame_rate_of("60000/1001"), Some(59.94));
        assert_eq!(frame_rate_of("25/1"), Some(25.0));
        assert_eq!(frame_rate_of("50"), Some(50.0));
        assert_eq!(frame_rate_of("0/0"), None);
        assert_eq!(frame_rate_of("1/0"), None);
        assert_eq!(frame_rate_of("90000/1"), None);
        assert_eq!(frame_rate_of("junk"), None);
        // A rate that rounds to 0 would break the column's CHECK.
        assert_eq!(frame_rate_of("1/3000"), None);
        assert_eq!(frame_rate_of("-25/1"), None);
        assert_eq!(frame_rate_of("1000/1"), Some(1000.0));
        assert_eq!(frame_rate_of("1/1000"), Some(0.001));
        // No average: the base rate.
        let json = r#"{"streams": [{"index": 0, "codec_type": "video",
          "avg_frame_rate": "0/0", "r_frame_rate": "24/1"}], "format": {}}"#;
        assert_eq!(
            parse_probe_json(json).unwrap().streams[0].frame_rate,
            Some(24.0)
        );
    }

    /// The display matrix's turn as ffprobe gives it, or an older
    /// ffprobe's clockwise `rotate` tag turned round; kept in
    /// (-180, 180].
    #[test]
    fn rotation_reads_the_matrix_or_the_old_tag() {
        let turn = |extra: &str| {
            let json = format!(
                r#"{{"streams": [{{"index": 0, "codec_type": "video" {extra}}}], "format": {{}}}}"#
            );
            parse_probe_json(&json).unwrap().streams[0].rotation
        };
        let matrix = |r: &str| {
            format!(
                r#", "side_data_list": [{{"side_data_type": "Display Matrix", "rotation": {r}}}]"#
            )
        };
        assert_eq!(turn(&matrix("-90")), Some(-90));
        assert_eq!(turn(&matrix("90")), Some(90));
        assert_eq!(turn(&matrix("-180")), Some(180));
        assert_eq!(turn(&matrix("270")), Some(-90));
        assert_eq!(turn(&matrix("89.6")), Some(90));
        assert_eq!(turn(&matrix("\"junk\"")), Some(0));
        assert_eq!(turn(r#", "tags": {"rotate": "90"}"#), Some(-90));
        assert_eq!(turn(r#", "tags": {"rotate": "180"}"#), Some(180));
        assert_eq!(turn(""), Some(0));
        // The matrix wins over the tag.
        assert_eq!(
            turn(&format!(r#"{}, "tags": {{"rotate": "90"}}"#, matrix("90"))),
            Some(90)
        );
    }

    #[test]
    fn dolby_vision_values_outside_the_record_are_unknown() {
        let record = |profile: &str, compat: &str| {
            let json = format!(
                r#"{{"streams": [{{"index": 0, "codec_type": "video", "side_data_list": [
                  {{"side_data_type": "DOVI configuration record",
                    "dv_profile": {profile}, "dv_bl_signal_compatibility_id": {compat}}}]}}],
                  "format": {{}}}}"#
            );
            let s = &parse_probe_json(&json).unwrap().streams[0];
            (s.dv_profile, s.dv_compat)
        };
        assert_eq!(record("8", "4"), (Some(8), Some(4)));
        assert_eq!(record("20", "0"), (Some(20), Some(0)));
        assert_eq!(record("128", "16"), (None, None));
        assert_eq!(record("-1", "1.5"), (None, None));
        assert_eq!(record("\"5\"", "\"0\""), (Some(5), Some(0)));
    }

    /// R8: a probe that outlasts its limit is stopped, and is an error.
    #[tokio::test]
    async fn a_probe_that_hangs_is_stopped() {
        let started = std::time::Instant::now();
        let err = run_tool("sleep", ["30"], Duration::from_millis(200))
            .await
            .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            err.describe("ffprobe", "sleep"),
            "ffprobe took more than 200 ms and was stopped"
        );
        let err = run_tool("parlour-no-such-tool", ["x"], Duration::from_secs(1))
            .await
            .unwrap_err();
        assert!(
            err.describe("ffprobe", "parlour-no-such-tool")
                .starts_with("could not run ffprobe (parlour-no-such-tool): "),
            "{err:?}"
        );
    }
}

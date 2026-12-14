//! Parlour playback decision engine (Milestone 1.6, P1 + P6).
//!
//! A **pure decision function**: given the file's probe facts and
//! what the client plays, decide how a video plays, with a reason the
//! UI can show. Quality is never a setting (D46): no per-profile
//! bitrate cap enters the plan.
//!
//! What the client plays is its own report (T23, D60): the device tests
//! itself and sends the result with playback-info, read into
//! [`DeviceCaps`]. A client that sends none is planned from its kind's
//! static table, as before ([`DeviceCaps::table`]: [`WEB_CAPS`],
//! [`NATIVE_CAPS`]).
//!
//! Stage A (T22, STREAMING.md S-2) plans one transcode: when only the
//! sound is outside the client's set, the video is copied and the
//! sound converted to AAC. When the video is outside it, the plan
//! names the video transcode the file needs, and the server refuses it
//! with [`video_refusal`] until Stage B builds a video transcoder.
//!
//! AB10: audio-only media (book tracks) has its own explicit
//! profiles, [`AudioProfile`], and [`decide_audio`] does plan a
//! Transcode — to AAC, the one codec every profile plays. Video is
//! unchanged.
//!
//! Also here: the subtitle auto-pick rules (P6) and the segment
//! precedence rule (SEG1), pure so the server and future clients
//! agree on them.

use parlour_core::{
    ClientKind, MediaSegment, PlaybackAction, PlaybackPlan, PlaybackReason, SegmentKind,
};

/// Probe facts about one media file (from `media_streams`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFacts {
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    /// Overall bit rate of the file, kbps, when known.
    pub bitrate_kbps: Option<i64>,
    /// The first video stream's HDR format as the catalog names it
    /// (`HDR10`, `HLG`, `Dolby Vision`), or `None` for SDR (T23).
    pub hdr_format: Option<String>,
    /// Its bits per sample (T29). `None` when the probe couldn't tell,
    /// and for a file no probe since T29 has read.
    pub bit_depth: Option<i32>,
    /// Its Dolby Vision configuration record, when it has one (T29): the
    /// profile, and the base layer's compatibility id. That id is 0 when
    /// the base layer is for Dolby Vision screens only (profile 5), 1
    /// HDR10, 2 SDR, 4 HLG and 6 Ultra HD Blu-ray HDR10.
    pub dv_profile: Option<i32>,
    pub dv_compat: Option<i32>,
}

/// What a client family plays: the static table [`DeviceCaps::table`]
/// reads for a client that sends no report (T23, D60). Never guessed
/// from a User-Agent: the client declares its kind.
#[derive(Debug, Clone, Copy)]
pub struct ClientCaps {
    pub containers: &'static [&'static str],
    pub video_codecs: &'static [&'static str],
    pub audio_codecs: &'static [&'static str],
}

/// Browser `<video>`, for a browser that sends no report. Since T23
/// (D60) the web player reports what its browser really plays, so this
/// is only the fallback. The sets are deliberately generous:
/// Chromium, Firefox and Safari between them cover these in an MP4 or
/// WebM wrapper. AC-3, E-AC-3 and HEVC are in it although not every
/// browser plays them.
pub const WEB_CAPS: ClientCaps = ClientCaps {
    containers: &["mp4", "m4v", "webm", "mov"],
    video_codecs: &["h264", "hevc", "vp9", "av1", "vp8"],
    audio_codecs: &[
        "aac", "mp3", "opus", "vorbis", "flac", "ac3", "eac3", "alac",
    ],
};

/// Native-app clients play essentially anything the OS ships; for an
/// app that sends no report, the same generous table with MKV added.
/// An app reports from the OS (T23, D60), and this stays the fallback.
pub const NATIVE_CAPS: ClientCaps = ClientCaps {
    containers: &[
        "mp4", "m4v", "webm", "mov", "matroska", "mkv", "avi", "ts", "m2ts",
    ],
    video_codecs: &[
        "h264",
        "hevc",
        "vp9",
        "av1",
        "vp8",
        "mpeg2video",
        "mpeg4",
        "vc1",
    ],
    audio_codecs: &[
        "aac",
        "mp3",
        "opus",
        "vorbis",
        "flac",
        "ac3",
        "eac3",
        "alac",
        "dts",
        "truehd",
        "pcm_s16le",
    ],
};

pub fn caps_for(client: ClientKind) -> ClientCaps {
    match client {
        ClientKind::Web => WEB_CAPS,
        _ => NATIVE_CAPS,
    }
}

/// Whether `set` names `value`, case-blind.
fn contains<S: AsRef<str>>(set: &[S], value: &str) -> bool {
    set.iter().any(|v| v.as_ref().eq_ignore_ascii_case(value))
}

/// Where a client's [`DeviceCaps`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapsSource {
    /// The client tested itself and sent the result (T23, D60).
    Report,
    /// It sent nothing, so its kind's static table stands in.
    Table,
}

/// One container a client opens as a file, with the codecs that play
/// in it: a direct-play claim (T23). Names are ffprobe's, in lower
/// case: the container as the catalog stores it, and the codecs as
/// ffprobe's `codec_name`. `mp4` covers the catalog's `mov`, and `webm`
/// is a WebM file ([`container_for_plan`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFormat {
    pub container: String,
    pub video: Vec<String>,
    pub audio: Vec<String>,
}

/// What one client plays (T23, D60): what [`decide`] plans from.
///
/// - `direct`: the files it plays as they are, by container.
/// - `hls_video` and `hls_audio`: what it decodes in Parlour's HLS, the
///   fMP4 segments a remux makes. A remux copies the video, and copies
///   the sound or converts it to AAC. The sound is in MP4 there,
///   whatever the source's container, so a browser tests it as
///   `audio/mp4`.
/// - `ten_bit`: the video codecs it decodes at 10 bits. Video of more
///   than 8 bits needs its codec here (T29); a report can't say more, so
///   12-bit video asks the same.
/// - `hdr`: the HDR formats it shows as HDR (`hdr10`, `hlg`,
///   `dolby_vision`). The plan uses it for one thing (T29): Dolby Vision
///   whose base layer is for Dolby Vision screens only (profile 5) plays
///   only where `dolby_vision` is listed. Otherwise there is no tone
///   mapping until T4. Now Playing shows it ([`shows_hdr`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCaps {
    pub direct: Vec<FileFormat>,
    pub hls_video: Vec<String>,
    pub hls_audio: Vec<String>,
    pub ten_bit: Vec<String>,
    pub hdr: Vec<String>,
    pub source: CapsSource,
}

impl DeviceCaps {
    /// For a client that sends no report: its kind's table, planned as
    /// before T23. Every container in the table opens with every codec
    /// in it, HLS carries them all, and each decodes at 10 bits. The
    /// tables say nothing about HDR screens.
    pub fn table(client: ClientKind) -> Self {
        let caps = caps_for(client);
        let names = |set: &[&str]| set.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        Self {
            direct: caps
                .containers
                .iter()
                .map(|c| FileFormat {
                    container: c.to_string(),
                    video: names(caps.video_codecs),
                    audio: names(caps.audio_codecs),
                })
                .collect(),
            hls_video: names(caps.video_codecs),
            hls_audio: names(caps.audio_codecs),
            ten_bit: names(caps.video_codecs),
            hdr: Vec::new(),
            source: CapsSource::Table,
        }
    }
}

/// Whether a file the catalog stores as `container` opens as a
/// `claimed` container. The catalog keeps ffprobe's first format name,
/// so an MP4 is `mov` (ffprobe's `mov,mp4,m4a,…`) and opens as `mp4`.
fn opens_as(claimed: &str, container: &str) -> bool {
    claimed.eq_ignore_ascii_case(container)
        || (container.eq_ignore_ascii_case("mov") && claimed.eq_ignore_ascii_case("mp4"))
}

/// The container [`decide`] plans a file with: the catalog's, except
/// that a WebM file is `webm`. ffprobe names WebM and Matroska alike
/// (`matroska,webm`), and the catalog keeps the first name, so the
/// file's extension tells them apart (T23).
pub fn container_for_plan(stored: Option<&str>, path: &str) -> Option<String> {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    match stored {
        Some(c) if c.eq_ignore_ascii_case("matroska") && ext.eq_ignore_ascii_case("webm") => {
            Some("webm".to_string())
        }
        other => other.map(str::to_string),
    }
}

/// An HDR format's name without case, spaces or punctuation, so the
/// catalog's labels (`HDR10`, `Dolby Vision`) match a report's (`hdr10`,
/// `dolby_vision`).
fn hdr_key(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether the client must decode the video at 10 bits (T29): when its
/// depth is above 8. A file whose depth the catalog doesn't know is held
/// to the rule from before T29 (D64): HDR10 (PQ) and Dolby Vision are
/// 10-bit, and HLG isn't assumed to be, because some cameras record it
/// at 8 bits.
fn needs_ten_bit(facts: &FileFacts) -> bool {
    match facts.bit_depth {
        Some(depth) => depth > 8,
        None => matches!(
            facts.hdr_format.as_deref().map(hdr_key).as_deref(),
            Some("hdr10" | "dolbyvision")
        ),
    }
}

/// Whether the video is Dolby Vision whose base layer only a Dolby
/// Vision screen shows (T29): compatibility id 0, as in profile 5. Any
/// other screen shows its colours wrong, where profiles 7 and 8 carry an
/// HDR10, SDR or HLG picture for it. A record whose id the probe
/// couldn't read is planned as before T29.
fn needs_dolby_vision(facts: &FileFacts) -> bool {
    facts.dv_compat == Some(0)
}

/// Whether the client says it shows Dolby Vision. The tables don't say,
/// so a client that sent no report doesn't (T29).
fn shows_dolby_vision(caps: &DeviceCaps) -> bool {
    caps.hdr.iter().any(|h| hdr_key(h) == "dolbyvision")
}

/// Whether the client shows the file's HDR as HDR: `None` for an SDR
/// file, and for a client that sent no report, because the tables don't
/// say (T23). Now Playing shows it. The plan depends on it only for
/// Dolby Vision profile 5 ([`decide`]) until T4 maps HDR to SDR.
pub fn shows_hdr(caps: &DeviceCaps, hdr_format: Option<&str>) -> Option<bool> {
    let key = hdr_key(hdr_format?);
    if caps.source == CapsSource::Table {
        return None;
    }
    Some(caps.hdr.iter().any(|h| hdr_key(h) == key))
}

/// What the client shows when its report says it doesn't show the
/// file's HDR ([`shows_hdr`] is `Some(false)`), for Now Playing (T29).
/// Dolby Vision that it doesn't show plays as its base layer: `HDR10`
/// for compatibility ids 1 and 6 (profiles 8.1 and 7), and `HLG` for 4
/// (8.4), when the report lists them. Otherwise `SDR`, as for any HDR
/// the client doesn't list, and for Dolby Vision whose base layer the
/// catalog doesn't know. `None` whenever [`shows_hdr`] isn't
/// `Some(false)`.
pub fn hdr_shown_as(caps: &DeviceCaps, facts: &FileFacts) -> Option<&'static str> {
    if shows_hdr(caps, facts.hdr_format.as_deref()) != Some(false) {
        return None;
    }
    let lists = |key: &str| caps.hdr.iter().any(|h| hdr_key(h) == key);
    Some(match facts.dv_compat {
        Some(1 | 6) if lists("hdr10") => "HDR10",
        Some(4) if lists("hlg") => "HLG",
        _ => "SDR",
    })
}

/// Decide the plan for one video file and client (Stage A: T22, T23,
/// T29). The first video and first audio stream decide, as they are the
/// ones a remux carries. In order:
///
/// | the client | plan |
/// |---|---|
/// | doesn't show Dolby Vision, and the video is Dolby Vision for Dolby Vision screens only | Transcode, `HdrToneMap`: refused for now (below) |
/// | opens the file's container with both its codecs | DirectPlay, `Direct` |
/// | doesn't decode the video in HLS | Transcode, `VideoCodecUnsupported`: refused for now (below) |
/// | decodes the video in HLS, but not the sound | Transcode, `AudioCodecUnsupported`: the video copied and the sound converted to AAC, into HLS |
/// | decodes both in HLS | Remux, `ContainerUnsupported`: both streams copied into HLS |
///
/// Video of more than 8 bits needs its codec in the client's `ten_bit`
/// too, both to play the file and in HLS; when the catalog doesn't know
/// the depth, HDR10 and Dolby Vision count as 10-bit ([`needs_ten_bit`]).
/// A codec the probe didn't name counts as playable. A file with no
/// sound has nothing to convert.
///
/// A video the client can't decode or show needs a video transcode. The
/// plan says so, but there is no video transcoder until Stage B, so the
/// server refuses the plan and tells the viewer why ([`video_refusal`]).
/// A copy can't help: it carries the same video.
pub fn decide(facts: &FileFacts, caps: &DeviceCaps) -> PlaybackPlan {
    if needs_dolby_vision(facts) && !shows_dolby_vision(caps) {
        return PlaybackPlan {
            action: PlaybackAction::Transcode,
            reason: PlaybackReason::HdrToneMap,
        };
    }
    let ten_bit = needs_ten_bit(facts);
    let video_in = |set: &[String]| match facts.video_codec.as_deref() {
        None => true,
        Some(c) => contains(set, c) && (!ten_bit || contains(&caps.ten_bit, c)),
    };
    let sound_in = |set: &[String]| {
        facts
            .audio_codec
            .as_deref()
            .map(|c| contains(set, c))
            .unwrap_or(true)
    };
    let container = facts.container.as_deref().unwrap_or("");
    if caps
        .direct
        .iter()
        .any(|f| opens_as(&f.container, container) && video_in(&f.video) && sound_in(&f.audio))
    {
        return PlaybackPlan::direct();
    }
    let (action, reason) = if !video_in(&caps.hls_video) {
        (
            PlaybackAction::Transcode,
            PlaybackReason::VideoCodecUnsupported,
        )
    } else if !sound_in(&caps.hls_audio) {
        (
            PlaybackAction::Transcode,
            PlaybackReason::AudioCodecUnsupported,
        )
    } else {
        (PlaybackAction::Remux, PlaybackReason::ContainerUnsupported)
    };
    PlaybackPlan { action, reason }
}

/// What a viewer is told when [`decide`] planned a video transcode,
/// which the server refuses until Stage B can transcode video (T22).
/// Worded like [`live_refusal`], it names the rule that refused (T29):
///
/// - `HdrToneMap`: Dolby Vision for Dolby Vision screens only, on a
///   client that doesn't say it shows Dolby Vision;
/// - `VideoCodecUnsupported`, the codec decoded but not at the video's
///   depth: video of more than 8 bits, which the client decodes only at
///   8 bits;
/// - otherwise: the codec, which the client can't decode.
///
/// An HDR video names its format (T23). `None` for the codec (one the
/// probe didn't name) can't come from [`decide`], but reads plainly
/// too.
pub fn video_refusal(
    facts: &FileFacts,
    caps: &DeviceCaps,
    reason: PlaybackReason,
    client: ClientKind,
) -> String {
    let player = match client {
        ClientKind::Web => "the web player",
        _ => "this app",
    };
    let video = match (reason, facts.video_codec.as_deref()) {
        (PlaybackReason::HdrToneMap, _) => {
            let dolby_vision = match facts.dv_profile {
                Some(profile) => format!("Dolby Vision profile {profile}"),
                None => "Dolby Vision".to_string(),
            };
            format!(
                "is {dolby_vision}, which only a Dolby Vision screen shows in its true \
                 colours, and {player} didn't report one"
            )
        }
        (_, Some(codec)) => {
            let hdr = facts
                .hdr_format
                .as_deref()
                .map(|h| format!(" in {h}"))
                .unwrap_or_default();
            if contains(&caps.hls_video, codec) && needs_ten_bit(facts) {
                let depth = facts.bit_depth.unwrap_or(10);
                format!(
                    "is {depth}-bit {}{hdr}, which {player} decodes only at 8 bits",
                    codec_label(codec)
                )
            } else {
                format!(
                    "is {}{hdr}, which {player} can't decode",
                    codec_label(codec)
                )
            }
        }
        (_, None) => format!("isn't in a format {player} can decode"),
    };
    format!("This file's video {video}. Parlour can't convert video until transcoding arrives.")
}

// ---------------------------------------------------------------------
// Audio capability profiles and the AAC fallback (AB10, CL5's
// profiles; `docs/AUDIOBOOKS-PODCASTS.md`, "Transcode fallback and
// audio profiles (AB10)")

/// What a client plays directly for **audio-only** media (book tracks;
/// podcast episodes later). The same explicit-profile rule as video
/// (ARCHITECTURE §4): the client names its profile, nothing is sniffed.
///
/// Unlike [`ClientCaps`], a profile lists **pairs**: each container
/// (ffprobe's first `format_name` token, as the catalog stores it) with
/// the codecs that play in it, so "Opus in Ogg" and "Opus in MP4" are
/// different claims. A codec only goes in when a source says the player
/// decodes it in that container on every version the profile covers;
/// anything uncertain falls back, because a needless conversion costs a
/// short wait while a wrong "direct" costs a book that doesn't play.
#[derive(Debug, Clone, Copy)]
pub struct AudioProfile {
    /// The profile's name on the wire (`?client=`'s family).
    pub name: &'static str,
    pub formats: &'static [(&'static str, &'static [&'static str])],
}

/// The 16- and 8-bit PCM that every WAV player handles.
const WAV_PCM: &[&str] = &["pcm_s16le", "pcm_u8"];

/// Browsers (`<audio>`): only what Chrome, Firefox and Safari on macOS
/// and iOS all play. Ogg Opus/Vorbis reached Safari only in 18.4, FLAC on
/// iOS Safari is disputed, ALAC is Safari-only: all of those convert.
/// Raw ADTS `.aac` is copied into MP4 for exact seeking.
pub const WEB_AUDIO: AudioProfile = AudioProfile {
    name: "web",
    formats: &[("mov", &["aac"]), ("mp3", &["mp3"]), ("wav", WAV_PCM)],
};

/// Android's Media3 ExoPlayer with the platform decoders only (no FFmpeg
/// or FLAC extension): phones and Android TV / Fire TV, from Android 5.0
/// (API 21; Fire OS 5 is API 22). No ALAC, AC-3 or WMA; ADTS is copied
/// because ExoPlayer seeks it only with constant-bitrate seeking switched
/// on.
///
/// CL5: **no FLAC**, in `.flac` or in Ogg. Media3's supported-formats
/// page says its FLAC extractor needs a platform FLAC decoder, which is
/// "required from API level 27"; Fire OS 5 and 6 sticks are API 22 and
/// 25, and the Android app's floor isn't set (AUDIOBOOKS-PODCASTS.md,
/// "Audio capability profiles (CL5)", reading 1).
pub const ANDROID_AUDIO: AudioProfile = AudioProfile {
    name: "android",
    formats: &[
        ("mov", &["aac"]),
        ("mp3", &["mp3"]),
        ("ogg", &["opus", "vorbis"]),
        ("wav", WAV_PCM),
    ],
};

/// Apple's AVPlayer (iOS, iPadOS, tvOS): no Ogg container at all, so
/// Opus and Vorbis convert; ALAC plays. CL5 found no Apple source that
/// contradicts it, and none that confirms every pair for files rather
/// than HLS: what still rests on general knowledge is the iOS app's
/// first device check (CL5, reading 2).
pub const APPLE_AUDIO: AudioProfile = AudioProfile {
    name: "apple",
    formats: &[
        ("mov", &["aac", "alac"]),
        ("mp3", &["mp3"]),
        ("flac", &["flac"]),
        ("wav", WAV_PCM),
    ],
};

pub fn audio_profile_for(client: ClientKind) -> AudioProfile {
    match client {
        ClientKind::Web => WEB_AUDIO,
        ClientKind::AndroidPhone | ClientKind::AndroidTv => ANDROID_AUDIO,
        ClientKind::Ios | ClientKind::TvOs => APPLE_AUDIO,
    }
}

/// The codec every profile plays, and so the one the fallback makes.
pub const FALLBACK_AUDIO_CODEC: &str = "aac";

/// Decide one audio track for a profile:
///
/// - the container and codec are a pair the profile lists → direct play;
/// - the codec is AAC in a container it doesn't list → remux (the AAC is
///   copied into MP4 untouched), reason `ContainerUnsupported`;
/// - any other codec the profile doesn't list in that container →
///   transcode to AAC, reason `CodecUnsupported` when the profile lists
///   the codec nowhere, `ContainerUnsupported` when it does elsewhere.
///
/// A track whose codec the probe didn't find plays as it is, as an
/// unknown codec does for video: there is nothing to convert from.
pub fn decide_audio(
    container: Option<&str>,
    codec: Option<&str>,
    client: ClientKind,
) -> PlaybackPlan {
    let profile = audio_profile_for(client);
    let Some(codec) = codec else {
        return PlaybackPlan::direct();
    };
    let container = container.unwrap_or("");
    let plays_in = |c: &str| {
        profile
            .formats
            .iter()
            .any(|(k, codecs)| k.eq_ignore_ascii_case(c) && contains(codecs, codec))
    };
    if plays_in(container) {
        return PlaybackPlan::direct();
    }
    if codec.eq_ignore_ascii_case(FALLBACK_AUDIO_CODEC) {
        return PlaybackPlan {
            action: PlaybackAction::Remux,
            reason: PlaybackReason::ContainerUnsupported,
        };
    }
    let codec_known = profile
        .formats
        .iter()
        .any(|(_, codecs)| contains(codecs, codec));
    PlaybackPlan {
        action: PlaybackAction::Transcode,
        reason: if codec_known {
            PlaybackReason::ContainerUnsupported
        } else {
            PlaybackReason::CodecUnsupported
        },
    }
}

// ---------------------------------------------------------------------
// Live TV (LTV6, D44): which channels a client can watch

/// What the browser's live player decodes from Parlour's live stream:
/// HLS with MPEG-TS segments, its streams copied, never converted (D44;
/// there is no transcode until Phase 2's T3). Narrower than
/// [`WEB_CAPS`] on purpose: those name what *some* browser plays in a
/// file, while a live channel copied into TS segments has to play in
/// hls.js on every browser the web player supports. So H.264 video, and
/// AAC or MP3 audio; MPEG-2 video (US over-the-air TV), HEVC and AC-3
/// are refused with the reason (TODO.md Phase 13, reading 9).
pub const LIVE_WEB_VIDEO: &[&str] = &["h264"];
pub const LIVE_WEB_AUDIO: &[&str] = &["aac", "mp3"];

/// A friendly name for a codec as ffmpeg reports it.
pub fn codec_label(codec: &str) -> String {
    match codec.to_ascii_lowercase().as_str() {
        "h264" => "H.264".into(),
        "hevc" => "HEVC (H.265)".into(),
        "mpeg2video" => "MPEG-2".into(),
        "mpeg4" => "MPEG-4 Part 2".into(),
        "vc1" => "VC-1".into(),
        "ac3" => "AC-3 (Dolby Digital)".into(),
        "eac3" => "E-AC-3 (Dolby Digital Plus)".into(),
        "mp2" => "MPEG audio layer II".into(),
        "aac_latm" => "AAC in LATM".into(),
        other => other.to_ascii_uppercase(),
    }
}

/// Why `client` can't watch a live channel whose first video and audio
/// streams are `video` and `audio` (ffmpeg's codec names), or `None`
/// when it can. A stream the input lacks (a radio channel's video)
/// passes. The web player uses [`LIVE_WEB_VIDEO`] / [`LIVE_WEB_AUDIO`];
/// a native client declares its kind, and gets [`NATIVE_CAPS`]' sets.
pub fn live_refusal(
    video: Option<&str>,
    audio: Option<&str>,
    client: ClientKind,
) -> Option<String> {
    let (video_ok, audio_ok, player): (&[&str], &[&str], &str) = match client {
        ClientKind::Web => (LIVE_WEB_VIDEO, LIVE_WEB_AUDIO, "the web player"),
        _ => (
            NATIVE_CAPS.video_codecs,
            NATIVE_CAPS.audio_codecs,
            "this app",
        ),
    };
    let bad_video = video.filter(|c| !contains(video_ok, c));
    let bad_audio = audio.filter(|c| !contains(audio_ok, c));
    let what = match (bad_video, bad_audio) {
        (None, None) => return None,
        (Some(v), None) => format!("video is {}", codec_label(v)),
        (None, Some(a)) => format!("sound is {}", codec_label(a)),
        (Some(v), Some(a)) => format!(
            "video is {} and its sound is {}",
            codec_label(v),
            codec_label(a)
        ),
    };
    Some(format!(
        "This channel's {what}, which {player} can't decode. Parlour copies live channels as \
         they are and can't convert them until transcoding arrives (Phase 2)."
    ))
}

// ---------------------------------------------------------------------
// Subtitle auto-pick (P6)

/// The subtitle-relevant facts of one track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleChoice {
    pub language: Option<String>,
    pub is_forced: bool,
    pub is_default: bool,
    /// Text tracks only — picture subs can't be served as WebVTT.
    pub is_text: bool,
}

/// Pick the subtitle track index to enable by default, or None.
///
/// Rules (Emby/Jellyfin-shaped, simplified):
/// - mode "never" → None
/// - mode "always" → best track in the profile's subtitle
///   language; if none matches, the default track; else first
///   text track
/// - mode "auto" → a *forced* track in the profile's audio
///   language (foreign-dialogue case); otherwise None
///
/// Only text tracks are eligible (picture subs need burn-in,
/// Phase 2).
pub fn pick_subtitle(
    tracks: &[SubtitleChoice],
    mode: &str,
    subtitle_lang: Option<&str>,
    audio_lang: Option<&str>,
) -> Option<usize> {
    let lang_eq = |track: &SubtitleChoice, lang: Option<&str>| -> bool {
        match (track.language.as_deref(), lang) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    };
    match mode {
        "never" => None,
        "always" => tracks
            .iter()
            .position(|t| t.is_text && lang_eq(t, subtitle_lang))
            .or_else(|| tracks.iter().position(|t| t.is_text && t.is_default))
            .or_else(|| tracks.iter().position(|t| t.is_text)),
        // "auto" and anything unknown
        _ => tracks
            .iter()
            .position(|t| t.is_text && t.is_forced && lang_eq(t, audio_lang)),
    }
}

// ---------------------------------------------------------------------
// Segment precedence (SEG1, D15; floor and heuristic order D17/D18;
// the editor's "no segment here" marker D21)

/// The lowest confidence an *automatic* segment row may have and
/// still be handed to a player (D17). Heuristic rows are stored at
/// 0.5, so they never pass it. Manual rows are exempt (D18): an
/// admin's edit always wins, whatever its stored confidence.
pub const PLAYBACK_CONFIDENCE_FLOOR: f32 = 0.6;

/// Reduce an item's stored segment rows to what the player gets:
/// **at most one segment per kind**, ordered by start time.
///
/// - A kind in `marked_none` gets no segment at all: an admin
///   deleted its detected segment in the editor (SEG4), which stores
///   a manual "no segment of this kind here" marker (D21). Like any
///   manual edit it beats every automatic source, including rows a
///   later detection run writes.
/// - A manual row always wins over every automatic source (D15),
///   whatever its stored confidence (D18).
/// - Automatic rows below [`PLAYBACK_CONFIDENCE_FLOOR`] are never
///   served (D17) — a guess is no segment.
/// - Otherwise the automatic row with the highest confidence wins;
///   on a tie, the earlier detector in D17's order (chapters, then
///   fingerprint, then heuristic).
/// - Rows that cannot be a span (`end_ms <= start_ms`, negative
///   start) are ignored rather than handed to a player.
pub fn effective_segments(rows: &[MediaSegment], marked_none: &[SegmentKind]) -> Vec<MediaSegment> {
    // Lower rank = preferred.
    fn source_rank(seg: &MediaSegment) -> u8 {
        match seg.source {
            parlour_core::SegmentSource::Manual => 0,
            parlour_core::SegmentSource::Chapters => 1,
            parlour_core::SegmentSource::Fingerprint => 2,
            parlour_core::SegmentSource::Heuristic => 3,
        }
    }
    fn servable(seg: &MediaSegment) -> bool {
        seg.start_ms >= 0
            && seg.end_ms > seg.start_ms
            && (seg.source.is_manual() || seg.confidence >= PLAYBACK_CONFIDENCE_FLOOR)
    }
    fn better(a: &MediaSegment, b: &MediaSegment) -> bool {
        match (a.source.is_manual(), b.source.is_manual()) {
            (true, false) => return true,
            (false, true) => return false,
            _ => {}
        }
        if a.confidence != b.confidence {
            return a.confidence > b.confidence;
        }
        source_rank(a) < source_rank(b)
    }

    let mut best: Vec<MediaSegment> = Vec::new();
    for row in rows
        .iter()
        .filter(|r| servable(r) && !marked_none.contains(&r.kind))
    {
        match best.iter_mut().find(|b| b.kind == row.kind) {
            Some(current) if better(row, current) => *current = *row,
            Some(_) => {}
            None => best.push(*row),
        }
    }
    best.sort_by_key(|s| (s.start_ms, s.kind));
    best
}

/// The segment of `kind` that contains `position_ms`, if any —
/// what SEG5's Skip button asks about.
pub fn segment_at(
    segments: &[MediaSegment],
    kind: SegmentKind,
    position_ms: i64,
) -> Option<&MediaSegment> {
    segments
        .iter()
        .find(|s| s.kind == kind && s.start_ms <= position_ms && position_ms < s.end_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(container: &str, video: &str, audio: &str) -> FileFacts {
        FileFacts {
            container: Some(container.into()),
            video_codec: Some(video.into()),
            audio_codec: Some(audio.into()),
            ..FileFacts::default()
        }
    }

    fn table(client: ClientKind) -> DeviceCaps {
        DeviceCaps::table(client)
    }

    #[test]
    fn live_channels_the_web_player_can_and_cannot_watch() {
        assert_eq!(
            live_refusal(Some("h264"), Some("aac"), ClientKind::Web),
            None
        );
        assert_eq!(
            live_refusal(Some("H264"), Some("mp3"), ClientKind::Web),
            None
        );
        // A radio channel: no video.
        assert_eq!(live_refusal(None, Some("aac"), ClientKind::Web), None);
        // US over-the-air (reading 9): MPEG-2 and AC-3, both named.
        let why = live_refusal(Some("mpeg2video"), Some("ac3"), ClientKind::Web).unwrap();
        assert!(why.contains("MPEG-2") && why.contains("AC-3"), "{why}");
        assert!(
            why.contains("web player") && why.contains("transcoding"),
            "{why}"
        );
        let why = live_refusal(Some("hevc"), Some("aac"), ClientKind::Web).unwrap();
        assert!(why.starts_with("This channel's video is HEVC"), "{why}");
        let why = live_refusal(Some("h264"), Some("eac3"), ClientKind::Web).unwrap();
        assert!(why.starts_with("This channel's sound is E-AC-3"), "{why}");
        // A native client declares itself and gets the native sets.
        assert_eq!(
            live_refusal(Some("mpeg2video"), Some("ac3"), ClientKind::AndroidTv),
            None
        );
        assert!(live_refusal(Some("theora"), None, ClientKind::Ios).is_some());
    }

    #[test]
    fn mp4_h264_aac_direct_plays_on_web() {
        let plan = decide(&facts("mp4", "h264", "aac"), &table(ClientKind::Web));
        assert_eq!(plan, PlaybackPlan::direct());
    }

    #[test]
    fn mkv_with_good_codecs_remuxes_for_container() {
        let plan = decide(&facts("matroska", "h264", "aac"), &table(ClientKind::Web));
        assert_eq!(plan.action, PlaybackAction::Remux);
        assert_eq!(plan.reason, PlaybackReason::ContainerUnsupported);
    }

    #[test]
    fn mkv_direct_plays_on_native() {
        let plan = decide(
            &facts("matroska", "h264", "aac"),
            &table(ClientKind::AndroidTv),
        );
        assert_eq!(plan.action, PlaybackAction::DirectPlay);
    }

    /// T22: every row of `decide`'s table, for the browser and an app.
    /// Since T23 these are the fallback tables', for a client that sends
    /// no report: every row is as it was.
    #[test]
    fn the_stage_a_table() {
        use PlaybackAction::{DirectPlay, Remux, Transcode};
        use PlaybackReason::{
            AudioCodecUnsupported as Sound, ContainerUnsupported as Container, Direct,
            VideoCodecUnsupported as Video,
        };
        /// Client, container, video, sound: the plan.
        type Row = (
            ClientKind,
            Option<&'static str>,
            Option<&'static str>,
            Option<&'static str>,
            PlaybackAction,
            PlaybackReason,
        );
        let web = ClientKind::Web;
        let app = ClientKind::AndroidTv;
        #[rustfmt::skip]
        let rows: &[Row] = &[
            // Video plays, sound plays: the container decides.
            (web, Some("mp4"), Some("h264"), Some("aac"), DirectPlay, Direct),
            (web, Some("mov"), Some("h264"), Some("aac"), DirectPlay, Direct),
            (web, Some("matroska"), Some("h264"), Some("aac"), Remux, Container),
            (web, Some("avi"), Some("h264"), Some("mp3"), Remux, Container),
            // Video plays, sound doesn't: converted, whatever the container.
            (web, Some("matroska"), Some("h264"), Some("dts"), Transcode, Sound),
            (web, Some("matroska"), Some("hevc"), Some("truehd"), Transcode, Sound),
            (web, Some("mp4"), Some("h264"), Some("dts"), Transcode, Sound),
            (web, Some("matroska"), Some("H264"), Some("DTS"), Transcode, Sound),
            (web, Some("matroska"), Some("h264"), Some("pcm_s16le"), Transcode, Sound),
            // Video doesn't play: the video decides, whatever else.
            (web, Some("mp4"), Some("mpeg2video"), Some("aac"), Transcode, Video),
            (web, Some("matroska"), Some("vc1"), Some("aac"), Transcode, Video),
            (web, Some("matroska"), Some("vc1"), Some("truehd"), Transcode, Video),
            (web, Some("avi"), Some("mpeg4"), Some("mp3"), Transcode, Video),
            // What the probe didn't name counts as playable; no sound is fine.
            (web, Some("mp4"), None, None, DirectPlay, Direct),
            (web, Some("matroska"), Some("h264"), None, Remux, Container),
            (web, None, Some("h264"), Some("aac"), Remux, Container),
            // An app declares itself and gets the native sets.
            (app, Some("matroska"), Some("h264"), Some("dts"), DirectPlay, Direct),
            (app, Some("matroska"), Some("vc1"), Some("truehd"), DirectPlay, Direct),
            (app, Some("asf"), Some("h264"), Some("aac"), Remux, Container),
            (app, Some("matroska"), Some("h264"), Some("wmapro"), Transcode, Sound),
            (app, Some("asf"), Some("wmv3"), Some("wmapro"), Transcode, Video),
        ];
        for &(client, container, video, audio, action, reason) in rows {
            let file = FileFacts {
                container: container.map(str::to_string),
                video_codec: video.map(str::to_string),
                audio_codec: audio.map(str::to_string),
                ..FileFacts::default()
            };
            assert_eq!(
                decide(&file, &table(client)),
                PlaybackPlan { action, reason },
                "{client:?} {container:?} {video:?} {audio:?}"
            );
        }
    }

    #[test]
    fn a_video_the_client_cant_decode_is_refused_in_plain_words() {
        let codec = PlaybackReason::VideoCodecUnsupported;
        let web = table(ClientKind::Web);
        assert_eq!(
            video_refusal(
                &facts("matroska", "vc1", "aac"),
                &web,
                codec,
                ClientKind::Web
            ),
            "This file's video is VC-1, which the web player can't decode. Parlour can't \
             convert video until transcoding arrives."
        );
        let why = video_refusal(
            &facts("mp4", "mpeg2video", "aac"),
            &web,
            codec,
            ClientKind::Web,
        );
        assert!(why.starts_with("This file's video is MPEG-2,"), "{why}");
        let app = table(ClientKind::Ios);
        let why = video_refusal(
            &facts("asf", "wmv3", "wmapro"),
            &app,
            codec,
            ClientKind::Ios,
        );
        assert!(why.contains("WMV3, which this app can't decode"), "{why}");
        // T23: an HDR video names its format.
        let mut hdr10 = facts("matroska", "hevc", "aac");
        hdr10.hdr_format = Some("HDR10".into());
        assert_eq!(
            video_refusal(&hdr10, &chromium_linux(), codec, ClientKind::Web),
            "This file's video is HEVC (H.265) in HDR10, which the web player can't decode. \
             Parlour can't convert video until transcoding arrives."
        );
        let mut dv = facts("matroska", "hevc", "aac");
        dv.hdr_format = Some("Dolby Vision".into());
        let why = video_refusal(&dv, &chromium_linux(), codec, ClientKind::AndroidTv);
        assert!(
            why.contains("HEVC (H.265) in Dolby Vision, which this app"),
            "{why}"
        );
        let unnamed = FileFacts {
            container: Some("mp4".into()),
            ..FileFacts::default()
        };
        assert_eq!(
            video_refusal(&unnamed, &web, codec, ClientKind::Web),
            "This file's video isn't in a format the web player can decode. Parlour can't \
             convert video until transcoding arrives."
        );
    }

    /// T29: the refusal names the rule that refused: the video's depth,
    /// or Dolby Vision that needs a Dolby Vision screen.
    #[test]
    fn the_refusal_names_the_depth_or_dolby_vision() {
        // 10-bit H.264, as anime is often encoded, to a browser that
        // decodes H.264 only at 8 bits.
        let mut anime = facts("matroska", "h264", "aac");
        anime.bit_depth = Some(10);
        let plan = decide(&anime, &firefox());
        assert_eq!(plan.reason, PlaybackReason::VideoCodecUnsupported);
        assert_eq!(
            video_refusal(&anime, &firefox(), plan.reason, ClientKind::Web),
            "This file's video is 10-bit H.264, which the web player decodes only at 8 bits. \
             Parlour can't convert video until transcoding arrives."
        );
        // HDR10 whose depth the catalog doesn't know yet is 10-bit all
        // the same; 12-bit names its own depth.
        let caps = hevc_8_bit_only();
        let mut hdr10 = facts("matroska", "hevc", "aac");
        hdr10.hdr_format = Some("HDR10".into());
        let plan = decide(&hdr10, &caps);
        assert_eq!(
            video_refusal(&hdr10, &caps, plan.reason, ClientKind::Web),
            "This file's video is 10-bit HEVC (H.265) in HDR10, which the web player decodes \
             only at 8 bits. Parlour can't convert video until transcoding arrives."
        );
        hdr10.bit_depth = Some(12);
        let plan = decide(&hdr10, &caps);
        let why = video_refusal(&hdr10, &caps, plan.reason, ClientKind::Web);
        assert!(why.starts_with("This file's video is 12-bit HEVC"), "{why}");
        // A codec it doesn't decode at all is named as before, whatever
        // the depth.
        let plan = decide(&hdr10, &chromium_linux());
        let why = video_refusal(&hdr10, &chromium_linux(), plan.reason, ClientKind::Web);
        assert!(
            why.contains("in HDR10, which the web player can't decode"),
            "{why}"
        );
        // Dolby Vision profile 5, to a browser and an app that don't say
        // they show Dolby Vision.
        let p5 = dolby_vision(5, Some(0), "aac");
        let plan = decide(&p5, &chrome_windows());
        assert_eq!(plan.reason, PlaybackReason::HdrToneMap);
        assert_eq!(
            video_refusal(&p5, &chrome_windows(), plan.reason, ClientKind::Web),
            "This file's video is Dolby Vision profile 5, which only a Dolby Vision screen \
             shows in its true colours, and the web player didn't report one. Parlour can't \
             convert video until transcoding arrives."
        );
        let app = table(ClientKind::AndroidTv);
        let why = video_refusal(&p5, &app, decide(&p5, &app).reason, ClientKind::AndroidTv);
        assert!(why.ends_with("and this app didn't report one. Parlour can't convert video until transcoding arrives."), "{why}");
    }

    /// A Dolby Vision MP4 with HEVC video of 10 bits: its profile, its
    /// base layer's compatibility id, and its sound.
    fn dolby_vision(profile: i32, compat: Option<i32>, sound: &str) -> FileFacts {
        FileFacts {
            container: Some("mov".into()),
            video_codec: Some("hevc".into()),
            audio_codec: Some(sound.into()),
            hdr_format: Some("Dolby Vision".into()),
            bit_depth: Some(10),
            dv_profile: Some(profile),
            dv_compat: compat,
            ..FileFacts::default()
        }
    }

    /// T29: Dolby Vision whose base layer is for Dolby Vision screens
    /// only (profile 5) plays only where the client says it shows Dolby
    /// Vision. A client that sent no report doesn't say, so it is refused
    /// it too. Profiles 7 and 8 carry a picture other screens show, and
    /// plan as their base layer.
    #[test]
    fn dolby_vision_profile_5_needs_a_dolby_vision_screen() {
        let tone_map = PlaybackPlan {
            action: PlaybackAction::Transcode,
            reason: PlaybackReason::HdrToneMap,
        };
        let p5 = dolby_vision(5, Some(0), "aac");
        assert_eq!(decide(&p5, &safari_mac()), PlaybackPlan::direct());
        for (name, caps) in [
            ("chrome_windows", chrome_windows()),
            ("chromium_linux", chromium_linux()),
            ("web table", table(ClientKind::Web)),
            ("app table", table(ClientKind::AndroidTv)),
        ] {
            assert_eq!(decide(&p5, &caps), tone_map, "{name}");
        }
        // The rule comes first: neither a remux nor a converted sound
        // changes the picture.
        let mut mkv = dolby_vision(5, Some(0), "dts");
        mkv.container = Some("matroska".into());
        assert_eq!(decide(&mkv, &chrome_windows()), tone_map);
        // Safari plans it as any 10-bit HEVC.
        assert_eq!(
            decide(&mkv, &safari_mac()).reason,
            PlaybackReason::AudioCodecUnsupported
        );
        // Profiles 7 (HDR10 for Ultra HD Blu-ray), 8.1 (HDR10), 8.2 (SDR)
        // and 8.4 (HLG): a base layer any screen shows.
        for (profile, compat) in [(7, 6), (8, 1), (8, 2), (8, 4)] {
            let file = dolby_vision(profile, Some(compat), "aac");
            assert_eq!(
                decide(&file, &chrome_windows()),
                PlaybackPlan::direct(),
                "{profile}/{compat}"
            );
            assert_eq!(
                decide(&file, &table(ClientKind::Web)),
                PlaybackPlan::direct(),
                "{profile}/{compat}"
            );
        }
        // A record whose base layer the probe couldn't read is planned as
        // before T29.
        assert_eq!(
            decide(&dolby_vision(5, None, "aac"), &chrome_windows()),
            PlaybackPlan::direct()
        );
    }

    /// T29: video of more than 8 bits needs its codec in `ten_bit`,
    /// whatever its HDR. SDR 10-bit H.264 did not before T29. 8-bit HLG
    /// plays where 8 bits do.
    #[test]
    fn the_depth_decides_ten_bit() {
        let caps = hevc_8_bit_only();
        let refused = |f: &FileFacts, caps: &DeviceCaps| {
            decide(f, caps).reason == PlaybackReason::VideoCodecUnsupported
        };
        let mut hevc = facts("matroska", "hevc", "aac");
        for (hdr, depth, plays) in [
            (None, Some(8), true),
            (None, Some(10), false),
            (None, Some(12), false),
            (Some("HLG"), Some(8), true),
            (Some("HLG"), Some(10), false),
            (Some("HDR10"), Some(10), false),
            // The depth wins over the HDR rule when the catalog has it.
            (Some("HDR10"), Some(8), true),
        ] {
            hevc.hdr_format = hdr.map(str::to_string);
            hevc.bit_depth = depth;
            assert_eq!(!refused(&hevc, &caps), plays, "{hdr:?} {depth:?}");
        }
        // 10-bit H.264 in an MP4: Firefox's report lacks H.264 in
        // `ten_bit`, so it is refused even as a file; Chromium's has it.
        let mut anime = facts("mov", "h264", "aac");
        anime.bit_depth = Some(10);
        assert!(refused(&anime, &firefox()));
        assert_eq!(decide(&anime, &chromium_linux()), PlaybackPlan::direct());
        anime.bit_depth = Some(8);
        assert_eq!(decide(&anime, &firefox()), PlaybackPlan::direct());
        // The tables decode everything at 10 bits, as before.
        anime.bit_depth = Some(10);
        assert_eq!(
            decide(&anime, &table(ClientKind::Web)),
            PlaybackPlan::direct()
        );
    }

    /// T29: each file `catalog/tests/fixtures/ffprobe` holds the probe's
    /// output for, with the facts the probe reads from it (the catalog's
    /// `the_video_facts_of_real_ffprobe_output`), planned for the
    /// browsers' reports and the tables.
    #[test]
    fn the_probe_fixtures_planned() {
        use PlaybackAction::{DirectPlay, Remux, Transcode};
        use PlaybackReason::{ContainerUnsupported, Direct, HdrToneMap, VideoCodecUnsupported};
        let d = PlaybackPlan {
            action: DirectPlay,
            reason: Direct,
        };
        let r = PlaybackPlan {
            action: Remux,
            reason: ContainerUnsupported,
        };
        let v = PlaybackPlan {
            action: Transcode,
            reason: VideoCodecUnsupported,
        };
        let t = PlaybackPlan {
            action: Transcode,
            reason: HdrToneMap,
        };
        /// Container, video, sound, HDR, depth, Dolby Vision profile and
        /// base layer.
        type Probed = (
            &'static str,
            &'static str,
            Option<&'static str>,
            Option<&'static str>,
            i32,
            Option<(i32, i32)>,
        );
        let dv = Some("Dolby Vision");
        #[rustfmt::skip]
        let rows: [(&str, Probed, [PlaybackPlan; 7]); 8] = [
            //                                                                          chromium chrome firefox safari hevc8 web app
            ("h264-8bit-23.976", ("matroska", "h264", Some("aac"), None, 8, None), [r, r, r, r, r, r, d]),
            ("h264-10bit", ("matroska", "h264", Some("aac"), None, 10, None), [r, r, v, v, r, r, d]),
            ("hevc-hdr10", ("matroska", "hevc", Some("aac"), Some("HDR10"), 10, None), [v, r, v, r, v, r, d]),
            ("hevc-hlg", ("matroska", "hevc", Some("aac"), Some("HLG"), 10, None), [v, r, v, r, v, r, d]),
            ("dv-profile5", ("mov", "hevc", None, dv, 10, Some((5, 0))), [t, t, t, d, t, t, t]),
            ("dv-profile7", ("mov", "hevc", None, dv, 10, Some((7, 6))), [v, d, v, d, v, d, d]),
            ("dv-profile8.1", ("mov", "hevc", None, dv, 10, Some((8, 1))), [v, d, v, d, v, d, d]),
            ("phone-rotated-59.94", ("mov", "h264", Some("aac"), None, 8, None), [d, d, d, d, d, d, d]),
        ];
        let clients = [
            ("chromium_linux", chromium_linux()),
            ("chrome_windows", chrome_windows()),
            ("firefox", firefox()),
            ("safari_mac", safari_mac()),
            ("hevc_8_bit_only", hevc_8_bit_only()),
            ("web table", table(ClientKind::Web)),
            ("app table", table(ClientKind::AndroidTv)),
        ];
        for (name, (container, video, audio, hdr, depth, record), plans) in rows {
            let file = FileFacts {
                container: Some(container.into()),
                video_codec: Some(video.into()),
                audio_codec: audio.map(str::to_string),
                hdr_format: hdr.map(str::to_string),
                bit_depth: Some(depth),
                dv_profile: record.map(|(profile, _)| profile),
                dv_compat: record.map(|(_, compat)| compat),
                ..FileFacts::default()
            };
            for ((client, caps), plan) in clients.iter().zip(plans) {
                assert_eq!(decide(&file, caps), plan, "{name} for {client}");
            }
        }
    }

    #[test]
    fn bitrate_is_never_a_reason() {
        // D46: no per-profile cap, so however high the file's
        // bitrate, a file the client plays is played as it is.
        let mut f = facts("mp4", "h264", "aac");
        f.bitrate_kbps = Some(80_000);
        assert_eq!(decide(&f, &table(ClientKind::Web)), PlaybackPlan::direct());
    }

    /// T23: a client that sends no report gets its kind's table, read so
    /// that it plans as the table always did.
    #[test]
    fn the_tables_are_the_fallback() {
        let web = table(ClientKind::Web);
        assert_eq!(web.source, CapsSource::Table);
        let containers: Vec<&str> = web.direct.iter().map(|f| f.container.as_str()).collect();
        assert_eq!(containers, WEB_CAPS.containers);
        for f in &web.direct {
            assert_eq!(f.video, WEB_CAPS.video_codecs);
            assert_eq!(f.audio, WEB_CAPS.audio_codecs);
        }
        assert_eq!(web.hls_video, WEB_CAPS.video_codecs);
        assert_eq!(web.hls_audio, WEB_CAPS.audio_codecs);
        assert_eq!(web.ten_bit, WEB_CAPS.video_codecs);
        assert!(web.hdr.is_empty());
        let app = table(ClientKind::Ios);
        assert_eq!(app.hls_video, NATIVE_CAPS.video_codecs);
        assert!(app.direct.iter().any(|f| f.container == "matroska"));
    }

    /// A client's report: each file format (container, video, sound),
    /// then what it decodes in HLS (video, sound), the codecs it decodes
    /// at 10 bits and the HDR formats it shows.
    fn report(
        direct: &[(&str, &[&str], &[&str])],
        hls: (&[&str], &[&str]),
        ten_bit: &[&str],
        hdr: &[&str],
    ) -> DeviceCaps {
        let names = |set: &[&str]| set.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        DeviceCaps {
            direct: direct
                .iter()
                .map(|(container, video, audio)| FileFormat {
                    container: container.to_string(),
                    video: names(video),
                    audio: names(audio),
                })
                .collect(),
            hls_video: names(hls.0),
            hls_audio: names(hls.1),
            ten_bit: names(ten_bit),
            hdr: names(hdr),
            source: CapsSource::Report,
        }
    }

    // Reports shaped like the main browsers' (T23). Only the first is a
    // measurement: the web player's probe in HeadlessChrome 158 on Linux,
    // with no GPU. The others are examples modelled on what each browser
    // is known to play, to show the differences the engine must handle:
    // HEVC, Dolby sound, MP3 in HLS, 10-bit and HDR.

    /// Measured: no HEVC, no AC-3 or E-AC-3, and neither MP3 nor Vorbis in
    /// MP4 under Media Source Extensions (MP3 does play from an MP4 file,
    /// and Vorbis from WebM).
    fn chromium_linux() -> DeviceCaps {
        report(
            &[
                (
                    "mp4",
                    &["h264", "vp9", "av1"],
                    &["aac", "mp3", "opus", "flac"],
                ),
                ("webm", &["vp8", "vp9", "av1"], &["opus", "vorbis"]),
            ],
            (&["h264", "vp9", "av1"], &["aac", "opus", "flac"]),
            &["h264", "vp9", "av1"],
            &[],
        )
    }

    /// Chrome on Windows with hardware HEVC and an HDR screen.
    fn chrome_windows() -> DeviceCaps {
        report(
            &[
                (
                    "mp4",
                    &["h264", "hevc", "vp9", "av1"],
                    &["aac", "mp3", "opus", "flac"],
                ),
                ("webm", &["vp8", "vp9", "av1"], &["opus", "vorbis"]),
            ],
            (&["h264", "hevc", "vp9", "av1"], &["aac", "opus", "flac"]),
            &["h264", "hevc", "vp9", "av1"],
            &["hdr10", "hlg"],
        )
    }

    /// Firefox on a desktop: no HEVC, but MP3 in HLS.
    fn firefox() -> DeviceCaps {
        report(
            &[
                (
                    "mp4",
                    &["h264", "vp9", "av1"],
                    &["aac", "mp3", "opus", "flac"],
                ),
                ("webm", &["vp8", "vp9", "av1"], &["opus", "vorbis"]),
            ],
            (&["h264", "vp9", "av1"], &["aac", "mp3", "opus", "flac"]),
            &["vp9", "av1"],
            &[],
        )
    }

    /// Safari on a Mac with an HDR screen: HEVC, AC-3 and E-AC-3, and
    /// Dolby Vision.
    fn safari_mac() -> DeviceCaps {
        let sound: &[&str] = &["aac", "mp3", "alac", "flac", "opus", "ac3", "eac3"];
        report(
            &[
                ("mp4", &["h264", "hevc", "vp9"], sound),
                ("webm", &["vp8", "vp9"], &["opus", "vorbis"]),
            ],
            (&["h264", "hevc", "vp9"], sound),
            &["hevc", "vp9"],
            &["hdr10", "hlg", "dolby_vision"],
        )
    }

    /// A browser whose hardware decodes HEVC only at 8 bits.
    fn hevc_8_bit_only() -> DeviceCaps {
        report(
            &[("mp4", &["h264", "hevc"], &["aac"])],
            (&["h264", "hevc"], &["aac"]),
            &["h264"],
            &[],
        )
    }

    /// T23: what each report plans for the same files.
    #[test]
    fn the_main_browsers_reports() {
        use PlaybackAction::{DirectPlay, Remux, Transcode};
        use PlaybackReason::{
            AudioCodecUnsupported, ContainerUnsupported, Direct, VideoCodecUnsupported,
        };
        let d = PlaybackPlan {
            action: DirectPlay,
            reason: Direct,
        };
        let r = PlaybackPlan {
            action: Remux,
            reason: ContainerUnsupported,
        };
        let s = PlaybackPlan {
            action: Transcode,
            reason: AudioCodecUnsupported,
        };
        let v = PlaybackPlan {
            action: Transcode,
            reason: VideoCodecUnsupported,
        };
        // Container (as planned), video, sound, HDR.
        type File = (
            &'static str,
            &'static str,
            &'static str,
            Option<&'static str>,
        );
        let files: [(&str, File); 13] = [
            ("mp4", ("mov", "h264", "aac", None)),
            ("mkv", ("matroska", "h264", "aac", None)),
            ("mp4 ac3", ("mov", "h264", "ac3", None)),
            ("mkv eac3", ("matroska", "h264", "eac3", None)),
            ("mkv hevc", ("matroska", "hevc", "aac", None)),
            ("mkv hdr10", ("matroska", "hevc", "aac", Some("HDR10"))),
            ("webm vp9", ("webm", "vp9", "opus", None)),
            ("webm vp8", ("webm", "vp8", "vorbis", None)),
            ("mkv vorbis", ("matroska", "vp9", "vorbis", None)),
            ("mkv mp3", ("matroska", "h264", "mp3", None)),
            ("mp4 dv", ("mov", "hevc", "eac3", Some("Dolby Vision"))),
            ("mkv hlg", ("matroska", "h264", "aac", Some("HLG"))),
            ("avi", ("avi", "mpeg4", "mp3", None)),
        ];
        #[rustfmt::skip]
        let expected: [(&str, DeviceCaps, [PlaybackPlan; 13]); 4] = [
            //                          mp4 mkv ac3 eac3 hevc hdr10 vp9 vp8 vorbis mp3 dv hlg avi
            ("chromium_linux", chromium_linux(), [d, r, s, s, v, v, d, d, s, s, v, r, v]),
            ("chrome_windows", chrome_windows(), [d, r, s, s, r, r, d, d, s, s, s, r, v]),
            ("firefox", firefox(), [d, r, s, s, v, v, d, d, s, r, v, r, v]),
            ("safari_mac", safari_mac(), [d, r, d, r, r, r, d, d, s, r, d, r, v]),
        ];
        for (browser, caps, plans) in &expected {
            for ((name, (container, video, audio, hdr)), plan) in files.iter().zip(plans) {
                let file = FileFacts {
                    container: Some(container.to_string()),
                    video_codec: Some(video.to_string()),
                    audio_codec: Some(audio.to_string()),
                    hdr_format: hdr.map(str::to_string),
                    ..FileFacts::default()
                };
                assert_eq!(&decide(&file, caps), plan, "{browser}: {name}");
            }
        }
    }

    /// T23: HDR10 and Dolby Vision video is 10-bit, so a client that
    /// decodes its codec only at 8 bits can't play it. HLG may be 8-bit,
    /// so it isn't held to that. Since T29 this is the rule only for a
    /// file whose depth the catalog doesn't know ([`needs_ten_bit`]).
    #[test]
    fn hdr10_and_dolby_vision_need_ten_bit_decoding() {
        let caps = hevc_8_bit_only();
        let mut f = facts("matroska", "hevc", "aac");
        for (hdr, plays) in [
            (None, true),
            (Some("HDR10"), false),
            (Some("Dolby Vision"), false),
            (Some("HLG"), true),
        ] {
            f.hdr_format = hdr.map(str::to_string);
            let refused = decide(&f, &caps).reason == PlaybackReason::VideoCodecUnsupported;
            assert_eq!(!refused, plays, "{hdr:?}");
        }
        // Direct play is held to it too.
        let mut mp4 = facts("mov", "hevc", "aac");
        assert_eq!(decide(&mp4, &caps), PlaybackPlan::direct());
        mp4.hdr_format = Some("HDR10".into());
        assert_eq!(
            decide(&mp4, &caps).reason,
            PlaybackReason::VideoCodecUnsupported
        );
        // The tables decode everything at 10 bits, as before T23.
        f.hdr_format = Some("HDR10".into());
        assert_eq!(
            decide(&f, &table(ClientKind::Web)).action,
            PlaybackAction::Remux
        );
    }

    /// T23: Now Playing's HDR answer comes only from a report.
    #[test]
    fn hdr_is_shown_only_as_a_report_says() {
        let chrome = chrome_windows();
        assert_eq!(shows_hdr(&chrome, None), None);
        assert_eq!(shows_hdr(&chrome, Some("HDR10")), Some(true));
        assert_eq!(shows_hdr(&chrome, Some("HLG")), Some(true));
        assert_eq!(shows_hdr(&chrome, Some("Dolby Vision")), Some(false));
        assert_eq!(shows_hdr(&safari_mac(), Some("Dolby Vision")), Some(true));
        assert_eq!(shows_hdr(&chromium_linux(), Some("HDR10")), Some(false));
        assert_eq!(shows_hdr(&table(ClientKind::Web), Some("HDR10")), None);
    }

    /// T29: what Now Playing says a client shows in place of HDR it
    /// doesn't show. Dolby Vision profiles 7 and 8 play as their base
    /// layer.
    #[test]
    fn now_playing_names_the_base_layer_shown() {
        // HDR10 and HLG, but no Dolby Vision; and no HDR at all.
        let hdr_screen = chrome_windows();
        let sdr_screen = chromium_linux();
        let dv = |profile, compat| dolby_vision(profile, compat, "aac");
        // 7 and 8.1: HDR10, where the screen shows it.
        assert_eq!(hdr_shown_as(&hdr_screen, &dv(7, Some(6))), Some("HDR10"));
        assert_eq!(hdr_shown_as(&hdr_screen, &dv(8, Some(1))), Some("HDR10"));
        assert_eq!(hdr_shown_as(&sdr_screen, &dv(8, Some(1))), Some("SDR"));
        // 8.4: HLG, where the screen shows it; 8.2: SDR.
        assert_eq!(hdr_shown_as(&hdr_screen, &dv(8, Some(4))), Some("HLG"));
        assert_eq!(hdr_shown_as(&sdr_screen, &dv(8, Some(4))), Some("SDR"));
        assert_eq!(hdr_shown_as(&hdr_screen, &dv(8, Some(2))), Some("SDR"));
        // A base layer the catalog doesn't know: SDR, as before T29.
        assert_eq!(hdr_shown_as(&hdr_screen, &dv(8, None)), Some("SDR"));
        // Other HDR the screen doesn't show is SDR.
        let mut hdr10 = facts("matroska", "hevc", "aac");
        hdr10.hdr_format = Some("HDR10".into());
        assert_eq!(hdr_shown_as(&sdr_screen, &hdr10), Some("SDR"));
        // Nothing to say: HDR shown as itself, a client with no report,
        // and SDR video.
        assert_eq!(hdr_shown_as(&safari_mac(), &dv(8, Some(1))), None);
        assert_eq!(hdr_shown_as(&hdr_screen, &hdr10), None);
        assert_eq!(hdr_shown_as(&table(ClientKind::Web), &dv(8, Some(1))), None);
        assert_eq!(
            hdr_shown_as(&sdr_screen, &facts("matroska", "h264", "aac")),
            None
        );
    }

    /// T23: ffprobe names WebM and Matroska alike, so a WebM file is told
    /// apart by its extension.
    #[test]
    fn a_webm_file_is_planned_as_webm() {
        let planned = |stored: Option<&str>, path: &str| container_for_plan(stored, path);
        assert_eq!(
            planned(Some("matroska"), "/m/Film (2020)/Film.webm").as_deref(),
            Some("webm")
        );
        assert_eq!(
            planned(Some("matroska"), "/m/a.WEBM").as_deref(),
            Some("webm")
        );
        assert_eq!(
            planned(Some("matroska"), "/m/a.mkv").as_deref(),
            Some("matroska")
        );
        assert_eq!(
            planned(Some("matroska"), "/m/webm").as_deref(),
            Some("matroska")
        );
        assert_eq!(planned(Some("mov"), "/m/a.webm").as_deref(), Some("mov"));
        assert_eq!(planned(None, "/m/a.webm"), None);
        // A WebM plays as it is where WebM opens; an MKV still remuxes.
        let mut f = facts("webm", "vp9", "opus");
        assert_eq!(decide(&f, &chromium_linux()), PlaybackPlan::direct());
        assert_eq!(decide(&f, &table(ClientKind::Web)), PlaybackPlan::direct());
        f.container = Some("matroska".into());
        assert_eq!(decide(&f, &chromium_linux()).action, PlaybackAction::Remux);
    }

    /// Reported names are matched case-blind, as the tables' are.
    #[test]
    fn report_names_match_case_blind() {
        let caps = report(
            &[("MP4", &["H264"], &["AAC"])],
            (&["H264"], &["AAC"]),
            &[],
            &[],
        );
        assert_eq!(
            decide(&facts("mov", "h264", "aac"), &caps),
            PlaybackPlan::direct()
        );
    }

    fn track(lang: &str, forced: bool, text: bool) -> SubtitleChoice {
        SubtitleChoice {
            language: Some(lang.into()),
            is_forced: forced,
            is_default: false,
            is_text: text,
        }
    }

    #[test]
    fn subtitle_modes() {
        let tracks = vec![track("en", false, true), track("en", true, true)];
        assert_eq!(
            pick_subtitle(&tracks, "never", Some("en"), Some("en")),
            None
        );
        // auto: the forced en track (index 1)
        assert_eq!(
            pick_subtitle(&tracks, "auto", Some("en"), Some("en")),
            Some(1)
        );
        // always: first en track
        assert_eq!(
            pick_subtitle(&tracks, "always", Some("en"), Some("en")),
            Some(0)
        );
        // picture subs are never picked
        let pics = vec![track("en", true, false)];
        assert_eq!(pick_subtitle(&pics, "auto", Some("en"), Some("en")), None);
        // ...in "always" mode either, on any of its three steps: the
        // language match, the default track, and the first-track
        // fallback.
        assert_eq!(pick_subtitle(&pics, "always", Some("en"), Some("en")), None);
        let lang_only_pic = vec![track("en", false, false), track("fr", false, true)];
        assert_eq!(
            pick_subtitle(&lang_only_pic, "always", Some("en"), Some("en")),
            Some(1)
        );
        let default_pic = vec![
            SubtitleChoice {
                is_default: true,
                ..track("de", false, false)
            },
            track("fr", false, true),
        ];
        assert_eq!(
            pick_subtitle(&default_pic, "always", Some("en"), Some("en")),
            Some(1)
        );
    }

    fn seg(
        kind: SegmentKind,
        source: parlour_core::SegmentSource,
        start_ms: i64,
        end_ms: i64,
        confidence: f32,
    ) -> MediaSegment {
        MediaSegment {
            kind,
            start_ms,
            end_ms,
            source,
            confidence,
        }
    }

    #[test]
    fn manual_segment_wins_over_auto() {
        use parlour_core::SegmentSource::*;
        let rows = vec![
            seg(SegmentKind::Intro, Fingerprint, 60_000, 90_000, 0.95),
            seg(SegmentKind::Intro, Manual, 61_000, 89_000, 1.0),
            seg(SegmentKind::Intro, Chapters, 0, 30_000, 1.0),
        ];
        let out = effective_segments(&rows, &[]);
        assert_eq!(out, vec![rows[1]]);
        // Even a manual row with a lower stored confidence wins.
        let rows = vec![
            seg(SegmentKind::Credits, Chapters, 1_000_000, 1_100_000, 1.0),
            seg(SegmentKind::Credits, Manual, 1_010_000, 1_100_000, 0.5),
        ];
        assert_eq!(effective_segments(&rows, &[]), vec![rows[1]]);
    }

    #[test]
    fn auto_sources_pick_by_confidence_then_detector_order() {
        use parlour_core::SegmentSource::*;
        let rows = vec![
            seg(SegmentKind::Intro, Chapters, 0, 30_000, 0.6),
            seg(SegmentKind::Intro, Fingerprint, 5_000, 35_000, 0.9),
        ];
        assert_eq!(effective_segments(&rows, &[]), vec![rows[1]]);
        let tie = vec![
            seg(SegmentKind::Intro, Fingerprint, 5_000, 35_000, 0.9),
            seg(SegmentKind::Intro, Chapters, 0, 30_000, 0.9),
        ];
        assert_eq!(effective_segments(&tie, &[]), vec![tie[1]]);
    }

    #[test]
    fn one_per_kind_sorted_by_start_and_invalid_dropped() {
        use parlour_core::SegmentSource::*;
        let rows = vec![
            seg(SegmentKind::Credits, Fingerprint, 1_200_000, 1_300_000, 0.8),
            seg(SegmentKind::Intro, Fingerprint, 90_000, 120_000, 0.8),
            seg(SegmentKind::Recap, Chapters, 0, 45_000, 1.0),
            seg(SegmentKind::Recap, Manual, 50_000, 50_000, 1.0), // empty span
        ];
        let out = effective_segments(&rows, &[]);
        let kinds: Vec<_> = out.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![SegmentKind::Recap, SegmentKind::Intro, SegmentKind::Credits]
        );
        assert_eq!(out[0].source, Chapters, "invalid manual row is ignored");
        assert!(effective_segments(&[], &[]).is_empty());
    }

    #[test]
    fn automatic_rows_below_the_floor_never_reach_the_player() {
        use parlour_core::SegmentSource::*;
        assert_eq!(PLAYBACK_CONFIDENCE_FLOOR, 0.6);
        // A heuristic guess (stored at 0.5) is no segment at all.
        let rows = vec![
            seg(SegmentKind::Intro, Heuristic, 11_000, 31_000, 0.5),
            seg(SegmentKind::Credits, Heuristic, 51_000, 70_000, 0.5),
        ];
        assert!(effective_segments(&rows, &[]).is_empty());
        // The floor holds for every automatic source, and is inclusive.
        let rows = vec![
            seg(SegmentKind::Intro, Fingerprint, 0, 30_000, 0.59),
            seg(SegmentKind::Credits, Chapters, 60_000, 90_000, 0.6),
        ];
        assert_eq!(effective_segments(&rows, &[]), vec![rows[1]]);
        // A below-floor row never displaces a servable one, even
        // when it would otherwise win on confidence or order.
        let rows = vec![
            seg(SegmentKind::Intro, Chapters, 1_000, 30_000, 0.4),
            seg(SegmentKind::Intro, Fingerprint, 2_000, 31_000, 0.7),
        ];
        assert_eq!(effective_segments(&rows, &[]), vec![rows[1]]);
    }

    #[test]
    fn manual_rows_are_exempt_from_the_floor() {
        use parlour_core::SegmentSource::*;
        let rows = vec![
            seg(SegmentKind::Intro, Heuristic, 11_000, 31_000, 0.5),
            seg(SegmentKind::Intro, Manual, 12_000, 30_000, 0.1),
        ];
        assert_eq!(effective_segments(&rows, &[]), vec![rows[1]]);
    }

    #[test]
    fn heuristic_is_last_in_the_detector_order() {
        use parlour_core::SegmentSource::*;
        // Only reachable if the floor ever drops below a heuristic
        // row's confidence; the order is D17's either way.
        let tie = vec![
            seg(SegmentKind::Intro, Heuristic, 0, 30_000, 0.8),
            seg(SegmentKind::Intro, Fingerprint, 5_000, 35_000, 0.8),
        ];
        assert_eq!(effective_segments(&tie, &[]), vec![tie[1]]);
        let tie = vec![
            seg(SegmentKind::Credits, Heuristic, 60_000, 90_000, 0.9),
            seg(SegmentKind::Credits, Chapters, 61_000, 90_000, 0.9),
        ];
        assert_eq!(effective_segments(&tie, &[]), vec![tie[1]]);
        // Higher confidence still beats detector order.
        let rows = vec![
            seg(SegmentKind::Intro, Chapters, 0, 30_000, 0.7),
            seg(SegmentKind::Intro, Heuristic, 1_000, 29_000, 0.9),
        ];
        assert_eq!(effective_segments(&rows, &[]), vec![rows[1]]);
    }

    #[test]
    fn a_none_marker_beats_every_detected_row_of_its_kind_only() {
        use parlour_core::SegmentSource::*;
        // D21: an admin deleted the detected intro. Whatever the
        // detectors store for the intro — now or after a re-run, at
        // any confidence — the player gets no intro; the other kinds
        // are decided as before.
        let rows = vec![
            seg(SegmentKind::Intro, Chapters, 5_000, 20_000, 1.0),
            seg(SegmentKind::Intro, Fingerprint, 6_000, 21_000, 0.93),
            seg(SegmentKind::Intro, Heuristic, 4_000, 22_000, 0.5),
            seg(SegmentKind::Credits, Fingerprint, 600_000, 640_000, 0.9),
        ];
        assert_eq!(
            effective_segments(&rows, &[SegmentKind::Intro]),
            vec![rows[3]]
        );
        // Without the marker the chapter intro is back: deleting the
        // marker hands the kind straight back to detection.
        assert_eq!(effective_segments(&rows, &[]), vec![rows[0], rows[3]]);
        // A marker for a kind with nothing stored changes nothing else.
        assert_eq!(
            effective_segments(&rows, &[SegmentKind::Recap]),
            vec![rows[0], rows[3]]
        );
        // Every kind marked: nothing at all.
        let all = [SegmentKind::Recap, SegmentKind::Intro, SegmentKind::Credits];
        assert!(effective_segments(&rows, &all).is_empty());
    }

    #[test]
    fn segment_at_is_half_open() {
        use parlour_core::SegmentSource::*;
        let segs = vec![seg(SegmentKind::Intro, Manual, 10_000, 20_000, 1.0)];
        assert!(segment_at(&segs, SegmentKind::Intro, 9_999).is_none());
        assert!(segment_at(&segs, SegmentKind::Intro, 10_000).is_some());
        assert!(segment_at(&segs, SegmentKind::Intro, 19_999).is_some());
        assert!(segment_at(&segs, SegmentKind::Intro, 20_000).is_none());
        assert!(segment_at(&segs, SegmentKind::Credits, 15_000).is_none());
    }

    // -----------------------------------------------------------------
    // AB10: audio profiles

    fn audio(container: &str, codec: &str, client: ClientKind) -> (PlaybackAction, PlaybackReason) {
        let plan = decide_audio(Some(container), Some(codec), client);
        (plan.action, plan.reason)
    }

    const DIRECT: (PlaybackAction, PlaybackReason) =
        (PlaybackAction::DirectPlay, PlaybackReason::Direct);
    const CONVERT: (PlaybackAction, PlaybackReason) =
        (PlaybackAction::Transcode, PlaybackReason::CodecUnsupported);
    const CONVERT_CONTAINER: (PlaybackAction, PlaybackReason) = (
        PlaybackAction::Transcode,
        PlaybackReason::ContainerUnsupported,
    );
    const COPY: (PlaybackAction, PlaybackReason) =
        (PlaybackAction::Remux, PlaybackReason::ContainerUnsupported);

    #[test]
    fn the_audio_profiles_as_specified() {
        use ClientKind::*;
        // (container, codec, web, android, apple), the table in
        // AUDIOBOOKS-PODCASTS.md "Transcode fallback and audio profiles".
        let table = [
            ("mov", "aac", DIRECT, DIRECT, DIRECT),
            ("mp3", "mp3", DIRECT, DIRECT, DIRECT),
            ("wav", "pcm_s16le", DIRECT, DIRECT, DIRECT),
            ("mov", "alac", CONVERT, CONVERT, DIRECT),
            // CL5: FLAC converts for Android (below API 27 ExoPlayer has
            // no platform FLAC decoder).
            ("flac", "flac", CONVERT, CONVERT, DIRECT),
            ("ogg", "flac", CONVERT, CONVERT, CONVERT_CONTAINER),
            ("ogg", "opus", CONVERT, DIRECT, CONVERT),
            ("ogg", "vorbis", CONVERT, DIRECT, CONVERT),
            ("aac", "aac", COPY, COPY, COPY),
            ("asf", "wmav2", CONVERT, CONVERT, CONVERT),
            ("mov", "ac3", CONVERT, CONVERT, CONVERT),
            ("wav", "pcm_s24le", CONVERT, CONVERT, CONVERT),
            // MP3 inside MP4 is not claimed for any player.
            (
                "mov",
                "mp3",
                CONVERT_CONTAINER,
                CONVERT_CONTAINER,
                CONVERT_CONTAINER,
            ),
        ];
        for (container, codec, web, android, apple) in table {
            assert_eq!(audio(container, codec, Web), web, "web {container}/{codec}");
            for client in [AndroidPhone, AndroidTv] {
                assert_eq!(
                    audio(container, codec, client),
                    android,
                    "{client:?} {container}/{codec}"
                );
            }
            for client in [Ios, TvOs] {
                assert_eq!(
                    audio(container, codec, client),
                    apple,
                    "{client:?} {container}/{codec}"
                );
            }
        }
    }

    /// CL5 correction (reading 1): Media3's supported-formats page says
    /// ExoPlayer's FLAC extractor relies on a platform FLAC decoder
    /// "required from API level 27", and the Android profile covers Fire
    /// OS 5/6 (API 22/25). So FLAC, as `.flac` or in Ogg, converts for
    /// every Android profile name; it is a codec the profile doesn't
    /// list anywhere, so the reason is the codec, not the container.
    #[test]
    fn android_converts_flac_in_either_container() {
        for client in [ClientKind::AndroidPhone, ClientKind::AndroidTv] {
            for container in ["flac", "ogg", "FLAC"] {
                let plan = decide_audio(Some(container), Some("flac"), client);
                assert_eq!(
                    (plan.action, plan.reason),
                    CONVERT,
                    "{client:?} {container}/flac"
                );
            }
        }
        assert!(!ANDROID_AUDIO
            .formats
            .iter()
            .any(|(_, codecs)| contains(codecs, "flac")));
        // Opus and Vorbis in Ogg still play: Opus from Android 5.0, below
        // every Fire OS; Vorbis on every version.
        for codec in ["opus", "vorbis"] {
            assert_eq!(
                audio("ogg", codec, ClientKind::AndroidTv),
                DIRECT,
                "ogg/{codec}"
            );
        }
        // Apple keeps FLAC (no source contradicts it; reading 2).
        assert_eq!(audio("flac", "flac", ClientKind::Ios), DIRECT);
    }

    /// CL5 (readings 1-2): the pairs the sources left out stay out of
    /// the native profiles — MP3, FLAC or Opus inside MP4 (Android 10+
    /// only on the platform page), AC-3 / E-AC-3 (no platform decoder on
    /// Android's page; HLS-only on Apple's), ALAC and WMA on Android,
    /// 24-bit or float WAV (the platform page says 8- and 16-bit).
    #[test]
    fn native_profiles_leave_out_what_no_source_confirms() {
        for client in [
            ClientKind::AndroidPhone,
            ClientKind::AndroidTv,
            ClientKind::Ios,
            ClientKind::TvOs,
        ] {
            for (container, codec) in [
                ("mov", "mp3"),
                ("mov", "flac"),
                ("mov", "opus"),
                ("mov", "ac3"),
                ("mov", "eac3"),
                ("ac3", "ac3"),
                ("eac3", "eac3"),
                ("asf", "wmav2"),
                ("wav", "pcm_s24le"),
                ("wav", "pcm_f32le"),
                ("matroska", "opus"),
            ] {
                assert_ne!(
                    decide_audio(Some(container), Some(codec), client).action,
                    PlaybackAction::DirectPlay,
                    "{client:?} {container}/{codec}"
                );
            }
        }
        for client in [ClientKind::AndroidPhone, ClientKind::AndroidTv] {
            assert_eq!(audio("mov", "alac", client), CONVERT);
        }
    }

    #[test]
    fn every_profile_plays_the_fallback_it_is_given() {
        for client in [
            ClientKind::Web,
            ClientKind::AndroidPhone,
            ClientKind::AndroidTv,
            ClientKind::Ios,
            ClientKind::TvOs,
        ] {
            assert_eq!(audio("mov", FALLBACK_AUDIO_CODEC, client), DIRECT);
        }
    }

    #[test]
    fn audio_names_match_case_blind_and_unknowns_play_as_they_are() {
        assert_eq!(audio("MOV", "AAC", ClientKind::Web), DIRECT);
        // No codec found by the probe: nothing to convert from.
        assert_eq!(
            decide_audio(Some("ogg"), None, ClientKind::Web),
            PlaybackPlan::direct()
        );
        // A known codec in an unknown container converts.
        assert_eq!(
            decide_audio(None, Some("mp3"), ClientKind::Web).action,
            PlaybackAction::Transcode
        );
        assert_eq!(
            decide_audio(None, Some("aac"), ClientKind::Web).action,
            PlaybackAction::Remux
        );
    }
}

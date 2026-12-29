//! A video transcode as T3 runs it: what each rung is encoded as, and
//! the HLS playlists the server writes for it (T3, D74).
//!
//! - **Segments** are 6 s, and keyframes come every 2 s at fixed times,
//!   so every rung cuts at the same instants.
//! - **The playlists are the server's.** The whole film is listed from
//!   the start, from its duration, so a player can seek anywhere; a
//!   segment not yet made is made when asked for (the server's job).
//! - **A run can start at any segment.** Its timestamps are those a run
//!   from the start would give that segment: the input is seeked to the
//!   segment's start, and [`align_fragment`] shifts the fragment. Once
//!   aligned, a fragment reads as one made by a run from the start, so a
//!   cached ladder (T13) mixes runs freely.
//!
//! No I/O here.

use parlour_core::ladder::{AudioSpec, LadderPlan};

/// A segment's length, in seconds.
pub const SEGMENT_SECS: u32 = 6;

/// The keyframe interval, in seconds: three to a segment.
pub const KEYFRAME_SECS: u32 = 2;

/// Find a child box in FFmpeg's single-track fMP4 output. Never scan
/// through sample data for a byte pattern that might also be a box name.
fn child<'a>(mut data: &'a mut [u8], name: &[u8; 4]) -> Option<&'a mut [u8]> {
    loop {
        let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
        if size < 8 || size > data.len() {
            return None;
        }
        let (head, tail) = data.split_at_mut(size);
        if &head[4..8] == name {
            return Some(&mut head[8..]);
        }
        data = tail;
    }
}

/// FFmpeg puts `-output_ts_offset` in the init segment's edit list.
/// Players keep the *first* init across seeks, so keep that list constant
/// and add the seek to the fragment itself. FFmpeg writes one fragment
/// per segment, numbered from 1 per run. Its sequence tells us where this
/// run began even when a later seek has filled a hole in an older run.
///
/// The sequence is then set to the one a run from the start gives
/// (`segment + 1`), so the fragment reads as aligned from then on (T13
/// writes it back to the cache). `Some(true)` when the fragment changed,
/// `Some(false)` when it was already aligned, `None` when it isn't one
/// FFmpeg wrote for this segment.
pub fn align_fragment(data: &mut [u8], segment: u32) -> Option<bool> {
    let moof = child(data, b"moof")?;
    let mfhd = child(moof, b"mfhd")?;
    let sequence: &mut [u8; 4] = mfhd.get_mut(4..8)?.try_into().ok()?;
    let start = segment.checked_sub(u32::from_be_bytes(*sequence).checked_sub(1)?)?;
    if start == 0 {
        return Some(false);
    }
    *sequence = segment.checked_add(1)?.to_be_bytes();
    let sidx = child(data, b"sidx")?;
    let scale = u32::from_be_bytes(sidx.get(8..12)?.try_into().ok()?);
    let shift = (u64::from(start) * u64::from(SEGMENT_SECS)).checked_mul(u64::from(scale))?;
    // Both boxes are version 1 (64-bit times) in FFmpeg's HLS muxer.
    let advance = |payload: &mut [u8], offset| {
        if *payload.first()? != 1 {
            return None;
        }
        let time: &mut [u8; 8] = payload.get_mut(offset..offset + 8)?.try_into().ok()?;
        *time = u64::from_be_bytes(*time).checked_add(shift)?.to_be_bytes();
        Some(())
    };
    advance(sidx, 12)?;
    let traf = child(child(data, b"moof")?, b"traf")?;
    advance(child(traf, b"tfdt")?, 4)?;
    Some(true)
}

/// One rung as the encoder makes it.
#[derive(Debug, Clone, PartialEq)]
pub struct RungOut {
    /// The ladder's name (`540p`): the rung's folder and address.
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub max_kbps: u32,
    /// Its frame rate; `None` when the source's isn't known.
    pub fps: Option<f64>,
    /// Every second frame of the source is dropped (D74).
    pub halved: bool,
    /// Its H.264 level, times ten: 31 is level 3.1.
    pub level: u32,
}

impl RungOut {
    pub fn hevc(&self) -> bool {
        self.name.starts_with("hevc-")
    }

    /// The level as x264 takes it: `3.1`.
    pub fn level_name(&self) -> String {
        format!("{}.{}", self.level / 10, self.level % 10)
    }

    /// The playlist's `CODECS` entry: H.264 High (`64`), no constraint
    /// flags, and the level in hex: `avc1.64001f`.
    pub fn codecs(&self) -> String {
        if self.hevc() {
            return "hvc1.1.6.L123.90".into();
        }
        format!("avc1.6400{:02x}", self.level)
    }
}

/// What one transcode makes from one file.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// Smallest first.
    pub rungs: Vec<RungOut>,
    /// The rung a player starts on.
    pub start: usize,
    /// The sound every rung shares, made from the audio stream at this
    /// place among the file's audio streams; `None` for a silent file.
    pub audio: Option<(AudioSpec, usize)>,
    /// The file's length, in milliseconds: what the playlists list.
    pub duration_ms: u64,
    /// T5: a picture subtitle drawn into every rung, if one was chosen.
    pub burn: Option<Burn>,
    /// T4: an HDR picture mapped to SDR, and how.
    pub tonemap: Option<ToneMap>,
}

/// T4 (D88): an HDR picture mapped to SDR BT.709.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToneMap {
    /// The source's transfer as FFmpeg names it: `smpte2084` (PQ) or
    /// `arib-std-b67` (HLG).
    pub transfer: &'static str,
    pub mapper: crate::Mapper,
}

/// T5 (D87): a picture subtitle (PGS, VobSub, DVB) drawn into the video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burn {
    /// Its stream index in the file, as ffprobe numbers them (`0:N`).
    pub stream: u32,
    /// The video's upright size, which the subtitle's canvas is scaled
    /// to: a cropped film's subtitles are often drawn for the uncropped
    /// frame.
    pub width: u32,
    pub height: u32,
}

/// H.264's levels, as (level × 10, frame size in macroblocks, macroblocks
/// a second, the High profile's bit rate cap in kb/s): ITU-T H.264
/// table A-1, with High's 1.25 factor on the cap.
const LEVELS: [(u32, u64, u64, u32); 9] = [
    (30, 1_620, 40_500, 12_500),
    (31, 3_600, 108_000, 17_500),
    (32, 5_120, 216_000, 25_000),
    (40, 8_192, 245_760, 25_000),
    (41, 8_192, 245_760, 62_500),
    (42, 8_704, 522_240, 62_500),
    (50, 22_080, 589_824, 168_750),
    (51, 36_864, 983_040, 300_000),
    (52, 36_864, 2_073_600, 300_000),
];

/// The lowest level that holds a picture of `width` × `height` at `fps`
/// (30 when unknown) and `kbps`. Level 3.0 at the least: every player
/// that plays H.264 High plays it.
pub fn h264_level(width: u32, height: u32, fps: Option<f64>, kbps: u32) -> u32 {
    let mbs = u64::from(width.div_ceil(16)) * u64::from(height.div_ceil(16));
    let per_sec = (mbs as f64 * fps.unwrap_or(30.0)).ceil() as u64;
    LEVELS
        .iter()
        .find(|(_, fs, mbps, br)| mbs <= *fs && per_sec <= *mbps && kbps <= *br)
        .map_or(52, |l| l.0)
}

/// Rungs below this height drop every second frame of a source above
/// [`HALVE_ABOVE_FPS`] (D74).
pub const HALVE_BELOW_HEIGHT: u32 = 720;

/// A source above this frame rate is halved on the low rungs: 50 and 60
/// fps (and 59.94) are, 30 isn't.
pub const HALVE_ABOVE_FPS: f64 = 40.0;

/// What `plan`'s rungs are encoded as, for a source of `fps`. The audio
/// and duration are the caller's.
pub fn rungs_out(plan: &LadderPlan, fps: Option<f64>) -> Vec<RungOut> {
    plan.rungs
        .iter()
        .map(|r| {
            let short = r.width.min(r.height);
            let halved = fps.is_some_and(|f| f > HALVE_ABOVE_FPS) && short < HALVE_BELOW_HEIGHT;
            let out_fps = fps.map(|f| if halved { f / 2.0 } else { f });
            RungOut {
                name: r.name,
                width: r.width,
                height: r.height,
                max_kbps: r.max_kbps,
                fps: out_fps,
                halved,
                level: h264_level(r.width, r.height, out_fps, r.max_kbps),
            }
        })
        .collect()
}

/// A rest shorter than this after the last whole segment isn't listed: it
/// may hold no frame, and every segment listed has to exist (R25-15).
const LEAST_REST_MS: u64 = 250;

/// How many segments the film has: its length in whole segments, the
/// last one shorter. At least one.
pub fn segment_count(duration_ms: u64) -> u32 {
    let seg = u64::from(SEGMENT_SECS) * 1000;
    let count = duration_ms.saturating_add(seg - LEAST_REST_MS) / seg;
    u32::try_from(count.max(1)).unwrap_or(u32::MAX)
}

/// A segment's file name, as FFmpeg writes it and the playlists list it.
pub fn segment_name(n: u32) -> String {
    format!("seg-{n:05}.m4s")
}

/// The folder of the sound's rendition, beside the rungs'.
pub const AUDIO_FOLDER: &str = "audio";

/// A rendition's init segment, as the server publishes it in the
/// rendition's folder.
pub const INIT: &str = "init.mp4";

/// The name each run gives its init segments, as FFmpeg takes it: the
/// run's number, then the rendition's folder name (`%v`), unless there
/// is only one rendition, which FFmpeg doesn't name.
pub fn run_init_pattern(out: &Output, run: u64) -> String {
    if out.rungs.len() + usize::from(out.audio.is_some()) == 1 {
        format!("init-r{run}.mp4")
    } else {
        format!("init-r{run}_%v.mp4")
    }
}

/// The init segment run `run` writes in the rendition folder `folder`.
pub fn run_init_name(out: &Output, run: u64, folder: &str) -> String {
    run_init_pattern(out, run).replace("%v", folder)
}

/// A rung's peak, as the master playlist's `BANDWIDTH` names it, in
/// kb/s: its cap and the shared sound.
pub fn peak_kbps(out: &Output, rung: &RungOut) -> u32 {
    rung.max_kbps + out.audio.map_or(0, |(a, _)| a.kbps)
}

/// T6 (D82): `out` cut to the rungs whose peak fits `share_kbps`, a
/// remote session's share of the uplink budget, highest first. HEVC
/// beside H.264 is never where a player starts (D91).
pub fn within_share(out: &Output, share_kbps: u32) -> Option<Output> {
    let mut cut = out.clone();
    cut.rungs.retain(|r| peak_kbps(out, r) <= share_kbps);
    let all = out.rungs.iter().all(RungOut::hevc);
    cut.start = cut.rungs.iter().rposition(|r| all || !r.hevc())?;
    Some(cut)
}

/// Append alternatives after all AVC rungs so admission and slow-run
/// reductions always discard HEVC first. Equal caps keep both in share.
pub fn add_hevc(out: &mut Output) {
    for i in 0..out.rungs.len() {
        let mut alt = out.rungs[i].clone();
        alt.name = match alt.name {
            "360p" => "hevc-360p",
            "480p" => "hevc-480p",
            "540p" => "hevc-540p",
            "720p" => "hevc-720p",
            "1080p" => "hevc-1080p",
            _ => continue,
        };
        out.rungs.push(alt);
    }
}

/// The master playlist: each rung with its bandwidth, size, frame rate
/// and codecs, the sound as an audio group they share, and the rung to
/// start on listed first, where players start.
pub fn master_playlist(out: &Output) -> String {
    let mut text = String::from("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n");
    let audio_kbps = out.audio.map_or(0, |(a, _)| a.kbps);
    if out.audio.is_some() {
        text.push_str(&format!(
            "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"Sound\",DEFAULT=YES,AUTOSELECT=YES,\
             CHANNELS=\"2\",URI=\"{AUDIO_FOLDER}/playlist.m3u8\"\n"
        ));
    }
    let mut order: Vec<usize> = (0..out.rungs.len()).collect();
    if out.start < order.len() {
        order.remove(out.start);
        order.insert(0, out.start);
    }
    for i in order {
        let r = &out.rungs[i];
        // The cap is the peak; a capped-quality encode averages less.
        let peak = (r.max_kbps + audio_kbps) * 1000;
        let average = (r.max_kbps * 3 / 4 + audio_kbps) * 1000;
        let mut attrs = format!(
            "BANDWIDTH={peak},AVERAGE-BANDWIDTH={average},RESOLUTION={}x{}",
            r.width, r.height
        );
        if let Some(fps) = r.fps {
            attrs.push_str(&format!(",FRAME-RATE={fps:.3}"));
        }
        match out.audio {
            Some(_) => attrs.push_str(&format!(
                ",CODECS=\"{},mp4a.40.2\",AUDIO=\"aud\"",
                r.codecs()
            )),
            None => attrs.push_str(&format!(",CODECS=\"{}\"", r.codecs())),
        }
        text.push_str(&format!(
            "#EXT-X-STREAM-INF:{attrs}\n{}/playlist.m3u8\n",
            r.name
        ));
    }
    text
}

/// One rendition's playlist: the whole film in 6 s segments, the last
/// shorter, whole from the start. `start_secs` is where a player starts
/// (`EXT-X-START`): where the session's first run starts, for a viewer
/// resuming part way.
pub fn media_playlist(duration_ms: u64, init: &str, start_secs: u32) -> String {
    let count = segment_count(duration_ms);
    let seg_ms = u64::from(SEGMENT_SECS) * 1000;
    let mut text = format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{SEGMENT_SECS}\n\
         #EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-INDEPENDENT-SEGMENTS\n"
    );
    if start_secs > 0 {
        text.push_str(&format!("#EXT-X-START:TIME-OFFSET={start_secs}\n"));
    }
    text.push_str(&format!("#EXT-X-MAP:URI=\"{init}\"\n"));
    for n in 0..count {
        let len = (duration_ms - u64::from(n) * seg_ms).min(seg_ms);
        text.push_str(&format!(
            "#EXTINF:{}.{:03},\n{}\n",
            len / 1000,
            len % 1000,
            segment_name(n)
        ));
    }
    text.push_str("#EXT-X-ENDLIST\n");
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use parlour_core::ladder::{SourceVideo, H264_V1};

    fn mp4_box(name: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut b = (8 + payload.len() as u32).to_be_bytes().to_vec();
        b.extend_from_slice(name);
        b.extend_from_slice(payload);
        b
    }

    /// A fragment as FFmpeg's HLS muxer writes it: `sidx` (version 1, at
    /// 90 kHz), then `moof` with `mfhd` and a `traf` holding `tfdt`.
    fn fragment(sequence: u32, time: u64) -> Vec<u8> {
        let mut sidx = vec![1, 0, 0, 0, 0, 0, 0, 1];
        sidx.extend_from_slice(&90_000u32.to_be_bytes());
        sidx.extend_from_slice(&time.to_be_bytes());
        sidx.extend_from_slice(&[0; 12]);
        let mut mfhd = vec![0; 4];
        mfhd.extend_from_slice(&sequence.to_be_bytes());
        let mut tfdt = vec![1, 0, 0, 0];
        tfdt.extend_from_slice(&time.to_be_bytes());
        let traf = mp4_box(b"traf", &mp4_box(b"tfdt", &tfdt));
        let mut moof = mp4_box(b"mfhd", &mfhd);
        moof.extend(traf);
        let mut data = mp4_box(b"sidx", &sidx);
        data.extend(mp4_box(b"moof", &moof));
        data.extend(mp4_box(b"mdat", b"tfdt moof sidx"));
        data
    }

    #[test]
    fn a_fragment_from_a_restart_reads_as_one_from_the_start() {
        // Segment 7 from a run that began at 7: its first fragment, timed
        // from zero (plus a B-frame offset of 0.1 s).
        let mut data = fragment(1, 9_000);
        assert_eq!(align_fragment(&mut data, 7), Some(true));
        // 42 s on, at 90 kHz, and numbered as a run from the start would.
        assert_eq!(data, fragment(8, 42 * 90_000 + 9_000));
        // Aligned once: never shifted again.
        assert_eq!(align_fragment(&mut data, 7), Some(false));
        assert_eq!(data, fragment(8, 42 * 90_000 + 9_000));
        // Segment 9 from a run that began at 7 is its third fragment.
        let mut third = fragment(3, 12 * 90_000);
        assert_eq!(align_fragment(&mut third, 9), Some(true));
        assert_eq!(third, fragment(10, 54 * 90_000));
        // A sequence past the segment isn't this segment's.
        assert_eq!(align_fragment(&mut fragment(9, 0), 7), None);
    }

    #[test]
    fn levels_by_size_rate_and_bits() {
        // 1080p: 4.0 at 30 fps and 8 Mb/s, 4.2 at 60.
        assert_eq!(h264_level(1920, 1080, Some(30.0), 8000), 40);
        assert_eq!(h264_level(1920, 1080, Some(23.976), 8000), 40);
        assert_eq!(h264_level(1920, 1080, Some(60.0), 8000), 42);
        // Unknown rate counts as 30.
        assert_eq!(h264_level(1920, 1080, None, 8000), 40);
        // 720p: 3.1 at 30, 3.2 at 60.
        assert_eq!(h264_level(1280, 720, Some(30.0), 4500), 31);
        assert_eq!(h264_level(1280, 720, Some(60.0), 4500), 32);
        // 540p at 30 is over 3.0's rate (40 500 MB/s): 3.1.
        assert_eq!(h264_level(960, 540, Some(30.0), 2000), 31);
        // 360p at 25: 3.0, the least.
        assert_eq!(h264_level(640, 360, Some(25.0), 800), 30);
        // Bits alone can raise it: 1080p30 over 25 Mb/s is 4.1.
        assert_eq!(h264_level(1920, 1080, Some(30.0), 30_000), 41);
        // A portrait 1080p picture has the same macroblocks.
        assert_eq!(h264_level(1080, 1920, Some(30.0), 8000), 40);
    }

    #[test]
    fn codecs_name_the_level_in_hex() {
        let r = |level| RungOut {
            name: "x",
            width: 2,
            height: 2,
            max_kbps: 1,
            fps: None,
            halved: false,
            level,
        };
        assert_eq!(r(31).codecs(), "avc1.64001f");
        assert_eq!(r(40).codecs(), "avc1.640028");
        assert_eq!(r(42).codecs(), "avc1.64002a");
        assert_eq!(r(40).level_name(), "4.0");
        assert_eq!(r(31).level_name(), "3.1");
    }

    fn plan(w: u32, h: u32) -> LadderPlan {
        H264_V1
            .plan(&SourceVideo {
                width: w,
                height: h,
                kbps: None,
            })
            .unwrap()
    }

    #[test]
    fn low_rungs_halve_a_fast_source() {
        let p = plan(1920, 1080);
        let at60 = rungs_out(&p, Some(59.94));
        let halved: Vec<(&str, bool)> = at60.iter().map(|r| (r.name, r.halved)).collect();
        assert_eq!(
            halved,
            [
                ("360p", true),
                ("480p", true),
                ("540p", true),
                ("720p", false),
                ("1080p", false)
            ]
        );
        assert_eq!(at60[2].fps, Some(29.97));
        assert_eq!(at60[2].level, 31);
        assert_eq!(at60[4].level, 42);
        // 30 fps, and an unknown rate, aren't halved.
        assert!(rungs_out(&p, Some(30.0)).iter().all(|r| !r.halved));
        assert!(rungs_out(&p, None)
            .iter()
            .all(|r| !r.halved && r.fps.is_none()));
        // A portrait phone video: its short side decides.
        let phone = rungs_out(&plan(1080, 1920), Some(60.0));
        assert_eq!(
            (phone[2].width, phone[2].height, phone[2].halved),
            (540, 960, true)
        );
    }

    fn output() -> Output {
        let rungs = rungs_out(&plan(1920, 1080), Some(24.0));
        Output {
            rungs: vec![rungs[2].clone(), rungs[4].clone()],
            start: 0,
            audio: Some((H264_V1.audio, 0)),
            duration_ms: 62_500,
            burn: None,
            tonemap: None,
        }
    }

    #[test]
    fn hevc_never_displaces_the_avc_start() {
        let mut out = output();
        add_hevc(&mut out);
        assert_eq!(out.rungs.len(), 4);
        let limit = peak_kbps(&out, &out.rungs[0]);
        let cut = within_share(&out, limit).unwrap();
        assert_eq!(cut.rungs.len(), 2);
        assert!(!cut.rungs[cut.start].hevc());
        assert_eq!(cut.rungs[1].name, "hevc-540p");
        assert!(within_share(&out, limit - 1).is_none());
    }

    /// D191: a ladder that is all HEVC is cut as an H.264 one is.
    #[test]
    fn a_share_of_an_hevc_ladder_starts_on_its_best() {
        let plan = parlour_core::ladder::HEVC_V1
            .plan(&SourceVideo {
                width: 1920,
                height: 1080,
                kbps: None,
            })
            .unwrap();
        let whole = Output {
            rungs: rungs_out(&plan, Some(24.0)),
            start: plan.start,
            ..output()
        };
        // Peaks: 360p 608, 480p 1028, 540p 1328, 720p 2828, 1080p 4928.
        let cut = within_share(&whole, 2828).unwrap();
        assert_eq!(
            (cut.rungs.len(), cut.rungs[cut.start].name),
            (4, "hevc-720p")
        );
        assert_eq!(within_share(&whole, 608).unwrap().rungs.len(), 1);
        assert!(within_share(&whole, 607).is_none());
        let first = master_playlist(&cut);
        let first = first.lines().find(|l| l.starts_with("#EXT-X-STREAM-INF"));
        assert_eq!(
            first,
            Some(
                "#EXT-X-STREAM-INF:BANDWIDTH=2828000,AVERAGE-BANDWIDTH=2153000,\
                 RESOLUTION=1280x720,FRAME-RATE=24.000,\
                 CODECS=\"hvc1.1.6.L123.90,mp4a.40.2\",AUDIO=\"aud\""
            )
        );
    }

    /// T6: a remote share keeps the rungs whose peak (cap + sound) fits,
    /// starting at the highest kept.
    #[test]
    fn a_share_keeps_the_rungs_that_fit() {
        let rungs = rungs_out(&plan(1920, 1080), Some(24.0));
        let three = Output {
            rungs: vec![rungs[2].clone(), rungs[3].clone(), rungs[4].clone()],
            start: 0,
            audio: Some((H264_V1.audio, 0)),
            duration_ms: 62_500,
            burn: None,
            tonemap: None,
        };
        let names = |o: &Output| o.rungs.iter().map(|r| r.name).collect::<Vec<_>>();
        // Peaks: 540p 2128, 720p 4628, 1080p 8128 kb/s.
        let whole = within_share(&three, 8128).unwrap();
        assert_eq!(names(&whole), ["540p", "720p", "1080p"]);
        assert_eq!(whole.start, 2);
        let cut = within_share(&three, 8127).unwrap();
        assert_eq!(names(&cut), ["540p", "720p"]);
        assert_eq!(cut.start, 1, "the highest left");
        assert_eq!(names(&within_share(&three, 4627).unwrap()), ["540p"]);
        assert!(within_share(&three, 2127).is_none());
    }

    #[test]
    fn the_master_playlist() {
        assert_eq!(
            master_playlist(&output()),
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n\
             #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"Sound\",DEFAULT=YES,AUTOSELECT=YES,\
             CHANNELS=\"2\",URI=\"audio/playlist.m3u8\"\n\
             #EXT-X-STREAM-INF:BANDWIDTH=2128000,AVERAGE-BANDWIDTH=1628000,RESOLUTION=960x540,\
             FRAME-RATE=24.000,CODECS=\"avc1.64001f,mp4a.40.2\",AUDIO=\"aud\"\n540p/playlist.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=8128000,AVERAGE-BANDWIDTH=6128000,RESOLUTION=1920x1080,\
             FRAME-RATE=24.000,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"aud\"\n1080p/playlist.m3u8\n"
        );
        // A silent file: no audio group; the start rung first.
        let mut silent = output();
        silent.audio = None;
        silent.start = 1;
        silent.rungs[1].fps = None;
        let text = master_playlist(&silent);
        assert!(!text.contains("TYPE=AUDIO"), "{text}");
        let first = text
            .lines()
            .find(|l| l.starts_with("#EXT-X-STREAM-INF"))
            .unwrap();
        assert!(first.ends_with("CODECS=\"avc1.640028\""), "{first}");
        assert!(!first.contains("FRAME-RATE"), "{first}");
    }

    #[test]
    fn a_media_playlist_lists_the_whole_film() {
        let text = media_playlist(62_500, "init_0.mp4", 0);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[..7],
            [
                "#EXTM3U",
                "#EXT-X-VERSION:7",
                "#EXT-X-TARGETDURATION:6",
                "#EXT-X-MEDIA-SEQUENCE:0",
                "#EXT-X-PLAYLIST-TYPE:VOD",
                "#EXT-X-INDEPENDENT-SEGMENTS",
                "#EXT-X-MAP:URI=\"init_0.mp4\"",
            ]
        );
        // 62.5 s: ten of 6 s, and one of 2.5 s.
        let durations: Vec<&str> = lines
            .iter()
            .filter(|l| l.starts_with("#EXTINF:"))
            .copied()
            .collect();
        assert_eq!(durations.len(), 11);
        assert!(durations[..10].iter().all(|d| *d == "#EXTINF:6.000,"));
        assert_eq!(durations[10], "#EXTINF:2.500,");
        assert_eq!(lines[lines.len() - 2], "seg-00010.m4s");
        assert_eq!(lines[lines.len() - 1], "#EXT-X-ENDLIST");
        // A whole number of segments ends with a full one.
        let even = media_playlist(60_000, "init_2.mp4", 0);
        assert_eq!(even.matches("#EXTINF:6.000,").count(), 10);
        assert!(!even.contains("seg-00010"));
        // Resuming part way: the start is named.
        assert!(media_playlist(60_000, "init_0.mp4", 42).contains("#EXT-X-START:TIME-OFFSET=42\n"));
        // A tiny file still has one segment.
        assert_eq!(segment_count(0), 1);
        // A rest too short to be sure of a frame isn't listed.
        assert_eq!(segment_count(6_249), 1);
        assert!(media_playlist(6_249, "i", 0).contains("#EXTINF:6.000,\nseg-00000.m4s\n#EXT-X-END"));
        assert_eq!(segment_count(6_250), 2);
        assert!(media_playlist(6_250, "i", 0).contains("#EXTINF:0.250,\nseg-00001.m4s\n#EXT-X-END"));
    }
}

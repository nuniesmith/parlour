//! A live channel converted for players that can't show it as it is
//! (D151): FFmpeg reads the channel's own sliding HLS window from disk and
//! writes another one beside it, H.264 and AAC, which every player shows.
//! Arguments only.
//!
//! The picture is decoded and prepared on the CPU, also for a card: a
//! broadcast is at most a few megabits, and a card's decoder gives up on
//! damage that the CPU's carries on through.

use crate::{hls, BackendKind};

/// What to make of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picture {
    pub backend: BackendKind,
    /// The source's size and frame rate, as far as known.
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    /// An HDR picture, mapped to SDR. Always by zscale: it needs no device.
    pub tonemap: Option<hls::ToneMap>,
}

impl Picture {
    fn card(&self) -> bool {
        self.backend != BackendKind::Software
    }

    /// The most lines and kb/s: the ladder's 1080p on a card, and its 720p
    /// on the CPU, which has to keep up with the broadcast.
    fn most(&self) -> (u32, u32) {
        if self.card() {
            (1080, 8000)
        } else {
            (720, 4500)
        }
    }

    pub fn out_height(&self) -> u32 {
        self.height.min(self.most().0)
    }

    /// What it takes of the encoder's budget. A card makes a frame of each
    /// field, so an interlaced picture doubles its rate.
    pub fn cost(&self) -> crate::budget::RungCost {
        let height = self.out_height();
        let fps = self.fps.unwrap_or(30.0);
        crate::budget::RungCost {
            width: self.width * height / self.height.max(1),
            height,
            fps: Some(if self.card() && fps <= 30.0 {
                fps * 2.0
            } else {
                fps
            }),
        }
    }
}

/// The arguments: `playlist` read as it grows, `picture` made or (`None`)
/// copied, the sound made AAC or copied, and `out` (the output's own HLS
/// arguments) last.
pub fn args(
    playlist: &str,
    picture: Option<&Picture>,
    convert_sound: bool,
    out: &[String],
) -> Vec<String> {
    let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-v", "error"]
        .map(String::from)
        .to_vec();
    let device = crate::vaapi_device();
    match picture.map(|p| p.backend) {
        Some(BackendKind::Vaapi) => args.extend(crate::vaapi_device_args(&device)),
        Some(BackendKind::QuickSync) => args.extend(crate::qsv_device_args(&device)),
        _ => {}
    }
    // From the window's start, and never tired of waiting for more: the
    // channel's own run says when it is over.
    args.extend(
        [
            "-live_start_index",
            "0",
            "-max_reload",
            "1000",
            "-i",
            playlist,
        ]
        .map(String::from),
    );
    args.extend(["-map", "0:v:0?", "-map", "0:a:0?", "-sn", "-dn"].map(String::from));
    match picture {
        None => args.extend(["-c:v", "copy"].map(String::from)),
        Some(p) => {
            let (lines, kbps) = p.most();
            // Pictures that aren't interlaced pass through untouched.
            let mode = if p.card() { "send_field" } else { "send_frame" };
            let mut filters = vec![
                format!("bwdif=mode={mode}:deint=interlaced"),
                format!("scale=-2:min({lines}\\,ih)"),
            ];
            // At 4K this alone is slower than the broadcast (R25-16).
            if let Some(t) = &p.tonemap {
                filters.push(crate::tonemap_filter(t));
            }
            let (encoder, idr): (&[&str], _) = match p.backend {
                BackendKind::Nvenc => {
                    filters.push("format=nv12".into());
                    (&crate::NVENC, Some("-forced-idr"))
                }
                BackendKind::Vaapi => {
                    filters.push("format=nv12,hwupload".into());
                    (&crate::VAAPI, None)
                }
                BackendKind::QuickSync => {
                    filters.push(crate::QSV_UPLOAD.into());
                    (&crate::QSV, Some("-forced_idr"))
                }
                _ => (&crate::X264, Some("-forced-idr")),
            };
            args.extend(["-vf".into(), filters.join(",")]);
            args.extend(encoder.iter().map(|s| s.to_string()));
            if matches!(p.backend, BackendKind::Vaapi | BackendKind::QuickSync) {
                args.extend(["-b:v".into(), format!("{}k", crate::vaapi_average(kbps))]);
            }
            args.extend([
                "-maxrate".into(),
                format!("{kbps}k"),
                "-bufsize".into(),
                format!("{}k", kbps * 2),
            ]);
            args.extend(crate::keyframe_args(idr));
        }
    }
    if convert_sound {
        args.extend(crate::sound_args(&parlour_core::ladder::H264_V1.audio));
    } else {
        args.extend(["-c:a", "copy"].map(String::from));
    }
    args.extend(out.iter().cloned());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(backend: BackendKind) -> Picture {
        Picture {
            backend,
            width: 1920,
            height: 1080,
            fps: Some(29.97),
            tonemap: None,
        }
    }

    #[test]
    fn only_what_a_player_cant_show_is_converted() {
        let line = args("in.m3u8", None, true, &[]).join(" ");
        assert!(
            line.contains("-c:v copy") && line.contains("-c:a aac"),
            "{line}"
        );
        let p = picture(BackendKind::Software);
        let line = args("in.m3u8", Some(&p), false, &[]).join(" ");
        assert!(
            line.contains("libx264") && line.contains("-c:a copy"),
            "{line}"
        );
    }

    #[test]
    fn a_card_makes_a_larger_and_smoother_picture_than_the_cpu() {
        let cpu = picture(BackendKind::Software);
        assert_eq!((cpu.cost().width, cpu.cost().height), (1280, 720));
        assert_eq!(cpu.cost().fps, Some(29.97));
        let line = args("in.m3u8", Some(&cpu), true, &[]).join(" ");
        assert!(
            line.contains("send_frame") && line.contains("-maxrate 4500k"),
            "{line}"
        );
        let card = picture(BackendKind::Nvenc);
        assert_eq!((card.cost().height, card.cost().fps), (1080, Some(59.94)));
        let line = args("in.m3u8", Some(&card), true, &[]).join(" ");
        assert!(
            line.contains("send_field") && line.contains("h264_nvenc"),
            "{line}"
        );
        // HDR is mapped at the size it is shown at: at 4K it can't keep up.
        let hdr = Picture {
            tonemap: Some(hls::ToneMap {
                transfer: "arib-std-b67",
                mapper: crate::Mapper::Zscale,
            }),
            ..cpu
        };
        let line = args("in.m3u8", Some(&hdr), true, &[]).join(" ");
        assert!(line.find("scale=-2:") < line.find("tonemap="), "{line}");
        // A small picture is never made larger.
        let small = Picture {
            width: 720,
            height: 480,
            ..card
        };
        assert_eq!((small.cost().width, small.cost().height), (720, 480));
    }
}

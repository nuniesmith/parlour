//! The adaptive bit rate ladder (T10; D8, D68): the table of renditions
//! a transcode makes, and which of them suit one file.
//!
//! A ladder is data: a table of rungs, smallest first. Each rung is a box
//! that the picture is fitted into and the bit rates that size needs.
//! [`H264_V1`] is the first table: five H.264 rungs from 360p to 1080p,
//! and one AAC stereo track that every rung shares. [`Ladder::plan`]
//! picks the rungs that suit a source:
//! - none larger than the source: a picture is never scaled up;
//! - none that needs more bits than the source has;
//! - each a real step up from the one below.
//!
//! T3 encodes a plan, T11 counts its rungs against the encoder's budget,
//! and the player moves among them as the network allows. There is no
//! 2160p rung: a 4K file plays directly, or later from a pre-transcode
//! (T14), never from a live ladder.
//!
//! No I/O here: the caller gives the source's size and bit rate, as the
//! scan recorded them.

/// One row of a ladder table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RungSpec {
    /// The rung's name, after its box's short side: `720p`. Caches and
    /// playback reports can name a rung by it.
    pub name: &'static str,
    /// The box's long side, in pixels: 1280 for 720p.
    pub width: u32,
    /// The box's short side: 720 for 720p.
    pub height: u32,
    /// The least bit rate, kb/s, at which this size looks right in the
    /// ladder's codec. A source with less than this can't fill the rung,
    /// so it isn't made.
    pub min_kbps: u32,
    /// The rung's cap, kb/s: the most the encoder may spend. Easy
    /// pictures use less (capped-quality rate control, STREAMING.md §5
    /// item 8).
    pub max_kbps: u32,
}

/// The one sound track that every rung of a ladder shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSpec {
    /// The codec, as the catalog names codecs: `aac` is AAC-LC.
    pub codec: &'static str,
    pub channels: u32,
    /// Samples a second: 48000.
    pub sample_rate: u32,
    pub kbps: u32,
}

/// A ladder table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ladder {
    /// The video codec, as the catalog names codecs: `h264`.
    pub codec: &'static str,
    /// The codec profile that every rung uses: `high`.
    pub profile: &'static str,
    /// Smallest first. [`Ladder::check`] lists what the plan relies on.
    pub rungs: &'static [RungSpec],
    /// The rung a player starts on when it has nothing better to go by.
    pub start: &'static str,
    pub audio: AudioSpec,
}

/// The first ladder (D8, T10, D68): H.264 High in five rungs from 360p
/// to 1080p, with AAC-LC stereo at 128 kb/s for all of them. A player
/// with nothing better to go by starts at 540p.
pub const H264_V1: Ladder = Ladder {
    codec: "h264",
    profile: "high",
    rungs: &[
        RungSpec {
            name: "360p",
            width: 640,
            height: 360,
            min_kbps: 400,
            max_kbps: 800,
        },
        RungSpec {
            name: "480p",
            width: 854,
            height: 480,
            min_kbps: 1200,
            max_kbps: 1500,
        },
        RungSpec {
            name: "540p",
            width: 960,
            height: 540,
            min_kbps: 2000,
            max_kbps: 2000,
        },
        RungSpec {
            name: "720p",
            width: 1280,
            height: 720,
            min_kbps: 3000,
            max_kbps: 4500,
        },
        RungSpec {
            name: "1080p",
            width: 1920,
            height: 1080,
            min_kbps: 6000,
            max_kbps: 8000,
        },
    ],
    start: "540p",
    audio: AudioSpec {
        codec: "aac",
        channels: 2,
        sample_rate: 48_000,
        kbps: 128,
    },
};

/// The same sizes in HEVC (D191), for a device whose chip plays it. Its
/// bit rates are three fifths of [`H264_V1`]'s, close to what Apple's
/// HLS specification gives HEVC at 24 frames a second.
pub const HEVC_V1: Ladder = Ladder {
    codec: "hevc",
    profile: "main",
    rungs: &[
        RungSpec {
            name: "hevc-360p",
            width: 640,
            height: 360,
            min_kbps: 240,
            max_kbps: 480,
        },
        RungSpec {
            name: "hevc-480p",
            width: 854,
            height: 480,
            min_kbps: 720,
            max_kbps: 900,
        },
        RungSpec {
            name: "hevc-540p",
            width: 960,
            height: 540,
            min_kbps: 1200,
            max_kbps: 1200,
        },
        RungSpec {
            name: "hevc-720p",
            width: 1280,
            height: 720,
            min_kbps: 1800,
            max_kbps: 2700,
        },
        RungSpec {
            name: "hevc-1080p",
            width: 1920,
            height: 1080,
            min_kbps: 3600,
            max_kbps: 4800,
        },
    ],
    start: "hevc-540p",
    audio: H264_V1.audio,
};

/// What a plan needs to know about a file's video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceVideo {
    /// The picture's width in pixels, as the scan recorded it.
    pub width: u32,
    /// The picture's height in pixels.
    pub height: u32,
    /// Its bit rate in kb/s: the video stream's own when the scan has
    /// it, otherwise the whole file's, which counts the sound too and so
    /// errs high. `None` or 0 when it isn't known: then only the size
    /// limits the plan.
    pub kbps: Option<u32>,
}

/// One rung of a plan: what T3 asks the encoder for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rung {
    /// The table row's name: `720p`.
    pub name: &'static str,
    /// The picture's width in pixels. Even, as H.264's 4:2:0 needs.
    pub width: u32,
    /// The picture's height in pixels. Even.
    pub height: u32,
    /// The encoder's cap, kb/s: the row's, or the source's bit rate when
    /// that is lower.
    pub max_kbps: u32,
}

/// The rungs that one file gets from a ladder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LadderPlan {
    pub codec: &'static str,
    pub profile: &'static str,
    /// Smallest first. Never empty.
    pub rungs: Vec<Rung>,
    /// Where in `rungs` a player starts: the ladder's start rung, or the
    /// biggest rung below it when the file doesn't get that one.
    pub start: usize,
    pub audio: AudioSpec,
}

impl LadderPlan {
    /// The rung a player starts on when it has nothing better to go by.
    pub fn start_rung(&self) -> &Rung {
        &self.rungs[self.start]
    }
}

/// How much bigger in pixels a rung must be than the one below it: 1.2
/// times (6/5). A picture only slightly bigger than a box would
/// otherwise get a rung of its own that looks the same as the one below.
const STEP: (u64, u64) = (6, 5);

impl Ladder {
    /// The rungs that suit `source`, or `None` when it has no size.
    ///
    /// Going up the table, each box holds the picture fitted inside it,
    /// keeping its shape; a portrait picture turns the box. The plan
    /// stops:
    /// - after the first box that holds the picture at its own size:
    ///   that rung is the source's size, and nothing is scaled up;
    /// - before a rung with less than 1.2 times the pixels of the one
    ///   below it;
    /// - before a rung whose least bit rate is more than the source's.
    ///
    /// The first rung is always made. Each rung's cap is the row's, or
    /// the source's bit rate when that is lower.
    pub fn plan(&self, source: &SourceVideo) -> Option<LadderPlan> {
        if source.width < 2 || source.height < 2 {
            return None;
        }
        let source_kbps = source.kbps.filter(|&kbps| kbps > 0);
        let start_row = self
            .rungs
            .iter()
            .position(|r| r.name == self.start)
            .unwrap_or(0);
        let mut rungs: Vec<Rung> = Vec::new();
        let mut start = 0;
        for (row, spec) in self.rungs.iter().enumerate() {
            let (width, height, whole) = fit(source.width, source.height, spec);
            if let Some(below) = rungs.last() {
                if pixels(width, height) * STEP.1 < pixels(below.width, below.height) * STEP.0 {
                    break;
                }
                if source_kbps.is_some_and(|kbps| spec.min_kbps > kbps) {
                    break;
                }
            }
            if row <= start_row {
                start = rungs.len();
            }
            rungs.push(Rung {
                name: spec.name,
                width,
                height,
                max_kbps: source_kbps.map_or(spec.max_kbps, |kbps| kbps.min(spec.max_kbps)),
            });
            if whole {
                break;
            }
        }
        if rungs.is_empty() {
            return None;
        }
        Some(LadderPlan {
            codec: self.codec,
            profile: self.profile,
            rungs,
            start,
            audio: self.audio,
        })
    }

    /// What the plan relies on, checked:
    /// - at least one rung, and the start rung among them, each name
    ///   once;
    /// - each box's sides even and above 0, the long side first;
    /// - each box bigger than the one below it on both sides, with at
    ///   least 1.2 times its pixels;
    /// - each rung's bit rates with 0 < least ≤ cap, and its least above
    ///   the cap of the rung below, so every rung is a step up in bits;
    /// - the sound's channels, rate and bit rate above 0.
    ///
    /// The tests check every ladder defined here.
    pub fn check(&self) -> Result<(), String> {
        if self.rungs.is_empty() {
            return Err("a ladder needs at least one rung".into());
        }
        if !self.rungs.iter().any(|r| r.name == self.start) {
            return Err(format!("the start rung {} isn't in the ladder", self.start));
        }
        for (i, r) in self.rungs.iter().enumerate() {
            if self.rungs[..i].iter().any(|other| other.name == r.name) {
                return Err(format!("{} is in the ladder twice", r.name));
            }
            if r.width == 0 || r.height == 0 || r.width % 2 != 0 || r.height % 2 != 0 {
                return Err(format!(
                    "{}: a box's sides must be even and above 0",
                    r.name
                ));
            }
            if r.width < r.height {
                return Err(format!("{}: a box gives its long side first", r.name));
            }
            if r.min_kbps == 0 || r.min_kbps > r.max_kbps {
                return Err(format!(
                    "{}: its bit rates must have 0 < least ≤ cap",
                    r.name
                ));
            }
        }
        for pair in self.rungs.windows(2) {
            let (below, above) = (&pair[0], &pair[1]);
            if above.width <= below.width || above.height <= below.height {
                return Err(format!(
                    "{}: its box must be bigger than {}'s on both sides",
                    above.name, below.name
                ));
            }
            if pixels(above.width, above.height) * STEP.1
                < pixels(below.width, below.height) * STEP.0
            {
                return Err(format!(
                    "{}: its box must have at least 1.2 times {}'s pixels",
                    above.name, below.name
                ));
            }
            if above.min_kbps <= below.max_kbps {
                return Err(format!(
                    "{}: its least bit rate must be above {}'s cap",
                    above.name, below.name
                ));
            }
        }
        let audio = &self.audio;
        if audio.channels == 0 || audio.sample_rate == 0 || audio.kbps == 0 {
            return Err("the sound's channels, rate and bit rate must be above 0".into());
        }
        Ok(())
    }
}

fn pixels(width: u32, height: u32) -> u64 {
    u64::from(width) * u64::from(height)
}

/// The size of a `width`×`height` picture fitted inside `spec`'s box,
/// keeping its shape, and whether the box holds it at its own size.
///
/// Sizes are even, as H.264's 4:2:0 needs. A scaled side is rounded to
/// the nearest even number, halves up, as FFmpeg's `scale=W:-2` does.
/// A side kept at the source's size is rounded down, so nothing grows.
fn fit(width: u32, height: u32, spec: &RungSpec) -> (u32, u32, bool) {
    // A portrait picture turns the box.
    let (box_w, box_h) = if height > width {
        (spec.height, spec.width)
    } else {
        (spec.width, spec.height)
    };
    if width <= box_w && height <= box_h {
        return (even_down(width), even_down(height), true);
    }
    // The side that reaches the box first binds. Compare the shapes,
    // width/height against box_w/box_h, without dividing.
    if u64::from(width) * u64::from(box_h) >= u64::from(height) * u64::from(box_w) {
        (box_w, scaled_even(height, box_w, width), false)
    } else {
        (scaled_even(width, box_h, height), box_h, false)
    }
}

/// `side × to / from`, rounded to the nearest even number, halves up;
/// never below 2. Only called to shrink a side (`to < from`), so the
/// result fits.
fn scaled_even(side: u32, to: u32, from: u32) -> u32 {
    let scaled = u64::from(side) * u64::from(to);
    let pair = u64::from(from) * 2;
    let pairs = (scaled + pair / 2) / pair;
    ((pairs * 2) as u32).max(2)
}

fn even_down(side: u32) -> u32 {
    (side & !1).max(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(width: u32, height: u32, kbps: Option<u32>) -> SourceVideo {
        SourceVideo {
            width,
            height,
            kbps,
        }
    }

    fn plan(width: u32, height: u32, kbps: Option<u32>) -> LadderPlan {
        H264_V1
            .plan(&source(width, height, kbps))
            .expect("a source with a size has a plan")
    }

    /// A plan made from the size alone.
    fn plan_of(width: u32, height: u32) -> LadderPlan {
        plan(width, height, None)
    }

    fn sizes(plan: &LadderPlan) -> Vec<(u32, u32)> {
        plan.rungs.iter().map(|r| (r.width, r.height)).collect()
    }

    fn names(plan: &LadderPlan) -> Vec<&'static str> {
        plan.rungs.iter().map(|r| r.name).collect()
    }

    fn caps(plan: &LadderPlan) -> Vec<u32> {
        plan.rungs.iter().map(|r| r.max_kbps).collect()
    }

    /// The table's row number for a rung's name.
    fn row(name: &str) -> usize {
        H264_V1
            .rungs
            .iter()
            .position(|r| r.name == name)
            .expect("a rung of the table")
    }

    #[test]
    fn the_first_ladder_keeps_its_own_rules() {
        assert_eq!(H264_V1.check(), Ok(()));
        assert_eq!(
            H264_V1.audio,
            AudioSpec {
                codec: "aac",
                channels: 2,
                sample_rate: 48_000,
                kbps: 128,
            }
        );
        // D8: no 2160p rung in a live ladder.
        assert_eq!(H264_V1.rungs.last().map(|r| r.height), Some(1080));
    }

    #[test]
    fn hevc_has_the_same_sizes_at_three_fifths_of_the_bits() {
        assert_eq!(HEVC_V1.check(), Ok(()));
        assert_eq!(HEVC_V1.audio, H264_V1.audio);
        assert_eq!(HEVC_V1.rungs.len(), H264_V1.rungs.len());
        for (hevc, avc) in HEVC_V1.rungs.iter().zip(H264_V1.rungs) {
            assert_eq!(hevc.name.strip_prefix("hevc-"), Some(avc.name));
            assert_eq!((hevc.width, hevc.height), (avc.width, avc.height));
            assert_eq!(hevc.min_kbps * 5, avc.min_kbps * 3, "{}", avc.name);
            assert_eq!(hevc.max_kbps * 5, avc.max_kbps * 3, "{}", avc.name);
        }
        // A film of 2.5 Mb/s, as HEVC films often are, keeps its 720p.
        let thin = source(1920, 1080, Some(2500));
        let plan = HEVC_V1.plan(&thin).unwrap();
        assert_eq!(caps(&plan), [480, 900, 1200, 2500]);
        assert_eq!(plan.start_rung().name, "hevc-540p");
    }

    #[test]
    fn check_says_what_is_wrong() {
        fn rung(
            name: &'static str,
            width: u32,
            height: u32,
            min_kbps: u32,
            max_kbps: u32,
        ) -> RungSpec {
            RungSpec {
                name,
                width,
                height,
                min_kbps,
                max_kbps,
            }
        }
        fn check(rungs: Vec<RungSpec>, start: &'static str) -> String {
            let ladder = Ladder {
                rungs: Box::leak(rungs.into_boxed_slice()),
                start,
                ..H264_V1
            };
            ladder.check().expect_err("a broken ladder")
        }
        let small = rung("360p", 640, 360, 400, 800);
        let big = rung("720p", 1280, 720, 3000, 4500);

        assert!(check(vec![], "360p").contains("at least one rung"));
        assert!(check(vec![small, big], "540p").contains("start rung 540p"));
        assert!(check(vec![small, small], "360p").contains("twice"));
        let odd = rung("480p", 853, 480, 1200, 1500);
        assert!(check(vec![small, odd], "360p").contains("even"));
        let tall = rung("360p", 360, 640, 400, 800);
        assert!(check(vec![tall], "360p").contains("long side first"));
        let upside_down = rung("360p", 640, 360, 900, 800);
        assert!(check(vec![upside_down], "360p").contains("least ≤ cap"));
        let not_bigger = rung("480p", 640, 480, 1200, 1500);
        assert!(check(vec![small, not_bigger], "360p").contains("on both sides"));
        let barely_bigger = rung("400p", 680, 382, 1200, 1500);
        assert!(check(vec![small, barely_bigger], "360p").contains("1.2 times"));
        let overlapping = rung("720p", 1280, 720, 700, 4500);
        assert!(check(vec![small, overlapping], "360p").contains("above 360p's cap"));
        let silent = Ladder {
            audio: AudioSpec {
                kbps: 0,
                ..H264_V1.audio
            },
            ..H264_V1
        };
        assert!(silent.check().unwrap_err().contains("sound"));
    }

    #[test]
    fn a_1080p_source_gets_every_rung() {
        let plan = plan(1920, 1080, None);
        assert_eq!(names(&plan), ["360p", "480p", "540p", "720p", "1080p"]);
        assert_eq!(
            sizes(&plan),
            [
                (640, 360),
                (854, 480),
                (960, 540),
                (1280, 720),
                (1920, 1080)
            ]
        );
        assert_eq!(caps(&plan), [800, 1500, 2000, 4500, 8000]);
        assert_eq!(plan.start_rung().name, "540p");
        assert_eq!((plan.codec, plan.profile), ("h264", "high"));
        assert_eq!(plan.audio, H264_V1.audio);
    }

    #[test]
    fn a_4k_source_tops_out_at_1080p() {
        let plan = plan(3840, 2160, Some(60_000));
        assert_eq!(plan.rungs.len(), 5);
        assert_eq!(
            plan.rungs.last(),
            Some(&Rung {
                name: "1080p",
                width: 1920,
                height: 1080,
                max_kbps: 8000,
            })
        );
        // DCI 4K is a little wider than 16:9: the width binds.
        assert_eq!(sizes(&plan_of(4096, 2160)).last(), Some(&(1920, 1012)));
    }

    #[test]
    fn a_wide_film_keeps_its_shape() {
        // 2.40:1 scope: the width binds, and the top rung is the source.
        assert_eq!(
            sizes(&plan_of(1920, 800)),
            [(640, 266), (854, 356), (960, 400), (1280, 534), (1920, 800)]
        );
        // 1.85:1 flat, cropped.
        assert_eq!(
            sizes(&plan_of(1920, 1040)),
            [
                (640, 346),
                (854, 462),
                (960, 520),
                (1280, 694),
                (1920, 1040)
            ]
        );
    }

    #[test]
    fn a_4_3_source_is_fitted_by_its_height() {
        assert_eq!(
            sizes(&plan_of(1440, 1080)),
            [(480, 360), (640, 480), (720, 540), (960, 720), (1440, 1080)]
        );
        // The source-size rung is named for the box that holds it.
        assert_eq!(plan_of(1440, 1080).rungs[4].name, "1080p");
    }

    #[test]
    fn a_smaller_source_stops_at_its_own_size() {
        let hd = plan(1280, 720, Some(3500));
        assert_eq!(names(&hd), ["360p", "480p", "540p", "720p"]);
        assert_eq!(sizes(&hd).last(), Some(&(1280, 720)));
        assert_eq!(caps(&hd), [800, 1500, 2000, 3500]);
        assert_eq!(hd.start_rung().name, "540p");

        // A DVD (720×480, stored size): two rungs, and a start below
        // 540p because the file has no 540p.
        let dvd = plan(720, 480, Some(6000));
        assert_eq!(sizes(&dvd), [(540, 360), (720, 480)]);
        assert_eq!(names(&dvd), ["360p", "480p"]);
        assert_eq!(dvd.start_rung().name, "480p");
    }

    #[test]
    fn a_source_just_over_a_box_gets_no_copy_of_the_rung_below() {
        // 1288×724 is barely bigger than 720p: its own size would be a
        // 1080p rung that looks like the 720p one, at twice the bits.
        let near = plan(1288, 724, Some(20_000));
        assert_eq!(names(&near), ["360p", "480p", "540p", "720p"]);
        assert_eq!(sizes(&near).last(), Some(&(1280, 720)));
        // 1600×900 is a real step above 720p, so it gets its own rung.
        let step = plan(1600, 900, Some(20_000));
        assert_eq!(names(&step).last(), Some(&"1080p"));
        assert_eq!(sizes(&step).last(), Some(&(1600, 900)));
    }

    #[test]
    fn a_tiny_source_gets_one_rung_at_its_own_size() {
        let plan = plan(320, 240, Some(500));
        assert_eq!(
            plan.rungs,
            [Rung {
                name: "360p",
                width: 320,
                height: 240,
                max_kbps: 500,
            }]
        );
        assert_eq!(plan.start, 0);
    }

    #[test]
    fn odd_sizes_are_made_even() {
        // Scaled sides round to the nearest even number; a side kept at
        // the source's size rounds down.
        assert_eq!(sizes(&plan_of(853, 479)), [(640, 360), (852, 478)]);
        assert_eq!(sizes(&plan_of(705, 397)), [(640, 360), (704, 396)]);
    }

    #[test]
    fn a_portrait_picture_turns_the_box() {
        let portrait = plan_of(1080, 1920);
        let landscape = plan_of(1920, 1080);
        assert_eq!(names(&portrait), names(&landscape));
        assert_eq!(caps(&portrait), caps(&landscape));
        let turned: Vec<(u32, u32)> = sizes(&landscape).into_iter().map(|(w, h)| (h, w)).collect();
        assert_eq!(sizes(&portrait), turned);
    }

    #[test]
    fn the_source_bit_rate_caps_and_prunes_the_rungs() {
        // Enough for every rung's least, but under the 1080p cap.
        assert_eq!(
            caps(&plan(1920, 1080, Some(6200))),
            [800, 1500, 2000, 4500, 6200]
        );
        // Below 1080p's least (6000): a 1080p H.264 rung would look
        // worse than the 720p one.
        let plan_5m = plan(1920, 1080, Some(5000));
        assert_eq!(names(&plan_5m), ["360p", "480p", "540p", "720p"]);
        assert_eq!(caps(&plan_5m), [800, 1500, 2000, 4500]);
        // Between rungs: 720p's least is 3000.
        let plan_2500 = plan(1920, 1080, Some(2500));
        assert_eq!(names(&plan_2500), ["360p", "480p", "540p"]);
        // No 540p: the start falls to the biggest rung below it.
        let plan_1800 = plan(1920, 1080, Some(1800));
        assert_eq!(caps(&plan_1800), [800, 1500]);
        assert_eq!(plan_1800.start_rung().name, "480p");
        // Below even the first rung's least: still one rung, capped at
        // what the file has.
        let plan_300 = plan(1920, 1080, Some(300));
        assert_eq!(sizes(&plan_300), [(640, 360)]);
        assert_eq!(caps(&plan_300), [300]);
    }

    #[test]
    fn an_unknown_bit_rate_limits_nothing() {
        let unknown = plan(1920, 1080, None);
        assert_eq!(plan(1920, 1080, Some(0)), unknown);
        assert_eq!(plan(1920, 1080, Some(u32::MAX)), unknown);
    }

    #[test]
    fn a_source_without_a_size_has_no_plan() {
        for (width, height) in [(0, 1080), (1920, 0), (1, 1), (1920, 1)] {
            assert_eq!(H264_V1.plan(&source(width, height, None)), None);
        }
        let empty = Ladder {
            rungs: &[],
            ..H264_V1
        };
        assert_eq!(empty.plan(&source(1920, 1080, None)), None);
    }

    #[test]
    fn every_plan_steps_up_within_the_source() {
        let sizes = [
            (7680, 4320),
            (3840, 2160),
            (4096, 2160),
            (3840, 1600),
            (1920, 1080),
            (1920, 1040),
            (1920, 800),
            (1440, 1080),
            (1600, 900),
            (1366, 768),
            (1288, 724),
            (1280, 720),
            (1280, 544),
            (1024, 576),
            (960, 540),
            (854, 480),
            (853, 479),
            (720, 576),
            (720, 480),
            (704, 396),
            (640, 480),
            (640, 352),
            (480, 270),
            (320, 240),
            (176, 144),
            (2, 2),
            (1080, 1920),
            (720, 1280),
            (1920, 1920),
            (5000, 400),
            (400, 5000),
        ];
        let rates = [
            None,
            Some(0),
            Some(1),
            Some(300),
            Some(1000),
            Some(1800),
            Some(2000),
            Some(2500),
            Some(4600),
            Some(6000),
            Some(7999),
            Some(8000),
            Some(20_000),
            Some(80_000),
        ];
        let start_row = row(H264_V1.start);
        for (width, height) in sizes {
            for kbps in rates {
                let plan = plan(width, height, kbps);
                let what = format!("{width}×{height} at {kbps:?}: {:?}", plan.rungs);
                assert!(!plan.rungs.is_empty(), "{what}");
                // The start is the biggest rung at or below the table's.
                assert!(row(plan.start_rung().name) <= start_row, "{what}");
                if let Some(next) = plan.rungs.get(plan.start + 1) {
                    assert!(row(next.name) > start_row, "{what}");
                }
                for r in &plan.rungs {
                    assert!(r.width % 2 == 0 && r.height % 2 == 0, "{what}");
                    assert!(r.width >= 2 && r.height >= 2, "{what}");
                    // Never bigger than the source, nor than the box.
                    assert!(r.width <= width && r.height <= height, "{what}");
                    let spec = &H264_V1.rungs[row(r.name)];
                    let (long, short) = (r.width.max(r.height), r.width.min(r.height));
                    assert!(long <= spec.width && short <= spec.height, "{what}");
                    // Its shape is the source's, to a pixel or two of rounding.
                    let skew = (i64::from(r.width) * i64::from(height)
                        - i64::from(r.height) * i64::from(width))
                    .unsigned_abs();
                    assert!(skew <= u64::from(width.max(height)), "{what}");
                    // Never more bits than the row's cap or the file's.
                    assert!(r.max_kbps > 0 && r.max_kbps <= spec.max_kbps, "{what}");
                    if let Some(kbps) = kbps.filter(|&kbps| kbps > 0) {
                        assert!(r.max_kbps <= kbps, "{what}");
                    }
                }
                for pair in plan.rungs.windows(2) {
                    let (below, above) = (&pair[0], &pair[1]);
                    assert!(row(above.name) > row(below.name), "{what}");
                    assert!(above.width >= below.width && above.height >= below.height);
                    assert!(
                        pixels(above.width, above.height) * 5
                            >= pixels(below.width, below.height) * 6,
                        "{what}"
                    );
                    assert!(above.max_kbps > below.max_kbps, "{what}");
                }
            }
        }
    }
}

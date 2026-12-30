//! T11 (D81): how much converting a backend can take at once, and
//! whether a new session fits. Pure functions; the server keeps the
//! measurements and counts what runs.
//!
//! - **NVENC** on a GeForce has a driver limit on encoder sessions:
//!   [`NVENC_SESSIONS`] per system today, which an admin can override.
//!   Every rung of a run is one encoder session.
//! - **VA-API, QSV and software** have no session limit, only
//!   throughput: a timed encode measures how many pixels a second the
//!   backend converts ([`pixel_rate`]), and each rung costs its picture
//!   size times its frame rate.
//! - **Headroom.** A session is admitted only within the budget less
//!   its headroom ([`HEADROOM_PERCENT`] of a throughput, one NVENC
//!   session), so a run already going keeps faster than real time.

/// NVENC's encoder sessions per system on a GeForce, as the driver
/// allows today (D48's card). Drivers change it: an admin can override.
pub const NVENC_SESSIONS: u32 = 12;

/// The share of a measured throughput kept free.
pub const HEADROOM_PERCENT: u64 = 20;

/// How long T11's timed encode runs, in seconds of the test picture.
pub const TIMED_SECS: u32 = 5;

/// What a backend can run at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    /// Encoder sessions (NVENC): one per rung.
    Sessions(u32),
    /// Pixels a second, measured.
    Pixels(u64),
}

/// The pixels a second a timed encode converted: `secs` seconds of a
/// `width`×`height` picture at `fps`, done in `elapsed`. `None` for an
/// encode that took no time.
pub fn pixel_rate(
    width: u32,
    height: u32,
    fps: u32,
    secs: u32,
    elapsed: std::time::Duration,
) -> Option<u64> {
    let micros = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
    if micros == 0 {
        return None;
    }
    let pixels = u64::from(width) * u64::from(height) * u64::from(fps) * u64::from(secs);
    Some(u64::try_from(u128::from(pixels) * 1_000_000 / u128::from(micros)).unwrap_or(u64::MAX))
}

/// One rung, as the budget counts it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RungCost {
    pub width: u32,
    pub height: u32,
    /// Its frame rate; 30 when the source's isn't known.
    pub fps: Option<f64>,
}

impl RungCost {
    /// Pixels a second to make this rung in real time.
    pub fn pixels(&self) -> u64 {
        let fps = self.fps.unwrap_or(30.0).max(1.0);
        (f64::from(self.width) * f64::from(self.height) * fps).ceil() as u64
    }
}

/// What `rungs` take of `budget`: sessions, or pixels a second.
pub fn usage(budget: Budget, rungs: &[RungCost]) -> u64 {
    match budget {
        Budget::Sessions(_) => rungs.len() as u64,
        Budget::Pixels(_) => rungs.iter().map(RungCost::pixels).sum(),
    }
}

/// The part of `budget` sessions may take: less the headroom.
pub fn usable(budget: Budget) -> u64 {
    match budget {
        Budget::Sessions(n) => u64::from(n.saturating_sub(1)),
        Budget::Pixels(p) => p / 100 * (100 - HEADROOM_PERCENT),
    }
}

/// Whether a new session's ladder fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// Every rung fits.
    Whole,
    /// Only this many of its rungs fit, counted from the smallest.
    Fewer(usize),
    /// Not even its smallest rung fits.
    Full,
}

/// Admit a session whose rungs (smallest first) are `wanted`, while
/// `used` of `budget` is taken by the sessions already converting:
/// whole if it fits within [`usable`], otherwise as many of its smallest
/// rungs as fit, otherwise not at all.
///
/// Of a card's sessions it takes at most half of what is free, but two
/// when there are two (D191): the whole ladder is five, and two viewers
/// would otherwise leave nothing for a third.
pub fn admit(budget: Budget, used: u64, wanted: &[RungCost]) -> Admission {
    let mut room = usable(budget).saturating_sub(used);
    if let Budget::Sessions(_) = budget {
        room = room.min((room / 2).max(2));
    }
    let mut taken = 0u64;
    let mut fit = 0;
    for rung in wanted {
        taken += usage(budget, std::slice::from_ref(rung));
        if taken > room {
            break;
        }
        fit += 1;
    }
    match fit {
        0 => Admission::Full,
        n if n == wanted.len() => Admission::Whole,
        n => Admission::Fewer(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P540: RungCost = RungCost {
        width: 960,
        height: 540,
        fps: Some(24.0),
    };
    const P1080: RungCost = RungCost {
        width: 1920,
        height: 1080,
        fps: Some(24.0),
    };

    #[test]
    fn a_timed_encode_gives_pixels_a_second() {
        // 5 s of 720p at 24 fps in 2.5 s: twice real time.
        use std::time::Duration;
        assert_eq!(
            pixel_rate(1280, 720, 24, 5, Duration::from_millis(2500)),
            Some(1280 * 720 * 24 * 2)
        );
        assert_eq!(pixel_rate(1280, 720, 24, 5, Duration::ZERO), None);
    }

    #[test]
    fn a_rung_costs_its_size_times_its_rate() {
        assert_eq!(P540.pixels(), 960 * 540 * 24);
        let unknown = RungCost { fps: None, ..P540 };
        assert_eq!(unknown.pixels(), 960 * 540 * 30);
    }

    /// NVENC: one session per rung, the cap less one.
    #[test]
    fn nvenc_admits_by_sessions() {
        let b = Budget::Sessions(NVENC_SESSIONS);
        let two = [P540, P1080];
        // 11 usable: 9 in use leaves 2.
        assert_eq!(admit(b, 9, &two), Admission::Whole);
        assert_eq!(admit(b, 10, &two), Admission::Fewer(1));
        assert_eq!(admit(b, 11, &two), Admission::Full);
        // An override below one session admits nothing.
        assert_eq!(admit(Budget::Sessions(1), 0, &two), Admission::Full);
    }

    /// D191: four viewers of a five-size ladder at once, each new one
    /// with fewer sizes, before a fifth is turned away.
    #[test]
    fn a_viewer_leaves_half_of_the_card_for_the_next() {
        let b = Budget::Sessions(NVENC_SESSIONS);
        let five = [P540; 5];
        assert_eq!(admit(b, 0, &five), Admission::Whole);
        assert_eq!(admit(b, 5, &five), Admission::Fewer(3));
        assert_eq!(admit(b, 5 + 3, &five), Admission::Fewer(2));
        assert_eq!(admit(b, 5 + 3 + 2, &five), Admission::Fewer(1));
        assert_eq!(admit(b, 5 + 3 + 2 + 1, &five), Admission::Full);
        // A ladder within half of it is whole.
        assert_eq!(admit(b, 5, &five[..3]), Admission::Whole);
    }

    /// A throughput: 80% of what was measured.
    #[test]
    fn a_throughput_admits_by_pixels() {
        let both = P540.pixels() + P1080.pixels();
        // Measured exactly what both rungs need: 80% of it doesn't
        // hold the 1080p rung, but holds the 540p one.
        let b = Budget::Pixels(both);
        assert_eq!(admit(b, 0, &[P540, P1080]), Admission::Fewer(1));
        // With room to spare, whole; already used up, full.
        let b = Budget::Pixels(both * 2);
        assert_eq!(admit(b, 0, &[P540, P1080]), Admission::Whole);
        assert_eq!(admit(b, usable(b), &[P540, P1080]), Admission::Full);
        assert_eq!(
            admit(b, usable(b) - P540.pixels(), &[P540, P1080]),
            Admission::Fewer(1)
        );
    }

    #[test]
    fn usage_counts_what_the_budget_counts() {
        let rungs = [P540, P1080];
        assert_eq!(usage(Budget::Sessions(12), &rungs), 2);
        assert_eq!(
            usage(Budget::Pixels(1), &rungs),
            P540.pixels() + P1080.pixels()
        );
    }
}

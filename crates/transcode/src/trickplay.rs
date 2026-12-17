//! T28 (D90): scrub thumbnails. One frame every [`INTERVAL_MS`], scaled
//! to [`WIDTH`] px wide, tiled [`COLUMNS`] × [`ROWS`] to a JPEG sheet.
//! Pure: the server runs the command and serves the sheets.
//!
//! Only keyframes are decoded (`-skip_frame nokey`), so a whole film
//! costs a fraction of a transcode; each tile is the keyframe nearest its
//! time, not the exact frame.

use serde::Serialize;

/// A thumbnail every 10 s.
pub const INTERVAL_MS: u64 = 10_000;
/// Each thumbnail's width; the height follows the picture.
pub const WIDTH: u32 = 320;
pub const COLUMNS: u32 = 10;
pub const ROWS: u32 = 10;
/// Bumped when the recipe changes, so old sheets get a new key.
pub const VERSION: u32 = 1;
/// The index, written last: a folder without it isn't finished.
pub const INDEX: &str = "index.json";

/// What the sheets of one file hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Index {
    pub interval_ms: u64,
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
    /// Thumbnails, the first at 0 ms.
    pub count: u32,
}

impl Index {
    /// For a picture `w`×`h` (upright) lasting `duration_ms`.
    pub fn new(w: u32, h: u32, duration_ms: u64) -> Option<Self> {
        if w == 0 || h == 0 || duration_ms == 0 {
            return None;
        }
        // The nearest even height, as `scale=320:-2` makes it.
        let (w, h) = (u64::from(w), u64::from(h));
        let height = ((h * u64::from(WIDTH) + w) / (2 * w) * 2).max(2);
        Some(Self {
            interval_ms: INTERVAL_MS,
            width: WIDTH,
            height: u32::try_from(height).ok()?,
            columns: COLUMNS,
            rows: ROWS,
            count: u32::try_from(duration_ms.div_ceil(INTERVAL_MS)).ok()?,
        })
    }

    /// The sheets the thumbnails fill.
    pub fn sheets(&self) -> u32 {
        self.count.div_ceil(self.columns * self.rows)
    }

    /// The time thumbnail `n` shows.
    pub fn time_ms(&self, n: u32) -> u64 {
        u64::from(n) * self.interval_ms
    }

    /// The thumbnail for `ms`: its sheet and its tile's top-left pixel.
    pub fn place(&self, ms: u64) -> (u32, u32, u32) {
        let n = u32::try_from(ms / self.interval_ms)
            .unwrap_or(u32::MAX)
            .min(self.count.saturating_sub(1));
        let per = self.columns * self.rows;
        let tile = n % per;
        (
            n / per,
            (tile % self.columns) * self.width,
            (tile / self.columns) * self.height,
        )
    }
}

/// A sheet's file name.
pub fn sheet_name(n: u32) -> String {
    format!("sheet-{n:03}.jpg")
}

/// FFmpeg's arguments: `src` to sheets in the folder `out`. `map`, a
/// tone-mapping filter chain (T4), comes before the scaling.
pub fn args(src: &str, map: Option<&str>, out: &str) -> Vec<String> {
    let mut vf = String::new();
    if let Some(map) = map {
        vf.push_str(map);
        vf.push(',');
    }
    vf.push_str(&format!(
        "fps=1000/{INTERVAL_MS}:start_time=0:round=up,scale={WIDTH}:-2,tile={COLUMNS}x{ROWS}"
    ));
    [
        "-hide_banner",
        "-nostdin",
        "-v",
        "error",
        "-skip_frame",
        "nokey",
        "-i",
        src,
        "-map",
        "0:v:0",
        "-an",
        "-sn",
        "-vf",
        &vf,
        "-q:v",
        "5",
        "-start_number",
        "0",
        "-y",
    ]
    .map(String::from)
    .into_iter()
    .chain([format!("{}/sheet-%03d.jpg", out.trim_end_matches('/'))])
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_counts_and_places_thumbnails() {
        // 27 s: 0, 10 and 20 s.
        let i = Index::new(1280, 720, 27_000).unwrap();
        assert_eq!((i.width, i.height, i.count, i.sheets()), (320, 180, 3, 1));
        assert_eq!(
            (0..3).map(|n| i.time_ms(n)).collect::<Vec<_>>(),
            [0, 10_000, 20_000]
        );
        // A time between two thumbnails shows the earlier; past the end, the last.
        assert_eq!(i.place(19_999), (0, 320, 0));
        assert_eq!(i.place(99_000), (0, 640, 0));
        // Exactly 30 s makes three, not four: nothing starts at 30 s.
        assert_eq!(Index::new(1280, 720, 30_000).unwrap().count, 3);
        // A two-hour film: 720 thumbnails over 8 sheets; the 101st is
        // the second sheet's first, and the 112th its second row.
        let film = Index::new(1920, 800, 7_200_000).unwrap();
        assert_eq!((film.height, film.count, film.sheets()), (134, 720, 8));
        assert_eq!(film.place(1_000_000), (1, 0, 0));
        assert_eq!(film.place(1_110_000), (1, 320, 134));
        assert!(Index::new(0, 720, 1).is_none());
    }

    #[test]
    fn keyframes_are_mapped_then_tiled() {
        let a = args("/m/f.mkv", Some("setparams=x"), "/c/t/");
        let at = |k: &str| a[a.iter().position(|x| x == k).unwrap() + 1].clone();
        assert_eq!(at("-skip_frame"), "nokey");
        assert!(a.iter().position(|x| x == "-skip_frame") < a.iter().position(|x| x == "-i"));
        assert_eq!(
            at("-vf"),
            "setparams=x,fps=1000/10000:start_time=0:round=up,scale=320:-2,tile=10x10"
        );
        assert_eq!(a.last().unwrap(), "/c/t/sheet-%03d.jpg");
    }
}

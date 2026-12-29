//! The folder walker (C3).
//!
//! Recursively lists a library root: video files on the extension
//! allowlist, sidecar subtitle files, everything else ignored.
//! Samples are left out and extras listed by themselves, by the
//! `parse` rules. Results are sorted so scans are deterministic.
//! Fingerprint = (size, mtime) — the scanner compares it against
//! the stored row and skips probing unchanged files.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::parse::{is_sample, read_extra};

pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "m4v", "avi", "mov", "webm", "ts", "m2ts", "mpg", "mpeg", "wmv", "flv",
];

/// Review L5 (D113): `.idx` is a VobSub pair's index (its pictures are in
/// the `.sub` beside it) and `.sup` is PGS. `.sbv` is not scanned:
/// FFmpeg can't read it.
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "vtt", "ass", "ssa", "sub", "idx", "sup"];

/// Review L5 (D113): the format a sidecar is stored with, which says
/// whether it is text or pictures. `None` for a file that isn't a track
/// of its own: the `.sub` of a VobSub pair, listed by its `.idx`.
///
/// A `.sub` alone is MicroDVD or SubViewer text, or VobSub pictures
/// without their index; its first bytes tell which.
fn sidecar_format(path: &Path, ext: &str) -> Option<String> {
    let format = match ext {
        "idx" => "vobsub",
        "sup" => "pgs",
        "sub" => {
            if ["idx", "IDX"]
                .iter()
                .any(|e| path.with_extension(e).is_file())
            {
                return None;
            }
            let mut head = [0u8; 512];
            let n = std::fs::File::open(path)
                .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
                .unwrap_or(0);
            let head = &head[..n];
            // UTF-16 text has zero bytes too; drop them to read it.
            let utf16 = head.starts_with(b"\xFF\xFE") || head.starts_with(b"\xFE\xFF");
            let text: Vec<u8> = if utf16 {
                head[2..].iter().copied().filter(|&b| b != 0).collect()
            } else {
                head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head).to_vec()
            };
            if !utf16 && head.contains(&0) {
                "vobsub"
            } else if text.trim_ascii_start().starts_with(b"{") {
                "microdvd"
            } else {
                "subviewer"
            }
        }
        other => other,
    };
    Some(format.to_string())
}

#[derive(Debug, Clone)]
pub struct DiscoveredVideo {
    pub abs_path: String,
    pub rel_path: String,
    pub size_bytes: u64,
    pub mtime: SystemTime,
}

#[derive(Debug, Clone)]
pub struct SidecarSubtitle {
    pub abs_path: String,
    pub rel_path: String,
    /// Library-relative path of the matching video file stem
    /// (no extension, no `.en`/`.forced` suffixes) — the join key.
    pub video_stem_rel: String,
    pub format: String,
    pub language: Option<String>,
    pub is_forced: bool,
    pub is_sdh: bool,
}

#[derive(Debug, Default)]
pub struct WalkResult {
    pub videos: Vec<DiscoveredVideo>,
    /// Trailers and other extras (D188).
    pub extras: Vec<DiscoveredVideo>,
    pub sidecars: Vec<SidecarSubtitle>,
    pub skipped_samples: usize,
    pub errors: Vec<String>,
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

fn rel_string(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Split a sidecar file name into (video stem, language, forced, sdh):
/// `Movie (2019).en.forced.srt` -> (`Movie (2019)`, en, true, false).
///
/// Review M2 (D73): the language may be an ISO 639 code, a BCP 47 tag
/// (`pt-BR`, `zh-Hans`) or an English name (`English`, stored as `en`):
/// [`parlour_core::language::from_file_name`]. `hi` right after a
/// language is Bazarr's hearing-impaired mark (`Movie.en.hi.srt`);
/// alone it is Hindi.
pub fn split_sidecar_name(file_name: &str) -> (String, Option<String>, bool, bool) {
    let stem = file_name
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(file_name);
    let mut parts: Vec<&str> = stem.split('.').collect();
    let mut language = None;
    let mut forced = false;
    let mut sdh = false;
    while parts.len() > 1 {
        let last = parts[parts.len() - 1].to_lowercase();
        match last.as_str() {
            "forced" => forced = true,
            "sdh" | "cc" => sdh = true,
            "default" => {}
            "hi" if language.is_none()
                && parts.len() > 2
                && parlour_core::language::from_file_name(parts[parts.len() - 2]).is_some() =>
            {
                sdh = true
            }
            _ => match parlour_core::language::from_file_name(&last) {
                Some(l) if language.is_none() => language = Some(l),
                _ => break,
            },
        }
        parts.pop();
    }
    (parts.join("."), language, forced, sdh)
}

fn is_junk_dir(name: &str) -> bool {
    name.starts_with('.') || name == "@eaDir" || name == "#recycle" || name == ".AppleDouble"
}

/// One folder's entries, sorted by path, each with whether it is a
/// folder (symlinks followed). An entry that can't be read or looked at
/// is an **error**, never skipped in silence: a walk that lost part of
/// its tree must not count as clean, or missing-marking would turn the
/// lost files unavailable (review/fix loop, sullivan finding B). A
/// dangling symlink is skipped: there is nothing behind it to list.
pub(crate) fn list_dir(dir: &Path, errors: &mut Vec<String>) -> Vec<(PathBuf, bool)> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            errors.push(format!("cannot read {}: {e}", dir.display()));
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                errors.push(format!("cannot read an entry of {}: {e}", dir.display()));
                continue;
            }
        };
        match std::fs::metadata(&path) {
            Ok(md) => out.push((path, md.is_dir())),
            Err(e) => {
                let dangling = e.kind() == std::io::ErrorKind::NotFound
                    && std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
                if !dangling {
                    errors.push(format!("cannot stat {}: {e}", path.display()));
                }
            }
        }
    }
    out.sort();
    out
}

pub fn walk_library(root: &Path) -> WalkResult {
    let mut result = WalkResult::default();
    if !root.is_dir() {
        result.errors.push(format!(
            "library path is not a directory: {}",
            root.display()
        ));
        return result;
    }
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for (path, is_dir) in list_dir(&dir, &mut result.errors) {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if is_dir {
                if !is_junk_dir(&name) {
                    stack.push(path);
                }
                continue;
            }
            let rel = rel_string(root, &path);
            let ext = extension(&path);
            if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
                if is_sample(&rel) {
                    result.skipped_samples += 1;
                    continue;
                }
                let list = match read_extra(&rel) {
                    Some(_) => &mut result.extras,
                    None => &mut result.videos,
                };
                match std::fs::metadata(&path) {
                    Ok(md) => list.push(DiscoveredVideo {
                        abs_path: path.to_string_lossy().to_string(),
                        rel_path: rel,
                        size_bytes: md.len(),
                        mtime: md.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    }),
                    Err(e) => result
                        .errors
                        .push(format!("cannot stat {}: {e}", path.display())),
                }
            } else if SUBTITLE_EXTENSIONS.contains(&ext.as_str()) {
                if is_sample(&rel) {
                    continue;
                }
                let Some(format) = sidecar_format(&path, &ext) else {
                    continue;
                };
                let (stem, language, forced, sdh) = split_sidecar_name(&name);
                let dir_rel = rel.rsplit_once('/').map(|(d, _)| d.to_string());
                let video_stem_rel = match dir_rel {
                    Some(d) => format!("{d}/{stem}"),
                    None => stem,
                };
                result.sidecars.push(SidecarSubtitle {
                    abs_path: path.to_string_lossy().to_string(),
                    rel_path: rel,
                    video_stem_rel,
                    format,
                    language,
                    is_forced: forced,
                    is_sdh: sdh,
                });
            }
        }
    }
    result.videos.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    result.extras.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    result.sidecars.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_names_split() {
        let (stem, lang, forced, sdh) = split_sidecar_name("Movie (2019).en.forced.srt");
        assert_eq!(stem, "Movie (2019)");
        assert_eq!(lang.as_deref(), Some("en"));
        assert!(forced);
        assert!(!sdh);

        let (stem, lang, forced, _) = split_sidecar_name("Show - S01E01.eng.srt");
        assert_eq!(stem, "Show - S01E01");
        assert_eq!(lang.as_deref(), Some("eng"));
        assert!(!forced);

        let (stem, lang, _, _) = split_sidecar_name("Plain.srt");
        assert_eq!(stem, "Plain");
        assert_eq!(lang, None);
    }

    /// Review M2: REVIEW-2026-12-11 Appendix A's names, which weren't
    /// attached to `Movie.mkv` before.
    #[test]
    fn sidecar_languages_in_every_naming_system() {
        let split = |n: &str| {
            let (stem, lang, forced, sdh) = split_sidecar_name(n);
            (stem, lang, forced, sdh)
        };
        let movie = |lang: &str, forced: bool, sdh: bool| {
            ("Movie".to_string(), Some(lang.to_string()), forced, sdh)
        };
        assert_eq!(split("Movie.en.srt"), movie("en", false, false));
        assert_eq!(split("Movie.eng.srt"), movie("eng", false, false));
        assert_eq!(split("Movie.pt-BR.srt"), movie("pt-BR", false, false));
        assert_eq!(
            split("Movie.zh-Hans.forced.srt"),
            movie("zh-Hans", true, false)
        );
        assert_eq!(split("Movie.English.srt"), movie("en", false, false));
        assert_eq!(split("Movie.es-419.sdh.srt"), movie("es-419", false, true));
        // Bazarr's hearing-impaired mark, and Hindi alone.
        assert_eq!(split("Movie.en.hi.srt"), movie("en", false, true));
        assert_eq!(split("Movie.hi.srt"), movie("hi", false, false));
        assert_eq!(split("Movie.hi.forced.srt"), movie("hi", true, false));
        // One language only: the part before it belongs to the stem.
        assert_eq!(
            split("Some Film.Part.en.srt"),
            (
                "Some Film.Part".to_string(),
                Some("en".to_string()),
                false,
                false
            )
        );
        assert_eq!(
            split("Film.1080p.x264.srt"),
            ("Film.1080p.x264".to_string(), None, false, false)
        );
        // `und` names no language, so it stays in the stem.
        assert_eq!(split("Movie.und.srt").1, None);
    }

    /// Review L5: a sidecar's format comes from what it holds.
    #[test]
    fn sidecar_formats_are_read_from_their_contents() {
        let dir = std::env::temp_dir().join(format!("parlour-subfmt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files: &[(&str, &[u8])] = &[
            ("Film.mkv", b"x"),
            ("Film.en.sub", b"{1}{48}Hello\n"),
            (
                "Film.fr.sub",
                b"\xEF\xBB\xBF[INFORMATION]\n00:00:01.00,00:00:02.00\nSalut\n",
            ),
            ("Film.de.sub", b"\xFF\xFE{\x001\x00}\x00"),
            ("Film.it.sub", b"\x00\x00\x01\xBA\x44\x00\x04\x00"),
            // A VobSub pair: one track, read through its index.
            ("Film.es.idx", b"# VobSub index file, v7\n"),
            ("Film.es.sub", b"\x00\x00\x01\xBA"),
            ("Film.ja.sup", b"PG\x00\x00"),
            ("Film.ko.sbv", b"0:00:01.000,0:00:02.000\nHi\n"),
        ];
        for (name, bytes) in files {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let result = walk_library(&dir);
        let formats: Vec<(&str, &str)> = result
            .sidecars
            .iter()
            .map(|s| (s.rel_path.as_str(), s.format.as_str()))
            .collect();
        assert_eq!(
            formats,
            [
                ("Film.de.sub", "microdvd"),
                ("Film.en.sub", "microdvd"),
                ("Film.es.idx", "vobsub"),
                ("Film.fr.sub", "subviewer"),
                ("Film.it.sub", "vobsub"),
                ("Film.ja.sup", "pgs"),
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn walk_finds_videos_and_sidecars_and_skips_samples() {
        let dir = std::env::temp_dir().join(format!("parlour-walk-{}", std::process::id()));
        let movie_dir = dir.join("Some Movie (2019)");
        let sample_dir = movie_dir.join("Sample");
        std::fs::create_dir_all(&sample_dir).unwrap();
        std::fs::write(movie_dir.join("Some Movie (2019).mkv"), b"x").unwrap();
        std::fs::write(movie_dir.join("Some Movie (2019).en.srt"), b"sub").unwrap();
        // Review M2: a regional tag and an English name, attached too.
        std::fs::write(movie_dir.join("Some Movie (2019).pt-BR.srt"), b"sub").unwrap();
        std::fs::write(movie_dir.join("Some Movie (2019).English.sdh.srt"), b"sub").unwrap();
        std::fs::write(sample_dir.join("sample.mkv"), b"x").unwrap();
        std::fs::write(movie_dir.join("notes.txt"), b"x").unwrap();

        let result = walk_library(&dir);
        assert_eq!(result.videos.len(), 1, "{:?}", result.errors);
        assert_eq!(result.sidecars.len(), 3);
        assert_eq!(result.skipped_samples, 1);
        assert_eq!(
            result.videos[0].rel_path,
            "Some Movie (2019)/Some Movie (2019).mkv"
        );
        for sidecar in &result.sidecars {
            assert_eq!(
                sidecar.video_stem_rel, "Some Movie (2019)/Some Movie (2019)",
                "{}",
                sidecar.rel_path
            );
        }
        let langs: Vec<(Option<&str>, bool)> = result
            .sidecars
            .iter()
            .map(|s| (s.language.as_deref(), s.is_sdh))
            .collect();
        assert_eq!(
            langs,
            [
                (Some("en"), true),
                (Some("en"), false),
                (Some("pt-BR"), false)
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn walk_missing_root_is_an_error_not_a_panic() {
        let result = walk_library(Path::new("/nonexistent/parlour/root"));
        assert_eq!(result.videos.len(), 0);
        assert_eq!(result.errors.len(), 1);
    }

    /// Sullivan finding B: a folder the walk can't look into is an
    /// error, so the root doesn't count as walked cleanly — before, it
    /// was taken for a file with no extension and skipped in silence,
    /// and missing-marking then turned everything under it unavailable.
    #[cfg(unix)]
    #[test]
    fn an_unreadable_folder_is_an_error_not_a_silent_skip() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("parlour-walk-locked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let book = dir.join("Shelf").join("Book");
        std::fs::create_dir_all(&book).unwrap();
        std::fs::write(book.join("Movie (2020).mkv"), b"x").unwrap();
        let shelf = dir.join("Shelf");
        // Listable but not searchable: its entries can't be looked at.
        std::fs::set_permissions(&shelf, std::fs::Permissions::from_mode(0o644)).unwrap();
        let blocked = std::fs::metadata(&book).is_err();
        let result = walk_library(&dir);
        let audio = crate::audiobooks::walk_audio(&dir);
        std::fs::set_permissions(&shelf, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        if !blocked {
            return; // running as root: permissions don't bind
        }
        assert!(result.videos.is_empty());
        assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
        assert!(
            result.errors[0].contains("cannot stat"),
            "{:?}",
            result.errors
        );
        assert_eq!(audio.errors.len(), 1, "{:?}", audio.errors);
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_symlink_is_skipped_quietly() {
        let dir =
            std::env::temp_dir().join(format!("parlour-walk-dangling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Film (2001).mkv"), b"x").unwrap();
        std::os::unix::fs::symlink(dir.join("gone"), dir.join("link.mkv")).unwrap();
        let result = walk_library(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(result.videos.len(), 1);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
    }
}

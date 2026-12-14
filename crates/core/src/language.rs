//! Languages as media names them (review M2, D73).
//!
//! One language has many names: ffprobe reads ISO 639-2 from a file
//! (`eng`, and Matroska's bibliographic `ger` where MP4 says `deu`),
//! Bazarr names sidecars in ISO 639-1 (`.en.srt`), others write BCP 47
//! tags (`.pt-BR.srt`, `.zh-Hans.srt`) or English names
//! (`.English.srt`), and a profile holds whatever its owner typed.
//! [`key`] reduces each to one key, so they match ([`same`]); what is
//! stored stays as it was written.
//!
//! The key is the primary language only: `pt-BR` and `pt-PT` are both
//! `pt`. No I/O.

/// One language: its ISO 639-1 code, its ISO 639-2 codes (the
/// terminological, then the bibliographic where it differs) and its
/// English names, in lower case.
struct Language {
    one: &'static str,
    two: &'static [&'static str],
    names: &'static [&'static str],
}

const fn lang(
    one: &'static str,
    two: &'static [&'static str],
    names: &'static [&'static str],
) -> Language {
    Language { one, two, names }
}

/// The languages media most often comes in. A code not here still
/// matches itself ([`key`]).
const LANGUAGES: &[Language] = &[
    lang("af", &["afr"], &["afrikaans"]),
    lang("am", &["amh"], &["amharic"]),
    lang("ar", &["ara"], &["arabic"]),
    lang("az", &["aze"], &["azerbaijani"]),
    lang("be", &["bel"], &["belarusian"]),
    lang("bg", &["bul"], &["bulgarian"]),
    lang("bn", &["ben"], &["bengali", "bangla"]),
    lang("bs", &["bos"], &["bosnian"]),
    lang("ca", &["cat"], &["catalan"]),
    lang("cs", &["ces", "cze"], &["czech"]),
    lang("cy", &["cym", "wel"], &["welsh"]),
    lang("da", &["dan"], &["danish"]),
    lang("de", &["deu", "ger"], &["german"]),
    lang("el", &["ell", "gre"], &["greek"]),
    lang("en", &["eng"], &["english"]),
    lang("eo", &["epo"], &["esperanto"]),
    lang("es", &["spa"], &["spanish", "castilian"]),
    lang("et", &["est"], &["estonian"]),
    lang("eu", &["eus", "baq"], &["basque"]),
    lang("fa", &["fas", "per"], &["persian", "farsi"]),
    lang("fi", &["fin"], &["finnish"]),
    lang("fil", &["fil"], &["filipino", "tagalog"]),
    lang("fr", &["fra", "fre"], &["french"]),
    lang("ga", &["gle"], &["irish"]),
    lang("gl", &["glg"], &["galician"]),
    lang("gu", &["guj"], &["gujarati"]),
    lang("he", &["heb"], &["hebrew"]),
    lang("hi", &["hin"], &["hindi"]),
    lang("hr", &["hrv"], &["croatian"]),
    lang("hu", &["hun"], &["hungarian"]),
    lang("hy", &["hye", "arm"], &["armenian"]),
    lang("id", &["ind"], &["indonesian"]),
    lang("is", &["isl", "ice"], &["icelandic"]),
    lang("it", &["ita"], &["italian"]),
    lang("ja", &["jpn"], &["japanese"]),
    lang("ka", &["kat", "geo"], &["georgian"]),
    lang("kk", &["kaz"], &["kazakh"]),
    lang("km", &["khm"], &["khmer"]),
    lang("kn", &["kan"], &["kannada"]),
    lang("ko", &["kor"], &["korean"]),
    lang("la", &["lat"], &["latin"]),
    lang("lt", &["lit"], &["lithuanian"]),
    lang("lv", &["lav"], &["latvian"]),
    lang("mk", &["mkd", "mac"], &["macedonian"]),
    lang("ml", &["mal"], &["malayalam"]),
    lang("mn", &["mon"], &["mongolian"]),
    lang("mr", &["mar"], &["marathi"]),
    lang("ms", &["msa", "may"], &["malay"]),
    lang("my", &["mya", "bur"], &["burmese"]),
    lang("nb", &["nob"], &["norwegian bokmal", "bokmal"]),
    lang("ne", &["nep"], &["nepali"]),
    lang("nl", &["nld", "dut"], &["dutch", "flemish"]),
    lang("nn", &["nno"], &["norwegian nynorsk", "nynorsk"]),
    lang("no", &["nor"], &["norwegian"]),
    lang("pa", &["pan"], &["punjabi", "panjabi"]),
    lang("pl", &["pol"], &["polish"]),
    lang("pt", &["por"], &["portuguese"]),
    lang("ro", &["ron", "rum"], &["romanian", "moldavian"]),
    lang("ru", &["rus"], &["russian"]),
    lang("si", &["sin"], &["sinhala", "sinhalese"]),
    lang("sk", &["slk", "slo"], &["slovak"]),
    lang("sl", &["slv"], &["slovenian", "slovene"]),
    lang("sq", &["sqi", "alb"], &["albanian"]),
    lang("sr", &["srp"], &["serbian"]),
    lang("sv", &["swe"], &["swedish"]),
    lang("sw", &["swa"], &["swahili"]),
    lang("ta", &["tam"], &["tamil"]),
    lang("te", &["tel"], &["telugu"]),
    lang("th", &["tha"], &["thai"]),
    lang("tr", &["tur"], &["turkish"]),
    lang("uk", &["ukr"], &["ukrainian"]),
    lang("ur", &["urd"], &["urdu"]),
    lang("uz", &["uzb"], &["uzbek"]),
    lang("vi", &["vie"], &["vietnamese"]),
    lang("yue", &["yue"], &["cantonese"]),
    lang("zh", &["zho", "chi"], &["chinese", "mandarin"]),
];

/// ISO 639-2's codes for no language in particular: undetermined,
/// several, none, and not coded. They match nothing.
const NO_LANGUAGE: [&str; 4] = ["und", "mul", "zxx", "mis"];

/// Whether `tag` is shaped like a BCP 47 tag Parlour reads: a language
/// of 2 or 3 letters, then a script of 4 letters and a region of 2
/// letters or 3 digits, each optional, joined by `-` or `_`.
fn is_tag(tag: &str) -> bool {
    let mut parts = tag.split(['-', '_']);
    let Some(primary) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    let mut script = false;
    let mut region = false;
    for part in parts {
        let letters = part.chars().all(|c| c.is_ascii_alphabetic());
        if part.len() == 4 && letters && !script && !region {
            script = true;
        } else if !region
            && ((part.len() == 2 && letters)
                || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit())))
        {
            region = true;
        } else {
            return false;
        }
    }
    true
}

/// The key a language name matches by: its ISO 639-1 code where it has
/// one (`en`), else its ISO 639-2 code. Reads ISO 639-1 and 639-2 codes
/// (both of 639-2's forms), BCP 47 tags by their primary language
/// (`pt-BR` is `pt`), and the English names in the table (`English`,
/// `Brazilian` isn't one). Case and spaces don't count. A code of 2 or
/// 3 letters that isn't in the table is its own key. `None` for no
/// language (`und`), and for anything else.
pub fn key(name: &str) -> Option<String> {
    let name = name.trim().to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    if let Some(l) = LANGUAGES.iter().find(|l| l.names.contains(&name.as_str())) {
        return Some(l.one.to_string());
    }
    if !is_tag(&name) {
        return None;
    }
    let primary = name.split(['-', '_']).next().unwrap_or_default();
    if NO_LANGUAGE.contains(&primary) {
        return None;
    }
    let known = LANGUAGES
        .iter()
        .find(|l| l.one == primary || l.two.contains(&primary));
    Some(known.map_or(primary, |l| l.one).to_string())
}

/// Whether two names are the same language ([`key`]). Two names of no
/// language aren't.
pub fn same(a: &str, b: &str) -> bool {
    key(a).is_some_and(|k| Some(k) == key(b))
}

/// A sidecar's language as the file name gives it, ready to store, or
/// `None` when the part isn't a language (review M2). A code or tag
/// keeps its own form, in BCP 47's case (`pt-BR`, `zh-Hans`, `eng`);
/// an English name becomes its ISO 639-1 code (`English` is `en`).
pub fn from_file_name(part: &str) -> Option<String> {
    let lower = part.trim().to_ascii_lowercase();
    if let Some(l) = LANGUAGES.iter().find(|l| l.names.contains(&lower.as_str())) {
        return Some(l.one.to_string());
    }
    if !is_tag(&lower) || key(&lower).is_none() {
        return None;
    }
    let tag = lower
        .split(['-', '_'])
        .enumerate()
        .map(|(i, p)| match (i, p.len()) {
            (0, _) => p.to_string(),
            (_, 4) => {
                let mut c = p.chars();
                c.next()
                    .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                    .unwrap_or_default()
            }
            _ => p.to_ascii_uppercase(),
        })
        .collect::<Vec<_>>()
        .join("-");
    Some(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_of_a_language_has_one_key() {
        for name in ["en", "eng", "EN", " English ", "en-GB", "en_US", "english"] {
            assert_eq!(key(name).as_deref(), Some("en"), "{name}");
        }
        // Both of ISO 639-2's forms: Matroska writes `ger`, MP4 `deu`.
        for name in ["de", "deu", "ger", "German", "de-AT"] {
            assert_eq!(key(name).as_deref(), Some("de"), "{name}");
        }
        for name in ["zh", "zho", "chi", "zh-Hans", "zh-Hant-TW", "Chinese"] {
            assert_eq!(key(name).as_deref(), Some("zh"), "{name}");
        }
        assert_eq!(key("pt-BR").as_deref(), Some("pt"));
        assert_eq!(key("es-419").as_deref(), Some("es"));
        // No ISO 639-1 code: the 639-2 one.
        assert_eq!(key("fil").as_deref(), Some("fil"));
        assert_eq!(key("Cantonese").as_deref(), Some("yue"));
        // A code not in the table matches itself.
        assert_eq!(key("tlh").as_deref(), Some("tlh"));
        assert!(same("TLH", "tlh"));
        // No language, and not a language.
        for name in [
            "",
            "und",
            "mul",
            "zxx",
            "x",
            "forced",
            "2019",
            "en-",
            "english-us",
        ] {
            assert_eq!(key(name), None, "{name:?}");
        }
    }

    #[test]
    fn names_match_across_systems() {
        assert!(same("en", "eng"));
        assert!(same("English", "en-US"));
        assert!(same("fre", "fra"));
        assert!(same("pt", "pt-BR"));
        assert!(!same("en", "de"));
        assert!(!same("nb", "nn"));
        assert!(!same("und", "und"));
        assert!(!same("", ""));
    }

    #[test]
    fn a_file_names_language_as_stored() {
        let f = |p: &str| from_file_name(p);
        assert_eq!(f("en").as_deref(), Some("en"));
        assert_eq!(f("ENG").as_deref(), Some("eng"));
        assert_eq!(f("pt-br").as_deref(), Some("pt-BR"));
        assert_eq!(f("pt_BR").as_deref(), Some("pt-BR"));
        assert_eq!(f("zh-hans").as_deref(), Some("zh-Hans"));
        assert_eq!(f("zh-Hant-TW").as_deref(), Some("zh-Hant-TW"));
        assert_eq!(f("es-419").as_deref(), Some("es-419"));
        assert_eq!(f("English").as_deref(), Some("en"));
        assert_eq!(f("Portuguese").as_deref(), Some("pt"));
        for part in [
            "Movie", "forced", "und", "1080p", "x264", "Part1", "en-xx-yy",
        ] {
            assert_eq!(f(part), None, "{part}");
        }
    }
}

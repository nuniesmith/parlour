//! Podcast transcripts (P2.0-2, D133): fetched from the publisher by the
//! server, read into passages, and stored for reading and search. Spec:
//! `docs/AUDIOBOOKS-PODCASTS.md` → "Transcripts and search (P2.0-2)".
//!
//! - **Which.** An episode often lists one transcript in several formats.
//!   One per language is fetched, the most useful first: Podcast Index
//!   JSON, WebVTT, SubRip, HTML, plain text. The next is tried only when
//!   one fails.
//! - **Passages.** Captions come a few words at a time, and some JSON
//!   files one word at a time. They are joined into passages, so that a
//!   phrase can be found and read.
//! - The address is a publisher's and may hold a paid feed's token: it is
//!   never in an answer, an error or the log.

use std::collections::HashMap;
use std::time::Duration;

use serde::Deserialize;
use uuid::Uuid;

use crate::podcast_chapters::fetch_capped;
use crate::podcast_feed::{decode_feed_text, resolve_entity};

/// The largest transcript file read: hours of speech at one JSON entry a
/// word come to a few MB.
const MAX_BYTES: usize = 10 * 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
/// The most passages kept of one transcript.
const MAX_PASSAGES: usize = 20_000;
/// The longest passage, in characters.
const MAX_PASSAGE: usize = 1_000;
/// Joined captions end at a sentence's end once this long, and anywhere
/// once twice as long.
const FULL_PASSAGE: usize = 160;
/// A silence that ends a passage.
const PAUSE_MS: i64 = 4_000;
/// How often a transcript is tried before it is given up on.
const MAX_ATTEMPTS: i32 = 5;
/// The pause between two requests.
const BETWEEN: Duration = Duration::from_millis(200);

/// A piece of a transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Passage {
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub speaker: Option<String>,
    pub body: String,
}

/// Read a transcript file. `declared` is the type its feed or its server
/// gives; what the file holds decides, except that a web page where a
/// timed file was promised is an error page.
pub fn parse_transcript(bytes: &[u8], declared: Option<&str>) -> Result<Vec<Passage>, String> {
    let text = decode_feed_text(bytes);
    let text = text.trim();
    let declared = declared.unwrap_or_default().to_lowercase();
    let promised_timed = ["json", "vtt", "srt", "subrip"]
        .iter()
        .any(|t| declared.contains(t));
    let passages = if text.starts_with('{') {
        joined(json_cues(text)?)
    } else if text.starts_with("WEBVTT") || (!text.starts_with('<') && text.contains("-->")) {
        joined(named(caption_cues(text)))
    } else if promised_timed {
        return Err("it isn't the kind of file the feed says".into());
    } else if text.starts_with('<') || declared.contains("html") {
        html_passages(text)
    } else {
        text.split("\n\n").map(untimed).collect()
    };
    let mut out: Vec<Passage> = passages.into_iter().flat_map(split_long).collect();
    out.truncate(MAX_PASSAGES);
    if out.is_empty() {
        return Err("it has no text".into());
    }
    Ok(out)
}

fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn untimed(s: &str) -> Passage {
    Passage {
        body: clean(s),
        ..Passage::default()
    }
}

/// A speaker's name, without the colon some files put after it.
fn speaker(s: &str) -> Option<String> {
    let name = clean(&unescape(s));
    let name = name.trim_end_matches(':').trim_end();
    (!name.is_empty()).then(|| name.chars().take(200).collect())
}

#[derive(Deserialize)]
struct JsonTranscript {
    #[serde(default)]
    segments: Vec<JsonSegment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonSegment {
    speaker: Option<String>,
    start_time: Option<serde_json::Value>,
    end_time: Option<serde_json::Value>,
    #[serde(default)]
    body: String,
}

fn json_cues(text: &str) -> Result<Vec<Passage>, String> {
    let doc: JsonTranscript =
        serde_json::from_str(text).map_err(|_| "it isn't Podcast Index JSON".to_string())?;
    let ms = |v: Option<serde_json::Value>| {
        let s = match v? {
            serde_json::Value::Number(n) => n.as_f64()?,
            serde_json::Value::String(s) => s.trim().parse().ok()?,
            _ => return None,
        };
        (s.is_finite() && s >= 0.0).then(|| (s * 1000.0).round() as i64)
    };
    Ok(doc
        .segments
        .into_iter()
        .map(|s| Passage {
            start_ms: ms(s.start_time),
            end_ms: ms(s.end_time),
            speaker: s.speaker.as_deref().and_then(speaker),
            body: clean(&s.body),
        })
        .collect())
}

/// WebVTT and SubRip: both are blocks of text under a line of two times.
fn caption_cues(text: &str) -> Vec<Passage> {
    let mut out = Vec::new();
    let mut open: Option<(i64, i64, Vec<&str>)> = None;
    let mut close = |open: &mut Option<(i64, i64, Vec<&str>)>| {
        if let Some((start, end, lines)) = open.take() {
            for (speaker, body) in voices(&lines.join("\n")) {
                out.push(Passage {
                    start_ms: Some(start),
                    end_ms: Some(end),
                    speaker,
                    body,
                });
            }
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if let Some((start, end)) = times(line) {
            // A file without blank lines: the next one's number is here.
            if let Some((_, _, lines)) = open.as_mut() {
                if lines
                    .last()
                    .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
                {
                    lines.pop();
                }
            }
            close(&mut open);
            open = Some((start, end, Vec::new()));
        } else if line.is_empty() {
            close(&mut open);
        } else if let Some((_, _, lines)) = open.as_mut() {
            lines.push(line);
        }
    }
    close(&mut open);
    out
}

/// `Ada: Hello`, how SubRip files say who speaks, as a speaker. Only a
/// name that starts more than one caption counts, so that a lone
/// "Remember: …" stays part of what is said.
fn named(mut cues: Vec<Passage>) -> Vec<Passage> {
    let name = |cue: &Passage| {
        let (name, _) = cue.body.split_once(": ")?;
        let is_name = cue.speaker.is_none()
            && name.chars().count() <= 40
            && name.split(' ').count() <= 4
            && name.starts_with(|c: char| c.is_alphanumeric() && !c.is_lowercase())
            && !name.contains([',', '?', '!', '"']);
        is_name.then(|| name.to_string())
    };
    let mut seen: HashMap<String, usize> = HashMap::new();
    for name in cues.iter().filter_map(name) {
        *seen.entry(name).or_default() += 1;
    }
    for cue in &mut cues {
        if let Some(name) = name(cue).filter(|n| seen[n] > 1) {
            cue.body.drain(..name.len() + 2);
            cue.speaker = Some(name);
        }
    }
    cues
}

/// `00:01:02.345 --> 00:01:04,000 align:start`.
fn times(line: &str) -> Option<(i64, i64)> {
    let (start, end) = line.split_once("-->")?;
    let at = |s: &str| clock_ms(s.split_whitespace().next()?);
    Some((at(start)?, at(end)?))
}

/// `1:02:03.450`, `02:03,450` or `2:03` in milliseconds.
fn clock_ms(s: &str) -> Option<i64> {
    let s = s.replace(',', ".");
    let (whole, fraction) = s.split_once('.').unwrap_or((&s, ""));
    let mut seconds: i64 = 0;
    let parts: Vec<&str> = whole.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    for part in parts {
        if part.len() > 4 {
            return None;
        }
        seconds = seconds * 60 + i64::from(part.parse::<u16>().ok()?);
    }
    let ms = match fraction {
        "" => 0,
        f if f.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{f:0<3}").get(..3)?.parse::<i64>().ok()?
        }
        _ => return None,
    };
    Some(seconds * 1000 + ms)
}

/// A caption's text without its markup, cut where the speaker changes
/// (`<v Ada>Hello`).
fn voices(text: &str) -> Vec<(Option<String>, String)> {
    let mut out: Vec<(Option<String>, String)> = vec![(None, String::new())];
    for piece in markup(text) {
        match piece {
            Markup::Text(t) => {
                if let Some((_, body)) = out.last_mut() {
                    body.push_str(t);
                }
            }
            Markup::Tag(tag) => match tag.split_once(char::is_whitespace) {
                Some((v, name)) if v == "v" || v.starts_with("v.") => {
                    out.push((speaker(name), String::new()));
                }
                _ if tag == "/v" => out.push((None, String::new())),
                _ => {}
            },
        }
    }
    out.into_iter()
        .map(|(speaker, body)| (speaker, clean(&unescape(&body))))
        .filter(|(_, body)| !body.is_empty())
        .collect()
}

enum Markup<'a> {
    Text(&'a str),
    /// What is between `<` and `>`.
    Tag(&'a str),
}

fn markup(text: &str) -> Vec<Markup<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let Some(len) = rest[open..].find('>') else {
            break;
        };
        out.push(Markup::Text(&rest[..open]));
        out.push(Markup::Tag(rest[open + 1..open + len].trim()));
        rest = &rest[open + len + 1..];
    }
    out.push(Markup::Text(rest));
    out
}

/// `&amp;`, `&#39;` and `&#x27;` as their characters.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name = rest
            .find(';')
            .map(|end| &rest[1..end])
            .filter(|n| n.len() <= 10 && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#'));
        let Some(name) = name else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let code = name.strip_prefix('#').and_then(|n| {
            match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => n.parse().ok(),
            }
            .filter(|c| *c != 0)
            .and_then(char::from_u32)
        });
        match code {
            Some(c) => out.push(c),
            None => out.push_str(&resolve_entity(name)),
        }
        rest = &rest[name.len() + 2..];
    }
    out.push_str(rest);
    out
}

/// Podcast Index's HTML: `<cite>` names who speaks, `<time>` says when,
/// and `<p>` is what they say. Any other page is read as its paragraphs.
fn html_passages(text: &str) -> Vec<Passage> {
    const BLOCKS: [&str; 16] = [
        "p", "div", "br", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "tr", "section",
        "cite", "time",
    ];
    const DROPPED: [&str; 4] = ["head", "script", "style", "noscript"];
    let mut out: Vec<Passage> = Vec::new();
    let mut now = Passage::default();
    let mut dropping: Option<String> = None;
    for piece in markup(text) {
        let tag = match piece {
            Markup::Text(t) => {
                if dropping.is_none() {
                    now.body.push_str(t);
                }
                continue;
            }
            Markup::Tag(tag) => tag.to_lowercase(),
        };
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        let closing = tag.starts_with('/');
        if let Some(dropped) = &dropping {
            if closing && name == dropped {
                dropping = None;
            }
            continue;
        }
        if DROPPED.contains(&name) && !closing {
            dropping = Some(name.to_string());
        } else if BLOCKS.contains(&name) {
            let body = clean(&unescape(&std::mem::take(&mut now.body)));
            match name {
                "cite" if closing => {
                    now.speaker = speaker(&body);
                    now.start_ms = None;
                }
                "time" if closing => now.start_ms = clock_ms(&body),
                _ if !body.is_empty() => {
                    out.push(Passage {
                        body,
                        ..now.clone()
                    });
                    now.start_ms = None;
                }
                _ => {}
            }
        }
    }
    let body = clean(&unescape(&now.body));
    if !body.is_empty() {
        out.push(Passage { body, ..now });
    }
    out
}

/// Captions and single words, joined into passages: a new one starts with
/// another speaker, after a pause, and once one is long enough.
fn joined(cues: Vec<Passage>) -> Vec<Passage> {
    let mut out: Vec<Passage> = Vec::new();
    let mut last_body = String::new();
    // Characters so far: counting them again at every word is slow.
    let mut length = 0;
    for cue in cues {
        // Rolling captions repeat a line.
        if cue.body.is_empty() || cue.body == last_body && cue.body.contains(' ') {
            continue;
        }
        last_body.clone_from(&cue.body);
        let size = cue.body.chars().count();
        if let Some(open) = out.last_mut() {
            let pause = match (open.end_ms, cue.start_ms) {
                (Some(end), Some(start)) => start - end >= PAUSE_MS,
                _ => false,
            };
            let ended = open.body.ends_with(['.', '!', '?', '…', '"', '”']);
            let full = length >= FULL_PASSAGE && ended || length >= 2 * FULL_PASSAGE;
            let same = cue.speaker.is_none() || cue.speaker == open.speaker;
            if same && !pause && !full {
                if !cue.body.starts_with([',', '.', '!', '?', ';', ':', '…']) {
                    open.body.push(' ');
                    length += 1;
                }
                open.body.push_str(&cue.body);
                length += size;
                open.end_ms = cue.end_ms.or(open.end_ms);
                continue;
            }
        }
        // A caption that names nobody goes on with whoever spoke.
        let speaker = cue
            .speaker
            .or_else(|| out.last().and_then(|p| p.speaker.clone()));
        length = size;
        out.push(Passage { speaker, ..cue });
    }
    out
}

/// Pieces of at most [`MAX_PASSAGE`] characters, cut between words. The
/// first keeps the time.
fn split_long(p: Passage) -> Vec<Passage> {
    if p.body.chars().count() <= MAX_PASSAGE {
        return if p.body.is_empty() { vec![] } else { vec![p] };
    }
    let mut out: Vec<Passage> = Vec::new();
    let mut length = 0;
    for word in p.body.split(' ') {
        let word: String = word.chars().take(MAX_PASSAGE).collect();
        let size = word.chars().count();
        match out.last_mut() {
            Some(open) if length + 1 + size <= MAX_PASSAGE => {
                open.body.push(' ');
                open.body.push_str(&word);
                length += 1 + size;
            }
            _ => {
                let first = out.is_empty();
                length = size;
                out.push(Passage {
                    start_ms: p.start_ms.filter(|_| first),
                    end_ms: p.end_ms.filter(|_| first),
                    speaker: p.speaker.clone(),
                    body: word,
                });
            }
        }
    }
    out
}

/// A transcript to fetch.
#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    url: String,
    mime_type: Option<String>,
    show: String,
    episode: String,
}

/// The transcripts due now, newest episodes first. A failed one waits
/// 1 hour, then 6, 36 and 216.
async fn pending(pool: &parlour_db::PgPool, limit: i64) -> Result<Vec<Pending>, sqlx::Error> {
    sqlx::query_as(
        "WITH listed AS (
             SELECT t.id, t.episode_id, t.url, t.mime_type, t.fetched_at, t.attempts,
                    t.last_tried_at, t.position, e.published_at,
                    p.title AS show, e.title AS episode,
                    split_part(lower(COALESCE(t.language, p.language, '')), '-', 1) AS lang,
                    CASE WHEN t.mime_type ILIKE '%json%' THEN 0
                         WHEN t.mime_type ILIKE '%vtt%' THEN 1
                         WHEN t.mime_type ILIKE '%srt%' OR t.mime_type ILIKE '%subrip%' THEN 2
                         WHEN t.mime_type ILIKE '%html%' THEN 3
                         WHEN t.mime_type ILIKE 'text/plain%' THEN 4
                         ELSE 5 END AS rank
             FROM podcast_transcripts t
             JOIN podcast_episodes e ON e.id = t.episode_id
             JOIN podcasts p ON p.id = e.podcast_id
         )
         SELECT t.id, t.url, t.mime_type, t.show, t.episode
         FROM listed t
         WHERE t.fetched_at IS NULL AND t.attempts < $2
           AND (t.last_tried_at IS NULL
                OR t.last_tried_at < now() - interval '1 hour' * power(6, t.attempts - 1))
           AND NOT EXISTS (
               SELECT 1 FROM listed o
               WHERE o.episode_id = t.episode_id AND o.lang = t.lang AND o.id <> t.id
                 AND (o.fetched_at IS NOT NULL
                      OR (o.attempts = 0 AND (o.rank, o.position) < (t.rank, t.position))))
         ORDER BY t.published_at DESC NULLS LAST, t.id
         LIMIT $1",
    )
    .bind(limit)
    .bind(MAX_ATTEMPTS)
    .fetch_all(pool)
    .await
}

/// Is there a transcript to fetch now?
pub async fn any_pending(pool: &parlour_db::PgPool) -> Result<bool, sqlx::Error> {
    Ok(!pending(pool, 1).await?.is_empty())
}

/// What a `fetch_transcripts` job did, for its result.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct TranscriptReport {
    pub fetched: usize,
    pub failed: usize,
}

/// Fetch up to `limit` transcripts, one at a time. A failure is kept on
/// the transcript and listed on the job by show and episode; only a
/// database error is an `Err`.
pub async fn fetch_transcripts(
    pool: &parlour_db::PgPool,
    http: &reqwest::Client,
    limit: i64,
    job_id: Option<Uuid>,
) -> Result<TranscriptReport, sqlx::Error> {
    let mut report = TranscriptReport::default();
    let due = pending(pool, limit).await?;
    let total = due.len() as i32;
    for (i, t) in due.iter().enumerate() {
        if let Some(job) = job_id {
            parlour_jobs::set_progress(pool, job, i as i32, total).await?;
        }
        if i > 0 {
            tokio::time::sleep(BETWEEN).await;
        }
        match fetch_one(http, t).await {
            Ok(passages) => {
                store(pool, t.id, &passages).await?;
                report.fetched += 1;
            }
            Err(why) => {
                report.failed += 1;
                sqlx::query(
                    "UPDATE podcast_transcripts
                     SET attempts = attempts + 1, last_tried_at = now(), last_error = $2
                     WHERE id = $1",
                )
                .bind(t.id)
                .bind(&why)
                .execute(pool)
                .await?;
                tracing::info!(transcript_id = %t.id, reason = %why,
                    "podcast transcript not fetched");
                if let Some(job) = job_id {
                    let label = format!("{} — {}", t.show, t.episode);
                    let message = format!("the transcript couldn't be read: {why}");
                    parlour_jobs::add_error(pool, job, Some(&label), &message).await?;
                }
            }
        }
    }
    if let Some(job) = job_id {
        parlour_jobs::set_progress(pool, job, total, total).await?;
    }
    Ok(report)
}

async fn fetch_one(http: &reqwest::Client, t: &Pending) -> Result<Vec<Passage>, String> {
    let (content_type, bytes) = fetch_capped(
        http,
        &t.url,
        "transcript",
        "application/json, text/vtt, application/x-subrip, text/html;q=0.8, */*;q=0.5",
        FETCH_TIMEOUT,
        MAX_BYTES,
    )
    .await?;
    let declared = t.mime_type.clone().or(content_type);
    tokio::task::spawn_blocking(move || parse_transcript(&bytes, declared.as_deref()))
        .await
        .unwrap_or_else(|_| Err("the reader stopped".into()))
}

async fn store(
    pool: &parlour_db::PgPool,
    id: Uuid,
    passages: &[Passage],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let kept = sqlx::query(
        "UPDATE podcast_transcripts
         SET fetched_at = now(), last_tried_at = now(), last_error = NULL
         WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    // A feed check took it away meanwhile.
    if kept.rows_affected() == 0 {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO podcast_transcript_segments
             (transcript_id, seq, start_ms, end_ms, speaker, body)
         SELECT $1, t.seq - 1, t.start_ms, t.end_ms, t.speaker, t.body
         FROM unnest($2::bigint[], $3::bigint[], $4::text[], $5::text[])
              WITH ORDINALITY AS t(start_ms, end_ms, speaker, body, seq)
         ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(passages.iter().map(|p| p.start_ms).collect::<Vec<_>>())
    .bind(passages.iter().map(|p| p.end_ms).collect::<Vec<_>>())
    .bind(
        passages
            .iter()
            .map(|p| p.speaker.as_deref())
            .collect::<Vec<_>>(),
    )
    .bind(passages.iter().map(|p| p.body.as_str()).collect::<Vec<_>>())
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(start: i64, end: i64, speaker: Option<&str>, body: &str) -> Passage {
        Passage {
            start_ms: Some(start),
            end_ms: Some(end),
            speaker: speaker.map(Into::into),
            body: body.into(),
        }
    }

    fn read(text: &str, declared: &str) -> Vec<Passage> {
        parse_transcript(text.as_bytes(), Some(declared)).unwrap()
    }

    #[test]
    fn json_words_become_what_each_person_says() {
        let json = r#"{"version":"1.0.0","segments":[
            {"speaker":"Alban","startTime":0.16,"endTime":0.4,"body":"Jordan"},
            {"speaker":"Alban","startTime":0.4,"endTime":0.5,"body":","},
            {"speaker":"Alban","startTime":0.64,"endTime":"1.12","body":" Kevin. "},
            {"speaker":"Kevin","startTime":1.44,"endTime":2.08,"body":"Hi"},
            {"speaker":"Kevin","startTime":2.1,"endTime":2.3,"body":"hi"},
            {"startTime":2.3,"endTime":2.4,"body":""},
            {"startTime":2.4,"endTime":2.5,"body":"there."},
            {"startTime":6.5,"endTime":7,"body":"After a pause."}]}"#;
        assert_eq!(
            read(json, "application/json"),
            [
                p(160, 1120, Some("Alban"), "Jordan, Kevin."),
                p(1440, 2500, Some("Kevin"), "Hi hi there."),
                p(6500, 7000, Some("Kevin"), "After a pause."),
            ]
        );
        assert!(parse_transcript(b"{oops", None).is_err());
        assert!(parse_transcript(br#"{"segments":[]}"#, None).is_err());
    }

    #[test]
    fn webvtt() {
        let vtt = "\u{feff}WEBVTT - Title\nKind: captions\n\nSTYLE\n::cue { color: red }\n\nNOTE 5 > 4\n\nintro\n00:01.000 --> 00:02.500 align:start\n<v Ada Lovelace>Rock &amp; <i>roll</i>\nis 3 < 4\n\n01:00:00.000 --> 01:00:01.000\n<v.loud Ada>One.</v> <v Bob>Two&#39;s.\n";
        assert_eq!(
            read(vtt, "text/vtt"),
            [
                p(1000, 2500, Some("Ada Lovelace"), "Rock & roll is 3 < 4"),
                p(3_600_000, 3_601_000, Some("Ada"), "One."),
                p(3_600_000, 3_601_000, Some("Bob"), "Two's."),
            ]
        );
    }

    #[test]
    fn subrip_with_and_without_blank_lines() {
        let want = [p(160, 6000, None, "First line second line. In 1999")];
        let spaced = "1\r\n00:00:00,160 --> 00:00:01,12\r\nFirst line\r\nsecond line.\r\n\r\n2\r\n00:00:02,000 --> 00:00:06,000\r\nIn 1999\r\n";
        assert_eq!(read(spaced, "application/x-subrip"), want);
        assert_eq!(read(&spaced.replace("\r\n\r\n", "\r\n"), "text/srt"), want);
    }

    #[test]
    fn subrip_names_who_speaks() {
        let srt = "1\n00:00:00,000 --> 00:00:01,000\nAda: Remember: be\nkind.\n\n2\n00:00:01,000 --> 00:00:02,000\nBob Ray: Yes.\n\n3\n00:00:02,000 --> 00:00:03,000\nAlways.\n\n4\n00:00:03,000 --> 00:00:04,000\nOne rule: smile.\n\n5\n00:00:04,000 --> 00:00:05,000\nAda: Right.\n\n6\n00:00:05,000 --> 00:00:06,000\nBob Ray: Bye.\n";
        assert_eq!(
            read(srt, "application/x-subrip"),
            [
                p(0, 1000, Some("Ada"), "Remember: be kind."),
                p(1000, 4000, Some("Bob Ray"), "Yes. Always. One rule: smile."),
                p(4000, 5000, Some("Ada"), "Right."),
                p(5000, 6000, Some("Bob Ray"), "Bye."),
            ]
        );
    }

    #[test]
    fn captions_join_at_sentences_and_do_not_repeat() {
        let line = "a caption of exactly forty characters ok";
        assert_eq!(line.len(), 40);
        let vtt: String = (0..12)
            .map(|i| {
                let end = if i == 5 { "." } else { "" };
                format!("00:{i:02}.000 --> 00:{:02}.000\n{i} {line}{end}\n\n", i + 1)
            })
            .collect();
        let got = read(&format!("WEBVTT\n\n{vtt}"), "text/vtt");
        // The first ends at its sentence, the second runs on to twice the
        // length.
        let starts: Vec<i64> = got.iter().map(|p| p.start_ms.unwrap()).collect();
        assert_eq!(starts, [0, 6000]);
        assert!(got[0].body.ends_with("ok."), "{}", got[0].body);
        let rolling = "WEBVTT\n\n00:00.000 --> 00:01.000\nsame line\n\n00:01.000 --> 00:02.000\nsame line\n\n00:02.000 --> 00:03.000\nno\n\n00:03.000 --> 00:04.000\nno\n";
        assert_eq!(
            read(rolling, "text/vtt"),
            [p(0, 4000, None, "same line no no")]
        );
    }

    #[test]
    fn html_names_who_speaks_and_when() {
        let html = "<!DOCTYPE html><html><head><title>Transcript</title><style>p{}</style></head><body>
            <h2>Trivia</h2>
            <CITE>Ada:</CITE> <time>1:02</time> <p>I&#x27;m <b>Ada</b> &mdash; hello.</p><p>Still me.</p>
            <script>if (a < b) { alert('<p>no</p>') }</script>
            <cite>Bob</cite><p>Bye<br/>now.</p></body></html>";
        let u = |start: Option<i64>, speaker: Option<&str>, body: &str| Passage {
            start_ms: start,
            end_ms: None,
            speaker: speaker.map(Into::into),
            body: body.into(),
        };
        assert_eq!(
            read(html, "text/html"),
            [
                u(None, None, "Trivia"),
                u(Some(62_000), Some("Ada"), "I'm Ada — hello."),
                u(None, Some("Ada"), "Still me."),
                u(None, Some("Bob"), "Bye"),
                u(None, Some("Bob"), "now."),
            ]
        );
    }

    #[test]
    fn plain_text_and_pages_that_are_not_transcripts() {
        let got = read("One\nline.\n\nTwo & a half.\n\n\n\n", "text/plain");
        let bodies: Vec<&str> = got.iter().map(|p| p.body.as_str()).collect();
        assert_eq!(bodies, ["One line.", "Two & a half."]);
        for (text, declared) in [
            ("<html><body>Not found</body></html>", "text/vtt"),
            ("Please sign in", "application/json"),
            ("  \n ", "text/plain"),
            ("WEBVTT\n\n", "text/vtt"),
        ] {
            assert!(
                parse_transcript(text.as_bytes(), Some(declared)).is_err(),
                "{text}"
            );
        }
    }

    #[test]
    fn a_wall_of_text_is_cut_between_words() {
        let wall = format!(
            "<cite>Ada</cite><time>0:05</time><p>{}</p>",
            "né ".repeat(900)
        );
        let got = read(&wall, "text/html");
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|p| p.body.chars().count() <= MAX_PASSAGE));
        assert!(got.iter().all(|p| p.speaker.as_deref() == Some("Ada")));
        assert_eq!(got[0].start_ms, Some(5000));
        assert_eq!(got[1].start_ms, None);
        let words: usize = got.iter().map(|p| p.body.split(' ').count()).sum();
        assert_eq!(words, 900);
        // One endless word still fits.
        assert_eq!(
            read(&"x".repeat(5000), "text/plain")[0].body.len(),
            MAX_PASSAGE
        );
    }

    #[test]
    fn clocks() {
        for (s, ms) in [
            ("0:00", Some(0)),
            ("1:02:03", Some(3_723_000)),
            ("00:00:01,5", Some(1500)),
            ("99:59.1234", Some(5_999_123)),
            ("12", None),
            ("1:x", None),
            ("1:2:3:4", None),
            ("-1:00", None),
            ("99999999999:00", None),
        ] {
            assert_eq!(clock_ms(s), ms, "{s}");
        }
    }
}

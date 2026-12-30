//! The export bundle format, `parlour-export` version 7 (Phase 8,
//! XFER1; D14, D25; version 2 by D40, review/fix loop 2026-12-02;
//! version 3 by D36(a), version 4 by D82, version 5 by D147, version 6 by D54,
//! version 7 by D188). Spec: `docs/IMPORT-EXPORT.md`.
//!
//! Version 2 adds three things to version 1, nothing else: a book's
//! match (`catalog.json` `items[].match`, the server's copy of its
//! `book.parlour.json` — D30's `book_sidecars`), an audiobooks
//! library's `metadata_precedence` (`libraries.json`), and a profile's
//! `allow_explicit` (`profiles.json`, D41).
//!
//! Version 3 adds two lists to each profile's group in
//! `user_data.json`, nothing else: its audiobook progress (`books`)
//! and its podcast-episode progress (`episodes`), the two kinds of
//! `book_progress` row (D29). A book is named like any item; an
//! episode, whose show and catalog row stay behind, by its show's
//! library and feed URL and its own `guid`.
//!
//! Version 5 adds two item kinds, `album` and `track`, nothing else.
//!
//! Version 6 adds `user_data.json` `profiles[].payments`, what a profile
//! paid to podcasts (D54), nothing else.
//!
//! Version 7 adds the item kind `extra`, nothing else.
//!
//! This server writes version 7 and reads 1 to 7: an older bundle
//! simply lacks the newer fields, and carrying a field under a version
//! older than the one that added it is a problem.
//!
//! A bundle is a plain zip (no encryption — D25) holding six JSON
//! documents and, optionally, artwork files:
//!
//! | entry            | type             | holds                                             |
//! |------------------|------------------|---------------------------------------------------|
//! | `manifest.json`  | [`Manifest`]     | format + server versions, export time, options    |
//! | `users.json`     | [`UsersFile`]    | logins; password + PIN hashes only when confirmed |
//! | `profiles.json`  | [`ProfilesFile`] | profiles, preferences, recent searches (D25)      |
//! | `libraries.json` | [`LibrariesFile`]| definitions, paths, access grants by name         |
//! | `catalog.json`   | [`CatalogFile`]  | items by library + stable_key, people, segments   |
//! | `user_data.json` | [`UserDataFile`] | watch + listening state per profile, Activity     |
//! | `artwork/…`      | image bytes      | only when the export opted in (XFER2)             |
//!
//! Nothing in a bundle is a database id: users are their usernames,
//! profiles are (username, profile name), libraries their names and
//! items (library name, `stable_key`). Server secrets (API keys, the
//! stream secret, the database URL) live only in the environment and
//! no type here has a field that could hold one.
//!
//! This module is the format only: the types, the zip layout
//! ([`BundleWriter`], [`BundleReader`]) and the consistency checks
//! ([`Bundle::problems`]). Reading the database into a bundle is
//! XFER2's job and applying one is XFER3's.

mod archive;
mod check;
pub mod coverage;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use archive::{
    artwork_file_name, bundles_in, clear_unfinished, parse_artwork_name, read_manifest,
    BundleReader, BundleWriter, MAX_DOCUMENT_BYTES,
};
pub use check::Problem;

/// `manifest.json`'s `format`: says "this zip is a Parlour bundle".
pub const FORMAT_NAME: &str = "parlour-export";
/// The format version this server writes, and the newest it reads.
/// Version 4 (T6, D82) drops `preferences.remote_bitrate_cap_kbps`.
pub const FORMAT_VERSION: u32 = 7;
/// The oldest format version this server still reads (version 1 to 7
/// bundles import on a version-7 server: D40, D36(a), D82, D147, D54, D188).
pub const OLDEST_READABLE_VERSION: u32 = 1;

/// Whether this server reads bundles of this format version.
pub fn reads_version(version: u32) -> bool {
    (OLDEST_READABLE_VERSION..=FORMAT_VERSION).contains(&version)
}

pub const MANIFEST_JSON: &str = "manifest.json";
pub const USERS_JSON: &str = "users.json";
pub const PROFILES_JSON: &str = "profiles.json";
pub const LIBRARIES_JSON: &str = "libraries.json";
pub const CATALOG_JSON: &str = "catalog.json";
pub const USER_DATA_JSON: &str = "user_data.json";
/// Folder for artwork files: `artwork/<sha256 hex>.<ext>`.
pub const ARTWORK_DIR: &str = "artwork/";

/// The six documents, in the order a writer stores them.
pub const DOCUMENTS: [&str; 6] = [
    MANIFEST_JSON,
    USERS_JSON,
    PROFILES_JSON,
    LIBRARIES_JSON,
    CATALOG_JSON,
    USER_DATA_JSON,
];

/// Closed value sets, carried as their database / wire names.
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $wire)] $variant),+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The database / wire name.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $wire),+
                }
            }

            /// The value for a database / wire name.
            pub fn parse(value: &str) -> Option<Self> {
                match value {
                    $($wire => Some($name::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

wire_enum!(
    /// `value_payments.action`.
    PaymentAction {
        Boost => "boost",
        Stream => "stream",
    }
);

wire_enum!(
    /// `libraries.kind` (its CHECK constraint).
    LibraryKind {
        Movies => "movies",
        Shows => "shows",
        Audiobooks => "audiobooks",
        Ebooks => "ebooks",
        Music => "music",
        Podcasts => "podcasts",
        LiveTv => "livetv",
        Radio => "radio",
    }
);

wire_enum!(
    /// `media_items.kind` (its CHECK constraint).
    ItemKind {
        Movie => "movie",
        Series => "series",
        Season => "season",
        Episode => "episode",
        Audiobook => "audiobook",
        Album => "album",
        Track => "track",
        Extra => "extra",
    }
);

wire_enum!(
    /// `media_items.metadata_status` (its CHECK constraint).
    MetadataStatus {
        Unmatched => "unmatched",
        Matched => "matched",
        NeedsReview => "needs_review",
        Failed => "failed",
    }
);

wire_enum!(
    /// `media_segments.kind` (its CHECK constraint; `parlour_core::SegmentKind`).
    SegmentKind {
        Intro => "intro",
        Credits => "credits",
        Recap => "recap",
    }
);

wire_enum!(
    /// `media_segments.source` (its CHECK constraint; `parlour_core::SegmentSource`).
    SegmentSource {
        Chapters => "chapters",
        Fingerprint => "fingerprint",
        Manual => "manual",
        Heuristic => "heuristic",
    }
);

wire_enum!(
    /// `images.kind` (its CHECK constraint).
    ImageKind {
        Poster => "poster",
        Backdrop => "backdrop",
        Logo => "logo",
        Still => "still",
    }
);

wire_enum!(
    /// `book_sidecars.mode` (its CHECK constraint): how an admin's book
    /// match was applied (AB6, D30). Format v2.
    MatchMode {
        Overwrite => "overwrite",
        FillGaps => "fill_gaps",
    }
);

wire_enum!(
    /// `profiles.subtitle_mode` (`profiles::SUBTITLE_MODES`).
    SubtitleMode {
        Auto => "auto",
        Always => "always",
        Never => "never",
    }
);

wire_enum!(
    /// `profiles.segment_skip` (`profiles::SEGMENT_SKIP_MODES`).
    SegmentSkip {
        Button => "button",
        Auto => "auto",
        Off => "off",
    }
);

impl From<SegmentKind> for parlour_core::SegmentKind {
    fn from(kind: SegmentKind) -> Self {
        match kind {
            SegmentKind::Intro => parlour_core::SegmentKind::Intro,
            SegmentKind::Credits => parlour_core::SegmentKind::Credits,
            SegmentKind::Recap => parlour_core::SegmentKind::Recap,
        }
    }
}

impl From<parlour_core::SegmentKind> for SegmentKind {
    fn from(kind: parlour_core::SegmentKind) -> Self {
        match kind {
            parlour_core::SegmentKind::Intro => SegmentKind::Intro,
            parlour_core::SegmentKind::Credits => SegmentKind::Credits,
            parlour_core::SegmentKind::Recap => SegmentKind::Recap,
        }
    }
}

impl From<SegmentSource> for parlour_core::SegmentSource {
    fn from(source: SegmentSource) -> Self {
        match source {
            SegmentSource::Chapters => parlour_core::SegmentSource::Chapters,
            SegmentSource::Fingerprint => parlour_core::SegmentSource::Fingerprint,
            SegmentSource::Manual => parlour_core::SegmentSource::Manual,
            SegmentSource::Heuristic => parlour_core::SegmentSource::Heuristic,
        }
    }
}

impl From<parlour_core::SegmentSource> for SegmentSource {
    fn from(source: parlour_core::SegmentSource) -> Self {
        match source {
            parlour_core::SegmentSource::Chapters => SegmentSource::Chapters,
            parlour_core::SegmentSource::Fingerprint => SegmentSource::Fingerprint,
            parlour_core::SegmentSource::Manual => SegmentSource::Manual,
            parlour_core::SegmentSource::Heuristic => SegmentSource::Heuristic,
        }
    }
}

// ------------------------------------------------------------ references

/// A profile, by name: `(username, profile name)` is unique.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRef {
    pub username: String,
    pub profile: String,
}

/// An item, by name: `(library name, stable_key)` is unique.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemRef {
    pub library: String,
    pub stable_key: String,
}

// ------------------------------------------------------------ manifest.json

/// `manifest.json`: what the bundle is and how it was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Always [`FORMAT_NAME`].
    pub format: String,
    /// [`FORMAT_VERSION`] when this server writes it; any version in
    /// [`reads_version`] when it reads one.
    pub format_version: u32,
    /// The exporting server's version (`/api/v1/version`).
    pub server_version: String,
    pub exported_at: DateTime<Utc>,
    /// Whether password and PIN hashes are in `users.json`. Only an
    /// export the admin explicitly confirmed, past a warning, sets
    /// this (D14); D25 lets them sit in the plain zip.
    pub hashes_included: bool,
    /// Whether artwork files are under `artwork/` (XFER2's opt-in).
    pub artwork_included: bool,
}

impl Manifest {
    /// The manifest of an export this server makes: this format and
    /// version, and this server's version.
    pub fn new(exported_at: DateTime<Utc>, hashes_included: bool, artwork_included: bool) -> Self {
        Self {
            format: FORMAT_NAME.to_string(),
            format_version: FORMAT_VERSION,
            server_version: env!("CARGO_PKG_VERSION").to_string(),
            exported_at,
            hashes_included,
            artwork_included,
        }
    }
}

// ------------------------------------------------------------ users.json

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsersFile {
    pub users: Vec<User>,
}

/// One login (`users`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct User {
    /// Unique ignoring case, like the database's `lower(username)` index.
    pub username: String,
    pub is_admin: bool,
    pub created_at: DateTime<Utc>,
    pub disabled_at: Option<DateTime<Utc>>,
    /// The Argon2id PHC string exactly as stored. Present only when
    /// [`Manifest::hashes_included`]; absent (not null) otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_hash: Option<String>,
    /// PIN hashes of this user's profiles that have a PIN, by profile
    /// name (the TODO puts PIN hashes here, so every hash in the
    /// bundle sits in this one file). Present only when
    /// [`Manifest::hashes_included`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_hashes: Option<BTreeMap<String, String>>,
}

// ------------------------------------------------------------ profiles.json

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfilesFile {
    pub profiles: Vec<Profile>,
}

/// One profile (`profiles`), with its preferences and, per D25, its
/// recent searches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub username: String,
    /// Unique per user.
    pub name: String,
    /// Orders Who's watching.
    pub created_at: DateTime<Utc>,
    /// Whether the profile has a PIN. Always carried: the PIN hash
    /// itself is in `users.json`, and only behind the confirm.
    pub has_pin: bool,
    pub avatar_color: Option<String>,
    pub preferences: Preferences,
    /// Newest first, as `GET /api/v1/search/recent` lists them.
    pub recent_searches: Vec<RecentSearch>,
    /// Format v2 (D41): whether the profile may reach shows marked
    /// explicit. Absent from a version-1 bundle (an imported profile
    /// then starts with the default, on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_explicit: Option<bool>,
}

/// A profile's settings (A5 defaults + the UI7 Preferences pages).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub audio_lang: Option<String>,
    pub subtitle_lang: Option<String>,
    pub subtitle_mode: SubtitleMode,
    /// Retired by D46; its column is gone (T6, D82). A version 1 to 3
    /// bundle carries it, set or `null`, and it is read and ignored;
    /// version 4 leaves it out. `Some(None)` is a `null` written there,
    /// so an old bundle still reads back as it was written.
    #[serde(
        default,
        deserialize_with = "retired_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub remote_bitrate_cap_kbps: Option<Option<i32>>,
    /// Rail ids as stored: the profile's chosen order (may be partial).
    pub home_rail_order: Vec<String>,
    /// Rail ids as stored: the rails the profile turned off.
    pub home_rails_hidden: Vec<String>,
    pub segment_skip: SegmentSkip,
    pub autoplay_next: bool,
}

/// A retired field present in the JSON, `null` included.
fn retired_value<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i32>>, D::Error> {
    Option::<i32>::deserialize(d).map(Some)
}

/// One recent search (`recent_searches`, UI9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecentSearch {
    /// Unique per profile ignoring case.
    pub query: String,
    pub searched_at: DateTime<Utc>,
}

// ------------------------------------------------------------ libraries.json

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibrariesFile {
    pub libraries: Vec<Library>,
}

/// One library (`libraries` + `library_paths` + `library_access`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    /// Unique.
    pub name: String,
    pub kind: LibraryKind,
    pub created_at: DateTime<Utc>,
    /// Root folders as the exporting host saw them.
    pub paths: Vec<String>,
    /// Which profiles may see the library, and up to what rating.
    pub access: Vec<AccessGrant>,
    /// Format v2 (D40), audiobooks libraries only: the order the
    /// books' local metadata sources merge in (AB6, D30), as stored.
    /// Absent from a version-1 bundle and from other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_precedence: Option<Vec<String>>,
}

/// One `library_access` row. Grants are per profile, so a grant
/// names the profile's user and the profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessGrant {
    pub username: String,
    pub profile: String,
    pub max_rating: Option<String>,
}

// ------------------------------------------------------------ catalog.json

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogFile {
    pub items: Vec<Item>,
}

/// One catalog item (`media_items`) with its people, segments and
/// provider artwork.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub library: String,
    /// The scanner's identity for the item inside its library.
    pub stable_key: String,
    /// The parent's `stable_key`, in the same library.
    pub parent: Option<String>,
    pub kind: ItemKind,
    pub title: String,
    pub sort_title: String,
    pub year: Option<i32>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub air_date: Option<NaiveDate>,
    pub overview: Option<String>,
    pub genres: Vec<String>,
    pub runtime_minutes: Option<i32>,
    pub content_rating: Option<String>,
    pub vote_average: Option<f64>,
    pub tmdb_id: Option<i64>,
    pub tvdb_id: Option<i64>,
    pub imdb_id: Option<String>,
    pub metadata_status: MetadataStatus,
    pub metadata_provider: Option<String>,
    pub last_metadata_at: Option<DateTime<Utc>>,
    /// Orders Recently Added and Latest.
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub people: Vec<Credit>,
    pub segments: Vec<Segment>,
    pub images: Vec<Image>,
    /// Format v2 (D40), audiobooks only: the admin's match, when the
    /// book has one. Absent otherwise, and from a version-1 bundle.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub book_match: Option<BookMatch>,
}

/// A book's match (`book_sidecars`, AB6/D30): the server's copy of the
/// `book.parlour.json` an admin's match left it holding. The file
/// fingerprint the match recorded stays behind (it names the old
/// host's path), so on the new host a `book.parlour.json` found beside
/// the book wins over it, as a changed file does (D30).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookMatch {
    /// The sidecar document, an `audiobook` `parlour-sidecar`.
    pub document: serde_json::Value,
    /// `google` or `openlibrary`.
    pub provider: String,
    pub provider_id: String,
    pub mode: MatchMode,
    pub matched_at: DateTime<Utc>,
}

/// One person on an item (`item_people` + `people`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credit {
    /// People are unique by name server-wide.
    pub name: String,
    pub tmdb_id: Option<i64>,
    /// `actor`, `author`, `narrator`, …
    pub role: String,
    pub character_name: Option<String>,
    pub sort_order: i32,
}

/// One `media_segments` row, whatever its source (SEG1–SEG4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub kind: SegmentKind,
    pub source: SegmentSource,
    /// Milliseconds into the item's file; both null on a manual
    /// "no segment of this kind here" marker (D21).
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub confidence: f32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// One provider artwork reference (an `images` row with a
/// `source_url`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub kind: ImageKind,
    /// `original`, `w300`, …
    pub variant: String,
    pub source_url: String,
    /// `artwork/<sha256>.<ext>` when the export included artwork and
    /// this image was cached; null otherwise.
    pub file: Option<String>,
}

// ------------------------------------------------------------ user_data.json

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserDataFile {
    /// Watch state, one group per profile that has any.
    pub profiles: Vec<ProfileUserData>,
    /// The Activity feed (D25), oldest first.
    pub activity: Vec<ActivityEntry>,
}

/// One profile's watch state and, from format v3, its listening
/// progress.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileUserData {
    pub username: String,
    pub profile: String,
    pub items: Vec<ItemUserData>,
    /// Format v3 (D36a): the profile's audiobook progress, one entry
    /// per `book_progress` row of a book. Absent from a version-1 or
    /// version-2 bundle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub books: Option<Vec<BookProgress>>,
    /// Format v3 (D36a): the profile's podcast-episode progress, one
    /// entry per `book_progress` row of an episode (POD1, D29). Absent
    /// from a version-1 or version-2 bundle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episodes: Option<Vec<EpisodeProgress>>,
    /// Format v6 (D54): what the profile paid to podcasts. Absent from an
    /// older bundle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payments: Option<Vec<Payment>>,
}

/// One `user_data` row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemUserData {
    pub item: ItemRef,
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub played: bool,
    pub is_favorite: bool,
    pub play_count: i32,
    pub last_played_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// Continue Watching's tie-break after `last_played_at`.
    pub updated_at: DateTime<Utc>,
}

/// A podcast show, by name: `(library name, feed_url)` is unique
/// (`podcasts`' `UNIQUE (library_id, feed_url)`). Shows themselves stay
/// behind; this names one on the importing server.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowRef {
    pub library: String,
    pub feed_url: String,
}

/// Format v3 (D36a): one `book_progress` row of a book (AB4, AB11).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookProgress {
    /// The book, as `catalog.json` names it.
    pub item: ItemRef,
    /// Book-global, as AB4 stores it.
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub finished: bool,
    pub finished_at: Option<DateTime<Utc>>,
    pub last_listened_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// The exporting server's time of the row's last change.
    pub updated_at: DateTime<Utc>,
    /// AB11: hidden from Continue Listening.
    pub hidden: bool,
    /// AB11: when the writer says it made the last change (its own
    /// clock); null on a row no write has stamped since AB11.
    pub client_updated_at: Option<DateTime<Utc>>,
}

/// Format v3 (D36a): one `book_progress` row of a podcast episode
/// (POD1, D29). The episode stays behind with its show, so it is named
/// by its show and its feed `guid` (`UNIQUE (podcast_id, guid)`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpisodeProgress {
    pub show: ShowRef,
    pub guid: String,
    pub position_ms: i64,
    pub duration_ms: Option<i64>,
    pub finished: bool,
    pub finished_at: Option<DateTime<Utc>>,
    pub last_listened_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub hidden: bool,
    pub client_updated_at: Option<DateTime<Utc>>,
}

/// Format v6 (D54): one `value_payments` row. Its id was made by the
/// phone that paid, so it travels: the same payment never counts twice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payment {
    pub id: Uuid,
    /// Null when the show is gone from the exporting server.
    pub show: Option<ShowRef>,
    /// The episode's; null for a payment to the show, or when it is gone.
    pub guid: Option<String>,
    pub show_title: String,
    pub episode_title: Option<String>,
    pub action: PaymentAction,
    pub sats: i64,
    pub paid: i32,
    pub failed: i32,
    pub unconfirmed: i32,
    pub message: Option<String>,
    pub sent_at: DateTime<Utc>,
}

/// One `activity` row as the server holds it (D25), with names in
/// place of its user / profile / item ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityEntry {
    pub created_at: DateTime<Utc>,
    /// `auth.login`, `playback.start`, `scan.completed`, …
    pub kind: String,
    /// The user's current name; null when the row has no user.
    pub username: Option<String>,
    pub profile: Option<ProfileRef>,
    pub item: Option<ItemRef>,
    /// The username at the time of the event, as written then.
    pub actor: Option<String>,
    pub summary: String,
    /// As the server holds it, with the old server's job / library /
    /// invite / session ids, but without a sign-in's client IP
    /// ([`without_sign_in_ip`]). Older bundles still carry that.
    pub detail: serde_json::Value,
}

/// An Activity entry's `detail` without the client IP of a sign-in,
/// which stays on the server that recorded it (D36(b)).
pub fn without_sign_in_ip(kind: &str, detail: &serde_json::Value) -> serde_json::Value {
    let mut detail = detail.clone();
    if let ("auth.login", Some(fields)) = (kind, detail.as_object_mut()) {
        fields.remove("ip");
    }
    detail
}

// ------------------------------------------------------------ the bundle

/// The six documents of one bundle.
#[derive(Debug, Clone, PartialEq)]
pub struct Bundle {
    pub manifest: Manifest,
    pub users: UsersFile,
    pub profiles: ProfilesFile,
    pub libraries: LibrariesFile,
    pub catalog: CatalogFile,
    pub user_data: UserDataFile,
}

impl Bundle {
    /// Everything that makes this bundle inconsistent — what the
    /// database would refuse (duplicate keys, broken CHECKs) and
    /// references between documents that lead nowhere. Empty means
    /// consistent. [`BundleWriter`] and [`BundleReader`] refuse a
    /// bundle with problems.
    pub fn problems(&self) -> Vec<Problem> {
        check::problems(self)
    }

    /// The artwork files the catalog refers to.
    pub fn artwork_files(&self) -> BTreeSet<&str> {
        self.catalog
            .items
            .iter()
            .flat_map(|item| item.images.iter())
            .filter_map(|image| image.file.as_deref())
            .collect()
    }
}

/// Why a bundle could not be written or read.
#[derive(Debug, thiserror::Error)]
pub enum BundleError {
    #[error("not a Parlour export bundle: {0}")]
    NotABundle(String),
    #[error(
        "the bundle is format version {0}; this server reads versions {oldest} to {newest}",
        oldest = OLDEST_READABLE_VERSION,
        newest = FORMAT_VERSION
    )]
    UnsupportedVersion(u32),
    #[error("the bundle has no {0}")]
    MissingEntry(&'static str),
    #[error("the bundle holds a file it shouldn't: {0}")]
    UnexpectedEntry(String),
    #[error("{file} could not be read: {source}")]
    Json {
        file: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("{file} is larger than this server reads ({limit} bytes unpacked)")]
    TooLarge { file: &'static str, limit: u64 },
    #[error("the bundle is inconsistent: {}", list(.0))]
    Invalid(Vec<Problem>),
    #[error("artwork {name}: {reason}")]
    Artwork { name: String, reason: String },
    #[error("zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
}

fn list(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(Problem::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests;

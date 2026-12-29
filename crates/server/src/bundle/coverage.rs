//! Where every column of the current schema goes in a bundle: the
//! machine-checked twin of the tables in `docs/IMPORT-EXPORT.md`
//! ("What the bundle carries" / "What stays behind").
//!
//! The ignored flow test `tests/bundle_schema_flow.rs` compares
//! [`SCHEMA`] with a freshly migrated database, so a migration that
//! adds a table or a column fails it until this list — and the doc —
//! say where the new thing goes. XFER2's export reads exactly the
//! [`Column::Value`] columns, and resolves the [`Column::Reference`]
//! ones to names.

/// What the bundle does with one column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// Carried as it is, at this place in the bundle.
    Value(&'static str),
    /// A database id: the bundle names the row instead, like this.
    Reference(&'static str),
    /// Not carried, and why.
    Left(&'static str),
}

/// What the bundle does with one table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    /// Carried; every column is accounted for.
    Carried {
        name: &'static str,
        columns: &'static [(&'static str, Column)],
    },
    /// Not carried at all, and why.
    LeftOut {
        name: &'static str,
        why: &'static str,
    },
    /// Not in the format (v1 to v3) — an open proposal waiting for the
    /// owner's answer (`docs/IMPORT-EXPORT.md`, "Proposed").
    Proposed {
        name: &'static str,
        proposal: &'static str,
    },
}

impl Table {
    pub fn name(&self) -> &'static str {
        match self {
            Table::Carried { name, .. }
            | Table::LeftOut { name, .. }
            | Table::Proposed { name, .. } => name,
        }
    }
}

use Column::{Left, Reference, Value};

const REBUILT_BY_SCAN: &str = "rebuilt by the new host's scan from the media files themselves";

/// Every table of the current schema (`migrations/`), in migration
/// order.
pub const SCHEMA: &[Table] = &[
    Table::LeftOut { name: "request_limits", why: "local account quotas" },
    Table::LeftOut { name: "media_requests", why: "local download workflow" },
    Table::LeftOut { name: "integrations", why: "host-specific connections and credentials" },
    Table::LeftOut { name: "genre_picks", why: "local onboarding choices for this catalogue" },
    Table::LeftOut { name: "recommendation_scores", why: "derived from local preferences and catalogue" },
    Table::LeftOut { name: "rec_impressions", why: "local recommendation measurements (D100)" },
    Table::LeftOut { name: "tmdb_recommendations", why: "rebuilt from TMDB details" },
    Table::LeftOut { name: "film_collections", why: "rebuilt from TMDB details" },
    Table::LeftOut { name: "film_collection_items", why: "rebuilt from TMDB details" },
    Table::LeftOut { name: "tmdb_trending", why: "global TMDB snapshots refresh daily" },
    Table::LeftOut { name: "profile_affinity", why: "derived from profile history" },
    Table::LeftOut { name: "affinity_pending", why: "local recomputation queue" },
    Table::LeftOut { name: "profile_feedback", why: "local recommendation choices, not part of the v3 bundle (D99)" },
    Table::LeftOut {
        name: "server_identity",
        why: "a library import does not replace the receiving server's identity",
    },
    Table::LeftOut {
        name: "uplink_settings",
        why: "the upload speed belongs to this host's connection",
    },
    Table::Carried {
        name: "users",
        columns: &[
            ("id", Reference("a user is its username everywhere")),
            ("username", Value("users.json users[].username")),
            (
                "password_hash",
                Value("users.json users[].password_hash — only behind the admin's confirm"),
            ),
            ("is_admin", Value("users.json users[].is_admin")),
            ("created_at", Value("users.json users[].created_at")),
            ("disabled_at", Value("users.json users[].disabled_at")),
            (
                "podcast_downloads",
                Left("not in the format; an imported account starts with the default (on, D140)"),
            ),
        ],
    },
    Table::Carried {
        name: "profiles",
        columns: &[
            (
                "id",
                Reference("a profile is (username, profile name) everywhere"),
            ),
            ("user_id", Reference("profiles.json profiles[].username")),
            ("name", Value("profiles.json profiles[].name")),
            (
                "pin_hash",
                Value("users.json users[].pin_hashes — only behind the admin's confirm; profiles[].has_pin always"),
            ),
            ("avatar_color", Value("profiles.json profiles[].avatar_color")),
            (
                "audio_lang",
                Value("profiles.json profiles[].preferences.audio_lang"),
            ),
            (
                "subtitle_lang",
                Value("profiles.json profiles[].preferences.subtitle_lang"),
            ),
            (
                "subtitle_mode",
                Value("profiles.json profiles[].preferences.subtitle_mode"),
            ),
            ("created_at", Value("profiles.json profiles[].created_at")),
            (
                "home_rail_order",
                Value("profiles.json profiles[].preferences.home_rail_order"),
            ),
            (
                "home_rails_hidden",
                Value("profiles.json profiles[].preferences.home_rails_hidden"),
            ),
            (
                "segment_skip",
                Value("profiles.json profiles[].preferences.segment_skip"),
            ),
            (
                "autoplay_next",
                Value("profiles.json profiles[].preferences.autoplay_next"),
            ),
            (
                "allow_explicit",
                Value("profiles.json profiles[].allow_explicit — format v2 (D40, D41); \
                       a version-1 bundle has none, and its profiles start with the default (on)"),
            ),
        ],
    },
    Table::LeftOut {
        name: "sessions",
        why: "live sign-ins on the old host (token hashes, IPs); everyone signs in again",
    },
    Table::Carried {
        name: "libraries",
        columns: &[
            ("id", Reference("a library is its name everywhere")),
            ("name", Value("libraries.json libraries[].name")),
            ("kind", Value("libraries.json libraries[].kind")),
            ("created_at", Value("libraries.json libraries[].created_at")),
            (
                "write_sidecars",
                Left(
                    "the sidecar-writing opt-in (XFER4/XFER5) depends on the host's mounts; \
                     an imported library starts with it off",
                ),
            ),
            (
                "metadata_precedence",
                Value(
                    "libraries.json libraries[].metadata_precedence — audiobooks libraries \
                     only, format v2 (D40); from a version-1 bundle a library starts with \
                     D30's default order",
                ),
            ),
            (
                "parse_subtitles",
                Left(
                    "an audiobooks library's parse-subtitles setting (AB11); not in the \
                     format (v1 to v3) — an imported library starts with it off, ABS's default",
                ),
            ),
            (
                "finish_remaining_seconds",
                Left(
                    "an audiobooks library's auto-finish time rule (AB11); not in the format \
                     (v1 to v3) — an imported library starts with ABS's 10 s",
                ),
            ),
            (
                "finish_percent",
                Left(
                    "an audiobooks library's auto-finish share (AB11); not in the format \
                     (v1 to v3) — an imported library starts with it off, ABS's default",
                ),
            ),
        ],
    },
    Table::Carried {
        name: "library_paths",
        columns: &[
            ("id", Left("database id; a path is its library + path")),
            (
                "library_id",
                Reference("libraries.json libraries[] — the library it sits under"),
            ),
            ("path", Value("libraries.json libraries[].paths[]")),
        ],
    },
    Table::Carried {
        name: "library_access",
        columns: &[
            (
                "profile_id",
                Reference("libraries.json libraries[].access[].username + .profile"),
            ),
            (
                "library_id",
                Reference("libraries.json libraries[] — the library it sits under"),
            ),
            (
                "max_rating",
                Value("libraries.json libraries[].access[].max_rating"),
            ),
        ],
    },
    Table::LeftOut {
        name: "invites",
        why: "pending invite links point at the old host; used invites are already users",
    },
    Table::LeftOut {
        name: "jobs",
        why: "the old host's queue and job history",
    },
    Table::Carried {
        name: "media_items",
        columns: &[
            (
                "id",
                Reference("an item is (library name, stable_key) everywhere"),
            ),
            ("library_id", Reference("catalog.json items[].library")),
            (
                "parent_id",
                Reference("catalog.json items[].parent — the parent's stable_key"),
            ),
            ("kind", Value("catalog.json items[].kind")),
            ("stable_key", Value("catalog.json items[].stable_key")),
            ("title", Value("catalog.json items[].title")),
            ("sort_title", Value("catalog.json items[].sort_title")),
            ("year", Value("catalog.json items[].year")),
            ("season_number", Value("catalog.json items[].season_number")),
            ("episode_number", Value("catalog.json items[].episode_number")),
            (
                "episode_number_end",
                Left("read from the file's name: the new host's scan sets it (D134)"),
            ),
            (
                "aired_on",
                Left("read from the file's name: the new host's scan sets it (D157)"),
            ),
            ("overview", Value("catalog.json items[].overview")),
            ("content_rating", Value("catalog.json items[].content_rating")),
            ("tmdb_id", Value("catalog.json items[].tmdb_id")),
            ("tvdb_id", Value("catalog.json items[].tvdb_id")),
            ("imdb_id", Value("catalog.json items[].imdb_id")),
            (
                "available",
                Left("file state, not metadata: the new host's scan decides it (C8)"),
            ),
            ("created_at", Value("catalog.json items[].created_at")),
            ("updated_at", Value("catalog.json items[].updated_at")),
            ("genres", Value("catalog.json items[].genres")),
            ("vote_average", Value("catalog.json items[].vote_average")),
            ("runtime_minutes", Value("catalog.json items[].runtime_minutes")),
            ("air_date", Value("catalog.json items[].air_date")),
            ("metadata_status", Value("catalog.json items[].metadata_status")),
            (
                "metadata_provider",
                Value("catalog.json items[].metadata_provider"),
            ),
            (
                "last_metadata_at",
                Value("catalog.json items[].last_metadata_at"),
            ),
        ],
    },
    Table::LeftOut {
        name: "media_files",
        why: REBUILT_BY_SCAN,
    },
    Table::LeftOut {
        name: "media_streams",
        why: REBUILT_BY_SCAN,
    },
    Table::LeftOut {
        name: "subtitle_tracks",
        why: REBUILT_BY_SCAN,
    },
    Table::Carried {
        name: "people",
        columns: &[
            ("id", Left("database id; people are unique by name")),
            ("name", Value("catalog.json items[].people[].name")),
            ("tmdb_id", Value("catalog.json items[].people[].tmdb_id")),
            ("photo_url", Left("found again from TMDB details")),
        ],
    },
    Table::Carried {
        name: "item_people",
        columns: &[
            (
                "item_id",
                Reference("catalog.json items[] — the item it sits under"),
            ),
            ("person_id", Reference("catalog.json items[].people[].name")),
            ("role", Value("catalog.json items[].people[].role")),
            (
                "character_name",
                Value("catalog.json items[].people[].character_name"),
            ),
            ("sort_order", Value("catalog.json items[].people[].sort_order")),
        ],
    },
    Table::Carried {
        name: "images",
        columns: &[
            ("id", Left("database id")),
            (
                "item_id",
                Reference("catalog.json items[] — the item it sits under"),
            ),
            ("kind", Value("catalog.json items[].images[].kind")),
            (
                "path",
                Left("a path in the old host's artwork cache; with artwork included, images[].file names the bytes in the zip"),
            ),
            (
                "hash",
                Value("catalog.json items[].images[].file (artwork/<hash>.<ext>) — only when artwork is included"),
            ),
            ("width", Left("never written by the current code")),
            ("height", Left("never written by the current code")),
            ("variant", Value("catalog.json items[].images[].variant")),
            (
                "source_url",
                Value("catalog.json items[].images[].source_url — rows without one (generated tiles, audiobook folder covers) are rebuilt by the new host and stay behind"),
            ),
        ],
    },
    Table::LeftOut {
        name: "metadata_candidates",
        why: "the matcher's review shortlist; the next metadata match on the new host rebuilds it",
    },
    Table::Carried {
        name: "user_data",
        columns: &[
            (
                "profile_id",
                Reference("user_data.json profiles[].username + .profile"),
            ),
            ("item_id", Reference("user_data.json profiles[].items[].item")),
            (
                "position_ms",
                Value("user_data.json profiles[].items[].position_ms"),
            ),
            (
                "duration_ms",
                Value("user_data.json profiles[].items[].duration_ms"),
            ),
            ("played", Value("user_data.json profiles[].items[].played")),
            (
                "is_favorite",
                Value("user_data.json profiles[].items[].is_favorite"),
            ),
            (
                "last_played_at",
                Value("user_data.json profiles[].items[].last_played_at"),
            ),
            (
                "created_at",
                Value("user_data.json profiles[].items[].created_at"),
            ),
            (
                "updated_at",
                Value("user_data.json profiles[].items[].updated_at"),
            ),
            (
                "play_count",
                Value("user_data.json profiles[].items[].play_count"),
            ),
            (
                "position_at",
                Left("an import sets it from the row's updated_at (D142)"),
            ),
            (
                "file_id",
                Left("files are rebuilt by a scan; a resume then opens the plain edition (D158)"),
            ),
        ],
    },
    Table::Carried {
        name: "activity",
        columns: &[
            ("id", Left("database id")),
            ("created_at", Value("user_data.json activity[].created_at")),
            ("kind", Value("user_data.json activity[].kind")),
            ("user_id", Reference("user_data.json activity[].username")),
            ("profile_id", Reference("user_data.json activity[].profile")),
            ("item_id", Reference("user_data.json activity[].item")),
            ("actor", Value("user_data.json activity[].actor")),
            ("summary", Value("user_data.json activity[].summary")),
            (
                "detail",
                Value("user_data.json activity[].detail — as held (D25), without a sign-in's IP (D36(b))"),
            ),
        ],
    },
    Table::LeftOut {
        name: "notices",
        why: "reconciled from live conditions once a minute on the new host",
    },
    Table::LeftOut {
        name: "notice_dismissals",
        why: "belongs to the notices, which stay behind",
    },
    Table::Carried {
        name: "recent_searches",
        columns: &[
            ("id", Left("database id; a search is its profile + query")),
            (
                "profile_id",
                Reference("profiles.json profiles[] — the profile it sits under"),
            ),
            (
                "query",
                Value("profiles.json profiles[].recent_searches[].query"),
            ),
            (
                "searched_at",
                Value("profiles.json profiles[].recent_searches[].searched_at"),
            ),
        ],
    },
    Table::Carried {
        name: "media_segments",
        columns: &[
            (
                "id",
                Left("database id; a segment is its item + kind + source"),
            ),
            (
                "item_id",
                Reference("catalog.json items[] — the item it sits under"),
            ),
            ("kind", Value("catalog.json items[].segments[].kind")),
            ("start_ms", Value("catalog.json items[].segments[].start_ms")),
            ("end_ms", Value("catalog.json items[].segments[].end_ms")),
            ("source", Value("catalog.json items[].segments[].source")),
            (
                "confidence",
                Value("catalog.json items[].segments[].confidence"),
            ),
            (
                "created_at",
                Value("catalog.json items[].segments[].created_at"),
            ),
            (
                "updated_at",
                Value("catalog.json items[].segments[].updated_at"),
            ),
        ],
    },
    Table::LeftOut {
        name: "audio_fingerprints",
        why: "a cache keyed by file content; segment detection on the new host rebuilds it",
    },
    Table::LeftOut {
        name: "book_chapters",
        why: "a book's chapters, rebuilt by every scan of the book from its files' tags \
              and chapters (D36(a) leaves them behind)",
    },
    Table::Carried {
        name: "book_progress",
        columns: &[
            (
                "profile_id",
                Reference("user_data.json profiles[].username + .profile — format v3 (D36a)"),
            ),
            (
                "item_id",
                Reference("user_data.json profiles[].books[].item — a book's row"),
            ),
            (
                "position_ms",
                Value("user_data.json profiles[].books[] / .episodes[] .position_ms"),
            ),
            (
                "duration_ms",
                Value("user_data.json profiles[].books[] / .episodes[] .duration_ms"),
            ),
            (
                "finished",
                Value("user_data.json profiles[].books[] / .episodes[] .finished"),
            ),
            (
                "finished_at",
                Value("user_data.json profiles[].books[] / .episodes[] .finished_at"),
            ),
            (
                "last_listened_at",
                Value("user_data.json profiles[].books[] / .episodes[] .last_listened_at"),
            ),
            (
                "created_at",
                Value("user_data.json profiles[].books[] / .episodes[] .created_at"),
            ),
            (
                "updated_at",
                Value(
                    "user_data.json profiles[].books[] / .episodes[] .updated_at; the \
                     newer-wins clock when client_updated_at is null. Import stamps its own \
                     time here (the CL2 sync cursor)",
                ),
            ),
            (
                "episode_id",
                Reference(
                    "user_data.json profiles[].episodes[] .show {library, feed_url} + .guid — \
                     an episode's row (POD1); the episode itself stays behind",
                ),
            ),
            (
                "hidden",
                Value("user_data.json profiles[].books[] / .episodes[] .hidden (AB11)"),
            ),
            (
                "client_updated_at",
                Value(
                    "user_data.json profiles[].books[] / .episodes[] .client_updated_at \
                     (AB11); import's newer-wins clock",
                ),
            ),
        ],
    },
    Table::LeftOut {
        name: "sidecar_artwork",
        why: "which poster.jpg / backdrop.jpg files this host wrote beside its own media \
              (XFER5); the new host's media mounts are its own",
    },
    Table::LeftOut {
        name: "item_sidecars",
        why: "what the scanner last read from the sidecar files (XFER4); the new host reads \
              the files themselves",
    },
    Table::LeftOut {
        name: "item_nfos",
        why: "what the scanner last read from the .nfo files (XFER6); the new host reads the \
              files themselves",
    },
    Table::LeftOut {
        name: "sidecar_nfos",
        why: "which .nfo files this host wrote beside its own media (XFER6); the new host's \
              media mounts are its own",
    },
    Table::LeftOut {
        name: "backup_settings",
        why: "this host's nightly backup folder, count and hash choice (D39, XFER8); a \
              server setting, not state, and the new host's folders are its own",
    },
    Table::LeftOut {
        name: "book_metadata",
        why: "a book's merged book-only fields and its sources fingerprint (AB6); the new \
              host's scan rebuilds them from the book's files and its match",
    },
    Table::Carried {
        name: "book_sidecars",
        columns: &[
            ("item_id", Reference("catalog.json items[] — the book the match is on")),
            (
                "document",
                Value("catalog.json items[].match.document — format v2 (D40)"),
            ),
            ("provider", Value("catalog.json items[].match.provider")),
            ("provider_id", Value("catalog.json items[].match.provider_id")),
            ("mode", Value("catalog.json items[].match.mode")),
            (
                "file_fingerprint",
                Left(
                    "the book.parlour.json's (path, size, mtime) at the match: the old \
                     host's path. An imported match has none, so a book.parlour.json the \
                     new host finds beside the book wins over it, as a changed file does",
                ),
            ),
            ("matched_at", Value("catalog.json items[].match.matched_at")),
        ],
    },
    Table::LeftOut {
        name: "series",
        why: "audiobook series (AB7); the new host's scan rebuilds them from each book's \
              series folder and tags",
    },
    Table::LeftOut {
        name: "book_series",
        why: "a book's place in its series (AB7); the new host's scan rebuilds it from the \
              book's series folder and tags",
    },
    Table::Proposed {
        name: "listening_sessions",
        proposal: "a profile's listening sessions — its listening history and stats (AB8, \
                   D29/D35); per-profile state like book_progress, but D36(a) (2026-12-07) \
                   carried only book_progress in format v3 and left these out (the review's \
                   'part to cut'), so they stay open and a later format change; not carried. \
                   A closed session's Activity line travels with the Activity feed (D25)",
    },
    Table::LeftOut {
        name: "podcasts",
        why: "a podcasts library's shows and their per-show settings (POD1, D31/D32); not \
              in format v1 — the shows' place in the bundle is later work (a format \
              change), so until then an admin adds them again on the new host",
    },
    Table::LeftOut {
        name: "podcast_episodes",
        why: "a show's episodes as its feed lists them, and where this host downloaded \
              them (POD1, D32); the new host's feed checks rebuild the list, and the \
              downloaded files live in this host's own podcast folder",
    },
    Table::LeftOut {
        name: "podcast_transcripts",
        why: "the transcripts an episode's feed lists (P2.0-1); the new host's feed checks \
              rebuild the list, as they do podcast_episodes",
    },
    Table::LeftOut {
        name: "podcast_transcript_segments",
        why: "the text of the fetched transcripts (P2.0-2); the new host fetches them again",
    },
    Table::LeftOut {
        name: "playlists",
        why: "a profile's own playlists (POD8, D35, D189); per-profile audio state \
              that D36(a)'s format v3 did not take up, so their place in the bundle is a \
              later format change; not in format v1 to v3",
    },
    Table::LeftOut {
        name: "playlist_items",
        why: "a playlist's books, podcast episodes, songs or videos in order (POD8); they go with \
              playlists, and episodes stay behind with podcast_episodes",
    },
    Table::LeftOut {
        name: "collections",
        why: "a library's shared book collections, an admin's work (POD8, D35); not in \
              format v1 to v3 — their place in the bundle is a later format change \
              (v2 shipped with D40's three only)",
    },
    Table::LeftOut {
        name: "collection_items",
        why: "a collection's books in order (POD8); they go with collections",
    },
    Table::LeftOut {
        name: "bookmarks",
        why: "a profile's bookmarks in its books (POD8, D35); per-profile audio state \
              that D36(a)'s format v3 did not take up, so their place in the bundle is a \
              later format change; not in format v1 to v3",
    },
    Table::LeftOut {
        name: "device_tokens",
        why: "native apps' sign-ins (CL1): a token's hash is a credential, so it never \
              travels in any bundle format, whatever D36 decides; the apps sign in again \
              on the new host",
    },
    Table::LeftOut {
        name: "sync_tombstones",
        why: "what the CL2 sync feed tells apps was deleted, for 90 days; sync state never \
              travels, and every app resyncs from scratch against the new host (progress \
              itself travels from format v3, D36a)",
    },
    Table::LeftOut {
        name: "offline_file_hashes",
        why: "the CL4 download manifests' cache of whole-file SHA-256s, keyed by the \
              file's path on this server; a cache, rebuilt from the files on the next \
              manifest, and the paths mean nothing on another host",
    },
    Table::LeftOut {
        name: "livetv_sources",
        why: "a Live TV library's playlists and tuners (LTV1, D42/D43); each address may \
              carry a provider's credentials (Phase 13 reading 5), and server secrets never \
              travel (D14), so the admin adds the sources again on the new host",
    },
    Table::LeftOut {
        name: "livetv_streams",
        why: "what each Live TV source lists (LTV1); the new host's first refresh rebuilds \
              them from the source, and their URLs may carry credentials (reading 5)",
    },
    Table::LeftOut {
        name: "livetv_guide_sources",
        why: "a Live TV library's XMLTV guides (LTV1, LTV5); their addresses may carry \
              credentials (reading 5) and never travel (D14)",
    },
    Table::LeftOut {
        name: "livetv_guide_channels",
        why: "the channels each XMLTV guide lists (LTV1); re-fetched from the guide on the \
              new host",
    },
    Table::LeftOut {
        name: "livetv_programmes",
        why: "the guide's programmes in the kept window (LTV1, LTV5); re-fetched from the \
              guide, and stale within a day anyway",
    },
    Table::Proposed {
        name: "livetv_channels",
        proposal: "a Live TV library's channels — numbers, names, groups, hidden flags and \
                   guide links (and whether a link was set by hand, LTV5) — an admin's work, like D40's match (LTV1, reading 12); not \
                   in format v1 to v3 (v2 shipped with D40's three only; these wait on \
                   their own decision). Carrying them is a later format step: a guide \
                   link would travel as (guide source name, XMLTV id), since guide rows stay behind. \
                   The library itself and its grants do travel (libraries.json)",
    },
    Table::Proposed {
        name: "livetv_channel_streams",
        proposal: "a channel's streams in failover order — the picks (LTV1, reading 12); \
                   they go with livetv_channels in a later format step, each stream named \
                   by (source name, identity key) since streams stay behind; not in \
                   format v1 to v3",
    },
    Table::Proposed {
        name: "radio_favourites",
        proposal: "each profile's starred radio stations (LTV10): a listener's own list, \
                   like a podcast subscription; not in format v1 to v3, since it names \
                   livetv_channels rows neither carries. It goes with livetv_channels in \
                   a later format step, keyed by (profile, library name, channel). A radio \
                   library's station list (a `stations` source, no address) is a \
                   livetv_sources row, left out with the rest; the library and its grants \
                   travel",
    },
    Table::LeftOut {
        name: "cache_settings",
        why: "this host's streaming cache size (T21, D58); a server setting sized to its \
              own disk, so the new host keeps its own (50 GB until an admin saves one)",
    },
    Table::LeftOut {
        name: "cache_entries",
        why: "the index of this host's streaming cache (T21, D9): copies made from its \
              files, kept on its disk; the new host makes its own copies as they are played",
    },
    Table::LeftOut {
        name: "playback_qoe",
        why: "what each playback measured on this host (T24, D65): its startup, stalls, \
              frames and bandwidth, and where a device's next estimate starts; it \
              measures this host's network and players, so the new host measures its own",
    },
    Table::LeftOut {
        name: "_sqlx_migrations",
        why: "the new host keeps its own migration ledger",
    },
    Table::Carried {
        name: "value_payments",
        columns: &[
            ("id", Value("user_data.json profiles[].payments[].id")),
            (
                "profile_id",
                Reference("user_data.json profiles[].username + .profile — format v6 (D54)"),
            ),
            (
                "podcast_id",
                Reference("user_data.json profiles[].payments[].show"),
            ),
            (
                "episode_id",
                Reference("user_data.json profiles[].payments[].show + .guid"),
            ),
            ("show_title", Value("user_data.json profiles[].payments[].show_title")),
            ("episode_title", Value("user_data.json profiles[].payments[].episode_title")),
            ("action", Value("user_data.json profiles[].payments[].action")),
            ("sats", Value("user_data.json profiles[].payments[].sats")),
            ("paid", Value("user_data.json profiles[].payments[].paid")),
            ("failed", Value("user_data.json profiles[].payments[].failed")),
            ("unconfirmed", Value("user_data.json profiles[].payments[].unconfirmed")),
            ("message", Value("user_data.json profiles[].payments[].message")),
            ("sent_at", Value("user_data.json profiles[].payments[].sent_at")),
            (
                "updated_at",
                Left("the import's own time, so synced apps see the row (CL2)"),
            ),
        ],
    },
];

/// The closed value sets the format mirrors from CHECK constraints:
/// (table, constraint, the format's values). The flow test reads each
/// constraint's definition and compares.
pub fn check_constraints() -> Vec<(&'static str, &'static str, Vec<&'static str>)> {
    use super::{
        ImageKind, ItemKind, LibraryKind, MatchMode, MetadataStatus, SegmentKind, SegmentSource,
    };
    vec![
        (
            "book_sidecars",
            "book_sidecars_mode_check",
            MatchMode::ALL.iter().map(|v| v.as_str()).collect(),
        ),
        (
            "libraries",
            "libraries_kind_check",
            LibraryKind::ALL.iter().map(|v| v.as_str()).collect(),
        ),
        (
            "media_items",
            "media_items_kind_check",
            ItemKind::ALL.iter().map(|v| v.as_str()).collect(),
        ),
        (
            "media_items",
            "media_items_metadata_status_check",
            MetadataStatus::ALL.iter().map(|v| v.as_str()).collect(),
        ),
        (
            "media_segments",
            "media_segments_kind_check",
            SegmentKind::ALL.iter().map(|v| v.as_str()).collect(),
        ),
        (
            "media_segments",
            "media_segments_source_check",
            SegmentSource::ALL.iter().map(|v| v.as_str()).collect(),
        ),
        (
            "images",
            "images_kind_check",
            ImageKind::ALL.iter().map(|v| v.as_str()).collect(),
        ),
    ]
}

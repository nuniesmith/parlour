-- LTV1 (Phase 13; D42/D43/D44): the Live TV schema and the `livetv`
-- library kind. Spec: TODO.md, Phase 13, LTV1 and its readings. The
-- timestamp is only an ordering key (it sorts after CL4's
-- 20261209000000); written 2026-12-01.
--
-- No fetching, parsing or playback happens yet: LTV2 parses M3U,
-- LTV3 refreshes sources (D43), LTV4 manages channels, LTV5 reads
-- XMLTV guides (D43), LTV6 plays (D44: a server-side proxied remux).
--
-- Access (reading 3, the D31 model): a channel is not a media_items
-- row (it has no file). It lives in these tables, inside a `livetv`
-- library, reached by the normal `library_access` grants and managed
-- by admins only. There is no per-channel access beyond the library
-- grant; a profile that should see fewer channels gets a second
-- library. A Live TV library has no root folders (library_paths): the
-- library API refuses them, and the scanner leaves the library alone.
--
-- Secrets (reading 5): `livetv_sources.address`,
-- `livetv_streams.url` and `livetv_guide_sources.address` may carry a
-- provider's user name and password. They never appear in a log, a
-- job's errors, a notice, Activity or web UI error text. No
-- constraint here is defined on their values, so a database error's
-- message never quotes one. Its *detail* can, though: a failed CHECK
-- reports "Failing row contains (…)", the whole row. So code writing
-- these tables checks its input first, and never logs or shows a
-- database error's detail or Debug form (AppError logs only its
-- message). They are left out of every bundle (D14).
--
-- livetv_sources — where a library's channels come from, one row per
--   playlist or tuner:
--   kind            — `m3u` (a playlist URL; Dispatcharr is an m3u
--                   source made by a preset, LTV8) or `hdhomerun` (a
--                   tuner by IP or host name, LTV8);
--   name            — the admin's name for it, unique in its library;
--   address         — the playlist URL or the tuner's address
--                   (secret-bearing, reading 5);
--   user_agent      — the User-Agent the fetch and the stream send;
--                   NULL is Parlour's own;
--   max_streams     — how many of its streams may run at once; 0 is
--                   no limit (an HDHomeRun's is its TunerCount, LTV6);
--   selection_mode  — D42 (c) / D43 (c): `all` carries every available
--                   entry, new ones included; `chosen` carries only
--                   what the admin picks, and lists new entries as new
--                   and unpicked. No default: the admin chooses when
--                   adding a source (LTV4);
--   refresh_schedule — D43 (a): when the scheduled refresh runs, a
--                   five-field cron expression in UTC (the podcast
--                   checks' format, `parlour_jobs::cron`). Daily by
--                   default, at 09:00 UTC; "refresh now" is LTV3's;
--   etag / last_modified — the validators from the last 200, sent
--                   back as If-None-Match / If-Modified-Since;
--   last_checked_at / last_error / consecutive_failures — the refresh
--                   state, as POD1's podcasts have it.
--
-- livetv_streams — what a source lists, one row per entry:
--   identity_key    — D43 (b): what makes an entry the same across
--                   refreshes. `tvg-id` when the entry has one, else
--                   its name within its group. The URL is the second
--                   match (LTV3), so it has an index of its own, on
--                   md5(url) because a long URL can outgrow a btree
--                   entry (query it as md5(url) = md5($2)). Written
--                   as `tvg-id:<tvg-id>` or `name:<group-title>` LF
--                   `<name>` (an empty group when there is none), so
--                   the two forms can't collide. Not unique: playlists
--                   often give several entries (an HD and an SD feed)
--                   one tvg-id;
--   tvg_id … group_title — the #EXTINF attributes as listed (LTV2);
--   name            — the display name after the comma;
--   url             — the stream (secret-bearing, reading 5);
--   user_agent / referrer — #EXTVLCOPT:http-user-agent /
--                   http-referrer, carried per stream (LTV2);
--   position        — the entry's place in the playlist, from 0;
--   available / last_seen_at — D43 (d): an entry missing from a
--                   refresh that succeeded is marked unavailable and
--                   kept, never deleted, so its channel keeps its
--                   number, name, guide link and pick; it comes back
--                   when the entry returns. A failed or empty fetch
--                   changes nothing (LTV3).
--
-- livetv_channels — what the library carries:
--   number          — the channel number, `N` or `N.N` (an ATSC-style
--                   major.minor such as `5.1`); text so `5.10` and
--                   `5.1` stay apart; unique in its library; NULL
--                   until numbered. Sort it with
--                   string_to_array(number, '.')::int[];
--   name, group_name — as shown; the admin may rename and regroup;
--   logo_path       — the cached copy of its logo in Parlour's artwork
--                   cache (reading 6, POD6's way); viewers never
--                   contact the provider;
--   hidden          — kept but not shown to viewers;
--   guide_channel_id — the guide link (LTV5): the XMLTV channel whose
--                   programmes it shows. Cleared if that guide source
--                   is removed.
--
-- livetv_channel_streams — a channel's streams in failover order
--   (`position`; gaps allowed, deferrable as POD8's lists are), so one
--   channel can fail over across sources. A channel and its streams
--   are in one library (LTV4 keeps them so). The pick (D43 (c)/(d)) is
--   a stream being on a channel here.
--
-- livetv_guide_sources — a library's XMLTV guides (LTV5): the address
--   (secret-bearing, reading 5), User-Agent, priority (lower first,
--   when several sources list a channel), schedule (D43 (a): daily,
--   at 09:30 UTC, after the playlists) and the same refresh state as
--   a playlist source.
-- livetv_guide_channels — the channels a guide lists: the XMLTV
--   channel id, display names and icon. Kept, with available /
--   last_seen_at, so a refresh doesn't break channels' guide links.
-- livetv_programmes — the programmes in the kept window (LTV5: about
--   6 hours back and the source's days ahead); the 15-minute tick
--   prunes what has passed. One per guide channel and start time.

ALTER TABLE libraries DROP CONSTRAINT libraries_kind_check;
ALTER TABLE libraries ADD CONSTRAINT libraries_kind_check
    CHECK (kind IN ('movies', 'shows', 'audiobooks', 'ebooks', 'music', 'podcasts', 'livetv'));

CREATE TABLE livetv_sources (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    library_id           uuid NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    kind                 text NOT NULL CHECK (kind IN ('m3u', 'hdhomerun')),
    name                 text NOT NULL CHECK (btrim(name) <> ''),
    address              text NOT NULL,
    user_agent           text,
    max_streams          integer NOT NULL DEFAULT 0 CHECK (max_streams >= 0),
    selection_mode       text NOT NULL CHECK (selection_mode IN ('all', 'chosen')),
    refresh_schedule     text NOT NULL DEFAULT '0 9 * * *',
    etag                 text,
    last_modified        text,
    last_checked_at      timestamptz,
    last_error           text,
    consecutive_failures integer NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (library_id, name)
);

CREATE TABLE livetv_streams (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source_id    uuid NOT NULL REFERENCES livetv_sources (id) ON DELETE CASCADE,
    identity_key text NOT NULL,
    tvg_id       text,
    tvg_name     text,
    tvg_chno     text,
    tvg_logo     text,
    group_title  text,
    name         text NOT NULL,
    url          text NOT NULL,
    user_agent   text,
    referrer     text,
    position     integer NOT NULL CHECK (position >= 0),
    available    boolean NOT NULL DEFAULT true,
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX livetv_streams_identity_idx ON livetv_streams (source_id, identity_key);
CREATE INDEX livetv_streams_url_idx ON livetv_streams (source_id, md5(url));
CREATE INDEX livetv_streams_position_idx ON livetv_streams (source_id, position);

CREATE TABLE livetv_guide_sources (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    library_id           uuid NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    name                 text NOT NULL CHECK (btrim(name) <> ''),
    address              text NOT NULL,
    user_agent           text,
    priority             integer NOT NULL DEFAULT 0 CHECK (priority >= 0),
    refresh_schedule     text NOT NULL DEFAULT '30 9 * * *',
    etag                 text,
    last_modified        text,
    last_checked_at      timestamptz,
    last_error           text,
    consecutive_failures integer NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (library_id, name)
);

CREATE TABLE livetv_guide_channels (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    guide_source_id uuid NOT NULL REFERENCES livetv_guide_sources (id) ON DELETE CASCADE,
    xmltv_id        text NOT NULL,
    display_names   text[] NOT NULL DEFAULT '{}',
    icon_url        text,
    available       boolean NOT NULL DEFAULT true,
    last_seen_at    timestamptz NOT NULL DEFAULT now(),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (guide_source_id, xmltv_id)
);

CREATE TABLE livetv_programmes (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    guide_channel_id uuid NOT NULL REFERENCES livetv_guide_channels (id) ON DELETE CASCADE,
    starts_at        timestamptz NOT NULL,
    ends_at          timestamptz NOT NULL,
    title            text NOT NULL,
    subtitle         text,
    description      text,
    categories       text[] NOT NULL DEFAULT '{}',
    episode_num      text,
    icon_url         text,
    UNIQUE (guide_channel_id, starts_at),
    CHECK (ends_at > starts_at)
);
CREATE INDEX livetv_programmes_ends_idx ON livetv_programmes (ends_at);

CREATE TABLE livetv_channels (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    library_id       uuid NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
    number           text CHECK (number ~ '^[0-9]{1,6}(\.[0-9]{1,4})?$'),
    name             text NOT NULL CHECK (btrim(name) <> ''),
    group_name       text,
    logo_path        text,
    hidden           boolean NOT NULL DEFAULT false,
    guide_channel_id uuid REFERENCES livetv_guide_channels (id) ON DELETE SET NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (library_id, number)
);
CREATE INDEX livetv_channels_guide_idx ON livetv_channels (guide_channel_id)
    WHERE guide_channel_id IS NOT NULL;

CREATE TABLE livetv_channel_streams (
    channel_id uuid NOT NULL REFERENCES livetv_channels (id) ON DELETE CASCADE,
    stream_id  uuid NOT NULL REFERENCES livetv_streams (id) ON DELETE CASCADE,
    position   integer NOT NULL CHECK (position >= 0),
    PRIMARY KEY (channel_id, stream_id),
    CONSTRAINT livetv_channel_streams_position_key UNIQUE (channel_id, position) DEFERRABLE
);
CREATE INDEX livetv_channel_streams_stream_idx ON livetv_channel_streams (stream_id);

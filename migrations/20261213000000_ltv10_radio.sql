-- LTV10 (Phase 13; D42/D43/D44): internet radio — FM stations as
-- audio-only live sources. Spec: TODO.md, Phase 13, LTV10 and its
-- readings. The timestamp is only an ordering key (it sorts after
-- LTV8's 20261212000000); written 2026-12-02.
--
-- Radio is a library kind of its own, `radio`, on LTV1's tables: a
-- station is a `livetv_channels` row in a radio library, its streams
-- `livetv_streams` rows of the library's sources, reached by the normal
-- `library_access` grants and managed by admins. It takes `livetv`'s
-- rules (no folders, the kind fixed, the scanner leaves it alone). TV's
-- channel list, guide and channel up/down select `livetv` libraries
-- only, so a station never appears there.
--
-- livetv_sources.kind gains `stations` — the station list an admin
--   keeps by hand in a radio library (one per library, made by the
--   first station added). It has no address and is never fetched, so
--   `address` is NULL for it, and only for it (LTV1 reading 11 foresaw
--   an address-less source). Its stations' identity keys (D43 (b)) are
--   `radio-browser:<stationuuid>` for one added from radio-browser and
--   `name:` LF `<name>` for one added by address. A radio library's
--   other source kind is `m3u` (a playlist of stations); a tuner isn't
--   one (the API refuses it, as it refuses `stations` in a Live TV
--   library: a source's library kind isn't a constraint here).
--
-- radio_favourites — each profile's own starred stations (LTV10: per
--   profile, not the admin's). A row names a profile and a channel; the
--   routes take a radio library's channel only (Phase 13 reading 11's
--   "per-profile channel favourites" stay unbuilt for TV). It goes with
--   its profile or its station. Left out of format v1; proposed for v2
--   with livetv_channels, whose rows it names (coverage.rs).

ALTER TABLE libraries DROP CONSTRAINT libraries_kind_check;
ALTER TABLE libraries ADD CONSTRAINT libraries_kind_check
    CHECK (kind IN ('movies', 'shows', 'audiobooks', 'ebooks', 'music', 'podcasts', 'livetv',
                    'radio'));

ALTER TABLE livetv_sources DROP CONSTRAINT livetv_sources_kind_check;
ALTER TABLE livetv_sources ADD CONSTRAINT livetv_sources_kind_check
    CHECK (kind IN ('m3u', 'hdhomerun', 'stations'));
ALTER TABLE livetv_sources ALTER COLUMN address DROP NOT NULL;
ALTER TABLE livetv_sources ADD CONSTRAINT livetv_sources_address_check
    CHECK ((kind = 'stations') = (address IS NULL));

CREATE TABLE radio_favourites (
    profile_id uuid NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    channel_id uuid NOT NULL REFERENCES livetv_channels (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (profile_id, channel_id)
);
CREATE INDEX radio_favourites_channel_idx ON radio_favourites (channel_id);

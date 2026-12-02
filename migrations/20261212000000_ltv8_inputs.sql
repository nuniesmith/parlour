-- LTV8 (Phase 13; D42): optional external inputs, HDHomeRun and the
-- Dispatcharr preset. Spec: TODO.md, Phase 13, LTV8 and its readings.
-- The timestamp is only an ordering key (it sorts after LTV5's
-- 20261211000000); written 2026-12-02.
--
-- LTV1 made `livetv_sources.kind` `m3u` or `hdhomerun` already. A
-- tuner (`hdhomerun`) source's address is the tuner's base address
-- (`http://<IP or host>[:port]/`, or an HDHomeRun-emulation link such
-- as Dispatcharr's); Parlour reads its `discover.json` and the
-- `lineup.json` it names. Dispatcharr is a preset that makes an `m3u`
-- source and a guide source, so it needs no column.
--
-- livetv_sources.device_id — a tuner's `DeviceID`, as its
--   `discover.json` last gave it (NULL for a playlist, and for a tuner
--   that names none). Shown to the admin; not a secret (the rotating
--   `DeviceAuth` is, and is never read or kept). The tuner's
--   `TunerCount` is kept in the existing `max_streams` (LTV6 reading 6).
--
-- livetv_streams.drm — the lineup entry's `Tags` hold `drm`: the
--   channel needs end-to-end copy protection, which Parlour can't play.
--   Such a stream is listed (marked unplayable), never ticked, never
--   carried by `all` mode and never tried by the live runner. Always
--   false for a playlist's entries.
-- livetv_streams.favorite — the lineup entry's `Tags` hold `favorite`:
--   the tuner's owner marked it. Shown, and offered as a way of
--   ticking; it ticks nothing on its own (D42: nothing auto-enabled).

ALTER TABLE livetv_sources ADD COLUMN device_id text;

ALTER TABLE livetv_streams
    ADD COLUMN drm boolean NOT NULL DEFAULT false,
    ADD COLUMN favorite boolean NOT NULL DEFAULT false;

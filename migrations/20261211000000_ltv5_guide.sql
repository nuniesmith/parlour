-- LTV5 (Phase 13; D43): the EPG (XMLTV guides). Spec: TODO.md,
-- Phase 13, LTV5 and its readings. The timestamp is only an ordering
-- key (it sorts after LTV1's 20261210000000); written 2026-12-01.
--
-- LTV1 made the guide tables (livetv_guide_sources,
-- livetv_guide_channels, livetv_programmes) and the guide link
-- (livetv_channels.guide_channel_id). LTV1 reading 10 left a "set by
-- hand" flag to LTV5. This is it, with how an automatic link was made:
--
-- livetv_channels.guide_match — how the channel's guide link was made:
--   NULL      automatic, and nothing matched (no link);
--   `tvg_id`  automatic: a stream's tvg-id is the XMLTV channel id;
--   `name`    automatic: the channel's name matched a display name
--             once normalised (case, punctuation and quality suffixes
--             such as HD / FHD ignored);
--   `manual`  the admin chose the link by hand, or chose "no guide"
--             (guide_channel_id NULL). Automatic matching never
--             touches a manual link.
--
-- No constraint ties guide_match to guide_channel_id: removing a guide
-- source sets its channels' links to NULL (ON DELETE SET NULL, LTV1),
-- and the matching that follows every removal hands those channels
-- back to automatic matching (TODO Phase 13, LTV5 reading 9).

ALTER TABLE livetv_channels
    ADD COLUMN guide_match text CHECK (guide_match IN ('tvg_id', 'name', 'manual'));

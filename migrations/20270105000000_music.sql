-- Music libraries (D147; docs/MUSIC.md).
--
-- An album is a top-level media_items row of kind 'album', and each song
-- a 'track' whose parent it is, in the catalog everything else shares.
-- A track's disc and number are `season_number` and `episode_number`,
-- the item's place inside its parent as an episode has. Artists are
-- `people`, linked with the roles 'album_artist' (on an album) and
-- 'artist' (on a track). A track can have several files: the same song
-- as MP3 and FLAC.

ALTER TABLE media_items DROP CONSTRAINT media_items_kind_check;
ALTER TABLE media_items ADD CONSTRAINT media_items_kind_check
    CHECK (kind IN ('movie', 'series', 'season', 'episode', 'audiobook', 'album', 'track'));

CREATE INDEX item_people_person_role_idx ON item_people (person_id, role);

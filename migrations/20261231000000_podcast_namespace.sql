-- P2.0-1 (D51, D132): what a feed says in the Podcasting 2.0 namespace.
-- Spec: docs/AUDIOBOOKS-PODCASTS.md, "Podcasting 2.0 storage (P2.0-1)".
--
-- ns_extra    — every `podcast:*` element of the show or the episode
--               except chapters and transcripts, as the parser keeps it
--               (`FeedTag`). The other new columns are read from it, so a
--               later tag can be too. It holds publisher addresses: never
--               answered (POD5).
-- podcast_guid, medium — the show's `podcast:guid` and `podcast:medium`.
-- funding     — [{url, text}], https addresses only (D52).
-- value_block — who a listener can pay (`ValueBlock`). An episode's own
--               block stands in for its show's; NULL is no block.
ALTER TABLE podcasts
    ADD COLUMN podcast_guid uuid,
    ADD COLUMN medium       text,
    ADD COLUMN funding      jsonb NOT NULL DEFAULT '[]',
    ADD COLUMN value_block  jsonb,
    ADD COLUMN ns_extra     jsonb NOT NULL DEFAULT '[]';

ALTER TABLE podcast_episodes
    ADD COLUMN value_block  jsonb,
    ADD COLUMN ns_extra     jsonb NOT NULL DEFAULT '[]';

-- Every transcript an episode lists, in the feed's order. A transcript
-- keeps its id while the feed lists its address. `url` is a publisher
-- address: never answered or logged (POD5). `language` NULL is the show's.
CREATE TABLE podcast_transcripts (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    episode_id uuid NOT NULL REFERENCES podcast_episodes (id) ON DELETE CASCADE,
    position   integer NOT NULL,
    url        text NOT NULL,
    mime_type  text,
    language   text,
    rel        text,
    UNIQUE (episode_id, url)
);

-- The one transcript an episode row held. The parser keeps addresses up to
-- 2048 bytes, which the unique index can hold.
INSERT INTO podcast_transcripts (episode_id, position, url, mime_type)
SELECT id, 0, transcript_url, transcript_type
FROM podcast_episodes
WHERE octet_length(transcript_url) BETWEEN 1 AND 2048;

ALTER TABLE podcast_episodes
    DROP COLUMN transcript_url,
    DROP COLUMN transcript_type;

-- An unchanged feed answers 304, which skips the parser. Without its
-- validators the next check reads it in full and fills the columns above.
UPDATE podcasts SET etag = NULL, last_modified = NULL;

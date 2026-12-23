-- P2.0-2 (D51, D133): transcripts, fetched by the server and kept as
-- passages of text. Spec: docs/AUDIOBOOKS-PODCASTS.md, "Transcripts and
-- search (P2.0-2)".
--
-- fetched_at    — when its passages were stored; NULL until then.
-- attempts, last_tried_at, last_error — failed tries. The error is a
--                 sentence without the publisher's address.
ALTER TABLE podcast_transcripts
    ADD COLUMN fetched_at    timestamptz,
    ADD COLUMN attempts      integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    ADD COLUMN last_tried_at timestamptz,
    ADD COLUMN last_error    text;

-- A transcript's text in order. start_ms and end_ms are NULL where the
-- file gives no times. `simple` keeps search the same in every language.
CREATE TABLE podcast_transcript_segments (
    transcript_id uuid NOT NULL REFERENCES podcast_transcripts (id) ON DELETE CASCADE,
    seq           integer NOT NULL,
    start_ms      bigint,
    end_ms        bigint,
    speaker       text,
    body          text NOT NULL,
    body_tsv      tsvector GENERATED ALWAYS AS (to_tsvector('simple', body)) STORED,
    PRIMARY KEY (transcript_id, seq)
);
CREATE INDEX podcast_transcript_segments_tsv_idx
    ON podcast_transcript_segments USING gin (body_tsv);

-- T21 / D58: the streaming cache's size and its index (D9).
--
-- cache_settings: one row at most, saved on Server → Streaming. No row
-- means the default size, 50 GB (decimal GB, as the web UI shows
-- sizes). Not carried in the export bundle (IMPORT-EXPORT.md §8): it
-- belongs to this server's disk.
CREATE TABLE cache_settings (
    id         boolean PRIMARY KEY DEFAULT true CHECK (id),
    max_gb     integer NOT NULL CHECK (max_gb BETWEEN 1 AND 100000),
    updated_at timestamptz NOT NULL DEFAULT now(),
    updated_by uuid REFERENCES users (id) ON DELETE SET NULL
);

-- cache_entries: one row per copy in the cache folder, keyed by its
-- path under that folder: `remux/<file id>`, `audio-aac/<file or
-- episode id>` or `subtitles/<track id>.vtt`. `owner_id` is the row it
-- is a copy of. It isn't a foreign key, because a copy outlives its row
-- until the next sweep deletes it. Each sweep measures the folder and
-- brings these rows in line with it. Serving a copy moves
-- `last_used_at`. Not carried in the export bundle either.
CREATE TABLE cache_entries (
    path         text PRIMARY KEY,
    kind         text NOT NULL CHECK (kind IN ('remux', 'audio', 'subtitle')),
    owner_id     uuid NOT NULL,
    bytes        bigint NOT NULL DEFAULT 0 CHECK (bytes >= 0),
    last_used_at timestamptz NOT NULL DEFAULT now()
);

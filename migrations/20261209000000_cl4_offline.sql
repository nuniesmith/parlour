-- CL4 (Phase 12; D33/D35/D41): offline downloads and the replay of
-- progress recorded offline. Spec: docs/AUDIOBOOKS-PODCASTS.md
-- "Offline (CL4)". The timestamp is only an ordering key (it sorts after
-- CL3's 20261208000000); written 2026-11-30.
--
-- offline_file_hashes — the SHA-256 of a whole audio file, as a
--   download manifest names it (`GET /api/v1/audiobooks/{id}/download`,
--   `GET /api/v1/podcast-episodes/{id}/download`). A cache, keyed by the
--   file's path on the server: the first manifest that lists a file reads
--   it once and stores the hash with the size and modification time it
--   was taken at; a later manifest uses the row only while the file on
--   disk still has that size and time, and hashes it again otherwise. It
--   serves book tracks (media_files.path) and downloaded episodes
--   (podcast_episodes.file_path) alike, so it has no foreign key: rows
--   whose path neither table names any more are pruned by the server's
--   15-minute tick (`parlour_server::offline::prune_hashes`).
--
-- The replay of offline progress (`POST /api/v1/sync/progress`) writes
-- book_progress only, through its existing columns (client_updated_at
-- came with AB11), so it needs no schema of its own.
--
-- offline_file_hashes is left out of export format v1 (coverage.rs): it
-- is a cache, rebuilt from the files on the next manifest. Format v1 is
-- unchanged.

CREATE TABLE offline_file_hashes (
    path       text PRIMARY KEY,
    size_bytes bigint NOT NULL CHECK (size_bytes >= 0),
    mtime_ns   bigint NOT NULL,
    sha256     bytea NOT NULL CHECK (octet_length(sha256) = 32),
    hashed_at  timestamptz NOT NULL DEFAULT now()
);

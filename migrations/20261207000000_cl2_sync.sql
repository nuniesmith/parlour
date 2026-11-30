-- CL2 (Phase 12; D33/D35/D41): the one sync endpoint,
-- `GET /api/v1/sync?cursor=`. Spec: docs/AUDIOBOOKS-PODCASTS.md "One
-- sync endpoint (CL2)". The timestamp is only an ordering key (it sorts
-- after CL1's 20261206000000); written 2026-11-29.
--
-- The feed reads each carried row's `updated_at` (the server's time on
-- every write, AB11 item 10). Two things were missing for that:
--
-- listening_sessions.updated_at — when the session last changed (a
--   report, its close). `last_seen_at` can't be the stamp: a timed-out
--   session is closed *at* its last report, in the past. Existing rows
--   take their last change.
--
-- sync_tombstones — what a deleted row leaves behind, so a client
--   that synced it learns it is gone. Written by the triggers below, so
--   every delete counts, cascades included (a book removed by a scan
--   takes its progress, bookmarks and sessions with it). One row per
--   deleted thing:
--     kind        — what it was, as the feed names it;
--     entity_id   — the id the feed used for it (a book's or episode's
--                   id for progress, which has no id of its own);
--     profile_id  — whose it was, for a profile's own things (progress,
--                   bookmarks, playlists, sessions);
--     library_id  — whose library, for shared things (collections,
--                   shows, episodes);
--     explicit    — a show's explicit flag when it went (D41: a
--                   profile without explicit content never hears of it);
--     deleted_at  — the server's time of the delete: the cursor key.
--   Kept 90 days, then pruned by the server's 15-minute tick
--   (`parlour_server::sync::prune_tombstones`), as are tombstones whose
--   profile or library is gone. A cursor older than that gets a full
--   resync instead. No foreign keys: a tombstone outlives what it names.
--   Something deleted together with its parent leaves no tombstone of
--   its own (an episode with its show, anything with its profile): the
--   parent's tombstone, or the profile's absence, says it.
--
-- playlist_items / collection_items — a deleted entry (a book or
--   episode removed from the catalog, by cascade) now stamps its
--   playlist's or collection's `updated_at`, as the API's own changes
--   already do, so the feed sends the list again.
--
-- sync_tombstones is left out of export format v1 (coverage.rs): sync
-- state never travels; apps resync from scratch on a new host.

ALTER TABLE listening_sessions
    ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now();
UPDATE listening_sessions SET updated_at = GREATEST(last_seen_at, COALESCE(ended_at, last_seen_at));
CREATE INDEX listening_sessions_profile_updated_idx
    ON listening_sessions (profile_id, updated_at);

CREATE INDEX bookmarks_profile_updated_idx ON bookmarks (profile_id, updated_at);
CREATE INDEX podcast_episodes_updated_idx ON podcast_episodes (updated_at);

CREATE TABLE sync_tombstones (
    id         bigserial PRIMARY KEY,
    kind       text NOT NULL CHECK (kind IN
                 ('book_progress', 'episode_progress', 'bookmark', 'playlist',
                  'collection', 'show', 'episode', 'listening_session')),
    entity_id  uuid NOT NULL,
    profile_id uuid,
    library_id uuid,
    explicit   boolean NOT NULL DEFAULT false,
    deleted_at timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(profile_id, library_id) = 1)
);
CREATE INDEX sync_tombstones_profile_idx
    ON sync_tombstones (profile_id, deleted_at) WHERE profile_id IS NOT NULL;
CREATE INDEX sync_tombstones_library_idx
    ON sync_tombstones (library_id, deleted_at) WHERE library_id IS NOT NULL;
CREATE INDEX sync_tombstones_deleted_idx ON sync_tombstones (deleted_at);

-- A profile's own things: no tombstone when the profile itself went.
CREATE FUNCTION sync_tombstone_profile_owned() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    what text;
    entity uuid;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM profiles WHERE id = OLD.profile_id) THEN
        RETURN OLD;
    END IF;
    IF TG_TABLE_NAME = 'book_progress' THEN
        IF OLD.item_id IS NOT NULL THEN
            what := 'book_progress';
            entity := OLD.item_id;
        ELSE
            what := 'episode_progress';
            entity := OLD.episode_id;
        END IF;
    ELSIF TG_TABLE_NAME = 'bookmarks' THEN
        what := 'bookmark';
        entity := OLD.id;
    ELSIF TG_TABLE_NAME = 'playlists' THEN
        what := 'playlist';
        entity := OLD.id;
    ELSE
        what := 'listening_session';
        entity := OLD.id;
    END IF;
    INSERT INTO sync_tombstones (kind, entity_id, profile_id) VALUES (what, entity, OLD.profile_id);
    RETURN OLD;
END $$;

CREATE TRIGGER book_progress_sync_tombstone AFTER DELETE ON book_progress
    FOR EACH ROW EXECUTE FUNCTION sync_tombstone_profile_owned();
CREATE TRIGGER bookmarks_sync_tombstone AFTER DELETE ON bookmarks
    FOR EACH ROW EXECUTE FUNCTION sync_tombstone_profile_owned();
CREATE TRIGGER playlists_sync_tombstone AFTER DELETE ON playlists
    FOR EACH ROW EXECUTE FUNCTION sync_tombstone_profile_owned();
CREATE TRIGGER listening_sessions_sync_tombstone AFTER DELETE ON listening_sessions
    FOR EACH ROW EXECUTE FUNCTION sync_tombstone_profile_owned();

-- A library's shared things: no tombstone when the library went (every
-- profile then loses the grant, and resyncs).
CREATE FUNCTION sync_tombstone_library_owned() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    lib uuid;
    is_explicit boolean;
BEGIN
    IF TG_TABLE_NAME = 'podcast_episodes' THEN
        SELECT p.library_id, p.explicit INTO lib, is_explicit
        FROM podcasts p WHERE p.id = OLD.podcast_id;
        IF NOT FOUND THEN
            RETURN OLD;  -- deleted with its show: the show's tombstone says it
        END IF;
        INSERT INTO sync_tombstones (kind, entity_id, library_id, explicit)
        VALUES ('episode', OLD.id, lib, is_explicit);
        RETURN OLD;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM libraries WHERE id = OLD.library_id) THEN
        RETURN OLD;
    END IF;
    IF TG_TABLE_NAME = 'podcasts' THEN
        INSERT INTO sync_tombstones (kind, entity_id, library_id, explicit)
        VALUES ('show', OLD.id, OLD.library_id, OLD.explicit);
    ELSE
        INSERT INTO sync_tombstones (kind, entity_id, library_id)
        VALUES ('collection', OLD.id, OLD.library_id);
    END IF;
    RETURN OLD;
END $$;

CREATE TRIGGER collections_sync_tombstone AFTER DELETE ON collections
    FOR EACH ROW EXECUTE FUNCTION sync_tombstone_library_owned();
CREATE TRIGGER podcasts_sync_tombstone AFTER DELETE ON podcasts
    FOR EACH ROW EXECUTE FUNCTION sync_tombstone_library_owned();
CREATE TRIGGER podcast_episodes_sync_tombstone AFTER DELETE ON podcast_episodes
    FOR EACH ROW EXECUTE FUNCTION sync_tombstone_library_owned();

-- An entry deleted under a playlist or collection (its book or episode
-- went) changes the list: stamp it, as the API's own changes do.
CREATE FUNCTION sync_stamp_list() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'playlist_items' THEN
        UPDATE playlists SET updated_at = now() WHERE id = OLD.playlist_id;
    ELSE
        UPDATE collections SET updated_at = now() WHERE id = OLD.collection_id;
    END IF;
    RETURN OLD;
END $$;

CREATE TRIGGER playlist_items_sync_stamp AFTER DELETE ON playlist_items
    FOR EACH ROW EXECUTE FUNCTION sync_stamp_list();
CREATE TRIGGER collection_items_sync_stamp AFTER DELETE ON collection_items
    FOR EACH ROW EXECUTE FUNCTION sync_stamp_list();

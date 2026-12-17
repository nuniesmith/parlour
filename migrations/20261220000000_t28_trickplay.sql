-- T28 (D90): scrub thumbnails join the streaming cache's index. Their
-- key is `trickplay/<media_files.id>/<key>`, and their owner the file.
ALTER TABLE cache_entries DROP CONSTRAINT cache_entries_kind_check;
ALTER TABLE cache_entries ADD CONSTRAINT cache_entries_kind_check
    CHECK (kind IN ('remux', 'audio', 'subtitle', 'segments', 'trickplay'));

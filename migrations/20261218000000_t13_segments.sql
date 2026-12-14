-- T13 (D75): converted ladders join the streaming cache's index. Their
-- key is `hls/<media_files.id>/<ladder key>`, and their owner the file.
ALTER TABLE cache_entries DROP CONSTRAINT cache_entries_kind_check;
ALTER TABLE cache_entries ADD CONSTRAINT cache_entries_kind_check
    CHECK (kind IN ('remux', 'audio', 'subtitle', 'segments'));

-- D158: a film can hold several editions, each a file under one title.
-- NULL is the plain film.
ALTER TABLE media_files ADD COLUMN edition text;

-- The file a profile last played, so resume returns to its edition.
ALTER TABLE user_data
    ADD COLUMN file_id uuid REFERENCES media_files (id) ON DELETE SET NULL;

-- "The file" of a title, for everything that takes one: segment times,
-- fingerprints, the segment editor and pre-conversion. The plain film
-- first, then by path. Playback starts from it too, and may choose another.
CREATE FUNCTION parlour_main_file(item uuid) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT f.id FROM media_files f
    WHERE f.item_id = item AND f.available
    ORDER BY f.edition IS NOT NULL, f.relative_path, f.path
    LIMIT 1
$$;

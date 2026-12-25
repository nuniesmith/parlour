-- Every list asks `parlour_rating_allows` of every row. Postgres can write a
-- function into the query that calls it only when it has no subquery, so the
-- part that has one is now a function of its own, and a profile without a
-- limit no longer pays for a call per row. The rule itself is unchanged
-- (20261214000000).
CREATE FUNCTION parlour_rating_within(cap text, item uuid) RETURNS boolean
    LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT NOT EXISTS (
        SELECT 1
        FROM media_items i
        LEFT JOIN media_items p ON p.id = i.parent_id
        JOIN media_items t ON t.id = COALESCE(p.parent_id, i.parent_id, i.id)
        WHERE i.id = item
          AND i.kind IN ('movie', 'series', 'season', 'episode')
          AND NOT COALESCE(
                parlour_rating_level(t.content_rating)
                    <= COALESCE(parlour_rating_level(cap), 0),
                false)
    )
$$;

CREATE OR REPLACE FUNCTION parlour_rating_allows(cap text, item uuid) RETURNS boolean
    LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT cap IS NULL OR parlour_rating_within(cap, item)
$$;

-- A show's seasons, a season's episodes and an album's songs are looked up by
-- parent alone; the index on (library_id, parent_id) can't serve that.
CREATE INDEX media_items_parent_idx ON media_items (parent_id);

-- Deleting a title looks for its rows in these tables. Without an index that
-- reads the whole table once for every episode, so deleting a large library
-- took minutes.
CREATE INDEX user_data_item_idx ON user_data (item_id);
CREATE INDEX user_data_file_idx ON user_data (file_id) WHERE file_id IS NOT NULL;
CREATE INDEX activity_item_idx ON activity (item_id) WHERE item_id IS NOT NULL;
CREATE INDEX recommendation_scores_item_idx ON recommendation_scores (item_id);

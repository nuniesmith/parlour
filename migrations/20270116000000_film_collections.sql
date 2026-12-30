-- D187: a film and its sequels, as TMDB has them. Films that were matched
-- before are asked about again within the hour, which fills this in.
CREATE TABLE film_collections (
    tmdb_id bigint PRIMARY KEY,
    name text NOT NULL,
    poster_url text
);
CREATE TABLE film_collection_items (
    item_id uuid PRIMARY KEY REFERENCES media_items ON DELETE CASCADE,
    collection_id bigint NOT NULL REFERENCES film_collections,
    -- When the film came out: its place among the others.
    released_on date
);
CREATE INDEX film_collection_items_collection_idx ON film_collection_items (collection_id);
UPDATE tmdb_recommendations SET fetched_at = '-infinity'
WHERE item_id IN (SELECT id FROM media_items WHERE kind = 'movie');

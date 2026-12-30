-- D188: trailers and extras, from the folder of their film or show. Each is
-- an item of its own, whose parent is the film or the show.
ALTER TABLE media_items DROP CONSTRAINT media_items_kind_check;
ALTER TABLE media_items ADD CONSTRAINT media_items_kind_check
    CHECK (kind IN ('movie', 'series', 'season', 'episode', 'audiobook', 'album', 'track', 'extra'));

-- An extra has its title's age rating.
CREATE OR REPLACE FUNCTION parlour_rating_within(cap text, item uuid) RETURNS boolean
    LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT NOT EXISTS (
        SELECT 1
        FROM media_items i
        LEFT JOIN media_items p ON p.id = i.parent_id
        JOIN media_items t ON t.id = COALESCE(p.parent_id, i.parent_id, i.id)
        WHERE i.id = item
          AND i.kind IN ('movie', 'series', 'season', 'episode', 'extra')
          AND NOT COALESCE(
                parlour_rating_level(t.content_rating)
                    <= COALESCE(parlour_rating_level(cap), 0),
                false)
    )
$$;

-- An extra keeps its place, but Continue Watching is for films and episodes.
CREATE OR REPLACE VIEW continue_watching AS
SELECT u.profile_id, u.item_id, u.position_ms, u.duration_ms, u.last_played_at, u.updated_at
FROM user_data u
WHERE parlour_resume(u.played, u.position_ms, u.duration_ms) > 0
  AND NOT EXISTS (SELECT FROM media_items i WHERE i.id = u.item_id AND i.kind = 'extra')
  AND NOT EXISTS (
      SELECT FROM media_items i
      JOIN media_items season ON season.id = i.parent_id
      JOIN media_items sibling ON sibling.parent_id = season.parent_id
      JOIN media_items e ON e.parent_id = sibling.id
      JOIN user_data later ON later.item_id = e.id AND later.profile_id = u.profile_id
      WHERE i.id = u.item_id AND i.kind = 'episode'
        AND (COALESCE(later.last_played_at, '-infinity'), later.item_id)
          > (COALESCE(u.last_played_at, '-infinity'), u.item_id)
  );

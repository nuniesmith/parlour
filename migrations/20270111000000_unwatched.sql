-- D163: how many episodes of a series or season a profile has left, for the
-- count on its poster. Null for anything without episodes. An episode whose
-- file is gone doesn't count: nobody can watch it.
CREATE FUNCTION parlour_unwatched(item uuid, profile uuid) RETURNS bigint
LANGUAGE sql STABLE AS $$
    SELECT CASE WHEN count(*) > 0
                THEN count(*) FILTER (WHERE NOT COALESCE(u.played, false)) END
    FROM media_items top
    JOIN media_items e ON e.library_id = top.library_id AND e.kind = 'episode' AND e.available
     AND e.parent_id = ANY (ARRAY(
           SELECT s.id FROM media_items s
           WHERE s.library_id = top.library_id AND s.parent_id = top.id
           UNION ALL SELECT top.id))
    LEFT JOIN user_data u ON u.item_id = e.id AND u.profile_id = $2
    WHERE top.id = $1 AND top.kind IN ('series', 'season')
$$;

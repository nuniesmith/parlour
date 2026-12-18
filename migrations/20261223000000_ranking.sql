CREATE TABLE recommendation_scores (
    profile_id uuid REFERENCES profiles ON DELETE CASCADE,
    item_id uuid REFERENCES media_items ON DELETE CASCADE,
    score double precision NOT NULL,
    quality double precision NOT NULL,
    PRIMARY KEY(profile_id,item_id)
);

-- Repeat access and watch checks at read time, even while a refresh is pending.
CREATE FUNCTION recommendation_titles(viewer uuid) RETURNS SETOF media_items
LANGUAGE sql STABLE AS $$
    SELECT i.* FROM media_items i JOIN library_access a ON a.library_id=i.library_id
    WHERE a.profile_id=viewer AND i.kind IN ('movie','series') AND i.available
      AND parlour_rating_allows(a.max_rating,i.id)
      AND NOT EXISTS (SELECT FROM profile_feedback f WHERE f.profile_id=viewer
          AND f.item_id=i.id AND f.signal IN ('down','not_interested'))
$$;

CREATE FUNCTION recommendation_history(viewer uuid)
RETURNS TABLE(item_id uuid, interest float8, watched_at timestamptz, started boolean)
LANGUAGE sql STABLE AS $$
    WITH watches AS (
        SELECT CASE WHEN i.kind='episode' THEN s.parent_id ELSE i.id END AS title,
            parlour_interest(u.played,u.is_favorite,u.play_count,u.position_ms,u.duration_ms,
                extract(epoch FROM now()-coalesce(u.last_played_at,u.updated_at))::float8/86400) AS value,
            CASE WHEN u.played OR u.position_ms>0 THEN u.last_played_at END AS seen,
            u.played OR u.position_ms>0 AS started
        FROM user_data u JOIN media_items i ON i.id=u.item_id
        JOIN library_access a ON a.library_id=i.library_id AND a.profile_id=viewer
        LEFT JOIN media_items s ON s.id=i.parent_id
        WHERE u.profile_id=viewer AND i.kind IN ('episode','movie','series')
          AND parlour_rating_allows(a.max_rating,i.id)
        UNION ALL
        SELECT item_id,3.0,NULL,false FROM profile_feedback WHERE profile_id=viewer AND signal='up'
    )
    SELECT title,max(value),max(seen),bool_or(started) FROM watches GROUP BY title
$$;

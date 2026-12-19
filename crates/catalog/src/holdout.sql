WITH completed AS (
    SELECT CASE WHEN i.kind='episode' THEN season.parent_id ELSE i.id END AS title,
           coalesce(u.last_played_at,u.updated_at) AS finished
    FROM user_data u JOIN media_items i ON i.id=u.item_id
    LEFT JOIN media_items season ON season.id=i.parent_id
    JOIN library_access a ON a.profile_id=u.profile_id AND a.library_id=i.library_id
    WHERE u.profile_id=$1 AND parlour_rating_allows(a.max_rating,i.id)
      AND (u.played OR (u.duration_ms>0 AND u.position_ms>=0.85*u.duration_ms))
)
SELECT t.id FROM recommendation_titles($1) t JOIN completed c ON c.title=t.id
GROUP BY t.id ORDER BY max(c.finished) DESC,t.id LIMIT 5

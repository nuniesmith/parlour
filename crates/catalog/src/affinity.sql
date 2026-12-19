-- Compute rarity over this profile's accessible titles, never the household catalogue.
WITH visible AS (
    SELECT i.id, i.genres, r.keywords
    FROM media_items i JOIN library_access a ON a.library_id=i.library_id AND a.profile_id=$1
    LEFT JOIN tmdb_recommendations r ON r.item_id=i.id AND r.tmdb_id=i.tmdb_id
    WHERE i.kind IN ('movie','series') AND i.available AND parlour_rating_allows(a.max_rating,i.id)
), signals AS (
    SELECT CASE WHEN i.kind='episode' THEN season.parent_id ELSE i.id END AS title,
           i.kind='episode' AS episode,
           u.played OR coalesce(u.duration_ms>0 AND u.position_ms>=0.85*u.duration_ms,false) AS completed,
           parlour_interest(u.played,u.is_favorite,u.play_count,u.position_ms,u.duration_ms,
               extract(epoch FROM now()-coalesce(u.last_played_at,u.updated_at))::float8/86400) AS interest
    FROM user_data u JOIN media_items i ON i.id=u.item_id
    JOIN library_access a ON a.library_id=i.library_id AND a.profile_id=u.profile_id
    LEFT JOIN media_items season ON season.id=i.parent_id
    WHERE u.profile_id=$1 AND i.kind IN ('movie','series','episode')
      AND parlour_rating_allows(a.max_rating,i.id)
    UNION ALL
    SELECT f.item_id,false,false,
           (CASE WHEN f.signal='up' THEN 3 ELSE -5 END)
           * power(0.5::float8,greatest(0,extract(epoch FROM now()-f.created_at)::float8)/15552000)
    FROM profile_feedback f JOIN visible v ON v.id=f.item_id WHERE f.profile_id=$1
), interests AS (
    SELECT title, coalesce(sum(interest) FILTER (WHERE NOT episode),0)
        + coalesce(max(interest) FILTER (WHERE episode AND interest<>0),0)
        + 0.5 * log(2, 1 + count(*) FILTER (WHERE episode AND completed)) AS weight
    FROM signals WHERE title <> ALL($2::uuid[]) GROUP BY title
), features AS (
    SELECT id, 'genre' AS kind, unnest(genres) AS key, 1.0 AS importance FROM visible
    UNION
    SELECT id, 'keyword', unnest(keywords), 1.0 FROM visible
    UNION
    SELECT v.id, 'person', p.person_id::text,
           max(CASE WHEN p.role='actor' AND p.sort_order>=3 THEN 0.5 ELSE 1 END)
    FROM visible v JOIN item_people p ON p.item_id=v.id
    WHERE p.role IN ('director','creator') OR (p.role='actor' AND p.sort_order<5)
    GROUP BY v.id,p.person_id
), scores AS (
    SELECT kind,key,(coalesce(sum(importance*i.weight),0) + CASE WHEN kind='genre' AND EXISTS(
        SELECT FROM genre_picks g WHERE g.profile_id=$1 AND key=ANY(g.genres)) THEN 3 ELSE 0 END)
        *ln(1+(SELECT count(*) FROM visible)::float8/count(*)) AS score
    FROM features f LEFT JOIN interests i ON i.title=f.id GROUP BY kind,key
)
INSERT INTO profile_affinity(profile_id,feature_kind,feature_key,score)
SELECT $1,kind,key,score/max(abs(score)) OVER (PARTITION BY kind) FROM scores WHERE score<>0

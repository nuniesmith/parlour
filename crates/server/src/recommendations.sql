WITH titles AS (
    SELECT i.id,i.kind,i.title,i.genres,i.tmdb_id,i.vote_average,h.interest,h.watched_at,h.started,
           coalesce(s.score,0) AS score,coalesce(s.quality,i.vote_average/10,0) AS quality
    FROM recommendation_titles($1) i LEFT JOIN recommendation_history($1) h ON h.item_id=i.id
    LEFT JOIN recommendation_scores s ON s.profile_id=$1 AND s.item_id=i.id
), positive AS (
    SELECT *, count(*) OVER () AS total FROM titles WHERE interest>0
), seeds AS (
    SELECT DISTINCT ON (genres[1]) * FROM positive
    WHERE watched_at>=now()-interval '90 days' ORDER BY genres[1],interest DESC,watched_at DESC,id
), sources AS (
    (SELECT id,title,genres FROM seeds WHERE $2::uuid IS NULL ORDER BY interest DESC,watched_at DESC,id LIMIT 3)
    UNION ALL SELECT id,title,genres FROM titles WHERE id=$2
), candidates AS (
    SELECT * FROM titles WHERE started IS NOT TRUE
), related AS (
    SELECT c.id,s.id AS seed_id,s.title AS seed,c.score,
        ARRAY(SELECT unnest(c.genres) INTERSECT SELECT unnest(s.genres) ORDER BY 1) AS genres,
        ARRAY(SELECT DISTINCT p.name FROM item_people a JOIN item_people b USING(person_id)
          JOIN people p ON p.id=a.person_id WHERE a.item_id=s.id AND b.item_id=c.id ORDER BY 1 LIMIT 3) AS people,
        (SELECT max(e.weight/e.rank) FROM tmdb_edges e WHERE e.item_id=s.id
          AND e.target_type=c.kind AND e.target_tmdb=c.tmdb_id) AS edge
    FROM sources s JOIN candidates c ON c.id<>s.id
    -- A film's page has its collection in a row of its own (D187).
    WHERE $2 IS NULL OR NOT EXISTS (SELECT FROM film_collection_items a
        JOIN film_collection_items b USING(collection_id) WHERE a.item_id=s.id AND b.item_id=c.id)
), best AS (
    SELECT title,total FROM positive ORDER BY interest DESC,id LIMIT 1
), rows AS (
    SELECT CASE WHEN $2 IS NULL THEN 'because' ELSE 'similar' END AS rail,seed_id,seed,id,genres,people,
        score+2.5*coalesce(edge,0)+cardinality(genres)+cardinality(people) AS relevance
    FROM related WHERE edge IS NOT NULL OR cardinality(genres)+cardinality(people)>0
    UNION ALL
    SELECT CASE WHEN best.total>=5 THEN 'top' ELSE 'popular' END,NULL,
        CASE WHEN best.total>=5 THEN best.title END,c.id,'{}','{}',
        CASE WHEN best.total>=5 THEN c.score ELSE c.quality END
    FROM candidates c LEFT JOIN best ON true WHERE $2 IS NULL
    UNION ALL
    SELECT 'genres',NULL,array_to_string(ARRAY(SELECT unnest(g.genres) INTERSECT
        SELECT unnest(genres) FROM titles ORDER BY 1),', '),c.id,'{}','{}',c.score
    FROM candidates c JOIN genre_picks g ON g.profile_id=$1 AND c.genres && g.genres
    WHERE $2 IS NULL AND (SELECT count(*) FROM positive)<5
    UNION ALL
    SELECT 'trending',NULL,NULL,c.id,'{}','{}',-min(array_position(t.ids,c.tmdb_id))
    FROM candidates c JOIN tmdb_trending t ON t.kind=c.kind AND c.tmdb_id=ANY(t.ids)
    WHERE $2 IS NULL GROUP BY c.id
), ordered AS (
    SELECT *,row_number() OVER (PARTITION BY rail,seed_id ORDER BY relevance DESC,id) AS pos FROM rows
)
SELECT o.rail,o.seed_id,o.seed,o.genres AS shared_genres,o.people AS shared_people,i.*,
    EXISTS(SELECT FROM images im WHERE im.item_id=i.id AND im.kind='poster' AND im.path<>'' AND im.path NOT LIKE 'pending:%') AS has_poster
FROM ordered o JOIN media_items i ON i.id=o.id
WHERE pos<=CASE WHEN rail='top' THEN 20 ELSE 12 END
ORDER BY rail DESC,seed_id,pos

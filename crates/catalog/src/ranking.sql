WITH titles AS (
    SELECT i.id,i.kind,i.tmdb_id,i.genres,i.vote_average,r.keywords,
           greatest(r.vote_count,0)::float8 AS votes,avg(i.vote_average) OVER () AS prior
    FROM recommendation_titles($1) i
    LEFT JOIN tmdb_recommendations r ON r.item_id=i.id AND r.tmdb_id=i.tmdb_id
), seeds AS (
    SELECT h.* FROM recommendation_history($1) h JOIN titles t ON t.id=h.item_id
    WHERE interest>0 AND item_id <> ALL($2::uuid[]) ORDER BY interest DESC,item_id LIMIT 20
), edges AS (
    SELECT e.target_type,e.target_tmdb,least(1,sum(s.interest/3*e.weight/e.rank)) AS weight
    FROM seeds s JOIN tmdb_edges e ON e.item_id=s.item_id GROUP BY 1,2
), features AS (
    SELECT id,'genre' AS kind,unnest(genres) AS key FROM titles
    UNION
    SELECT id,'keyword',unnest(keywords) FROM titles
    UNION
    SELECT t.id,'person',p.person_id::text FROM titles t JOIN item_people p ON p.item_id=t.id
), ranked AS (
    SELECT id,kind,coalesce(a.score,0) AS value,
           row_number() OVER (PARTITION BY id,kind ORDER BY abs(a.score) DESC NULLS LAST,key) AS n
    FROM features f LEFT JOIN profile_affinity a ON a.profile_id=$1 AND a.feature_kind=f.kind AND a.feature_key=f.key
), terms AS (
    SELECT id,avg(value) FILTER (WHERE kind='genre') AS genre,
        sum(value) FILTER (WHERE kind='person' AND n<=3) AS people,
        sum(value) FILTER (WHERE kind='keyword' AND n<=5) AS keywords
    FROM ranked GROUP BY id
), candidates AS (
    SELECT t.id,(coalesce(t.vote_average,0)*t.votes+200*coalesce(t.prior,0))/(t.votes+200)/10 AS quality,
           3*coalesce(f.genre,0)+2*greatest(-1,least(1,coalesce(f.people,0)))
           +greatest(-1,least(1,coalesce(f.keywords,0)))+2.5*coalesce(e.weight,0) AS relevance
    FROM titles t LEFT JOIN terms f ON f.id=t.id
    LEFT JOIN edges e ON e.target_type=t.kind AND e.target_tmdb=t.tmdb_id
)
INSERT INTO recommendation_scores(profile_id,item_id,score,quality)
SELECT $1,id,relevance+0.5*quality,quality FROM candidates

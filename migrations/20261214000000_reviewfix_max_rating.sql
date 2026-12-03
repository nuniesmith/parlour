-- Review/fix loop (2026-12-02): `library_access.max_rating` is enforced.
-- The column has been stored since the first schema and enforced
-- nowhere (DECISIONS.md D41 and TODO.md called it a known gap). The
-- timestamp is only an ordering key (it sorts after LTV10's
-- 20261213000000).
--
-- The rule (a reading for the owner's veto; TODO.md, "Review/fix
-- loop"):
--   * It applies to **video** only: movies, series and their seasons
--     and episodes. A season or an episode takes its series' rating
--     (TV ratings are given per show), a movie its own. Audiobooks,
--     podcasts (D41's explicit flag governs those), Live TV and radio
--     carry no rating and are untouched.
--   * Ratings are placed on one ladder of US film and TV
--     certifications (what TMDB gives first, and NFOs' `mpaa`):
--       0 G, TV-Y, TV-G          3 PG-13, TV-14
--       1 TV-Y7, TV-Y7-FV        4 R, TV-MA
--       2 PG, TV-PG              5 NC-17
--     An item is allowed when its level is at most the cap's.
--   * Under a cap, an item with no rating, or one off the ladder (NR,
--     Unrated, another country's), is **hidden**: a capped profile is
--     a child's, and failing closed is the safe side. A cap off the
--     ladder (none can be set through the API any more; an old row or
--     an import could hold one) counts as the lowest rung.
--   * A NULL cap is no cap.
-- Every query that checks a video item's grant calls
-- `parlour_rating_allows(a.max_rating, <item id>)`, so the rule lives
-- in this one place; a hidden item answers as one without a grant does
-- (404, absent from lists).

CREATE FUNCTION parlour_rating_level(rating text) RETURNS integer
    LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT CASE upper(btrim(rating))
        WHEN 'G' THEN 0 WHEN 'TV-Y' THEN 0 WHEN 'TV-G' THEN 0
        WHEN 'TV-Y7' THEN 1 WHEN 'TV-Y7-FV' THEN 1
        WHEN 'PG' THEN 2 WHEN 'TV-PG' THEN 2
        WHEN 'PG-13' THEN 3 WHEN 'TV-14' THEN 3
        WHEN 'R' THEN 4 WHEN 'TV-MA' THEN 4
        WHEN 'NC-17' THEN 5
        ELSE NULL
    END
$$;

CREATE FUNCTION parlour_rating_allows(cap text, item uuid) RETURNS boolean
    LANGUAGE sql STABLE PARALLEL SAFE AS $$
    SELECT cap IS NULL OR NOT EXISTS (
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

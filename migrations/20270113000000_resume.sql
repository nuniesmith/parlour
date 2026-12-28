-- D183: where a film or an episode goes on. One seen before goes on where its
-- last viewing stopped, and starts again when that was in its last tenth.
CREATE FUNCTION parlour_resume(played boolean, place bigint, duration bigint) RETURNS bigint
LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE WHEN played AND place >= duration * 0.9 THEN 0 ELSE place END
$$;

-- Marking a title watched kept its place, and nothing used it. Such a place
-- is older than the mark, and no second viewing stopped there.
UPDATE user_data SET position_ms = 0
WHERE played AND position_ms > 0 AND position_at > COALESCE(last_played_at, '-infinity');

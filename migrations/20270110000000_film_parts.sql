-- D159: a film or episode can be split over several files.
-- `part_index` counts from 1; NULL for a whole film. Parts of one version
-- share `version_key`, their path without the part's number.
ALTER TABLE media_files
    ADD COLUMN part_index integer CHECK (part_index > 0),
    ADD COLUMN version_key text,
    ADD CONSTRAINT media_files_part_check CHECK ((part_index IS NULL) = (version_key IS NULL));

-- As before, with a whole film ahead of one in parts, and parts in order.
CREATE OR REPLACE FUNCTION parlour_main_file(item uuid) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT f.id FROM media_files f
    WHERE f.item_id = item AND f.available
    ORDER BY f.edition IS NOT NULL, f.part_index NULLS FIRST, f.relative_path, f.path
    LIMIT 1
$$;

-- The parts of the version a file belongs to, in order: where each starts
-- in the whole film, and how long the film is. Both are NULL when a part's
-- length is unknown. No rows for a whole film. A part that is missing now
-- still counts, so a saved place doesn't move while a disk is away.
CREATE FUNCTION parlour_parts(file uuid)
RETURNS TABLE (id uuid, part_index integer, available boolean, duration_ms bigint,
               start_ms bigint, total_ms bigint)
LANGUAGE sql STABLE AS $$
    SELECT p.id, p.part_index, p.available, p.duration_ms,
           CASE WHEN bool_and(COALESCE(p.duration_ms, 0) > 0) OVER ()
                THEN (sum(p.duration_ms) OVER (ORDER BY p.part_index)
                      - p.duration_ms)::bigint END,
           CASE WHEN bool_and(COALESCE(p.duration_ms, 0) > 0) OVER ()
                THEN (sum(p.duration_ms) OVER ())::bigint END
    FROM (SELECT DISTINCT ON (o.part_index)
                 o.id, o.part_index, o.available, o.duration_ms
          FROM media_files f
          JOIN media_files o ON o.item_id = f.item_id AND o.version_key = f.version_key
          WHERE f.id = file
          ORDER BY o.part_index, o.available DESC, o.path) p
    ORDER BY p.part_index
$$;

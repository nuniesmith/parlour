-- Ranked arrays preserve provider order and distinguish an empty page from a cache miss.
CREATE TABLE tmdb_recommendations (
    item_id uuid PRIMARY KEY REFERENCES media_items ON DELETE CASCADE,
    tmdb_id bigint NOT NULL,
    keywords text[] NOT NULL,
    vote_count bigint,
    recommended bigint[] NOT NULL,
    similar_ids bigint[] NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now()
);
-- A rematch invalidates the old source immediately, even before the next successful fetch.
CREATE VIEW tmdb_edges AS
SELECT r.item_id, i.kind AS target_type, edge.kind, target.id AS target_tmdb,
       target.rank, edge.weight, r.fetched_at
FROM tmdb_recommendations r JOIN media_items i ON i.id=r.item_id AND i.tmdb_id=r.tmdb_id
CROSS JOIN LATERAL (VALUES ('recommendation',r.recommended,1.0),('similar',r.similar_ids,0.6))
    edge(kind,ids,weight)
CROSS JOIN LATERAL unnest(edge.ids) WITH ORDINALITY target(id,rank);

CREATE TABLE tmdb_trending (
    kind text NOT NULL CHECK (kind IN ('movie','series')),
    weekly boolean NOT NULL,
    ids bigint[] NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (kind, weekly)
);

CREATE TABLE profile_affinity (
    profile_id uuid REFERENCES profiles ON DELETE CASCADE,
    feature_kind text NOT NULL,
    feature_key text NOT NULL,
    score double precision NOT NULL,
    computed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (profile_id, feature_kind, feature_key)
);
CREATE TABLE affinity_pending (
    profile_id uuid PRIMARY KEY REFERENCES profiles ON DELETE CASCADE
);
INSERT INTO affinity_pending SELECT id FROM profiles;

-- Coalesce reports, including imports and manual edits. Never score inside a playback request.
CREATE FUNCTION parlour_queue_affinity() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO affinity_pending SELECT id FROM profiles WHERE id = COALESCE(NEW.profile_id, OLD.profile_id)
    ON CONFLICT (profile_id) DO NOTHING;
    RETURN NULL;
END $$;
CREATE TRIGGER affinity_watch AFTER INSERT OR UPDATE OR DELETE ON user_data
    FOR EACH ROW EXECUTE FUNCTION parlour_queue_affinity();
CREATE TRIGGER affinity_access AFTER INSERT OR UPDATE OR DELETE ON library_access
    FOR EACH ROW EXECUTE FUNCTION parlour_queue_affinity();

CREATE TABLE profile_feedback (
    profile_id uuid REFERENCES profiles ON DELETE CASCADE,
    item_id uuid REFERENCES media_items ON DELETE CASCADE,
    signal text NOT NULL CHECK (signal IN ('up','down','not_interested')),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (profile_id,item_id)
);
CREATE TRIGGER affinity_feedback AFTER INSERT OR UPDATE OR DELETE ON profile_feedback
    FOR EACH ROW EXECUTE FUNCTION parlour_queue_affinity();

CREATE FUNCTION parlour_interest(played boolean, favourite boolean, plays integer,
    pos bigint, duration bigint, age_days double precision) RETURNS double precision
LANGUAGE sql IMMUTABLE AS $$
    SELECT (CASE WHEN played OR (duration > 0 AND pos >= duration * 0.85) THEN 3
                 WHEN duration > 0 AND pos >= duration * 0.20 THEN 1
                 WHEN duration > 0 AND pos >= 300000 AND age_days >= 14 THEN -2 ELSE 0 END
          + CASE WHEN favourite THEN 3 ELSE 0 END + CASE WHEN plays >= 2 THEN 2 ELSE 0 END)
          * power(0.5::float8, greatest(0, age_days) / 180)
$$;

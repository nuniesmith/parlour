CREATE TABLE genre_picks (
    profile_id uuid PRIMARY KEY REFERENCES profiles ON DELETE CASCADE,
    genres text[] NOT NULL
);
CREATE TRIGGER affinity_picks AFTER INSERT OR UPDATE OR DELETE ON genre_picks
    FOR EACH ROW EXECUTE FUNCTION parlour_queue_affinity();

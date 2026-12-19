CREATE TABLE rec_impressions (
    id uuid PRIMARY KEY,
    profile_id uuid NOT NULL REFERENCES profiles ON DELETE CASCADE,
    item_id uuid NOT NULL REFERENCES media_items ON DELETE CASCADE,
    rail text NOT NULL,
    served_at timestamptz NOT NULL DEFAULT now(),
    opened_at timestamptz,
    played boolean NOT NULL DEFAULT false
);
CREATE INDEX rec_expiry ON rec_impressions(served_at);
CREATE INDEX rec_opened ON rec_impressions(profile_id,item_id,opened_at DESC) WHERE opened_at IS NOT NULL;

CREATE FUNCTION rec_play() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.last_played_at IS NULL OR (TG_OP='UPDATE' AND NEW.last_played_at IS NOT DISTINCT FROM OLD.last_played_at) THEN
        RETURN NEW;
    END IF;
    UPDATE rec_impressions SET played=true WHERE id=(
        SELECT r.id FROM rec_impressions r JOIN media_items i ON i.id=NEW.item_id
        LEFT JOIN media_items season ON season.id=i.parent_id
        WHERE r.profile_id=NEW.profile_id AND r.item_id IN (i.id,season.parent_id)
          AND r.opened_at BETWEEN NEW.last_played_at-interval '1 hour' AND NEW.last_played_at
        ORDER BY r.opened_at DESC LIMIT 1
    ) AND NOT played;
    RETURN NEW;
END $$;
CREATE TRIGGER rec_play AFTER INSERT OR UPDATE OF last_played_at ON user_data
FOR EACH ROW EXECUTE FUNCTION rec_play();

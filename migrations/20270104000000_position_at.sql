-- When a film's or an episode's position was last set, by watching or by
-- marking (D142). updated_at also moves with a favourite, so it can't say
-- whether a position reached offline is newer. NULL: never had one.
ALTER TABLE user_data ADD COLUMN position_at timestamptz;
UPDATE user_data SET position_at = updated_at WHERE position_ms > 0 OR played;

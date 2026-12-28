-- D185: what each profile is in the middle of. Of a show that is the episode
-- watched last, and nothing once that one is finished: Next up has the show then.
CREATE VIEW continue_watching AS
SELECT u.profile_id, u.item_id, u.position_ms, u.duration_ms, u.last_played_at, u.updated_at
FROM user_data u
WHERE parlour_resume(u.played, u.position_ms, u.duration_ms) > 0
  AND NOT EXISTS (
      SELECT FROM media_items i
      JOIN media_items season ON season.id = i.parent_id
      JOIN media_items sibling ON sibling.parent_id = season.parent_id
      JOIN media_items e ON e.parent_id = sibling.id
      JOIN user_data later ON later.item_id = e.id AND later.profile_id = u.profile_id
      WHERE i.id = u.item_id AND i.kind = 'episode'
        AND (COALESCE(later.last_played_at, '-infinity'), later.item_id)
          > (COALESCE(u.last_played_at, '-infinity'), u.item_id)
  );

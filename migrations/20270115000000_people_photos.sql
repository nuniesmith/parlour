-- D186: where TMDB has a picture of someone in a cast. Titles that were matched
-- before are asked about again within the hour, which fills it in.
ALTER TABLE people ADD COLUMN photo_url text;
UPDATE tmdb_recommendations SET fetched_at = '-infinity';

-- The last episode in a file that holds several (D134): the item for
-- `S01E01-E02` is episode 1 with an end of 2. NULL for one episode.
ALTER TABLE media_items
    ADD COLUMN episode_number_end integer CHECK (episode_number_end > episode_number);

-- The date in the name of a file that gives one instead of a number
-- (`Show - 2024-03-05.mkv`, D157). NULL for every other item.
ALTER TABLE media_items ADD COLUMN aired_on date;

-- How loud each song is (D152; docs/MUSIC.md), so that players can play
-- them at one level.
--
-- `loudness` is the file's integrated loudness in LUFS (EBU R 128), and
-- -70 for silence. It is null until the file was measured, and again
-- when the file changes. `loudness_tried_at` is the last attempt, so a
-- file that can't be read isn't tried every minute.

ALTER TABLE media_files
    ADD COLUMN loudness real,
    ADD COLUMN loudness_tried_at timestamptz;

-- V4 (D189): a playlist of films and episodes takes them from every library
-- the profile has, so it belongs to none: its library_id is NULL, and each
-- library of films or shows lists it. One of books, podcast episodes or songs
-- stays in its library, as before.
ALTER TABLE playlists ALTER COLUMN library_id DROP NOT NULL;

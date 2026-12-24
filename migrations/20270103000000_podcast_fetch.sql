-- Whether an account's listeners may have the server download a podcast
-- episode, to keep it on their phones (D140). Admins change it under
-- Server -> Users.
ALTER TABLE users
    ADD COLUMN podcast_downloads boolean NOT NULL DEFAULT true;

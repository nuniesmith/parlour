ALTER TABLE media_requests
    ALTER COLUMN tmdb_id DROP NOT NULL,
    ADD COLUMN book_kind text CHECK (book_kind IN ('ebooks','audiobooks')),
    ADD COLUMN book_hash text,
    ADD COLUMN book_path uuid REFERENCES library_paths ON DELETE SET NULL,
    ADD CONSTRAINT request_source CHECK ((tmdb_id IS NULL) = (book_kind IS NOT NULL)
        AND (book_kind IS NULL OR season=0));
CREATE UNIQUE INDEX active_book ON media_requests(user_id,book_kind,lower(title))
    WHERE book_kind IS NOT NULL AND status NOT IN ('declined','available');

CREATE OR REPLACE FUNCTION request_available() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.unread := true;
    INSERT INTO jobs(kind,library_id,payload)
    SELECT 'scan_library',l.id,'{"trigger":"request"}'::jsonb
    FROM libraries l JOIN library_access a ON l.id=a.library_id
    WHERE a.profile_id=NEW.profile_id AND a.max_rating IS NULL
      AND l.kind=coalesce(NEW.book_kind, CASE WHEN NEW.season=0 THEN 'movies' ELSE 'shows' END)
      AND l.kind <> 'ebooks'
      AND (NEW.book_kind IS NULL OR EXISTS (SELECT FROM library_paths p WHERE p.id=NEW.book_path AND p.library_id=l.id))
      AND NOT EXISTS (SELECT FROM jobs j WHERE j.library_id=l.id
                      AND j.kind='scan_library' AND j.status='queued');
    RETURN NEW;
END $$;

ALTER TABLE media_requests ADD COLUMN unread boolean NOT NULL DEFAULT false;
CREATE FUNCTION request_available() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.unread := true;
    INSERT INTO jobs(kind,library_id,payload)
    SELECT 'scan_library',l.id,'{"trigger":"request"}'::jsonb
    FROM libraries l JOIN library_access a ON l.id=a.library_id
    WHERE a.profile_id=NEW.profile_id AND a.max_rating IS NULL
      AND l.kind=CASE WHEN NEW.season=0 THEN 'movies' ELSE 'shows' END
      AND NOT EXISTS (SELECT FROM jobs j WHERE j.library_id=l.id
                      AND j.kind='scan_library' AND j.status='queued');
    RETURN NEW;
END $$;
CREATE TRIGGER notify_request BEFORE UPDATE OF status ON media_requests
FOR EACH ROW WHEN (NEW.status='available' AND OLD.status<>'available')
EXECUTE FUNCTION request_available();

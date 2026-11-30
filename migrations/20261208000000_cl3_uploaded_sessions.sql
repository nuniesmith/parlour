-- CL3 (Phase 12; D29/D33/D35/D41): listening sessions a native app
-- recorded while offline and uploads later,
-- `POST /api/v1/listening/sessions`. Spec: docs/AUDIOBOOKS-PODCASTS.md
-- "Listening sessions (CL3)". The timestamp is only an ordering key (it
-- sorts after CL2's 20261207000000); written 2026-11-29.
--
-- An uploaded session is an ordinary listening_sessions row: the same
-- history, stats, Activity line and sync feed as a session the player
-- reported live (AB8, POD5). Its id is the one the app made, so a
-- retried upload finds it again. Its started_at / last_seen_at /
-- ended_at are the app's own clock (D33: the client's time stored);
-- updated_at stays the server's time, so the CL2 feed carries it at
-- upload time however old it is.
--
-- listening_sessions.uploaded_at — the server's time the session was
--   uploaded (last uploaded, after a re-upload); NULL for a session the
--   player reported live. An uploaded session is always closed.
--
-- listening_sessions stays Proposed in coverage.rs (D36), uploaded_at
-- with it: format v1 is unchanged.

ALTER TABLE listening_sessions ADD COLUMN uploaded_at timestamptz;
ALTER TABLE listening_sessions
    ADD CONSTRAINT listening_sessions_uploaded_closed_check
    CHECK (uploaded_at IS NULL OR ended_at IS NOT NULL);

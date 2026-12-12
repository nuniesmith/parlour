-- T24 / D65: what each video playback measured, as its player posted it
-- with the stopped report: one row per playback session, keyed by the
-- id the start report returned (`session_id`). A second stopped report
-- for the same session (players send one when the video ends and
-- another when the page closes) updates the row.
--
-- The device is the credential the report came in on: a web sign-in
-- (`sessions`) or an app's device token. Its latest `bandwidth_kbps` on
-- the same kind of network (`network`, the server's call from the
-- address, T19) is where its next playback's bandwidth estimate starts
-- (S-7). Rows older than 90 days go with the nightly Activity clean-up.
-- Not carried in the export bundle (IMPORT-EXPORT.md §8): it measures
-- this server's network and players.
CREATE TABLE playback_qoe (
    session_id       uuid PRIMARY KEY,
    profile_id       uuid NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    item_id          uuid NOT NULL REFERENCES media_items (id) ON DELETE CASCADE,
    file_id          uuid REFERENCES media_files (id) ON DELETE SET NULL,
    web_session_id   uuid REFERENCES sessions (id) ON DELETE SET NULL,
    device_token_id  uuid REFERENCES device_tokens (id) ON DELETE SET NULL,
    client_name      text,
    device_name      text,
    network          text NOT NULL CHECK (network IN ('lan', 'tailnet', 'public')),
    -- From the plan playback-info handed the session (UI3): `file` or
    -- `hls`, and the engine's action. Null when the player never asked.
    delivery         text,
    action           text,
    started_at       timestamptz NOT NULL,
    ended_at         timestamptz NOT NULL DEFAULT now(),
    played_ms        bigint NOT NULL DEFAULT 0 CHECK (played_ms >= 0),
    -- Null when it never started playing.
    startup_ms       integer CHECK (startup_ms >= 0),
    rebuffer_count   integer NOT NULL DEFAULT 0 CHECK (rebuffer_count >= 0),
    rebuffer_ms      bigint NOT NULL DEFAULT 0 CHECK (rebuffer_ms >= 0),
    switch_count     integer NOT NULL DEFAULT 0 CHECK (switch_count >= 0),
    -- Null when the browser can't count frames.
    dropped_frames   bigint CHECK (dropped_frames >= 0),
    total_frames     bigint CHECK (total_frames >= 0),
    -- Null when nothing was measured: direct play has no segments.
    avg_bitrate_kbps integer CHECK (avg_bitrate_kbps >= 0),
    bandwidth_kbps   integer CHECK (bandwidth_kbps > 0),
    recoveries       integer NOT NULL DEFAULT 0 CHECK (recoveries >= 0),
    -- Why playback stopped, when it ended on an error.
    error            text
);

CREATE INDEX playback_qoe_ended ON playback_qoe (ended_at DESC);
CREATE INDEX playback_qoe_web_seed ON playback_qoe (web_session_id, network, ended_at DESC)
    WHERE bandwidth_kbps IS NOT NULL;
CREATE INDEX playback_qoe_device_seed ON playback_qoe (device_token_id, network, ended_at DESC)
    WHERE bandwidth_kbps IS NOT NULL;

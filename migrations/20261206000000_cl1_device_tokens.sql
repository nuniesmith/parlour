-- CL1 (Phase 12): device tokens for Parlour's native apps. Spec:
-- docs/AUDIOBOOKS-PODCASTS.md "Device tokens (CL1)". The timestamp is
-- only an ordering key (it sorts after POD8's 20261205000000); written
-- 2026-11-29.
--
-- A native app signs in once and then sends `Authorization: Bearer
-- <token>`. The token is a random value shown to its creator exactly
-- once; like a session (D7), only its SHA-256 hash is stored, so a
-- database leak leaks no live token.
--
-- A token belongs to one user and is pinned to one of that user's
-- profiles: everything it reaches (grants, D41's explicit flag,
-- progress, playlists, bookmarks, listening sessions) is that
-- profile's. It has no expiry; it lasts until it is revoked — by its
-- owner (Settings → Devices, or the app signing out), by a password
-- change, or by deleting its profile or user (the cascades below). A
-- disabled user's tokens are refused while the user stays disabled.
--
-- Left out of export format v1 unconditionally (coverage.rs): a
-- token's hash is a credential, and never travels in a bundle.

CREATE TABLE device_tokens (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    profile_id   uuid NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    label        text NOT NULL CHECK (length(btrim(label)) BETWEEN 1 AND 64),
    token_hash   text NOT NULL UNIQUE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz
);
CREATE INDEX device_tokens_user_idx ON device_tokens (user_id);
CREATE INDEX device_tokens_profile_idx ON device_tokens (profile_id);

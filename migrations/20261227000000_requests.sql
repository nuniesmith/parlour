CREATE TABLE request_limits (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    auto_approve boolean NOT NULL DEFAULT false,
    movies int NOT NULL DEFAULT 5 CHECK(movies>=0),
    seasons int NOT NULL DEFAULT 10 CHECK(seasons>=0),
    days int NOT NULL DEFAULT 30 CHECK(days BETWEEN 1 AND 365)
);
CREATE TABLE media_requests (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    profile_id uuid NOT NULL REFERENCES profiles ON DELETE CASCADE,
    title text NOT NULL,
    tmdb_id bigint NOT NULL,
    tvdb_id bigint,
    season int NOT NULL CHECK(season>=0 AND (season=0)=(tvdb_id IS NULL)),
    status text NOT NULL CHECK(status IN ('pending','approved','declined','processing','available','failed','no-releases')),
    created_at timestamptz NOT NULL DEFAULT now(),
    next_check timestamptz NOT NULL DEFAULT now(),
    reason text,
    queue_id bigint
);
CREATE UNIQUE INDEX one_active_request ON media_requests(user_id,tmdb_id,season)
    WHERE status NOT IN ('declined','available');
CREATE INDEX request_due ON media_requests(next_check) WHERE status IN ('approved','processing','no-releases');

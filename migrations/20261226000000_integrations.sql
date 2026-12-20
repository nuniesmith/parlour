CREATE TABLE integrations (
    service text PRIMARY KEY CHECK (service IN ('sonarr','radarr','prowlarr','qbittorrent')),
    endpoint text NOT NULL,
    credential bytea NOT NULL,
    root_path text,
    quality_id bigint
);

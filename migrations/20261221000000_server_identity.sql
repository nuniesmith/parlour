CREATE TABLE server_identity (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    server_id uuid NOT NULL DEFAULT gen_random_uuid()
);
INSERT INTO server_identity DEFAULT VALUES;

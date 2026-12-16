-- T6 / D82: the uplink budget replaces the per-profile remote cap.
--
-- The cap (D8) has had no effect since D46 (2026-12-12); its column
-- goes. Bundles of format 1 to 3 still carry it, and import ignores it.
ALTER TABLE profiles DROP COLUMN remote_bitrate_cap_kbps;

-- uplink_settings: one row at most, saved on Server → Streaming. No
-- row, or a null total, means no budget: remote sessions get every
-- rung. `tailnet_home` counts tailnet sessions as at home, so they
-- don't share the budget. Not carried in the export bundle: it
-- belongs to this server's connection.
CREATE TABLE uplink_settings (
    id           boolean PRIMARY KEY DEFAULT true CHECK (id),
    total_kbps   integer CHECK (total_kbps IS NULL OR total_kbps BETWEEN 500 AND 10000000),
    tailnet_home boolean NOT NULL DEFAULT false,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    updated_by   uuid REFERENCES users (id) ON DELETE SET NULL
);

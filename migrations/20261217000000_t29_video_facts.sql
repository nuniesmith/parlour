-- T29: what the probe now reads about a video stream, so playback can
-- plan for it (STREAMING.md §5 item 13). All of them are null for an
-- audio stream, and for a video stream the probe couldn't read them on.
--
-- `bit_depth`: bits per sample, from ffprobe's raw sample depth when it
-- gives one, otherwise from the pixel format (HEVC gives none).
-- `dv_profile` / `dv_compat`: the Dolby Vision configuration record's
-- profile and base-layer compatibility id (0 none, 1 HDR10, 2 SDR,
-- 4 HLG, 6 Ultra HD Blu-ray HDR10). Null when the stream isn't Dolby
-- Vision. The ranges are the record's own field widths.
-- `frame_rate`: frames per second, from the average rate, to 3 places.
-- `rotation`: the degrees a player turns the picture counter-clockwise
-- to show it upright, as the display matrix gives it, in (-180, 180];
-- 0 when the file says nothing.
ALTER TABLE media_streams
    ADD COLUMN bit_depth  integer CHECK (bit_depth BETWEEN 1 AND 32),
    ADD COLUMN dv_profile integer CHECK (dv_profile BETWEEN 0 AND 127),
    ADD COLUMN dv_compat  integer CHECK (dv_compat BETWEEN 0 AND 15),
    ADD COLUMN frame_rate double precision CHECK (frame_rate > 0 AND frame_rate <= 1000),
    ADD COLUMN rotation   integer CHECK (rotation > -180 AND rotation <= 180);

-- Which probe read the file (`parlour_catalog::PROBE_VERSION`). The scan
-- probes an unchanged video file again when an older probe read it, so
-- a probe that learns to read more fills it in on the next scan. Every
-- row from before T29 is version 0. The audiobook scanner doesn't use
-- it: it rebuilds a book's rows whenever one of its files changes.
ALTER TABLE media_files
    ADD COLUMN probe_version integer NOT NULL DEFAULT 0 CHECK (probe_version >= 0);

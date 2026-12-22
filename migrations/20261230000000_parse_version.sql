-- Which parser read the file's name (`parlour_catalog::PARSE_VERSION`,
-- review M7, D117). A scan reads an unchanged video file's name again
-- when an older parser read it, so a parser that learns a new shape
-- reaches the files already in the catalog. Every row from before this
-- is version 0. The audiobook scanner doesn't use it.
ALTER TABLE media_files
    ADD COLUMN parse_version integer NOT NULL DEFAULT 0 CHECK (parse_version >= 0);

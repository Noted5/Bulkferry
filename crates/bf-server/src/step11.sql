-- The files were encrypted before they came here, and only the link has the key. Then `path` is just a number.
ALTER TABLE shares ADD COLUMN encrypted INTEGER NOT NULL DEFAULT 0;
-- Names, title and message of such a link, encrypted too. Apart, because lists do not need it and it can be long.
CREATE TABLE sealed (
    share_id TEXT PRIMARY KEY REFERENCES shares (id) ON DELETE CASCADE,
    data TEXT NOT NULL
) STRICT;

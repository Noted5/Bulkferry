-- Links where others send files to the owner
CREATE TABLE requests (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    owner TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    message TEXT NOT NULL,
    password TEXT,
    -- For one upload. NULL: the limits of the owner and the server
    max_size INTEGER,
    -- NULL: any number
    max_uploads INTEGER,
    -- How long received files stay. NULL: no end
    keep INTEGER,
    created INTEGER NOT NULL,
    expires INTEGER,
    closed INTEGER
) STRICT;
CREATE INDEX requests_owner ON requests (owner);

ALTER TABLE shares ADD COLUMN request_id TEXT REFERENCES requests (id) ON DELETE SET NULL;
-- Whether chats may show the title and a picture
ALTER TABLE shares ADD COLUMN card INTEGER NOT NULL DEFAULT 1;
-- A withdrawn link can come back until then. NULL: the files go at once
ALTER TABLE shares ADD COLUMN purge INTEGER;

-- There is a small preview picture next to the file.
ALTER TABLE files ADD COLUMN thumb INTEGER NOT NULL DEFAULT 0;
-- Since when this is an old version, or was removed from the link
ALTER TABLE files ADD COLUMN replaced INTEGER;
-- The file this one is a copy of. Both share their place on the disk.
ALTER TABLE files ADD COLUMN origin TEXT;

-- For the statistics. A day is the number of days since 1970, in UTC.
CREATE TABLE days (
    day INTEGER PRIMARY KEY,
    uploads INTEGER NOT NULL DEFAULT 0,
    received INTEGER NOT NULL DEFAULT 0,
    downloads INTEGER NOT NULL DEFAULT 0,
    stored INTEGER NOT NULL DEFAULT 0
) STRICT;

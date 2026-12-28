-- When visitors see what is in a link. NULL: at once
ALTER TABLE shares ADD COLUMN opens INTEGER;
-- Who may open it: anybody, everybody with an account here, or only some of them
ALTER TABLE shares ADD COLUMN audience TEXT NOT NULL DEFAULT 'anyone' CHECK (audience IN ('anyone', 'users', 'some'));
CREATE TABLE guests (
    share_id TEXT NOT NULL REFERENCES shares (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (share_id, user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX guests_user ON guests (user_id);

-- A look of its own. NULL: as everywhere on this server
ALTER TABLE shares ADD COLUMN accent TEXT;
ALTER TABLE shares ADD COLUMN accent_color TEXT;
-- When the picture behind the page was changed. It lies in the folder of the database.
ALTER TABLE shares ADD COLUMN background INTEGER;

-- One page with several links
CREATE TABLE collections (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    owner TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    message TEXT NOT NULL,
    created INTEGER NOT NULL
) STRICT;
CREATE INDEX collections_owner ON collections (owner);
CREATE TABLE collected (
    collection_id TEXT NOT NULL REFERENCES collections (id) ON DELETE CASCADE,
    share_id TEXT NOT NULL REFERENCES shares (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY (collection_id, share_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX collected_share ON collected (share_id);

-- People see where they are signed in, and end a session by this number. The browser is filled in with its next visit.
ALTER TABLE sessions ADD COLUMN id TEXT;
UPDATE sessions SET id = lower(hex(randomblob(8)));
ALTER TABLE sessions ADD COLUMN browser TEXT;

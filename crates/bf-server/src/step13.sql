-- Rooms where several people add and load files together
CREATE TABLE rooms (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    owner TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    message TEXT NOT NULL,
    password TEXT,
    -- Who may add files: everybody with the link, or only people with an account here
    adders TEXT NOT NULL CHECK (adders IN ('anyone', 'users')),
    -- For everything in it. NULL: the limits of the owner and the server
    max_size INTEGER,
    created INTEGER NOT NULL,
    expires INTEGER,
    closed INTEGER,
    -- As for links: its owner hears about the end one day before.
    far INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX rooms_owner ON rooms (owner);

-- What somebody adds at once is a share of its own. It opens only through its room, so it must never forget that it
-- belongs to one. That is why this is no reference: it stays when the room is gone, and then nobody can open it.
ALTER TABLE shares ADD COLUMN room_id TEXT;
-- Who added it: an account, or a browser without one
ALTER TABLE shares ADD COLUMN member_id TEXT REFERENCES users (id) ON DELETE SET NULL;
ALTER TABLE shares ADD COLUMN member BLOB;
CREATE INDEX shares_room ON shares (room_id) WHERE room_id IS NOT NULL;

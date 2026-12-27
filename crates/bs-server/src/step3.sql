-- Computers with BulkShare that belong to an account
CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    hash BLOB NOT NULL UNIQUE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    os TEXT NOT NULL,
    created INTEGER NOT NULL,
    used INTEGER NOT NULL
) STRICT;
CREATE INDEX devices_user ON devices (user_id);

-- Files for one computer instead of a link. `offer` stays when the computer is removed, so they never become a link.
ALTER TABLE shares ADD COLUMN device_id TEXT REFERENCES devices (id) ON DELETE SET NULL;
ALTER TABLE shares ADD COLUMN offer TEXT
    CHECK (offer IN ('waiting', 'accepted', 'declined', 'expired', 'taken', 'failed'));
-- The sender was in the home network.
ALTER TABLE shares ADD COLUMN near INTEGER NOT NULL DEFAULT 0;
CREATE INDEX shares_device ON shares (device_id);

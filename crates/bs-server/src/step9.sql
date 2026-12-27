-- Files that come through this link go to a computer by themselves.
ALTER TABLE requests ADD COLUMN device_id TEXT REFERENCES devices (id) ON DELETE SET NULL;
ALTER TABLE shares ADD COLUMN deliver TEXT REFERENCES devices (id) ON DELETE SET NULL;
-- When that computer had them, or did not want them
ALTER TABLE shares ADD COLUMN fetched INTEGER;
CREATE INDEX shares_deliver ON shares (deliver) WHERE deliver IS NOT NULL;

-- Downloads that the owner hears about in the app. One for each link in a while, not one for each file.
CREATE TABLE pickups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    share_id TEXT NOT NULL REFERENCES shares (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    time INTEGER NOT NULL
) STRICT;
CREATE INDEX pickups_user ON pickups (user_id, id);
CREATE INDEX pickups_share ON pickups (share_id);

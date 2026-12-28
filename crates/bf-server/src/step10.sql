-- Letters that wait to be sent. The ones with a link stay, so that its owner sees who got it.
CREATE TABLE mails (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Who sent it. NULL: the server itself
    user_id TEXT REFERENCES users (id) ON DELETE CASCADE,
    share_id TEXT REFERENCES shares (id) ON DELETE CASCADE,
    recipient TEXT NOT NULL,
    -- Encrypted with the key of the server, because there can be a link in it. NULL when it is over
    letter BLOB,
    created INTEGER NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    -- NULL when it is over
    next INTEGER,
    sent INTEGER,
    problem TEXT
) STRICT;
CREATE INDEX mails_next ON mails (next) WHERE next IS NOT NULL;
CREATE INDEX mails_share ON mails (share_id);
CREATE INDEX mails_user ON mails (user_id, created);

-- Confirmed with a code
ALTER TABLE users ADD COLUMN mail TEXT;
-- The end was more than two days away, so its owner hears about it one day before.
ALTER TABLE shares ADD COLUMN far INTEGER NOT NULL DEFAULT 0;

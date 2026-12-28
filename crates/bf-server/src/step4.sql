-- Services that hear about events, such as Discord
CREATE TABLE channels (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('discord', 'slack', 'ntfy', 'gotify', 'webhook')),
    name TEXT NOT NULL,
    -- Both encrypted with the key of the server. The address alone often lets anybody write there.
    url BLOB NOT NULL,
    token BLOB,
    host TEXT NOT NULL,
    -- An admin allowed an address in the home network.
    near INTEGER NOT NULL,
    events TEXT NOT NULL,
    created INTEGER NOT NULL,
    -- How the last message went
    sent INTEGER,
    problem TEXT
) STRICT;

-- Waiting to be sent. They survive a restart and a day without internet.
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id TEXT NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    event TEXT NOT NULL,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    created INTEGER NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    next INTEGER NOT NULL
) STRICT;
CREATE INDEX messages_channel ON messages (channel_id, id);

-- What is wrong with the server right now
CREATE TABLE problems (
    kind TEXT PRIMARY KEY,
    since INTEGER NOT NULL,
    told INTEGER
) STRICT, WITHOUT ROWID;

-- What the server found out about itself, as JSON
CREATE TABLE notes (
    name TEXT PRIMARY KEY,
    data TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- The best speed to the internet on that day, in bytes per second
ALTER TABLE days ADD COLUMN speed INTEGER NOT NULL DEFAULT 0;

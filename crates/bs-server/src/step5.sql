-- Telegram joins the services. SQLite cannot change a rule of a column, so both tables are made anew.
CREATE TABLE channels_new (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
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
INSERT INTO channels_new SELECT id, kind, name, url, token, host, near, events, created, sent, problem FROM channels;
CREATE TABLE messages_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id TEXT NOT NULL REFERENCES channels_new (id) ON DELETE CASCADE,
    event TEXT NOT NULL,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    created INTEGER NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    next INTEGER NOT NULL
) STRICT;
INSERT INTO messages_new SELECT id, channel_id, event, title, text, created, tries, next FROM messages;
DROP TABLE messages;
DROP TABLE channels;
ALTER TABLE channels_new RENAME TO channels;
ALTER TABLE messages_new RENAME TO messages;
CREATE INDEX messages_channel ON messages (channel_id, id);

-- Links from an admin for somebody who cannot sign in any more
CREATE TABLE resets (
    hash BLOB PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    expires INTEGER NOT NULL
) STRICT;

-- Services that say who somebody is, such as Google or Discord (OpenID Connect)
CREATE TABLE providers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    issuer TEXT NOT NULL,
    client_id TEXT NOT NULL,
    -- Encrypted with the key of the server
    secret BLOB NOT NULL,
    -- Whether strangers get an account by signing in
    signup INTEGER NOT NULL,
    created INTEGER NOT NULL
) STRICT;

-- Accounts there that belong to accounts here
CREATE TABLE identities (
    provider_id TEXT NOT NULL REFERENCES providers (id) ON DELETE CASCADE,
    -- The number of the account there. Names can change and be reused, this one cannot.
    subject TEXT NOT NULL,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    created INTEGER NOT NULL,
    PRIMARY KEY (provider_id, subject)
) STRICT;
CREATE INDEX identities_user ON identities (user_id);

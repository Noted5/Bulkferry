-- Times are milliseconds since 1970, sizes are bytes.
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    role TEXT NOT NULL CHECK (role IN ('admin', 'user')),
    password TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1,
    -- NULL: the limits of the server apply
    storage_limit INTEGER,
    share_limit INTEGER,
    lifetime_limit INTEGER,
    -- Encrypted with the key of the server
    totp BLOB,
    totp_step INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL
) STRICT;

CREATE TABLE recovery_codes (
    hash BLOB PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE
) STRICT;

CREATE TABLE passkeys (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    data TEXT NOT NULL,
    created INTEGER NOT NULL,
    used INTEGER
) STRICT;

CREATE TABLE sessions (
    hash BLOB PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created INTEGER NOT NULL,
    -- When the password was last entered, for sensitive changes
    confirmed INTEGER NOT NULL,
    expires INTEGER NOT NULL
) STRICT;

CREATE TABLE invites (
    id TEXT PRIMARY KEY,
    hash BLOB NOT NULL UNIQUE,
    role TEXT NOT NULL CHECK (role IN ('admin', 'user')),
    storage_limit INTEGER,
    share_limit INTEGER,
    lifetime_limit INTEGER,
    created INTEGER NOT NULL,
    expires INTEGER NOT NULL
) STRICT;

CREATE TABLE api_keys (
    id TEXT PRIMARY KEY,
    hash BLOB NOT NULL UNIQUE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    scopes TEXT NOT NULL,
    created INTEGER NOT NULL,
    used INTEGER,
    expires INTEGER
) STRICT;

CREATE TABLE shares (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    -- NULL: uploaded without an account, or the account is gone
    owner TEXT REFERENCES users (id) ON DELETE SET NULL,
    status TEXT NOT NULL CHECK (status IN ('uploading', 'ready', 'expired', 'revoked', 'failed')),
    title TEXT NOT NULL DEFAULT '',
    message TEXT NOT NULL DEFAULT '',
    sender TEXT NOT NULL DEFAULT '',
    password TEXT,
    -- Visitors get one zip instead of single files
    as_zip INTEGER NOT NULL DEFAULT 0,
    size INTEGER NOT NULL,
    upload_token BLOB,
    created INTEGER NOT NULL,
    -- Last sign of life of an upload
    active INTEGER NOT NULL,
    -- The time starts when the upload is finished. NULL: no end
    lifetime INTEGER,
    ready INTEGER,
    expires INTEGER,
    ended INTEGER,
    -- When the files disappeared from the disk
    deleted INTEGER,
    downloads INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX shares_owner ON shares (owner);
CREATE INDEX shares_status ON shares (status, deleted);

CREATE TABLE files (
    id TEXT PRIMARY KEY,
    share_id TEXT NOT NULL REFERENCES shares (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    modified INTEGER,
    crc INTEGER,
    downloads INTEGER NOT NULL DEFAULT 0,
    -- The reason, if an admin holds the file back
    quarantine TEXT
) STRICT;
CREATE INDEX files_share ON files (share_id, position);

-- Part n starts at n MiB.
CREATE TABLE parts (
    file_id TEXT NOT NULL REFERENCES files (id) ON DELETE CASCADE,
    n INTEGER NOT NULL,
    size INTEGER NOT NULL,
    hash BLOB NOT NULL,
    crc INTEGER NOT NULL,
    PRIMARY KEY (file_id, n)
) STRICT, WITHOUT ROWID;

CREATE TABLE blocked (
    id TEXT PRIMARY KEY,
    net TEXT NOT NULL UNIQUE,
    reason TEXT NOT NULL,
    created INTEGER NOT NULL
) STRICT;

CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    data TEXT NOT NULL
) STRICT;

CREATE TABLE logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    time INTEGER NOT NULL,
    level TEXT NOT NULL,
    category TEXT NOT NULL,
    message TEXT NOT NULL,
    share_id TEXT,
    user_id TEXT,
    ip TEXT
) STRICT;
CREATE INDEX logs_time ON logs (time);

-- Who changed what. Names are copies, so entries stay readable when an account is gone.
CREATE TABLE audit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    time INTEGER NOT NULL,
    user_id TEXT,
    user_name TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT NOT NULL,
    detail TEXT NOT NULL,
    ip TEXT
) STRICT;
CREATE INDEX audit_time ON audit (time);

-- Where a file lies: the disk ('' is the first one) and a folder on it. Later changes of the settings move nothing.
ALTER TABLE files ADD COLUMN place TEXT NOT NULL DEFAULT '';
ALTER TABLE files ADD COLUMN folder TEXT NOT NULL DEFAULT '';
-- The free room is asked for all the time, and only unfinished files matter for it.
CREATE INDEX files_open ON files (place) WHERE crc IS NULL;

-- When somebody was last seen on the website, for the list of users
ALTER TABLE sessions ADD COLUMN used INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN seen INTEGER;

-- BLAKE3 of the whole file. Known only where another file has the same size.
ALTER TABLE files ADD COLUMN hash BLOB;
-- Its name in the S3 storage, if `place` is 's3'. Several files with the same content share one.
ALTER TABLE files ADD COLUMN object TEXT;
-- Where it is on its way to. NULL: it stays
ALTER TABLE files ADD COLUMN goal_place TEXT;
ALTER TABLE files ADD COLUMN goal_folder TEXT;
CREATE INDEX files_goal ON files (id) WHERE goal_place IS NOT NULL;
CREATE INDEX files_size ON files (size);

-- What may have to be deleted. It is written down before a copy starts and before an original goes, so that a crash
-- leaves nothing behind that nobody knows.
CREATE TABLE leftovers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    place TEXT NOT NULL,
    folder TEXT NOT NULL,
    share_id TEXT NOT NULL,
    file_id TEXT NOT NULL,
    -- In the S3 storage
    object TEXT,
    -- Of an upload to the S3 storage that was not finished
    upload TEXT
) STRICT;

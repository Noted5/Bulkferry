-- What the virus scanner says. NULL: nobody asked it
--   waiting   nobody gets the file before it was checked
--   queued    it is checked too, but was there before and stays available
--   clean, infected
--   large     more than the scanner can check
--   failed    the scanner could not read it
--   released  an admin has let it go
ALTER TABLE files ADD COLUMN scan TEXT
    CHECK (scan IN ('waiting', 'queued', 'clean', 'infected', 'large', 'failed', 'released'));
CREATE INDEX files_scan ON files (scan) WHERE scan IN ('waiting', 'queued', 'infected');

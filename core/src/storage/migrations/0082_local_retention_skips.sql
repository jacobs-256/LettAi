-- UIDs this device chose not to keep because they are older than the local
-- retention cutoff. Hot sync removes them from the fetch plan so starred or
-- unread mail outside the shortened search is not downloaded again. Widening
-- retention deletes the rows that fall back inside the window.
--
-- The row does not mean the server deleted the message.
CREATE TABLE local_retention_skips (
    folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    uid_validity INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    received_at TEXT NOT NULL,
    PRIMARY KEY (folder_id, uid_validity, uid)
) STRICT, WITHOUT ROWID;

CREATE INDEX messages_local_retention
ON messages(received_at)
WHERE sync_link_state = 'linked' AND body_retention = 'cache';

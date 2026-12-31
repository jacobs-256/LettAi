-- Cached plain-language explanations of a message's header block. A row is
-- used only while its source hash (the header text actually sent) and prompt
-- version still match. Deleting the message drops the row. Marking the
-- message deleted does too, so a soft delete does not leave the explanation
-- behind until a later cleanup.
CREATE TABLE message_header_analyses (
    message_id TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    source_sha256 TEXT NOT NULL,
    prompt_version INTEGER NOT NULL,
    text TEXT NOT NULL,
    created_at TEXT NOT NULL
) STRICT;

CREATE TRIGGER message_header_analyses_clear_deleted
AFTER UPDATE OF remote_state ON messages
WHEN new.remote_state = 'deleted' AND old.remote_state <> 'deleted'
BEGIN
    DELETE FROM message_header_analyses WHERE message_id = new.id;
END;

-- One row after automatic tagging has considered a message, so a later
-- download of the same message does not ask the model again. The row does
-- not store the model's answer or any mail text.
CREATE TABLE message_auto_tags (
    message_id TEXT NOT NULL PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    attempted_at TEXT NOT NULL
) STRICT;

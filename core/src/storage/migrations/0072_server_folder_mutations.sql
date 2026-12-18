CREATE TABLE server_folder_mutations (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    mailbox_source_id TEXT NOT NULL,
    folder_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('create', 'delete')),
    remote_name TEXT NOT NULL,
    parent_id TEXT,
    name TEXT NOT NULL,
    before_json TEXT,
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'running', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (folder_id)
) STRICT;

ALTER TABLE folders ADD COLUMN mutation_id TEXT REFERENCES server_folder_mutations(id) ON DELETE SET NULL;
ALTER TABLE folders ADD COLUMN local_state TEXT NOT NULL DEFAULT 'synced'
    CHECK (local_state IN ('synced', 'pending_create', 'pending_delete'));

CREATE INDEX server_folder_mutations_due
    ON server_folder_mutations (account_id, state, created_at);

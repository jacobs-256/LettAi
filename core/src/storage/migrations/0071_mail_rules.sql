-- Local mail rules. They run on mail that arrives after the folder has already
-- been synced, and when the user asks to run a rule on mail already stored.
-- A hit remembers that a rule already handled a message, so editing other
-- rules does not make this one act twice.
CREATE TABLE mail_rules (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    match_mode TEXT NOT NULL CHECK (match_mode IN ('any', 'all')),
    -- JSON array of account ids. An empty array means every account.
    account_ids TEXT NOT NULL,
    conditions TEXT NOT NULL,
    actions TEXT NOT NULL,
    sort_order INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE INDEX mail_rules_order ON mail_rules(sort_order, created_at);

CREATE TABLE mail_rule_hits (
    rule_id TEXT NOT NULL REFERENCES mail_rules(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    applied_at TEXT NOT NULL,
    PRIMARY KEY (rule_id, message_id)
) STRICT;

-- A copy onto another server folder of the same account. The original stays.
-- The write-back worker UID COPYs it; the copy shows up when that folder syncs.
CREATE TABLE message_copies (
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    target_folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    mailbox_source_id TEXT NOT NULL,
    folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    uid_validity INTEGER NOT NULL CHECK (uid_validity >= 0),
    uid INTEGER NOT NULL CHECK (uid > 0),
    due_at TEXT NOT NULL,
    started INTEGER NOT NULL DEFAULT 0 CHECK (started IN (0, 1)),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    created_at TEXT NOT NULL,
    PRIMARY KEY (message_id, target_folder_id)
) STRICT;

CREATE INDEX message_copies_account_due ON message_copies(account_id, due_at);

-- Saved automatic summaries of one day, week, or month.
-- The rows stay on this computer and are not part of end-to-end sync.
CREATE TABLE period_digests (
    id TEXT PRIMARY KEY NOT NULL,
    cadence TEXT NOT NULL,
    period_key TEXT NOT NULL UNIQUE,
    range_start TEXT NOT NULL,
    range_end TEXT NOT NULL,
    created_at TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL
);

CREATE TABLE period_digest_mails (
    digest_id TEXT NOT NULL REFERENCES period_digests(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    email_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    subject TEXT NOT NULL,
    sender TEXT NOT NULL,
    note TEXT NOT NULL,
    PRIMARY KEY (digest_id, email_id)
);

CREATE INDEX period_digest_mails_order ON period_digest_mails(digest_id, position);

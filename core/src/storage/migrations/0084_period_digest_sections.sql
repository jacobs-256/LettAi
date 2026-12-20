-- A period summary can cover more than one project, task, or time.
-- `sections` is a JSON array of {heading, body}. Each linked message
-- records which section it belongs to. These columns stay on this computer.
ALTER TABLE period_digests ADD COLUMN sections TEXT NOT NULL DEFAULT '[]';

ALTER TABLE period_digest_mails ADD COLUMN section_index INTEGER NOT NULL DEFAULT 0;

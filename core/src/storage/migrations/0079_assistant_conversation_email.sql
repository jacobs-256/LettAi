-- The email whose own assistant thread a conversation belongs to.
-- Null for the shared thread (Now, a list, a draft, a multi-selection) and
-- for conversations saved before this column. Not a foreign key: deleting
-- the email keeps the conversation, so history can still open it alone.
ALTER TABLE assistant_conversations ADD COLUMN email_id TEXT;

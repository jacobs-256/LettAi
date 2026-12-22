-- Kind, link and notes for events and to-dos, including copies imported
-- from a subscription or the Mac calendar. Existing rows stay events.
-- None of this enters end-to-end sync.
ALTER TABLE calendar_events ADD COLUMN kind TEXT NOT NULL DEFAULT 'event';
ALTER TABLE calendar_events ADD COLUMN url TEXT;
ALTER TABLE calendar_events ADD COLUMN notes TEXT;

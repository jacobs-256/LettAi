-- A local edit of a subscribed or Mac calendar event. Refresh still
-- replaces the feed, then puts these fields back for the same uid.
-- Nothing is written back to the subscription or to Calendar.app.
ALTER TABLE calendar_events ADD COLUMN locally_edited INTEGER NOT NULL DEFAULT 0;

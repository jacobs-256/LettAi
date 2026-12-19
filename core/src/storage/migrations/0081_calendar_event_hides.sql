-- Uids the user deleted from a subscribed or Mac calendar.
-- Refresh skips them. Deleting the source removes these rows, so adding
-- that calendar again shows the events.
CREATE TABLE calendar_event_hides (
    source_id TEXT NOT NULL REFERENCES calendar_sources(id) ON DELETE CASCADE,
    uid TEXT NOT NULL,
    PRIMARY KEY (source_id, uid)
);

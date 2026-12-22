-- One stamp per event or to-do, so a reminder fires once. Changing the
-- start time or the all-day flag clears it. Not part of end-to-end sync.
ALTER TABLE calendar_events ADD COLUMN reminded_at TEXT;

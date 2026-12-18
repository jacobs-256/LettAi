ALTER TABLE calendar_sources ADD COLUMN visible INTEGER NOT NULL DEFAULT 1;

CREATE TABLE calendar_prefs (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    sync_minutes INTEGER NOT NULL DEFAULT 30
);

INSERT INTO calendar_prefs(id, sync_minutes) VALUES (1, 30);

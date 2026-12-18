CREATE TABLE calendar_sources (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    url TEXT,
    refreshed_at TEXT,
    error TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE calendar_events (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES calendar_sources(id) ON DELETE CASCADE,
    uid TEXT NOT NULL,
    title TEXT NOT NULL,
    location TEXT,
    start_at TEXT NOT NULL,
    end_at TEXT NOT NULL,
    all_day INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source_id, uid)
);

CREATE INDEX idx_calendar_events_range ON calendar_events(start_at, end_at);

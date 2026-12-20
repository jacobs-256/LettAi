//! Local calendars: one manual source and any number of subscribed feeds.
use rusqlite::{OptionalExtension, params};

use super::Storage;
use crate::{
    AppError, ErrorCode,
    schedules::{LOCAL_SOURCE_ID, ScheduleEvent, ScheduleSource},
};

pub(crate) struct NewScheduleEvent<'a> {
    pub id: &'a str,
    pub uid: &'a str,
    pub title: &'a str,
    pub location: Option<&'a str>,
    pub start_at: &'a str,
    pub end_at: &'a str,
    pub all_day: bool,
}

impl Storage {
    pub(crate) fn ensure_local_calendar(&self, now: &str) -> Result<(), AppError> {
        self.db.execute(
            "INSERT INTO calendar_sources(id, name, url, created_at) VALUES(?1, 'local', NULL, ?2) ON CONFLICT(id) DO NOTHING",
            params![LOCAL_SOURCE_ID, now],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }

    pub(crate) fn ensure_macos_calendar(&self, now: &str) -> Result<(), AppError> {
        self.db.execute(
            "INSERT INTO calendar_sources(id, name, url, color, created_at) VALUES(?1, 'macOS', NULL, ?2, ?3) ON CONFLICT(id) DO NOTHING",
            params![crate::schedules::MACOS_SOURCE_ID, crate::schedules::MACOS_CALENDAR_COLOR, now],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }

    pub(crate) fn list_calendar_sources(&self) -> Result<Vec<ScheduleSource>, AppError> {
        let mut statement = self.db.prepare(
            "SELECT id, name, url, refreshed_at, error, color, visible FROM calendar_sources ORDER BY id = 'local' DESC, created_at, id",
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        let rows = statement
            .query_map([], source_row)
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))
    }

    pub(crate) fn calendar_source(&self, id: &str) -> Result<Option<ScheduleSource>, AppError> {
        self.db
            .query_row(
                "SELECT id, name, url, refreshed_at, error, color, visible FROM calendar_sources WHERE id = ?1",
                [id],
                source_row,
            )
            .optional()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))
    }

    pub(crate) fn insert_calendar_source(
        &self,
        id: &str,
        name: &str,
        url: &str,
        color: &str,
        now: &str,
    ) -> Result<(), AppError> {
        self.db.execute(
            "INSERT INTO calendar_sources(id, name, url, color, refreshed_at, error, created_at) VALUES(?1, ?2, ?3, ?4, ?5, NULL, ?5)",
            params![id, name, url, color, now],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }

    pub(crate) fn set_calendar_visible(&self, id: &str, visible: bool) -> Result<(), AppError> {
        let changed = self
            .db
            .execute(
                "UPDATE calendar_sources SET visible = ?2 WHERE id = ?1",
                params![id, visible as i64],
            )
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        if changed == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn calendar_sync_minutes(&self) -> Result<u32, AppError> {
        self.db
            .query_row(
                "SELECT sync_minutes FROM calendar_prefs WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?
            .ok_or_else(|| AppError::new(ErrorCode::StorageIncompatible))
    }

    pub(crate) fn set_calendar_sync_minutes(&self, minutes: u32) -> Result<(), AppError> {
        self.db.execute(
            "INSERT INTO calendar_prefs(id, sync_minutes) VALUES(1, ?1) ON CONFLICT(id) DO UPDATE SET sync_minutes = excluded.sync_minutes",
            [minutes],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }

    pub(crate) fn touch_calendar_source(
        &self,
        id: &str,
        name: &str,
        now: &str,
        error: Option<&str>,
    ) -> Result<(), AppError> {
        let changed = self.db.execute(
            "UPDATE calendar_sources SET name = ?2, refreshed_at = ?3, error = ?4 WHERE id = ?1",
            params![id, name, now, error],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        if changed == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn delete_calendar_source(&self, id: &str) -> Result<(), AppError> {
        let changed = self
            .db
            .execute("DELETE FROM calendar_sources WHERE id = ?1", [id])
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        if changed == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn set_calendar_error(&self, id: &str, error: &str) -> Result<(), AppError> {
        let changed = self
            .db
            .execute(
                "UPDATE calendar_sources SET error = ?2 WHERE id = ?1 AND url IS NOT NULL",
                params![id, error],
            )
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        if changed == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn calendar_events_between(
        &self,
        start: &str,
        end: &str,
    ) -> Result<Vec<ScheduleEvent>, AppError> {
        let mut statement = self.db.prepare(
            "SELECT e.id, e.source_id, e.title, e.location, e.start_at, e.end_at, e.all_day, s.id = 'local', s.color
             FROM calendar_events e JOIN calendar_sources s ON s.id = e.source_id
             WHERE e.start_at < ?2 AND e.end_at > ?1
             ORDER BY e.start_at, e.title, e.id",
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        let rows = statement
            .query_map(params![start, end], event_row)
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))
    }

    /// Which calendar an event belongs to. Missing events are `NotFound`.
    pub(crate) fn calendar_event_origin(&self, id: &str) -> Result<CalendarEventOrigin, AppError> {
        self.db.query_row(
            "SELECT s.id, s.id = 'local', s.color, e.uid FROM calendar_events e JOIN calendar_sources s ON s.id = e.source_id WHERE e.id = ?1",
            [id],
            |row| {
                Ok(CalendarEventOrigin {
                    source_id: row.get(0)?,
                    manual: row.get::<_, i64>(1)? != 0,
                    color: row.get(2)?,
                    uid: row.get(3)?,
                })
            },
        ).optional().map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?.ok_or_else(|| AppError::new(ErrorCode::NotFound))
    }

    pub(crate) fn insert_calendar_event(
        &self,
        source_id: &str,
        event: &NewScheduleEvent<'_>,
    ) -> Result<(), AppError> {
        self.db.execute(
            "INSERT INTO calendar_events(id, source_id, uid, title, location, start_at, end_at, all_day) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![event.id, source_id, event.uid, event.title, event.location, event.start_at, event.end_at, event.all_day as i64],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }

    /// Remember a feed uid so the next refresh does not bring that event back.
    pub(crate) fn hide_calendar_event(&self, source_id: &str, uid: &str) -> Result<(), AppError> {
        self.db.execute(
            "INSERT INTO calendar_event_hides(source_id, uid) VALUES(?1, ?2) ON CONFLICT(source_id, uid) DO NOTHING",
            params![source_id, uid],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }

    pub(crate) fn update_calendar_event(
        &self,
        event: &NewScheduleEvent<'_>,
        locally_edited: bool,
    ) -> Result<(), AppError> {
        let changed = self.db.execute(
            "UPDATE calendar_events SET title = ?2, location = ?3, start_at = ?4, end_at = ?5, all_day = ?6, locally_edited = CASE WHEN ?7 THEN 1 ELSE locally_edited END WHERE id = ?1",
            params![event.id, event.title, event.location, event.start_at, event.end_at, event.all_day as i64, locally_edited as i64],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        if changed == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn delete_calendar_event(&self, id: &str) -> Result<(), AppError> {
        let changed = self
            .db
            .execute("DELETE FROM calendar_events WHERE id = ?1", [id])
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        if changed == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn replace_calendar_feed(
        &mut self,
        source_id: &str,
        events: &[NewScheduleEvent<'_>],
    ) -> Result<(), AppError> {
        let tx = self
            .db
            .transaction()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        let kept = {
            let mut statement = tx
                .prepare("SELECT uid, title, location, start_at, end_at, all_day FROM calendar_events WHERE source_id = ?1 AND locally_edited != 0")
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
            let rows = statement
                .query_map([source_id], |row| {
                    Ok(LocalEdit {
                        uid: row.get(0)?,
                        title: row.get(1)?,
                        location: row.get(2)?,
                        start_at: row.get(3)?,
                        end_at: row.get(4)?,
                        all_day: row.get(5)?,
                    })
                })
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?
        };
        tx.execute(
            "DELETE FROM calendar_events WHERE source_id = ?1",
            [source_id],
        )
        .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        for event in events {
            tx.execute(
                "INSERT INTO calendar_events(id, source_id, uid, title, location, start_at, end_at, all_day) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![event.id, source_id, event.uid, event.title, event.location, event.start_at, event.end_at, event.all_day as i64],
            ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        }
        for edit in &kept {
            tx.execute(
                "UPDATE calendar_events SET title = ?3, location = ?4, start_at = ?5, end_at = ?6, all_day = ?7, locally_edited = 1 WHERE source_id = ?1 AND uid = ?2",
                params![source_id, edit.uid, edit.title, edit.location, edit.start_at, edit.end_at, edit.all_day],
            ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        }
        tx.execute(
            "DELETE FROM calendar_events WHERE source_id = ?1 AND uid IN (SELECT uid FROM calendar_event_hides WHERE source_id = ?1)",
            [source_id],
        ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        tx.commit()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }
}

pub(crate) struct CalendarEventOrigin {
    pub(crate) source_id: String,
    pub(crate) manual: bool,
    pub(crate) color: String,
    pub(crate) uid: String,
}

struct LocalEdit {
    uid: String,
    title: String,
    location: Option<String>,
    start_at: String,
    end_at: String,
    all_day: i64,
}

fn source_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ScheduleSource> {
    Ok(ScheduleSource {
        id: row.get(0)?,
        name: row.get(1)?,
        url: row.get(2)?,
        refreshed_at: row.get(3)?,
        error: row.get(4)?,
        color: row.get(5)?,
        visible: row.get::<_, i64>(6)? != 0,
    })
}

fn event_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ScheduleEvent> {
    Ok(ScheduleEvent {
        id: row.get(0)?,
        source_id: row.get(1)?,
        title: row.get(2)?,
        location: row.get(3)?,
        start_at: row.get(4)?,
        end_at: row.get(5)?,
        all_day: row.get::<_, i64>(6)? != 0,
        manual: row.get::<_, i64>(7)? != 0,
        color: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedules::LOCAL_SOURCE_ID;
    use tempfile::TempDir;

    #[test]
    fn refreshing_a_subscription_keeps_manual_events() {
        let directory = TempDir::new().unwrap();
        let mut storage = Storage::open(directory.path()).unwrap();
        storage.ensure_local_calendar("t").unwrap();
        storage
            .insert_calendar_event(
                LOCAL_SOURCE_ID,
                &NewScheduleEvent {
                    id: "mine",
                    uid: "mine",
                    title: "Mine",
                    location: None,
                    start_at: "2026-12-18T01:00:00Z",
                    end_at: "2026-12-18T02:00:00Z",
                    all_day: false,
                },
            )
            .unwrap();
        storage
            .insert_calendar_source(
                "sub",
                "Work",
                "https://calendar.example/feed.ics",
                "#2563eb",
                "t",
            )
            .unwrap();
        storage
            .replace_calendar_feed(
                "sub",
                &[NewScheduleEvent {
                    id: "remote",
                    uid: "remote-uid",
                    title: "Standup",
                    location: Some("Room"),
                    start_at: "2026-12-18T03:00:00Z",
                    end_at: "2026-12-18T04:00:00Z",
                    all_day: false,
                }],
            )
            .unwrap();
        let events = storage
            .calendar_events_between("2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z")
            .unwrap();
        assert!(
            events
                .iter()
                .any(|event| event.manual && event.title == "Mine")
        );
        assert!(
            events
                .iter()
                .any(|event| !event.manual && event.title == "Standup")
        );
        assert_eq!(
            events
                .iter()
                .find(|event| event.title == "Standup")
                .map(|event| event.color.as_str()),
            Some("#2563eb")
        );
        assert!(
            storage
                .list_calendar_sources()
                .unwrap()
                .iter()
                .all(|source| source.visible)
        );
        assert_eq!(storage.calendar_sync_minutes().unwrap(), 30);
        storage.ensure_macos_calendar("t").unwrap();
        storage
            .replace_calendar_feed(
                crate::schedules::MACOS_SOURCE_ID,
                &[NewScheduleEvent {
                    id: "mac",
                    uid: "mac-uid",
                    title: "Dentist",
                    location: None,
                    start_at: "2026-12-18T05:00:00Z",
                    end_at: "2026-12-18T06:00:00Z",
                    all_day: false,
                }],
            )
            .unwrap();
        let again = storage
            .calendar_events_between("2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z")
            .unwrap();
        assert!(
            again
                .iter()
                .any(|event| event.title == "Dentist" && !event.manual)
        );
        assert!(
            again
                .iter()
                .any(|event| event.title == "Mine" && event.manual)
        );
    }

    #[test]
    fn a_local_edit_of_a_feed_event_survives_refresh_and_is_not_a_new_event() {
        let directory = TempDir::new().unwrap();
        let mut storage = Storage::open(directory.path()).unwrap();
        storage
            .insert_calendar_source(
                "sub",
                "Work",
                "https://calendar.example/feed.ics",
                "#2563eb",
                "t",
            )
            .unwrap();
        storage
            .replace_calendar_feed(
                "sub",
                &[NewScheduleEvent {
                    id: "remote",
                    uid: "remote-uid",
                    title: "Standup",
                    location: Some("Room"),
                    start_at: "2026-12-18T03:00:00Z",
                    end_at: "2026-12-18T04:00:00Z",
                    all_day: false,
                }],
            )
            .unwrap();
        storage
            .update_calendar_event(
                &NewScheduleEvent {
                    id: "remote",
                    uid: "remote-uid",
                    title: "Moved standup",
                    location: Some("Desk"),
                    start_at: "2026-12-18T05:00:00Z",
                    end_at: "2026-12-18T06:00:00Z",
                    all_day: false,
                },
                true,
            )
            .unwrap();
        storage
            .replace_calendar_feed(
                "sub",
                &[
                    NewScheduleEvent {
                        id: "remote-2",
                        uid: "remote-uid",
                        title: "Standup",
                        location: Some("Room"),
                        start_at: "2026-12-18T03:00:00Z",
                        end_at: "2026-12-18T04:00:00Z",
                        all_day: false,
                    },
                    NewScheduleEvent {
                        id: "other",
                        uid: "other-uid",
                        title: "Planning",
                        location: None,
                        start_at: "2026-12-18T07:00:00Z",
                        end_at: "2026-12-18T08:00:00Z",
                        all_day: false,
                    },
                ],
            )
            .unwrap();
        let events = storage
            .calendar_events_between("2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z")
            .unwrap();
        let edited = events
            .iter()
            .find(|event| event.title == "Moved standup")
            .expect("local edit");
        assert_eq!(edited.location.as_deref(), Some("Desk"));
        assert_eq!(edited.start_at, "2026-12-18T05:00:00Z");
        assert!(!edited.manual);
        assert!(events.iter().any(|event| event.title == "Planning"));
        assert!(!events.iter().any(|event| event.title == "Standup"));
        storage
            .replace_calendar_feed(
                "sub",
                &[NewScheduleEvent {
                    id: "other-2",
                    uid: "other-uid",
                    title: "Planning",
                    location: None,
                    start_at: "2026-12-18T07:00:00Z",
                    end_at: "2026-12-18T08:00:00Z",
                    all_day: false,
                }],
            )
            .unwrap();
        let left = storage
            .calendar_events_between("2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z")
            .unwrap();
        assert!(left.iter().all(|event| event.title != "Moved standup"));
    }

    #[test]
    fn a_hidden_feed_event_stays_gone_until_the_source_is_added_again() {
        let directory = TempDir::new().unwrap();
        let mut storage = Storage::open(directory.path()).unwrap();
        storage
            .insert_calendar_source(
                "sub",
                "Work",
                "https://calendar.example/feed.ics",
                "#2563eb",
                "t",
            )
            .unwrap();
        storage
            .replace_calendar_feed(
                "sub",
                &[
                    NewScheduleEvent {
                        id: "remote",
                        uid: "remote-uid",
                        title: "Standup",
                        location: None,
                        start_at: "2026-12-18T03:00:00Z",
                        end_at: "2026-12-18T04:00:00Z",
                        all_day: false,
                    },
                    NewScheduleEvent {
                        id: "other",
                        uid: "other-uid",
                        title: "Planning",
                        location: None,
                        start_at: "2026-12-18T03:00:00Z",
                        end_at: "2026-12-18T04:00:00Z",
                        all_day: false,
                    },
                ],
            )
            .unwrap();
        storage.hide_calendar_event("sub", "remote-uid").unwrap();
        storage
            .replace_calendar_feed(
                "sub",
                &[
                    NewScheduleEvent {
                        id: "remote-2",
                        uid: "remote-uid",
                        title: "Standup",
                        location: None,
                        start_at: "2026-12-18T03:00:00Z",
                        end_at: "2026-12-18T04:00:00Z",
                        all_day: false,
                    },
                    NewScheduleEvent {
                        id: "other-2",
                        uid: "other-uid",
                        title: "Planning",
                        location: None,
                        start_at: "2026-12-18T03:00:00Z",
                        end_at: "2026-12-18T04:00:00Z",
                        all_day: false,
                    },
                ],
            )
            .unwrap();
        let hidden = storage
            .calendar_events_between("2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z")
            .unwrap();
        assert!(hidden.iter().all(|event| event.title != "Standup"));
        assert!(hidden.iter().any(|event| event.title == "Planning"));
        storage.delete_calendar_source("sub").unwrap();
        storage
            .insert_calendar_source(
                "sub-again",
                "Work",
                "https://calendar.example/feed.ics",
                "#2563eb",
                "t",
            )
            .unwrap();
        storage
            .replace_calendar_feed(
                "sub-again",
                &[NewScheduleEvent {
                    id: "remote-3",
                    uid: "remote-uid",
                    title: "Standup",
                    location: None,
                    start_at: "2026-12-18T03:00:00Z",
                    end_at: "2026-12-18T04:00:00Z",
                    all_day: false,
                }],
            )
            .unwrap();
        let again = storage
            .calendar_events_between("2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z")
            .unwrap();
        assert!(again.iter().any(|event| event.title == "Standup"));
    }
}

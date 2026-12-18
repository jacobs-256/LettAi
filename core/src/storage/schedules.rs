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

    pub(crate) fn calendar_event_manual(&self, id: &str) -> Result<bool, AppError> {
        self.db.query_row(
            "SELECT s.id = 'local' FROM calendar_events e JOIN calendar_sources s ON s.id = e.source_id WHERE e.id = ?1",
            [id],
            |row| row.get(0),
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

    pub(crate) fn update_calendar_event(
        &self,
        event: &NewScheduleEvent<'_>,
    ) -> Result<(), AppError> {
        let changed = self.db.execute(
            "UPDATE calendar_events SET title = ?2, location = ?3, start_at = ?4, end_at = ?5, all_day = ?6 WHERE id = ?1",
            params![event.id, event.title, event.location, event.start_at, event.end_at, event.all_day as i64],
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
        tx.commit()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }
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
}

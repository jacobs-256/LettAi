//! Local calendars: one manual source and any number of subscribed feeds.
use rusqlite::{OptionalExtension, params};

use super::Storage;
use crate::{
    AppError, ErrorCode,
    schedules::{LOCAL_SOURCE_ID, ScheduleEvent, ScheduleKind, ScheduleSource},
};

/// A https calendar subscription, without downloaded events or refresh errors.
/// Backup files carry this. Cloud sync does not.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PortableCalendarSubscription {
    pub id: String,
    pub name: String,
    pub url: String,
    pub color: String,
    pub visible: bool,
}

pub(crate) struct NewScheduleEvent<'a> {
    pub id: &'a str,
    pub uid: &'a str,
    pub title: &'a str,
    pub location: Option<&'a str>,
    pub start_at: &'a str,
    pub end_at: &'a str,
    pub all_day: bool,
    pub kind: ScheduleKind,
    pub url: Option<&'a str>,
    pub notes: Option<&'a str>,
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

    pub(crate) fn export_calendar_subscriptions(
        &self,
    ) -> Result<Vec<PortableCalendarSubscription>, AppError> {
        let mut statement = self
            .db
            .prepare(
                "SELECT id, name, url, color, visible FROM calendar_sources
                 WHERE url IS NOT NULL AND id NOT IN ('local', 'macos')
                 ORDER BY created_at, id",
            )
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        let rows = statement
            .query_map([], |row| {
                Ok(PortableCalendarSubscription {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    url: row.get(2)?,
                    color: row.get(3)?,
                    visible: row.get::<_, i64>(4)? != 0,
                })
            })
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))
    }

    /// Restores one subscription from sync or a backup. The same address is never stored
    /// twice. Downloaded events are not part of the backup; the next refresh
    /// fetches them. `refreshed_at` stays empty so that refresh is not skipped.
    pub(crate) fn apply_portable_calendar_subscription(
        &self,
        row: &PortableCalendarSubscription,
        now: &str,
    ) -> Result<(), AppError> {
        if !portable_calendar_id(&row.id) {
            return Err(AppError::new(ErrorCode::SyncCorruptData));
        }
        let url = crate::schedules::checked_calendar_url(&row.url)
            .map_err(|_| AppError::new(ErrorCode::SyncCorruptData))?
            .to_string();
        let color = crate::schedules::clean_color(&row.color)
            .map_err(|_| AppError::new(ErrorCode::SyncCorruptData))?;
        let name =
            crate::schedules::clean_name(&row.name, url.split('/').nth(2).unwrap_or("calendar"));
        let visible = i64::from(row.visible);
        let existing_url: Option<String> = self
            .db
            .query_row(
                "SELECT id FROM calendar_sources WHERE url = ?1",
                [&url],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        if let Some(existing_id) = existing_url {
            if existing_id != row.id && self.calendar_source(&row.id)?.is_none() {
                return self.rekey_calendar_subscription(
                    &existing_id,
                    &row.id,
                    &name,
                    &color,
                    visible,
                );
            }
            self.db
                .execute(
                    "UPDATE calendar_sources SET name = ?2, color = ?3, visible = ?4 WHERE id = ?1",
                    params![existing_id, name, color, visible],
                )
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
            return Ok(());
        }
        if self.calendar_source(&row.id)?.is_some() {
            self.db
                .execute(
                    "UPDATE calendar_sources SET name = ?2, url = ?3, color = ?4, visible = ?5, error = NULL
                     WHERE id = ?1 AND url IS NOT NULL",
                    params![row.id, name, url, color, visible],
                )
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
            return Ok(());
        }
        self.db
            .execute(
                "INSERT INTO calendar_sources(id, name, url, color, visible, refreshed_at, error, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, NULL, NULL, ?6)",
                params![row.id, name, url, color, visible, now],
            )
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
    }

    /// Removes one synced subscription. The LettAi calendar and the Mac calendar
    /// have no address and are never removed by a sync record.
    pub(crate) fn delete_portable_calendar_subscription(&self, id: &str) -> Result<(), AppError> {
        if !portable_calendar_id(id) {
            return Ok(());
        }
        let Some(source) = self.calendar_source(id)? else {
            return Ok(());
        };
        if source.url.is_none() {
            return Ok(());
        }
        self.delete_calendar_source(id)
    }

    /// Keeps one subscription when two devices added the same address under
    /// different ids. Events and hidden uids move with it, so the next sync
    /// does not treat the other id as deleted.
    fn rekey_calendar_subscription(
        &self,
        from_id: &str,
        to_id: &str,
        name: &str,
        color: &str,
        visible: i64,
    ) -> Result<(), AppError> {
        let tx = self
            .db
            .unchecked_transaction()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        tx.execute(
            "INSERT INTO calendar_sources(id, name, url, color, visible, refreshed_at, error, created_at)
             SELECT ?1, ?2, url, ?3, ?4, refreshed_at, error, created_at
             FROM calendar_sources WHERE id = ?5",
            params![to_id, name, color, visible, from_id],
        )
        .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        tx.execute(
            "UPDATE calendar_events SET source_id = ?1 WHERE source_id = ?2",
            params![to_id, from_id],
        )
        .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        tx.execute(
            "UPDATE calendar_event_hides SET source_id = ?1 WHERE source_id = ?2",
            params![to_id, from_id],
        )
        .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        tx.execute("DELETE FROM calendar_sources WHERE id = ?1", [from_id])
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        tx.commit()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        Ok(())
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
            "SELECT e.id, e.source_id, e.title, e.location, e.start_at, e.end_at, e.all_day, s.id = 'local', s.color, e.kind, e.url, e.notes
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
            "INSERT INTO calendar_events(id, source_id, uid, title, location, start_at, end_at, all_day, kind, url, notes) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![event.id, source_id, event.uid, event.title, event.location, event.start_at, event.end_at, event.all_day as i64, event.kind.as_str(), event.url, event.notes],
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
            "UPDATE calendar_events SET title = ?2, location = ?3, start_at = ?4, end_at = ?5, all_day = ?6, kind = ?7, url = ?8, notes = ?9, locally_edited = CASE WHEN ?10 THEN 1 ELSE locally_edited END, reminded_at = CASE WHEN start_at = ?4 AND all_day = ?6 THEN reminded_at ELSE NULL END WHERE id = ?1",
            params![event.id, event.title, event.location, event.start_at, event.end_at, event.all_day as i64, event.kind.as_str(), event.url, event.notes, locally_edited as i64],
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
        let reminders = {
            let mut statement = tx
                .prepare("SELECT uid, start_at, all_day, reminded_at FROM calendar_events WHERE source_id = ?1 AND reminded_at IS NOT NULL")
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
            let rows = statement
                .query_map([source_id], |row| {
                    Ok(KeptReminder {
                        uid: row.get(0)?,
                        start_at: row.get(1)?,
                        all_day: row.get(2)?,
                        reminded_at: row.get(3)?,
                    })
                })
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?
        };
        let kept = {
            let mut statement = tx
                .prepare("SELECT uid, title, location, start_at, end_at, all_day, kind, url, notes FROM calendar_events WHERE source_id = ?1 AND locally_edited != 0")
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
                        kind: row.get(6)?,
                        url: row.get(7)?,
                        notes: row.get(8)?,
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
                "INSERT INTO calendar_events(id, source_id, uid, title, location, start_at, end_at, all_day, kind, url, notes) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![event.id, source_id, event.uid, event.title, event.location, event.start_at, event.end_at, event.all_day as i64, event.kind.as_str(), event.url, event.notes],
            ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        }
        for edit in &kept {
            tx.execute(
                "UPDATE calendar_events SET title = ?3, location = ?4, start_at = ?5, end_at = ?6, all_day = ?7, kind = ?8, url = ?9, notes = ?10, locally_edited = 1 WHERE source_id = ?1 AND uid = ?2",
                params![source_id, edit.uid, edit.title, edit.location, edit.start_at, edit.end_at, edit.all_day, edit.kind, edit.url, edit.notes],
            ).map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        }
        for reminder in &reminders {
            tx.execute(
                "UPDATE calendar_events SET reminded_at = ?3 WHERE source_id = ?1 AND uid = ?2 AND start_at = ?4 AND all_day = ?5",
                params![source_id, reminder.uid, reminder.reminded_at, reminder.start_at, reminder.all_day],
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

    /// Visible events and to-dos that have not been reminded yet.
    pub(crate) fn unreminded_visible_events(
        &self,
    ) -> Result<Vec<crate::schedules::ReminderCandidate>, AppError> {
        let mut statement = self
            .db
            .prepare(
                "SELECT e.id, e.title, e.kind, e.all_day, e.start_at, e.end_at, e.location, e.notes, e.url FROM calendar_events e JOIN calendar_sources s ON s.id = e.source_id WHERE s.visible != 0 AND e.reminded_at IS NULL",
            )
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        let rows = statement
            .query_map([], |row| {
                Ok(crate::schedules::ReminderCandidate {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    kind: row.get(2)?,
                    all_day: row.get::<_, i64>(3)? != 0,
                    start_at: row.get(4)?,
                    end_at: row.get(5)?,
                    location: row.get(6)?,
                    notes: row.get(7)?,
                    url: row.get(8)?,
                })
            })
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))
    }

    /// Marks these entries reminded. A second call does not move an existing stamp.
    pub(crate) fn mark_schedule_reminded(&self, ids: &[String], at: &str) -> Result<(), AppError> {
        for id in ids {
            self.db
                .execute(
                    "UPDATE calendar_events SET reminded_at = ?2 WHERE id = ?1 AND reminded_at IS NULL",
                    params![id, at],
                )
                .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))?;
        }
        Ok(())
    }
}

pub(crate) struct CalendarEventOrigin {
    pub(crate) source_id: String,
    pub(crate) manual: bool,
    pub(crate) color: String,
    pub(crate) uid: String,
}

struct KeptReminder {
    uid: String,
    start_at: String,
    all_day: i64,
    reminded_at: String,
}

struct LocalEdit {
    uid: String,
    title: String,
    location: Option<String>,
    start_at: String,
    end_at: String,
    all_day: i64,
    kind: String,
    url: Option<String>,
    notes: Option<String>,
}

fn portable_calendar_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && id != crate::schedules::LOCAL_SOURCE_ID
        && id != crate::schedules::MACOS_SOURCE_ID
        && id.len() <= 80
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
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
        kind: ScheduleKind::parse(&row.get::<_, String>(9)?),
        url: row.get(10)?,
        notes: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedules::{LOCAL_SOURCE_ID, ScheduleKind};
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
                    kind: ScheduleKind::Event,
                    url: None,
                    notes: None,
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
                    kind: ScheduleKind::Event,
                    url: None,
                    notes: None,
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
                    kind: ScheduleKind::Event,
                    url: None,
                    notes: None,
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
                    kind: ScheduleKind::Event,
                    url: None,
                    notes: None,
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
                    kind: ScheduleKind::Task,
                    url: Some("https://meet.example/room"),
                    notes: Some("Bring the notes"),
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
                        kind: ScheduleKind::Event,
                        url: None,
                        notes: None,
                    },
                    NewScheduleEvent {
                        id: "other",
                        uid: "other-uid",
                        title: "Planning",
                        location: None,
                        start_at: "2026-12-18T07:00:00Z",
                        end_at: "2026-12-18T08:00:00Z",
                        all_day: false,
                        kind: ScheduleKind::Event,
                        url: None,
                        notes: None,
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
        assert_eq!(edited.kind, ScheduleKind::Task);
        assert_eq!(edited.url.as_deref(), Some("https://meet.example/room"));
        assert_eq!(edited.notes.as_deref(), Some("Bring the notes"));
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
                    kind: ScheduleKind::Event,
                    url: None,
                    notes: None,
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
                        kind: ScheduleKind::Event,
                        url: None,
                        notes: None,
                    },
                    NewScheduleEvent {
                        id: "other",
                        uid: "other-uid",
                        title: "Planning",
                        location: None,
                        start_at: "2026-12-18T03:00:00Z",
                        end_at: "2026-12-18T04:00:00Z",
                        all_day: false,
                        kind: ScheduleKind::Event,
                        url: None,
                        notes: None,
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
                        kind: ScheduleKind::Event,
                        url: None,
                        notes: None,
                    },
                    NewScheduleEvent {
                        id: "other-2",
                        uid: "other-uid",
                        title: "Planning",
                        location: None,
                        start_at: "2026-12-18T03:00:00Z",
                        end_at: "2026-12-18T04:00:00Z",
                        all_day: false,
                        kind: ScheduleKind::Event,
                        url: None,
                        notes: None,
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
                    kind: ScheduleKind::Event,
                    url: None,
                    notes: None,
                }],
            )
            .unwrap();
        let again = storage
            .calendar_events_between("2026-12-01T00:00:00Z", "2026-12-31T00:00:00Z")
            .unwrap();
        assert!(again.iter().any(|event| event.title == "Standup"));
    }

    fn event<'a>(
        id: &'a str,
        title: &'a str,
        start_at: &'a str,
        end_at: &'a str,
    ) -> NewScheduleEvent<'a> {
        NewScheduleEvent {
            id,
            uid: "meet",
            title,
            location: None,
            start_at,
            end_at,
            all_day: false,
            kind: ScheduleKind::Event,
            url: None,
            notes: None,
        }
    }

    #[test]
    fn a_reminder_fires_once_and_follows_a_time_change() {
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
                &[event(
                    "meet",
                    "Standup",
                    "2026-06-15T10:00:00Z",
                    "2026-06-15T11:00:00Z",
                )],
            )
            .unwrap();
        let pending = storage.unreminded_visible_events().unwrap();
        assert_eq!(pending.len(), 1);
        storage
            .mark_schedule_reminded(&[pending[0].id.clone()], "2026-06-15T10:00:00.000Z")
            .unwrap();
        assert!(storage.unreminded_visible_events().unwrap().is_empty());
        storage
            .replace_calendar_feed(
                "sub",
                &[event(
                    "meet-2",
                    "Standup",
                    "2026-06-15T10:00:00Z",
                    "2026-06-15T11:00:00Z",
                )],
            )
            .unwrap();
        assert!(
            storage.unreminded_visible_events().unwrap().is_empty(),
            "the same start stays reminded after a refresh"
        );
        storage
            .replace_calendar_feed(
                "sub",
                &[event(
                    "meet-3",
                    "Standup moved",
                    "2026-06-15T12:00:00Z",
                    "2026-06-15T13:00:00Z",
                )],
            )
            .unwrap();
        let moved = storage.unreminded_visible_events().unwrap();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].title, "Standup moved");
        storage.set_calendar_visible("sub", false).unwrap();
        assert!(storage.unreminded_visible_events().unwrap().is_empty());
    }

    #[test]
    fn editing_the_time_arms_the_reminder_again() {
        let directory = TempDir::new().unwrap();
        let storage = Storage::open(directory.path()).unwrap();
        storage.ensure_local_calendar("t").unwrap();
        storage
            .insert_calendar_event(
                LOCAL_SOURCE_ID,
                &event(
                    "mine",
                    "Dentist",
                    "2026-06-15T10:00:00Z",
                    "2026-06-15T11:00:00Z",
                ),
            )
            .unwrap();
        storage
            .mark_schedule_reminded(&["mine".into()], "2026-06-15T10:00:00.000Z")
            .unwrap();
        storage
            .update_calendar_event(
                &event(
                    "mine",
                    "Dentist",
                    "2026-06-15T10:00:00Z",
                    "2026-06-15T11:00:00Z",
                ),
                true,
            )
            .unwrap();
        assert!(storage.unreminded_visible_events().unwrap().is_empty());
        storage
            .update_calendar_event(
                &event(
                    "mine",
                    "Dentist",
                    "2026-06-15T15:00:00Z",
                    "2026-06-15T16:00:00Z",
                ),
                true,
            )
            .unwrap();
        assert_eq!(storage.unreminded_visible_events().unwrap().len(), 1);
    }
}

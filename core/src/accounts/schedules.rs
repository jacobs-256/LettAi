//! Manual events and subscribed calendars stored on this computer.
use super::{AccountService, new_id, now};
use crate::{
    AppError, ErrorCode,
    mail::calendar::parse_ics_feed,
    schedules::{
        LOCAL_SOURCE_ID, MACOS_SOURCE_ID, SaveScheduleEvent, ScheduleEvent, ScheduleKind,
        ScheduleRange, ScheduleSource, ScheduleWindow, checked_calendar_url, clean_color,
        clean_link, clean_location, clean_name, clean_notes, clean_sync_minutes, clean_title,
        feed_bounds, parse_event_bounds, parse_range,
    },
    storage::schedules::NewScheduleEvent,
};

impl AccountService {
    pub fn schedule_window(&mut self, range: ScheduleRange) -> Result<ScheduleWindow, AppError> {
        let (start, end) = parse_range(&range)?;
        self.storage_mut().ensure_local_calendar(&now())?;
        Ok(ScheduleWindow {
            sources: self.storage().list_calendar_sources()?,
            events: self.storage().calendar_events_between(
                &crate::schedules::stamp(start),
                &crate::schedules::stamp(end),
            )?,
            sync_minutes: self.storage().calendar_sync_minutes()?,
        })
    }

    pub fn save_schedule_event(
        &mut self,
        request: SaveScheduleEvent,
    ) -> Result<ScheduleEvent, AppError> {
        let title = clean_title(&request.title)?;
        let location = if request.kind == ScheduleKind::Task {
            None
        } else {
            clean_location(request.location.as_deref())
        };
        let url = clean_link(request.url.as_deref())?;
        let notes = clean_notes(request.notes.as_deref());
        let (start_at, end_at) = parse_event_bounds(&request.start_at, &request.end_at)?;
        let stamp = now();
        self.storage_mut().ensure_local_calendar(&stamp)?;
        let id = match request.id.as_deref().filter(|id| !id.is_empty()) {
            Some(id) => {
                let origin = self.storage().calendar_event_origin(id)?;
                let event = NewScheduleEvent {
                    id,
                    uid: id,
                    title: &title,
                    location: location.as_deref(),
                    start_at: &start_at,
                    end_at: &end_at,
                    all_day: request.all_day,
                    kind: request.kind,
                    url: url.as_deref(),
                    notes: notes.as_deref(),
                };
                // Subscribed and Mac events can be changed here, but the flag
                // only keeps the copy on this computer. Refresh never writes it back.
                self.storage_mut()
                    .update_calendar_event(&event, !origin.manual)?;
                return Ok(ScheduleEvent {
                    id: id.to_owned(),
                    source_id: origin.source_id,
                    title,
                    location,
                    start_at,
                    end_at,
                    all_day: request.all_day,
                    kind: request.kind,
                    url,
                    notes,
                    manual: origin.manual,
                    color: origin.color,
                });
            }
            None => {
                let id = new_id();
                let event = NewScheduleEvent {
                    id: &id,
                    uid: &id,
                    title: &title,
                    location: location.as_deref(),
                    start_at: &start_at,
                    end_at: &end_at,
                    all_day: request.all_day,
                    kind: request.kind,
                    url: url.as_deref(),
                    notes: notes.as_deref(),
                };
                self.storage_mut()
                    .insert_calendar_event(LOCAL_SOURCE_ID, &event)?;
                id
            }
        };
        Ok(ScheduleEvent {
            id,
            source_id: LOCAL_SOURCE_ID.to_owned(),
            title,
            location,
            start_at,
            end_at,
            all_day: request.all_day,
            kind: request.kind,
            url,
            notes,
            manual: true,
            color: self
                .storage()
                .calendar_source(LOCAL_SOURCE_ID)?
                .map(|source| source.color)
                .unwrap_or_else(|| crate::schedules::DEFAULT_CALENDAR_COLOR.to_owned()),
        })
    }

    pub fn delete_schedule_event(&mut self, id: &str) -> Result<(), AppError> {
        let origin = self.storage().calendar_event_origin(id)?;
        if !origin.manual {
            self.storage_mut()
                .hide_calendar_event(&origin.source_id, &origin.uid)?;
        }
        self.storage_mut().delete_calendar_event(id)
    }

    pub fn calendar_subscription_url(&self, id: &str) -> Result<String, AppError> {
        let source = self
            .storage()
            .calendar_source(id)?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound))?;
        source
            .url
            .ok_or_else(|| AppError::validation("calendar.url"))
    }

    pub fn subscribe_calendar(
        &mut self,
        url: &str,
        name: Option<String>,
        color: &str,
        ics: &str,
    ) -> Result<ScheduleSource, AppError> {
        let url = checked_calendar_url(url)?.to_string();
        let color = clean_color(color)?;
        if self
            .storage()
            .list_calendar_sources()?
            .iter()
            .any(|source| source.url.as_deref() == Some(url.as_str()))
        {
            return Err(AppError::new(ErrorCode::Conflict));
        }
        let id = new_id();
        let stamp = now();
        let feed_name = parse_ics_feed(ics).name.unwrap_or_default();
        let fallback = url.split('/').nth(2).unwrap_or("calendar");
        let name = clean_name(
            name.as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&feed_name),
            fallback,
        );
        self.storage_mut()
            .insert_calendar_source(&id, &name, &url, &color, &stamp)?;
        if let Err(error) = self.replace_feed(&id, &name, ics, &stamp) {
            let _ = self.storage_mut().delete_calendar_source(&id);
            return Err(error);
        }
        self.storage()
            .calendar_source(&id)?
            .ok_or_else(|| AppError::new(ErrorCode::StorageIncompatible))
    }

    pub fn refresh_calendar(&mut self, id: &str, ics: &str) -> Result<ScheduleSource, AppError> {
        let source = self
            .storage()
            .calendar_source(id)?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound))?;
        if source.url.is_none() {
            return Err(AppError::validation("calendar.url"));
        }
        let stamp = now();
        if let Err(error) = self.replace_feed(id, &source.name, ics, &stamp) {
            let _ = self.storage_mut().set_calendar_error(id, "download");
            return Err(error);
        }
        self.storage()
            .calendar_source(id)?
            .ok_or_else(|| AppError::new(ErrorCode::StorageIncompatible))
    }

    pub fn delete_calendar_source(&mut self, id: &str) -> Result<(), AppError> {
        if id == LOCAL_SOURCE_ID {
            return Err(AppError::new(ErrorCode::Forbidden));
        }
        self.storage_mut().delete_calendar_source(id)
    }

    /// Replaces the single macOS calendar. Creating it twice keeps the same source.
    pub fn import_macos_calendar(
        &mut self,
        events: Vec<crate::schedules::ImportedCalendarEvent>,
    ) -> Result<ScheduleSource, AppError> {
        const MAX_EVENTS: usize = 5_000;
        let stamp = now();
        self.storage_mut().ensure_macos_calendar(&stamp)?;
        let mut owned = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for event in events {
            if owned.len() >= MAX_EVENTS {
                break;
            }
            let uid = event.uid.trim();
            if uid.is_empty() || uid.len() > 500 || !seen.insert(uid.to_owned()) {
                continue;
            }
            let Ok((start_at, end_at)) = parse_event_bounds(&event.start_at, &event.end_at) else {
                continue;
            };
            let title = clean_title(&event.title).unwrap_or_else(|_| "Calendar event".to_owned());
            let location = clean_location(event.location.as_deref());
            let url = clean_link(event.url.as_deref()).unwrap_or(None);
            let notes = clean_notes(event.notes.as_deref());
            owned.push(PreparedEvent {
                id: new_id(),
                uid: uid.to_owned(),
                title,
                location,
                start_at,
                end_at,
                all_day: event.all_day,
                kind: event.kind,
                url,
                notes,
            });
        }
        let stored: Vec<NewScheduleEvent<'_>> = owned.iter().map(PreparedEvent::as_new).collect();
        self.storage_mut()
            .replace_calendar_feed(MACOS_SOURCE_ID, &stored)?;
        self.storage_mut()
            .touch_calendar_source(MACOS_SOURCE_ID, "macOS", &stamp, None)?;
        self.storage()
            .calendar_source(MACOS_SOURCE_ID)?
            .ok_or_else(|| AppError::new(ErrorCode::StorageIncompatible))
    }

    /// Records a failed Mac calendar read without creating the source when it was never added.
    pub fn note_macos_calendar_error(&mut self) -> Result<(), AppError> {
        if self.storage().calendar_source(MACOS_SOURCE_ID)?.is_none() {
            return Ok(());
        }
        self.storage_mut()
            .touch_calendar_source(MACOS_SOURCE_ID, "macOS", &now(), Some("read"))
    }

    pub fn set_calendar_visible(&mut self, id: &str, visible: bool) -> Result<(), AppError> {
        self.storage_mut().ensure_local_calendar(&now())?;
        self.storage_mut().set_calendar_visible(id, visible)
    }

    pub fn set_calendar_sync_minutes(&mut self, minutes: u32) -> Result<(), AppError> {
        let minutes = clean_sync_minutes(minutes)?;
        self.storage_mut().set_calendar_sync_minutes(minutes)
    }

    fn replace_feed(
        &mut self,
        id: &str,
        name: &str,
        ics: &str,
        stamp: &str,
    ) -> Result<(), AppError> {
        if !ics.to_ascii_uppercase().contains("BEGIN:VCALENDAR") {
            return Err(AppError::new(ErrorCode::SyncNetwork));
        }
        let parsed = parse_ics_feed(ics);
        let expanded = crate::schedules::expand_simple_yearly(&parsed.events);
        let mut events = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for item in &expanded {
            let Some((start_at, end_at, all_day)) = feed_bounds(item) else {
                continue;
            };
            let uid = item.id.clone();
            if !seen.insert(uid.clone()) {
                continue;
            }
            let title = clean_title(&item.title).unwrap_or_else(|_| "Calendar event".to_owned());
            let url = clean_link(item.url.as_deref()).unwrap_or(None);
            let notes = clean_notes(item.notes.as_deref());
            events.push(PreparedEvent {
                id: new_id(),
                uid,
                title,
                location: item.location.clone(),
                start_at,
                end_at,
                all_day,
                kind: ScheduleKind::from(item.kind),
                url,
                notes,
            });
        }
        let stored: Vec<NewScheduleEvent<'_>> = events.iter().map(PreparedEvent::as_new).collect();
        self.storage_mut().replace_calendar_feed(id, &stored)?;
        self.storage_mut()
            .touch_calendar_source(id, name, stamp, None)
    }

    pub fn note_calendar_error(&mut self, id: &str) -> Result<(), AppError> {
        let source = self
            .storage()
            .calendar_source(id)?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound))?;
        if source.url.is_none() {
            return Err(AppError::validation("calendar.url"));
        }
        self.storage_mut().set_calendar_error(id, "download")
    }
}

struct PreparedEvent {
    id: String,
    uid: String,
    title: String,
    location: Option<String>,
    start_at: String,
    end_at: String,
    all_day: bool,
    kind: ScheduleKind,
    url: Option<String>,
    notes: Option<String>,
}

impl PreparedEvent {
    fn as_new(&self) -> NewScheduleEvent<'_> {
        NewScheduleEvent {
            id: &self.id,
            uid: &self.uid,
            title: &self.title,
            location: self.location.as_deref(),
            start_at: &self.start_at,
            end_at: &self.end_at,
            all_day: self.all_day,
            kind: self.kind,
            url: self.url.as_deref(),
            notes: self.notes.as_deref(),
        }
    }
}

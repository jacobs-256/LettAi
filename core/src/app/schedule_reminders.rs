//! Announces a visible calendar event when it starts, and a to-do when it is due.
//!
//! Timed items use their start. All-day items use 09:00 local on that day.
//! Each item is announced once. A new start time clears the stamp. Anything
//! more than twelve hours late is stamped without a notice.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use tokio::runtime::Handle;
use tokio::sync::Notify;

use crate::AppError;
use crate::accounts::{AccountService, lock_service};
use crate::events::{CoreEvent, Events, ScheduleDue, ScheduleDueItem};
use crate::schedules::{QuitCalendarReminder, classify_reminders, handoff_reminders};

/// Poll ceiling so sleep, wake, or a clock change is noticed even if nothing
/// asks the worker to look again.
const MAX_SLEEP: Duration = Duration::from_secs(60);

/// Marks reminders the system was asked to deliver while LettAi was quit, once
/// their time has passed. Future ones stay unreminded: the desktop cancels the
/// system copies and this worker announces them.
pub(super) fn reconcile_quit_file(directory: &Path, storage: &crate::storage::Storage) {
    let path = directory.join(crate::schedules::QUIT_CALENDAR_REMINDER_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let Ok(items) = serde_json::from_slice::<Vec<QuitCalendarReminder>>(&bytes) else {
        return;
    };
    let now = Utc::now();
    let ids = items
        .into_iter()
        .filter_map(|item| {
            let at = DateTime::parse_from_rfc3339(&item.at)
                .ok()?
                .with_timezone(&Utc);
            (at <= now).then_some(item.id)
        })
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return;
    }
    let stamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    let _ = storage.mark_schedule_reminded(&ids, &stamp);
}

pub(super) fn upcoming_for_quit(
    storage: &crate::storage::Storage,
) -> Result<Vec<QuitCalendarReminder>, AppError> {
    let rows = storage.unreminded_visible_events()?;
    Ok(handoff_reminders(&rows, Utc::now()))
}

pub(super) struct ScheduleReminderManager {
    notify: Arc<Notify>,
    stop: Arc<AtomicBool>,
    task: tokio::task::AbortHandle,
}

impl ScheduleReminderManager {
    pub(super) fn new(
        service: &Arc<Mutex<AccountService>>,
        runtime: Handle,
        events: Events,
    ) -> Self {
        let weak: Weak<Mutex<AccountService>> = Arc::downgrade(service);
        let notify = Arc::new(Notify::new());
        let stop = Arc::new(AtomicBool::new(false));
        let loop_notify = notify.clone();
        let loop_stop = stop.clone();
        let task = runtime
            .spawn(async move {
                loop {
                    if loop_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some(service) = weak.upgrade() else {
                        return;
                    };
                    let next_due = wake_and_next(service, events.clone()).await;
                    if loop_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    tokio::select! {
                        _ = loop_notify.notified() => {}
                        _ = tokio::time::sleep(next_wait(next_due.as_deref())) => {}
                    }
                }
            })
            .abort_handle();
        Self { notify, stop, task }
    }

    pub(super) fn wake(&self) {
        self.notify.notify_one();
    }

    pub(super) fn shutdown(&self) -> Vec<tokio::task::AbortHandle> {
        self.stop.store(true, Ordering::Relaxed);
        self.notify.notify_waiters();
        self.task.abort();
        vec![self.task.clone()]
    }
}

fn next_wait(next_due: Option<&str>) -> Duration {
    let Some(due_str) = next_due else {
        return MAX_SLEEP;
    };
    let Ok(due) = DateTime::parse_from_rfc3339(due_str) else {
        return MAX_SLEEP;
    };
    let delta = due.with_timezone(&Utc) - Utc::now();
    match delta.to_std() {
        Ok(wait) => wait.min(MAX_SLEEP).max(Duration::from_millis(50)),
        Err(_) => Duration::from_millis(50),
    }
}

async fn wake_and_next(service: Arc<Mutex<AccountService>>, events: Events) -> Option<String> {
    let step = tokio::task::spawn_blocking(
        move || -> Result<(Vec<ScheduleDueItem>, u32, Option<String>), AppError> {
            let guard = lock_service(&service);
            let now = Utc::now();
            let rows = guard.storage().unreminded_visible_events()?;
            let classified = classify_reminders(&rows, now);
            let mut ids = classified.silence;
            ids.extend(classified.due.iter().map(|item| item.id.clone()));
            let stamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
            guard.storage().mark_schedule_reminded(&ids, &stamp)?;
            let count = u32::try_from(classified.due.len()).unwrap_or(u32::MAX);
            let items = classified
                .due
                .into_iter()
                .map(|item| ScheduleDueItem {
                    id: item.id,
                    title: item.title,
                    kind: item.kind,
                    start_at: item.start_at,
                    end_at: item.end_at,
                    all_day: item.all_day,
                    location: item.location,
                    notes: item.notes,
                    url: item.url,
                })
                .collect();
            let next = classified
                .next
                .map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true));
            Ok((items, count, next))
        },
    )
    .await;
    let Ok(Ok((items, count, next))) = step else {
        return None;
    };
    if count > 0 {
        events.emit(&CoreEvent::ScheduleDue(ScheduleDue { count, items }));
    }
    next
}

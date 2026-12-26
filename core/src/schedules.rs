//! Local schedules: events typed in LettAi and calendars subscribed by URL.
//! Subscription bodies are downloaded on this computer and stored locally.

use std::net::IpAddr;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;

use crate::{
    AppError, ErrorCode,
    mail::action_items::{
        ActionItemKind, DetectedActionItem, MAX_NOTES_CHARS, clean_text, sanitize_http_url,
    },
    net,
};

pub const LOCAL_SOURCE_ID: &str = "local";
/// One macOS calendar source. It has no subscription URL and can exist only once.
pub const MACOS_SOURCE_ID: &str = "macos";
pub const MACOS_CALENDAR_COLOR: &str = "#0891b2";
pub const DEFAULT_CALENDAR_COLOR: &str = "#d97706";
const CALENDAR_COLORS: &[&str] = &[
    "#2563eb", "#16a34a", "#d97706", "#dc2626", "#7c3aed", "#db2777", "#0891b2", "#475569",
];
const MAX_FEED_BYTES: usize = 4 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 200;
const MAX_LOCATION_CHARS: usize = 300;
const MAX_NAME_CHARS: usize = 200;
const MAX_URL_CHARS: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSource {
    pub id: String,
    pub name: String,
    /// One of the preset identification colors. Manual events use the local source color.
    pub color: String,
    /// Present only for a subscription. The LettAi calendar and the Mac calendar have none.
    pub url: Option<String>,
    pub refreshed_at: Option<String>,
    pub error: Option<String>,
    /// When false, this calendar's events stay stored but are hidden.
    pub visible: bool,
}

/// A calendar entry is either an event or a to-do. Both use the same fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleKind {
    #[default]
    Event,
    Task,
}

impl ScheduleKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Task => "task",
        }
    }

    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "task" => Self::Task,
            _ => Self::Event,
        }
    }
}

impl From<ActionItemKind> for ScheduleKind {
    fn from(kind: ActionItemKind) -> Self {
        match kind {
            ActionItemKind::Event => Self::Event,
            ActionItemKind::Task => Self::Task,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleEvent {
    pub id: String,
    pub source_id: String,
    pub title: String,
    pub location: Option<String>,
    /// RFC 3339. All-day events start at local midnight.
    pub start_at: String,
    /// RFC 3339, exclusive.
    pub end_at: String,
    pub all_day: bool,
    pub kind: ScheduleKind,
    /// An http or https link. Empty when the entry has none.
    pub url: Option<String>,
    pub notes: Option<String>,
    /// True only for entries typed into LettAi. Subscribed and Mac copies can
    /// still be changed on this computer; refresh does not write them back.
    pub manual: bool,
    /// The color of the calendar this event belongs to.
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleWindow {
    pub sources: Vec<ScheduleSource>,
    pub events: Vec<ScheduleEvent>,
    /// How often subscribed calendars are downloaded, in minutes.
    pub sync_minutes: u32,
}

/// One event read from the macOS calendar. The desktop host fills this; core only stores it.
#[derive(Clone, Debug)]
pub struct ImportedCalendarEvent {
    pub uid: String,
    pub title: String,
    pub location: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub kind: ScheduleKind,
    pub url: Option<String>,
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleVisibility {
    pub id: String,
    pub visible: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSync {
    pub minutes: u32,
}

pub(crate) fn clean_sync_minutes(minutes: u32) -> Result<u32, AppError> {
    match minutes {
        1 | 5 | 30 | 60 => Ok(minutes),
        _ => Err(AppError::validation("calendar.sync")),
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRange {
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveScheduleEvent {
    pub id: Option<String>,
    pub title: String,
    pub location: Option<String>,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    /// Missing on older callers. Those stay events.
    #[serde(default)]
    pub kind: ScheduleKind,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeSchedule {
    pub url: String,
    pub name: Option<String>,
    pub color: String,
}

pub(crate) fn clean_color(value: &str) -> Result<String, AppError> {
    let color = value.trim().to_ascii_lowercase();
    if CALENDAR_COLORS.contains(&color.as_str()) {
        Ok(color)
    } else {
        Err(AppError::validation("calendar.color"))
    }
}

pub(crate) fn clean_title(value: &str) -> Result<String, AppError> {
    let title = collapse(value, MAX_TITLE_CHARS);
    if title.is_empty() {
        return Err(AppError::validation("calendar.title"));
    }
    Ok(title)
}

pub(crate) fn clean_location(value: Option<&str>) -> Option<String> {
    value
        .map(|value| collapse(value, MAX_LOCATION_CHARS))
        .filter(|value| !value.is_empty())
}

/// Keeps an http or https link. A blank value is no link; anything else is rejected.
pub(crate) fn clean_link(value: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    sanitize_http_url(raw)
        .map(Some)
        .ok_or_else(|| AppError::validation("calendar.url"))
}

pub(crate) fn clean_notes(value: Option<&str>) -> Option<String> {
    value
        .map(|value| clean_text(value, MAX_NOTES_CHARS, true))
        .filter(|value| !value.is_empty())
}

pub(crate) fn clean_name(value: &str, fallback: &str) -> String {
    let name = collapse(value, MAX_NAME_CHARS);
    if name.is_empty() {
        collapse(fallback, MAX_NAME_CHARS)
    } else {
        name
    }
}

fn collapse(value: &str, max_chars: usize) -> String {
    let flat: String = value.split_whitespace().collect::<Vec<_>>().join(" ");
    flat.chars().take(max_chars).collect()
}

pub(crate) fn parse_range(
    range: &ScheduleRange,
) -> Result<(DateTime<Utc>, DateTime<Utc>), AppError> {
    let start = DateTime::parse_from_rfc3339(&range.start)
        .map_err(|_| AppError::validation("calendar.range"))?
        .with_timezone(&Utc);
    let end = DateTime::parse_from_rfc3339(&range.end)
        .map_err(|_| AppError::validation("calendar.range"))?
        .with_timezone(&Utc);
    if end <= start || end - start > Duration::days(400) {
        return Err(AppError::validation("calendar.range"));
    }
    Ok((start, end))
}

pub(crate) fn parse_event_bounds(start: &str, end: &str) -> Result<(String, String), AppError> {
    let start_at = DateTime::parse_from_rfc3339(start)
        .map_err(|_| AppError::validation("calendar.time"))?
        .with_timezone(&Utc);
    let end_at = DateTime::parse_from_rfc3339(end)
        .map_err(|_| AppError::validation("calendar.time"))?
        .with_timezone(&Utc);
    if end_at <= start_at || end_at - start_at > Duration::days(400) {
        return Err(AppError::validation("calendar.time"));
    }
    Ok((stamp(start_at), stamp(end_at)))
}

pub(crate) fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// How late a reminder may be and still be announced. Older ones are marked
/// done without a notice, so opening LettAi does not replay a backlog.
pub(crate) const REMINDER_GRACE: Duration = Duration::hours(12);

/// Written when LettAi quits after handing upcoming reminders to the system.
/// The next launch marks the ones whose time has passed, so they are not announced again.
pub const QUIT_CALENDAR_REMINDER_FILE: &str = "calendar-reminder-schedule.json";
/// How far ahead a quit may ask the system to keep reminding.
pub(crate) const QUIT_REMINDER_HORIZON: Duration = Duration::days(7);
pub(crate) const QUIT_REMINDER_LIMIT: usize = 32;

/// One reminder the operating system can deliver after LettAi has quit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuitCalendarReminder {
    pub id: String,
    pub title: String,
    pub kind: String,
    /// RFC3339 instant. The next launch compares this with the clock.
    pub at: String,
    /// Unix seconds, for the system notification's delivery date.
    pub at_unix: i64,
}

/// One stored entry the reminder worker may announce.
pub(crate) struct ReminderCandidate {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub all_day: bool,
    pub start_at: String,
    pub end_at: String,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub url: Option<String>,
}

/// An entry whose reminder time has arrived and is still inside the grace window.
pub(crate) struct DueReminder {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub start_at: String,
    pub end_at: String,
    pub all_day: bool,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub url: Option<String>,
}

pub(crate) struct ClassifiedReminders {
    pub due: Vec<DueReminder>,
    /// Already reminded, or too old / unreadable, so they must not be scanned again.
    pub silence: Vec<String>,
    pub next: Option<DateTime<Utc>>,
}

/// When this entry should notify. Timed entries use their start. All-day
/// entries use 09:00 in the local time zone on the start's local date.
pub(crate) fn reminder_instant(all_day: bool, start_at: &str) -> Option<DateTime<Utc>> {
    let start = DateTime::parse_from_rfc3339(start_at)
        .ok()?
        .with_timezone(&Utc);
    if !all_day {
        return Some(start);
    }
    let day = start.with_timezone(&Local).date_naive();
    let naive = day.and_hms_opt(9, 0, 0)?;
    Local
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| Local.from_local_datetime(&naive).latest())
        .map(|time| time.with_timezone(&Utc))
        .or(Some(start))
}

/// Split unreminded entries into those to announce, those to retire quietly,
/// and the soonest reminder that is still ahead.
pub(crate) fn classify_reminders(
    rows: &[ReminderCandidate],
    now: DateTime<Utc>,
) -> ClassifiedReminders {
    let mut due = Vec::new();
    let mut silence = Vec::new();
    let mut next = None;
    for row in rows {
        let Some(at) = reminder_instant(row.all_day, &row.start_at) else {
            silence.push(row.id.clone());
            continue;
        };
        if at > now {
            next = Some(match next {
                Some(best) if best <= at => best,
                _ => at,
            });
            continue;
        }
        if now - at > REMINDER_GRACE {
            silence.push(row.id.clone());
            continue;
        }
        due.push(DueReminder {
            id: row.id.clone(),
            title: row.title.clone(),
            kind: row.kind.clone(),
            start_at: row.start_at.clone(),
            end_at: row.end_at.clone(),
            all_day: row.all_day,
            location: row.location.clone(),
            notes: row.notes.clone(),
            url: row.url.clone(),
        });
    }
    ClassifiedReminders { due, silence, next }
}

/// Future reminders to hand to the system when LettAi quits. Past and far-future
/// items stay with the in-app worker.
pub(crate) fn handoff_reminders(
    rows: &[ReminderCandidate],
    now: DateTime<Utc>,
) -> Vec<QuitCalendarReminder> {
    let mut upcoming = Vec::new();
    for row in rows {
        let Some(at) = reminder_instant(row.all_day, &row.start_at) else {
            continue;
        };
        if at <= now || at > now + QUIT_REMINDER_HORIZON {
            continue;
        }
        upcoming.push((at, row));
    }
    upcoming.sort_by_key(|(at, _)| *at);
    upcoming.truncate(QUIT_REMINDER_LIMIT);
    upcoming
        .into_iter()
        .map(|(at, row)| QuitCalendarReminder {
            id: row.id.clone(),
            title: row.title.clone(),
            kind: row.kind.clone(),
            at: at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            at_unix: at.timestamp(),
        })
        .collect()
}

/// Turns one parsed feed event into stored UTC bounds. All-day dates use local midnights.
pub(crate) fn feed_bounds(item: &DetectedActionItem) -> Option<(String, String, bool)> {
    if item.cancelled || item.start_at.as_deref().unwrap_or("").is_empty() {
        return None;
    }
    let start = item.start_at.as_deref()?;
    if item.all_day {
        let first = NaiveDate::parse_from_str(start, "%Y-%m-%d").ok()?;
        let last = item
            .end_at
            .as_deref()
            .and_then(|end| NaiveDate::parse_from_str(end, "%Y-%m-%d").ok())
            .unwrap_or(first);
        let end_day = last.checked_add_signed(chrono::Duration::days(1))?;
        let start_at = local_midnight(first)?;
        let end_at = local_midnight(end_day)?;
        if end_at <= start_at {
            return None;
        }
        return Some((stamp(start_at), stamp(end_at), true));
    }
    let start_at = DateTime::parse_from_rfc3339(start)
        .ok()?
        .with_timezone(&Utc);
    let end_at = item
        .end_at
        .as_deref()
        .and_then(|end| DateTime::parse_from_rfc3339(end).ok())
        .map(|end| end.with_timezone(&Utc))
        .unwrap_or_else(|| start_at + Duration::hours(1));
    if end_at <= start_at {
        return None;
    }
    Some((stamp(start_at), stamp(end_at), false))
}

fn local_midnight(date: NaiveDate) -> Option<DateTime<Utc>> {
    let naive = date.and_hms_opt(0, 0, 0)?;
    chrono::Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|local| local.with_timezone(&Utc))
}

pub(crate) fn checked_calendar_url(value: &str) -> Result<Url, AppError> {
    let url = Url::parse(value.trim()).map_err(|_| AppError::validation("calendar.url"))?;
    if url.scheme() != "https"
        || url.username() != ""
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return Err(AppError::validation("calendar.url"));
    }
    if value.trim().chars().count() > MAX_URL_CHARS || blocked_host(url.host_str().unwrap_or("")) {
        return Err(AppError::validation("calendar.url"));
    }
    Ok(url)
}

fn blocked_host(host: &str) -> bool {
    let host = host
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_documentation()
        }
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
        }
        Err(_) => false,
    }
}

struct HttpText {
    status: u16,
    location: Option<String>,
    body: String,
}

/// Downloads one public HTTPS calendar. Redirects stay on HTTPS and are limited.
pub async fn download_ics(url: &str) -> Result<String, AppError> {
    let mut current = checked_calendar_url(url)?;
    for _ in 0..3 {
        let response = http_get(&current).await?;
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .location
                .ok_or_else(|| AppError::validation("calendar.url"))?;
            current = checked_calendar_url(
                &current
                    .join(&location)
                    .map_err(|_| AppError::validation("calendar.url"))?
                    .to_string(),
            )?;
            continue;
        }
        if response.status != 200 || response.body.trim().is_empty() {
            return Err(AppError::new(ErrorCode::SyncNetwork));
        }
        return Ok(response.body);
    }
    Err(AppError::validation("calendar.url"))
}

async fn http_get(url: &Url) -> Result<HttpText, AppError> {
    let host = url
        .host_str()
        .ok_or_else(|| AppError::validation("calendar.url"))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| AppError::validation("calendar.url"))?;
    let host_header = if port == 443 {
        host.to_owned()
    } else {
        format!("{host}:{port}")
    };
    let path = match url.query() {
        Some(query) => format!(
            "{}?{query}",
            if url.path().is_empty() {
                "/"
            } else {
                url.path()
            }
        ),
        None => {
            if url.path().is_empty() {
                "/".to_owned()
            } else {
                url.path().to_owned()
            }
        }
    };
    let route = net::NetRoute::system(false);
    let addresses = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| AppError::new(ErrorCode::SyncNetwork))?;
    let mut saw_address = false;
    for address in addresses {
        saw_address = true;
        if !net::images::public_ip(address.ip()) {
            return Err(AppError::validation("calendar.url"));
        }
    }
    if !saw_address {
        return Err(AppError::new(ErrorCode::SyncNetwork));
    }
    let stream = net::connect(&route, host, port)
        .await
        .map_err(|_| AppError::new(ErrorCode::SyncNetwork))?;
    let mut stream = net::upgrade_tls(stream, host)
        .await
        .map_err(|_| AppError::new(ErrorCode::SyncNetwork))?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: LettAi\r\nAccept: text/calendar, text/plain, */*\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|_| AppError::new(ErrorCode::SyncNetwork))?;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|_| AppError::new(ErrorCode::SyncNetwork))?;
        if read == 0 {
            break;
        }
        if raw.len() + read > MAX_FEED_BYTES + 64 * 1024 {
            return Err(AppError::new(ErrorCode::SyncNetwork));
        }
        raw.extend_from_slice(&chunk[..read]);
    }
    parse_http(&raw).ok_or_else(|| AppError::new(ErrorCode::SyncNetwork))
}

fn parse_http(raw: &[u8]) -> Option<HttpText> {
    let split = raw.windows(4).position(|mark| mark == b"\r\n\r\n")?;
    let header = std::str::from_utf8(&raw[..split]).ok()?;
    let mut lines = header.lines();
    let status = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let mut location = None;
    let mut length = None;
    let mut chunked = false;
    let mut encoding = String::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("location") {
            location = Some(value.trim().to_owned());
        } else if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().ok();
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && value.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        } else if name.eq_ignore_ascii_case("content-encoding") {
            encoding = value.trim().to_ascii_lowercase();
        }
    }
    let body_bytes = &raw[split + 4..];
    let body_bytes = if chunked {
        decode_chunks(body_bytes)?
    } else if let Some(length) = length {
        body_bytes.get(..length)?.to_vec()
    } else {
        body_bytes.to_vec()
    };
    let body_bytes = decode_feed_body(&body_bytes, &encoding)?;
    Some(HttpText {
        status,
        location,
        body: String::from_utf8_lossy(&body_bytes).into_owned(),
    })
}

/// Apple's public holiday calendars answer with `Content-Encoding: gzip`.
/// The limit applies to the calendar text, not the compressed bytes.
fn decode_feed_body(bytes: &[u8], encoding: &str) -> Option<Vec<u8>> {
    let encoding = encoding.split(',').next()?.trim();
    match encoding {
        "" | "identity" => bounded_copy(bytes),
        "gzip" | "x-gzip" => inflate_limited(flate2::read::GzDecoder::new(bytes)).ok(),
        "deflate" => match inflate_limited(flate2::read::ZlibDecoder::new(bytes)) {
            Ok(decoded) => Some(decoded),
            Err(InflateError::TooLarge) => None,
            Err(InflateError::Invalid) => {
                inflate_limited(flate2::read::DeflateDecoder::new(bytes)).ok()
            }
        },
        _ => None,
    }
}

enum InflateError {
    TooLarge,
    Invalid,
}

fn bounded_copy(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > MAX_FEED_BYTES {
        return None;
    }
    Some(bytes.to_vec())
}

fn inflate_limited(mut reader: impl std::io::Read) -> Result<Vec<u8>, InflateError> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8 * 1024];
    loop {
        let read = reader.read(&mut buf).map_err(|_| InflateError::Invalid)?;
        if read == 0 {
            return Ok(out);
        }
        if out.len() + read > MAX_FEED_BYTES {
            return Err(InflateError::TooLarge);
        }
        out.extend_from_slice(&buf[..read]);
    }
}

/// Repeats an all-day `FREQ=YEARLY;COUNT=n` event. Anything else is left as the
/// single instance the feed wrote down. Each later year gets its own id.
pub(crate) fn expand_simple_yearly(events: &[DetectedActionItem]) -> Vec<DetectedActionItem> {
    const MAX_STORED: usize = 8_000;
    const MAX_COUNT: usize = 30;
    let mut out = Vec::with_capacity(events.len());
    for item in events {
        let Some(dates) = simple_yearly_dates(item, MAX_COUNT) else {
            out.push(item.clone());
            if out.len() >= MAX_STORED {
                break;
            }
            continue;
        };
        let span = inclusive_span_days(item);
        for (index, date) in dates.into_iter().enumerate() {
            let mut copy = item.clone();
            if index > 0 {
                copy.id = format!("{id}#{date}", id = item.id);
            }
            copy.start_at = Some(date.format("%Y-%m-%d").to_string());
            copy.end_at = span.and_then(|days| {
                date.checked_add_signed(Duration::days(days))
                    .map(|end| end.format("%Y-%m-%d").to_string())
            });
            copy.rrule = None;
            out.push(copy);
            if out.len() >= MAX_STORED {
                return out;
            }
        }
    }
    out
}

/// `FREQ=YEARLY` plus `COUNT`, and `INTERVAL` only when it is 1. Other parts
/// (a month list, a weekday, `UNTIL`) are not guessed.
fn simple_yearly_dates(item: &DetectedActionItem, max_count: usize) -> Option<Vec<NaiveDate>> {
    if !item.all_day {
        return None;
    }
    let rule = item.rrule.as_deref()?;
    let mut yearly = false;
    let mut count = None;
    for part in rule.split(';') {
        let (key, value) = part.split_once('=')?;
        match key {
            "FREQ" if value == "YEARLY" => yearly = true,
            "COUNT" => count = value.parse::<usize>().ok().filter(|count| *count > 0),
            "INTERVAL" if value == "1" => {}
            _ => return None,
        }
    }
    if !yearly {
        return None;
    }
    let count = count?.min(max_count);
    let start = NaiveDate::parse_from_str(item.start_at.as_deref()?, "%Y-%m-%d").ok()?;
    let mut dates = Vec::with_capacity(count);
    for offset in 0..count {
        let date = start.with_year(start.year() + offset as i32)?;
        dates.push(date);
    }
    Some(dates)
}

fn inclusive_span_days(item: &DetectedActionItem) -> Option<i64> {
    let start = NaiveDate::parse_from_str(item.start_at.as_deref()?, "%Y-%m-%d").ok()?;
    let end = NaiveDate::parse_from_str(item.end_at.as_deref()?, "%Y-%m-%d").ok()?;
    let days = (end - start).num_days();
    (days >= 0).then_some(days)
}

fn decode_chunks(mut bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = bytes.windows(2).position(|mark| mark == b"\r\n")?;
        let size = std::str::from_utf8(bytes.get(..line_end)?)
            .ok()?
            .split(';')
            .next()?
            .trim();
        let size = usize::from_str_radix(size, 16).ok()?;
        bytes = bytes.get(line_end + 2..)?;
        if size == 0 {
            return Some(out);
        }
        if out.len() + size > MAX_FEED_BYTES {
            return None;
        }
        out.extend_from_slice(bytes.get(..size)?);
        bytes = bytes.get(size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Duration, Local, Utc};

    use super::*;

    fn row(id: &str, all_day: bool, start_at: &str) -> ReminderCandidate {
        ReminderCandidate {
            id: id.to_owned(),
            title: id.to_owned(),
            kind: "event".to_owned(),
            all_day,
            start_at: start_at.to_owned(),
            end_at: start_at.to_owned(),
            location: None,
            notes: None,
            url: None,
        }
    }

    #[test]
    fn a_timed_reminder_is_the_start_and_an_all_day_one_is_nine() {
        let start = "2026-06-15T16:00:00Z";
        let timed = reminder_instant(false, start).unwrap();
        assert_eq!(
            timed,
            DateTime::parse_from_rfc3339(start)
                .unwrap()
                .with_timezone(&Utc)
        );
        let all_day = reminder_instant(true, start).unwrap();
        let local = all_day.with_timezone(&Local);
        let start_local = timed.with_timezone(&Local);
        assert_eq!(local.date_naive(), start_local.date_naive());
        assert_eq!(local.format("%H:%M").to_string(), "09:00");
    }

    #[test]
    fn reminders_inside_the_grace_window_fire_once_and_older_ones_do_not() {
        let start = "2026-06-15T10:00:00Z";
        let at = reminder_instant(false, start).unwrap();
        let due = classify_reminders(&[row("soon", false, start)], at + Duration::hours(1));
        assert_eq!(due.due.len(), 1);
        assert!(due.silence.is_empty());
        let late = classify_reminders(&[row("old", false, start)], at + Duration::hours(13));
        assert!(late.due.is_empty());
        assert_eq!(late.silence, vec!["old".to_owned()]);
        let waiting = classify_reminders(&[row("later", false, start)], at - Duration::minutes(5));
        assert!(waiting.due.is_empty());
        assert_eq!(waiting.next, Some(at));
    }

    #[test]
    fn an_all_day_item_waits_until_morning() {
        let start = "2026-06-15T00:00:00Z";
        let morning = reminder_instant(true, start).unwrap();
        let before = classify_reminders(&[row("day", true, start)], morning - Duration::minutes(1));
        assert!(before.due.is_empty());
        assert_eq!(before.next, Some(morning));
        let after = classify_reminders(&[row("day", true, start)], morning + Duration::minutes(1));
        assert_eq!(after.due.len(), 1);
    }

    #[test]
    fn quitting_hands_off_only_the_next_week() {
        let now = DateTime::parse_from_rfc3339("2026-06-15T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let soon = (now + Duration::hours(2)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let later = (now + Duration::days(8)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let past = (now - Duration::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let handed = handoff_reminders(
            &[
                row("past", false, &past),
                row("soon", false, &soon),
                row("later", false, &later),
            ],
            now,
        );
        assert_eq!(handed.len(), 1);
        assert_eq!(handed[0].id, "soon");
        assert_eq!(handed[0].at_unix, (now + Duration::hours(2)).timestamp());
    }

    fn gzip(plain: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(plain).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn a_gzip_chunked_calendar_is_read_as_text() {
        let plain = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:\xe5\x85\x83\xe6\x97\xa6\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let compressed = gzip(plain);
        let mut raw =
            b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n"
                .to_vec();
        raw.extend(format!("{:x}\r\n", compressed.len()).into_bytes());
        raw.extend_from_slice(&compressed);
        raw.extend_from_slice(b"\r\n0\r\n\r\n");
        let parsed = parse_http(&raw).unwrap();
        assert_eq!(parsed.status, 200);
        assert!(parsed.body.contains("BEGIN:VCALENDAR"));
        assert!(parsed.body.contains("元旦"));
    }

    #[test]
    fn an_uncompressed_calendar_is_unchanged() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\nBEGIN:VCALENDAR";
        let parsed = parse_http(raw).unwrap();
        assert_eq!(parsed.body, "BEGIN:VCALENDAR");
    }

    #[test]
    fn a_yearly_count_becomes_one_all_day_event_per_year() {
        use crate::mail::action_items::{ActionItemKind, ActionItemSource, ActionItemStatus};
        let item = DetectedActionItem {
            id: "new-year".into(),
            kind: ActionItemKind::Event,
            source: ActionItemSource::Ics,
            status: ActionItemStatus::Pending,
            title: "元旦".into(),
            start_at: Some("2025-01-01".into()),
            end_at: None,
            all_day: true,
            rrule: Some("FREQ=YEARLY;COUNT=5".into()),
            cancelled: false,
            location: None,
            url: None,
            notes: None,
            matched_text: None,
        };
        let expanded = expand_simple_yearly(&[item]);
        assert_eq!(expanded.len(), 5);
        assert_eq!(expanded[0].id, "new-year");
        assert_eq!(expanded[0].start_at.as_deref(), Some("2025-01-01"));
        assert_eq!(expanded[4].id, "new-year#2029-01-01");
        assert_eq!(expanded[4].start_at.as_deref(), Some("2029-01-01"));
        assert!(expanded.iter().all(|item| item.rrule.is_none()));
    }

    #[test]
    fn a_rule_with_a_weekday_is_not_guessed() {
        use crate::mail::action_items::{ActionItemKind, ActionItemSource, ActionItemStatus};
        let item = DetectedActionItem {
            id: "weekly".into(),
            kind: ActionItemKind::Event,
            source: ActionItemSource::Ics,
            status: ActionItemStatus::Pending,
            title: "例会".into(),
            start_at: Some("2026-01-01".into()),
            end_at: None,
            all_day: true,
            rrule: Some("FREQ=YEARLY;BYDAY=MO;COUNT=5".into()),
            cancelled: false,
            location: None,
            url: None,
            notes: None,
            matched_text: None,
        };
        let expanded = expand_simple_yearly(&[item]);
        assert_eq!(expanded.len(), 1);
        assert_eq!(expanded[0].start_at.as_deref(), Some("2026-01-01"));
        assert_eq!(
            expanded[0].rrule.as_deref(),
            Some("FREQ=YEARLY;BYDAY=MO;COUNT=5")
        );
    }
}

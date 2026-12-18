//! Local schedules: events typed in LettAi and calendars subscribed by URL.
//! Subscription bodies are downloaded on this computer and stored locally.

use std::net::IpAddr;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;

use crate::{AppError, ErrorCode, mail::action_items::DetectedActionItem, net};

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
    /// True only for events typed into LettAi. Subscribed and Mac events are not editable here.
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
    if body_bytes.len() > MAX_FEED_BYTES {
        return None;
    }
    Some(HttpText {
        status,
        location,
        body: String::from_utf8_lossy(&body_bytes).into_owned(),
    })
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

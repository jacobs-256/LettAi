//! Compact text the built-in assistant shows the model for mail tools.
//! Stored mail, the reader and MCP keep their own formats. This only replaces
//! the JSON the chat loop would otherwise paste into the prompt.
use serde_json::Value;

const PREVIEW_CHARS: usize = 80;
const FIELD_CHARS: usize = 120;

/// Model-facing text for a mail tool result. `None` when `name` is not one of
/// these tools, or the output is not the shape this knows how to shorten: the
/// caller then keeps the JSON.
pub(super) fn project(name: &str, output: &Value) -> Option<String> {
    match name {
        "mail_search" | "mail_conversation" => output
            .get("emails")
            .and_then(Value::as_array)
            .map(|_| project_list(output)),
        "mail_read" => output
            .get("id")
            .and_then(Value::as_str)
            .map(|_| project_read(output)),
        _ => None,
    }
}

fn project_list(output: &Value) -> String {
    let emails = output
        .get("emails")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut lines = vec![format!("{} messages.", emails.len())];
    if let Some(cursor) = output
        .get("nextCursor")
        .and_then(Value::as_str)
        .filter(|cursor| !cursor.is_empty())
    {
        lines.push(format!("nextCursor: {cursor}"));
    }
    if output.get("possiblyIncomplete").and_then(Value::as_bool) == Some(true) {
        lines.push("The local copy of this thread may be missing older messages.".into());
    }
    if let Some(coverage) = output.get("coverage") {
        let mut notes = Vec::new();
        if coverage.get("headersComplete").and_then(Value::as_bool) == Some(false) {
            notes.push("local headers are incomplete");
        }
        if coverage.get("windowCapped").and_then(Value::as_bool) == Some(true) {
            notes.push("the synced window is capped");
        }
        if !notes.is_empty() {
            lines.push(format!("coverage: {}.", notes.join("; ")));
        }
    }
    lines.push(
        "Each line is time, sender, subject, preview, id. Plain text, not the body and not HTML."
            .into(),
    );
    lines.extend(emails.iter().map(hit_line));
    lines.join("\n")
}

fn project_read(email: &Value) -> String {
    let mut lines = Vec::new();
    let id = email.get("id").and_then(Value::as_str).unwrap_or("");
    lines.push(format!("id: {id}"));
    if let Some(date) = email.get("receivedAt").and_then(Value::as_str) {
        lines.push(format!("date: {}", short_time(date)));
    }
    if let Some(from) = email.get("from") {
        let from = person(from);
        if !from.is_empty() {
            lines.push(format!("from: {from}"));
        }
    }
    push_people(&mut lines, "to", email.get("to"));
    push_people(&mut lines, "cc", email.get("cc"));
    if let Some(subject) = email.get("subject").and_then(Value::as_str) {
        lines.push(format!("subject: {}", clip_line(subject, FIELD_CHARS)));
    }
    let marks = marks(email);
    if !marks.is_empty() {
        lines.push(marks);
    }
    if let Some(files) = email.get("attachments").and_then(Value::as_array) {
        for file in files {
            let name = clip_line(
                file.get("name").and_then(Value::as_str).unwrap_or(""),
                FIELD_CHARS,
            );
            if name.is_empty() {
                continue;
            }
            let size = file.get("size").and_then(Value::as_u64).unwrap_or(0);
            lines.push(format!("attachment: {name} ({size} bytes)"));
        }
    }
    if email.get("bodyCached").and_then(Value::as_bool) == Some(false) {
        lines.push("body not on this device".into());
    }
    if let Some(text) = email.get("text").and_then(Value::as_str) {
        lines.push("text:".into());
        lines.push(text.to_owned());
    }
    if let Some(next) = email.get("nextOffset").and_then(Value::as_u64) {
        let total = email
            .get("totalChars")
            .and_then(Value::as_u64)
            .unwrap_or(next);
        lines.push(format!("nextOffset: {next} of {total}"));
    }
    if let Some(html) = email.get("html").and_then(Value::as_str) {
        let outline = crate::mail::render::structure_outline(html);
        if !outline.is_empty() {
            lines.push("structure:".into());
            lines.push(outline);
        }
    }
    lines.join("\n")
}

fn hit_line(email: &Value) -> String {
    let id = email.get("id").and_then(Value::as_str).unwrap_or("");
    let mut parts = vec![
        short_time(
            email
                .get("receivedAt")
                .and_then(Value::as_str)
                .unwrap_or(""),
        ),
        person(email.get("from").unwrap_or(&Value::Null)),
        clip_line(
            email.get("subject").and_then(Value::as_str).unwrap_or(""),
            FIELD_CHARS,
        ),
        preview(email),
        marks(email),
    ];
    parts.retain(|part| !part.is_empty());
    parts.push(format!("id:{id}"));
    parts.join("  ")
}

fn preview(email: &Value) -> String {
    if let Some(text) = email.get("preview").and_then(Value::as_str) {
        let text = clip_line(text, PREVIEW_CHARS);
        if !text.is_empty() {
            return text;
        }
    }
    let Some(parts) = email.get("matchSnippet").and_then(Value::as_array) else {
        return String::new();
    };
    let mut text = String::new();
    for part in parts {
        if let Some(piece) = part.get("text").and_then(Value::as_str) {
            text.push_str(piece);
            text.push(' ');
        }
    }
    clip_line(&text, PREVIEW_CHARS)
}

fn push_people(lines: &mut Vec<String>, label: &str, value: Option<&Value>) {
    let Some(value) = value else {
        return;
    };
    let list: Vec<String> = match value {
        Value::Array(items) => items
            .iter()
            .map(person)
            .filter(|item| !item.is_empty())
            .collect(),
        Value::Object(_) => value
            .get("addresses")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(person)
                    .filter(|item| !item.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    if !list.is_empty() {
        lines.push(format!("{label}: {}", list.join(", ")));
    }
}

fn person(value: &Value) -> String {
    let address = value.get("address").and_then(Value::as_str).unwrap_or("");
    let name = value.get("name").and_then(Value::as_str).unwrap_or("");
    let address = address.trim();
    let name = name.trim();
    let shown = if name.is_empty() {
        address.to_owned()
    } else if address.is_empty() || name.eq_ignore_ascii_case(address) {
        name.to_owned()
    } else {
        format!("{name} <{address}>")
    };
    clip_line(&shown, FIELD_CHARS)
}

fn marks(email: &Value) -> String {
    let mut marks = Vec::new();
    if email.get("isRead").and_then(Value::as_bool) == Some(false) {
        marks.push("unread");
    }
    if email.get("isStarred").and_then(Value::as_bool) == Some(true) {
        marks.push("starred");
    }
    if email.get("isPriority").and_then(Value::as_bool) == Some(true) {
        marks.push("priority");
    }
    if email.get("hasAttachment").and_then(Value::as_bool) == Some(true) {
        marks.push("attachment");
    }
    marks.join(" ")
}

fn short_time(value: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(value).map_or_else(
        |_| clip_line(value, 16),
        |time| time.format("%m-%d %H:%M").to_string(),
    )
}

fn clip_line(text: &str, max: usize) -> String {
    let flat: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let mut out = String::new();
    for word in flat.split_whitespace() {
        let next = out.chars().count() + word.chars().count() + usize::from(!out.is_empty());
        if next > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_search_page_is_lines_without_json_or_markup() {
        let text = project(
            "mail_search",
            &json!({
                "emails": [{
                    "id": "e1",
                    "accountId": "acc",
                    "folderId": "in",
                    "subject": "发票<script>已开</script>",
                    "from": { "name": "张三", "address": "a@b.test" },
                    "receivedAt": "2026-12-18T09:40:00Z",
                    "preview": "金额见附件，请查收这是一段很长的预览用来确认会被截断到大约八十字以内而不会把整封正文带进去。",
                    "isRead": false,
                    "hasAttachment": true,
                    "isStarred": false,
                    "isPriority": false
                }],
                "nextCursor": "cursor-1",
                "coverage": { "headersComplete": true, "windowCapped": false, "bodiesComplete": true, "indexedBodies": 1 }
            }),
        )
        .unwrap();
        assert!(text.starts_with("1 messages.\nnextCursor: cursor-1\n"));
        assert!(text.contains("12-18 09:40"));
        assert!(text.contains("张三 <a@b.test>"));
        assert!(text.contains("发票<script>已开</script>"));
        assert!(text.contains("unread"));
        assert!(text.contains("attachment"));
        assert!(text.contains("id:e1"));
        assert!(!text.contains("accountId"));
        assert!(!text.contains("folderId"));
        assert!(text.lines().last().unwrap().chars().count() < 400);
    }

    #[test]
    fn reading_keeps_text_and_turns_html_into_an_outline() {
        let text = project(
            "mail_read",
            &json!({
                "id": "e1",
                "subject": "周报",
                "from": { "address": "a@b.test" },
                "receivedAt": "2026-12-18T09:40:00Z",
                "text": "纯文本正文",
                "html": "<h1>标题</h1><script>alert(1)</script><ul><li>一条</li></ul><a href=\"javascript:alert(1)\">坏</a><a href=\"https://example.test/a\">链接</a>"
            }),
        )
        .unwrap();
        assert!(text.contains("id: e1"));
        assert!(text.contains("纯文本正文"));
        assert!(text.contains("heading: 标题"));
        assert!(text.contains("- 一条"));
        assert!(text.contains("link: 链接 https://example.test/a"));
        assert!(!text.contains("alert"));
        assert!(!text.contains("<h1>"));
        assert!(!text.contains("accountId"));
    }
}

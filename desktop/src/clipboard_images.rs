//! Pictures copied with a web page.
//!
//! The page never names a path. It only asks, after a paste, and the host reads
//! the pasteboard itself: `data:` images already on it, and local image files
//! that page referenced. Remote `http(s)` images are not fetched.

use std::path::{Component, Path, PathBuf};

use base64::Engine;
use percent_encoding::percent_decode_str;
use serde::Serialize;
use tauri::{Manager, WebviewWindow};

use crate::commands::{authorize, respond};
use lettai_core::ApiResult;

/// One stored picture, in the same order the editor numbered pasted `<img>` tags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClipboardLocalImage {
    pub index: usize,
    pub file_name: String,
    pub bytes_base64: String,
}

const MAX_IMAGES: usize = 20;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// Both windows. Images from the user's current copy; empty when there are none.
/// The page supplies no path.
#[tauri::command]
pub(crate) async fn clipboard_local_images(
    window: WebviewWindow,
) -> Result<ApiResult<Vec<ClipboardLocalImage>>, ()> {
    if let Err(error) = authorize(&window, "clipboard_local_images") {
        return Ok(respond(Err(error)));
    }
    Ok(respond(Ok(read_clipboard_images(&window).await)))
}

async fn read_clipboard_images(window: &WebviewWindow) -> Vec<ClipboardLocalImage> {
    let (html, source) = match pasteboard_html(window).await {
        Some(pair) => pair,
        None => return Vec::new(),
    };
    images_from_html(&html, source.as_deref())
}

async fn pasteboard_html(window: &WebviewWindow) -> Option<(String, Option<String>)> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let app = window.app_handle().clone();
        app.run_on_main_thread(move || {
            let _ = tx.send(macos::read());
        })
        .ok()?;
        return rx.await.ok();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}

/// Images referenced by clipboard HTML. `source` is the copied page's URL, when
/// the pasteboard has one. A remote page cannot pull in local files.
pub(crate) fn images_from_html(html: &str, source: Option<&str>) -> Vec<ClipboardLocalImage> {
    let source = source
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .or_else(|| base_href(html));
    let source_kind = source.as_deref().and_then(classify_source);
    let source_dir = match &source_kind {
        Some(SourceKind::Local(dir)) => Some(dir.clone()),
        Some(SourceKind::Remote) => None,
        None => directory_hint(html),
    };
    let mut images = Vec::new();
    for (index, src) in img_sources(html).into_iter().take(MAX_IMAGES) {
        let Some((name, bytes)) = load_source(&src, source_kind.as_ref(), source_dir.as_deref())
        else {
            continue;
        };
        images.push(ClipboardLocalImage {
            index,
            file_name: name,
            bytes_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        });
    }
    images
}

enum SourceKind {
    Local(PathBuf),
    Remote,
}

fn base_href(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<base")?;
    let end = lower[start..].find('>')? + start;
    attribute(&html[start..end], "href")
}

/// When the copy did not name its page, a file URL already in the HTML still
/// tells us which folder the relative pictures sit in.
fn directory_hint(html: &str) -> Option<PathBuf> {
    img_sources(html).into_iter().find_map(|(_, src)| {
        let src = decode_entities(&src);
        if !src.trim().to_ascii_lowercase().starts_with("file:") {
            return None;
        }
        file_url_to_path(src.trim())?
            .parent()
            .map(Path::to_path_buf)
    })
}

fn classify_source(source: &str) -> Option<SourceKind> {
    let value = source.trim();
    if value.is_empty() {
        return None;
    }
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("https:") || lower.starts_with("http:") {
        return Some(SourceKind::Remote);
    }
    file_url_to_path(value).and_then(|path| {
        path.parent()
            .map(|dir| SourceKind::Local(dir.to_path_buf()))
    })
}

fn load_source(
    src: &str,
    kind: Option<&SourceKind>,
    dir: Option<&Path>,
) -> Option<(String, Vec<u8>)> {
    let src = decode_entities(src.trim());
    if src.to_ascii_lowercase().starts_with("data:") {
        return decode_data_image(&src);
    }
    if matches!(kind, Some(SourceKind::Remote)) {
        return None;
    }
    let path = if src.to_ascii_lowercase().starts_with("file:") {
        file_url_to_path(&src)?
    } else if src.contains(':')
        || src.starts_with("//")
        || src.starts_with('/')
        || src.starts_with('\\')
    {
        return None;
    } else {
        let dir = dir?;
        if src
            .split(['/', '\\'])
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return None;
        }
        dir.join(&src)
    };
    read_image_file(&path, dir)
}

fn read_image_file(path: &Path, dir: Option<&Path>) -> Option<(String, Vec<u8>)> {
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return None;
    }
    let name = path.file_name()?.to_str()?.to_string();
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "ico"
    ) {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let canonical = path.canonicalize().ok()?;
    if let Some(dir) = dir {
        let root = dir.canonicalize().ok()?;
        if !canonical.starts_with(&root) {
            return None;
        }
    }
    let bytes = std::fs::read(&canonical).ok()?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES || !looks_like_image(&bytes) {
        return None;
    }
    Some((name, bytes))
}

fn decode_data_image(src: &str) -> Option<(String, Vec<u8>)> {
    let rest = src.get(5..)?;
    let rest = rest
        .strip_prefix("image/")
        .or_else(|| rest.strip_prefix("IMAGE/"))?;
    let (mime, data) = rest.split_once(',')?;
    if !mime.to_ascii_lowercase().contains("base64") {
        return None;
    }
    let subtype = mime.split(';').next()?.trim().to_ascii_lowercase();
    let ext = match subtype.as_str() {
        "png" | "x-icon" | "vnd.microsoft.icon" | "ico" => "png",
        "jpeg" | "jpg" => "jpg",
        "gif" => "gif",
        "webp" => "webp",
        "bmp" => "bmp",
        "avif" => "avif",
        _ => return None,
    };
    let cleaned: String = data.chars().filter(|ch| !ch.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned)
        .ok()?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_IMAGE_BYTES || !looks_like_image(&bytes) {
        return None;
    }
    Some((format!("image.{ext}"), bytes))
}

fn looks_like_image(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xFF\xD8\xFF")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(b"BM")
        || bytes.starts_with(&[0, 0, 1, 0])
        || (bytes.len() >= 12
            && &bytes[4..8] == b"ftyp"
            && matches!(&bytes[8..12], b"avif" | b"avis"))
}

/// Non-`cid` image sources in document order, numbered from 1. Skips the same
/// active elements the editor removes before it counts.
fn img_sources(html: &str) -> Vec<(usize, String)> {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = Vec::new();
    let mut index = 0usize;
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        if bytes[cursor] != b'<' {
            cursor += 1;
            continue;
        }
        if let Some(end) = skipped_region(&lower, cursor) {
            cursor = end;
            continue;
        }
        if !tag_at(&lower, cursor, "img") {
            cursor += 1;
            continue;
        }
        let close = lower[cursor..]
            .find('>')
            .map(|at| cursor + at)
            .unwrap_or(html.len());
        let tag = &html[cursor..close];
        cursor = (close + 1).min(html.len());
        let Some(src) = attribute(tag, "src") else {
            continue;
        };
        if src.trim().to_ascii_lowercase().starts_with("cid:") {
            continue;
        }
        index += 1;
        out.push((index, src));
    }
    out
}

fn skipped_region(lower: &str, at: usize) -> Option<usize> {
    const SKIP: &[&str] = &[
        "script", "style", "iframe", "object", "svg", "math", "template", "noscript", "video",
        "audio",
    ];
    let name = SKIP.iter().find(|name| tag_at(lower, at, name))?;
    let close = format!("</{name}");
    let end = lower[at + 1..].find(&close)? + at + 1;
    let after = lower[end..].find('>')? + end + 1;
    Some(after.min(lower.len()))
}

fn tag_at(lower: &str, at: usize, name: &str) -> bool {
    let Some(rest) = lower.get(at + 1..).and_then(|rest| rest.strip_prefix(name)) else {
        return false;
    };
    rest.starts_with(|ch: char| ch.is_ascii_whitespace() || ch == '/' || ch == '>')
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0usize;
    let needle = format!("{name}=");
    while let Some(at) = lower[search..].find(&needle) {
        let start = search + at;
        let boundary = start == 0
            || lower
                .as_bytes()
                .get(start - 1)
                .is_some_and(|ch| ch.is_ascii_whitespace() || *ch == b'<');
        let value_at = start + needle.len();
        search = value_at;
        if !boundary {
            continue;
        }
        let value = tag.get(value_at..)?;
        let raw = if let Some(quoted) = value.strip_prefix('"').or_else(|| value.strip_prefix('\''))
        {
            let quote = value.as_bytes()[0] as char;
            quoted.split(quote).next().unwrap_or("")
        } else {
            value.split_whitespace().next().unwrap_or("")
        };
        return Some(decode_entities(raw));
    }
    None
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn file_url_to_path(src: &str) -> Option<PathBuf> {
    let rest = src.trim().strip_prefix("file:")?;
    let rest = rest.strip_prefix("//localhost").unwrap_or(rest);
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let decoded = percent_decode_str(rest).decode_utf8().ok()?;
    let mut text = decoded.into_owned();
    if cfg!(windows) && text.len() >= 3 && text.as_bytes()[0] == b'/' && text.as_bytes()[2] == b':'
    {
        text.remove(0);
    }
    let path = PathBuf::from(text);
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return None;
    }
    Some(path)
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::NSString;

    pub(super) fn read() -> (String, Option<String>) {
        let board = NSPasteboard::generalPasteboard();
        let html = board
            .stringForType(&NSString::from_str("public.html"))
            .map(|value| value.to_string())
            .unwrap_or_default();
        let source = [
            "org.chromium.source-url",
            "public.url",
            "Apple URL pasteboard type",
        ]
        .into_iter()
        .find_map(|kind| {
            board
                .stringForType(&NSString::from_str(kind))
                .map(|value| value.to_string())
        });
        (html, source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lettai-paste-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file_url(path: &Path) -> String {
        let text = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let text = text.to_string_lossy().replace('\\', "/");
        let prefixed = if text.starts_with('/') {
            text
        } else {
            format!("/{text}")
        };
        format!("file://{prefixed}")
    }

    #[test]
    fn a_local_page_keeps_its_pictures_and_ignores_the_web() {
        let dir = temp_dir("local");
        let picture = dir.join("shot.png");
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\nrest").unwrap();
        let outside =
            std::env::temp_dir().join(format!("lettai-paste-outside-{}.png", std::process::id()));
        std::fs::write(&outside, b"\x89PNG\r\n\x1a\nnope").unwrap();
        let page = dir.join("page.html");
        let html = format!(
            r#"<p><img src="shot.png" alt="图"></p><img src="https://tracker.invalid/a.png"><img src="../secret.png"><img src="{}"><img src="cid:keep@x.test"><img src="notes.txt">"#,
            file_url(&outside)
        );
        let images = images_from_html(&html, Some(&file_url(&page)));
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].index, 1);
        assert_eq!(images[0].file_name, "shot.png");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&images[0].bytes_base64)
            .unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_file(&outside);
    }

    #[test]
    fn a_remote_page_cannot_read_local_files_but_data_images_still_count() {
        let dir = temp_dir("remote");
        std::fs::write(dir.join("shot.png"), b"\x89PNG\r\n\x1a\nrest").unwrap();
        let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nrest");
        let html = format!(
            r#"<img src="shot.png"><img src="{}"><img src="data:image/png;base64,{png}">"#,
            file_url(&dir.join("shot.png"))
        );
        let images = images_from_html(&html, Some("https://example.invalid/page"));
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].index, 3);
        assert_eq!(images[0].file_name, "image.png");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_absolute_file_url_is_read_when_the_copy_has_no_page_address() {
        let dir = temp_dir("absolute");
        let picture = dir.join("邮件.png");
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\nrest").unwrap();
        let html = format!(r#"<img src="{}">"#, file_url(&picture));
        let images = images_from_html(&html, None);
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].file_name, "邮件.png");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

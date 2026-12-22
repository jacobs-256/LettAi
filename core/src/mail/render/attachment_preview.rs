//! In-app preview of a received attachment. The declared type is only a hint:
//! PDF must carry a `%PDF-` header, HTML is passed through the mail sanitizer,
//! and other text is escaped. Nothing here is safe to execute or to hand to
//! the system as a document to open.
use serde::Serialize;

use super::html;

/// Decoded HTML (sanitized fragment) or plain text larger than this is refused.
pub const MAX_HTML_PREVIEW_BYTES: usize = 4 * 1024 * 1024;
/// Plain-text preview cap. HTML reports get [`MAX_HTML_PREVIEW_BYTES`].
pub const MAX_TEXT_PREVIEW_BYTES: usize = 1024 * 1024;
/// Sniffed PDF preview cap. Larger files stay download-only.
pub const MAX_PDF_PREVIEW_BYTES: usize = 32 * 1024 * 1024;

const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "markdown", "json", "yaml", "yml", "toml", "xml", "css", "js", "jsx", "ts", "tsx",
    "rs", "py", "go", "java", "c", "cpp", "h", "sh", "sql", "log", "csv", "tsv", "ics",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentPreviewKind {
    Html,
    /// A self-contained exported page. Its own unpacker script has to run;
    /// the host still serves it with no network and no same origin.
    Page,
    Pdf,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewReject {
    Unsupported,
    TooLarge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreparedAttachmentPreview {
    /// Sanitized HTML fragment. No scripts, no remote URLs, no active content.
    Html(String),
    /// Original HTML for a packed page whose script unpacks the document.
    Page(String),
    /// Bytes that begin with a PDF header (or declare PDF and contain one).
    Pdf(Vec<u8>),
    /// UTF-8 text that must be escaped before it is placed in a document.
    Text(String),
}

impl PreparedAttachmentPreview {
    pub fn kind(&self) -> AttachmentPreviewKind {
        match self {
            Self::Html(_) => AttachmentPreviewKind::Html,
            Self::Page(_) => AttachmentPreviewKind::Page,
            Self::Pdf(_) => AttachmentPreviewKind::Pdf,
            Self::Text(_) => AttachmentPreviewKind::Text,
        }
    }

    pub fn pdf_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Pdf(bytes) => Some(bytes),
            Self::Html(_) | Self::Page(_) | Self::Text(_) => None,
        }
    }

    /// A full document. `dark` only restyles plain text. HTML keeps the file's
    /// own colors. PDF is a viewer page that draws the bytes; it is not the raw file.
    pub fn html_document(&self, dark: bool) -> Option<String> {
        match self {
            Self::Html(fragment) => Some(wrap_document(fragment, false)),
            Self::Page(document) => Some(document.clone()),
            Self::Text(text) => {
                let body = format!(
                    "<pre class=\"lettai-preview-text\">{}</pre>",
                    escape_text(text)
                );
                Some(wrap_document(&body, dark))
            }
            Self::Pdf(bytes) => Some(super::pdf_viewer::pdf_viewer_document(bytes)),
        }
    }
}

/// Classifies `bytes` for an in-app preview. `file_name` and `declared_mime`
/// never override a PDF header, and a PDF name without that header is refused
/// rather than rendered as HTML.
pub fn prepare_attachment_preview(
    bytes: &[u8],
    file_name: &str,
    declared_mime: &str,
) -> Result<PreparedAttachmentPreview, PreviewReject> {
    let ext = extension(file_name);
    let mime = media_type(declared_mime);
    if mime.starts_with("image/") || matches!(ext.as_str(), "svg" | "svgz") {
        return Err(PreviewReject::Unsupported);
    }
    if pdf_at_start(bytes) {
        return pdf_bytes(bytes);
    }
    if ext == "pdf" || mime == "application/pdf" {
        if pdf_header_within(bytes, 1024) {
            return pdf_bytes(bytes);
        }
        return Err(if bytes.len() > MAX_PDF_PREVIEW_BYTES {
            PreviewReject::TooLarge
        } else {
            PreviewReject::Unsupported
        });
    }
    if is_html(&ext, &mime) {
        if bytes.len() > MAX_HTML_PREVIEW_BYTES {
            return Err(PreviewReject::TooLarge);
        }
        let Some(text) = utf8_text(bytes) else {
            return Err(PreviewReject::Unsupported);
        };
        if is_bundled_page(text) {
            return Ok(PreparedAttachmentPreview::Page(text.to_owned()));
        }
        return Ok(PreparedAttachmentPreview::Html(html::sanitize(text).html));
    }
    if is_text(&ext, &mime) {
        if bytes.len() > MAX_TEXT_PREVIEW_BYTES {
            return Err(PreviewReject::TooLarge);
        }
        let Some(text) = utf8_text(bytes) else {
            return Err(PreviewReject::Unsupported);
        };
        return Ok(PreparedAttachmentPreview::Text(text.to_owned()));
    }
    Err(PreviewReject::Unsupported)
}

fn pdf_bytes(bytes: &[u8]) -> Result<PreparedAttachmentPreview, PreviewReject> {
    if bytes.len() > MAX_PDF_PREVIEW_BYTES {
        Err(PreviewReject::TooLarge)
    } else {
        Ok(PreparedAttachmentPreview::Pdf(bytes.to_vec()))
    }
}

fn pdf_at_start(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let start = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    bytes[start..].starts_with(b"%PDF-")
}

fn pdf_header_within(bytes: &[u8], window: usize) -> bool {
    let window = &bytes[..bytes.len().min(window)];
    window.windows(5).any(|slice| slice == b"%PDF-")
}

/// Exported pages that unpack themselves (a `__bundler/manifest` payload plus
/// a script). Sanitizing that script leaves the page stuck on "Unpacking...".
fn is_bundled_page(text: &str) -> bool {
    text.contains("type=\"__bundler/manifest\"") || text.contains("type='__bundler/manifest'")
}

fn is_html(ext: &str, mime: &str) -> bool {
    matches!(ext, "html" | "htm" | "xhtml") || matches!(mime, "text/html" | "application/xhtml+xml")
}

fn is_text(ext: &str, mime: &str) -> bool {
    TEXT_EXTENSIONS.contains(&ext)
        || mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/ecmascript"
                | "application/csv"
                | "application/yaml"
                | "application/toml"
                | "text/calendar"
        )
}

fn utf8_text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    if text.contains('\0') {
        return None;
    }
    Some(text.trim_start_matches('\u{feff}'))
}

fn extension(filename: &str) -> String {
    let trimmed = filename.trim();
    let Some(dot) = trimmed.rfind('.') else {
        return String::new();
    };
    if dot == 0 || dot + 1 >= trimmed.len() {
        return String::new();
    }
    trimmed[dot + 1..].to_ascii_lowercase()
}

fn media_type(declared: &str) -> String {
    declared
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn escape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn wrap_document(body: &str, dark: bool) -> String {
    let canvas = if dark {
        "html,body{margin:0;background:#171717;color:#e8e8e8}"
    } else {
        "html,body{margin:0;background:#fff;color:#111}"
    };
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>{canvas}.lettai-preview{{padding:16px;overflow-wrap:anywhere}}pre.lettai-preview-text{{margin:0;white-space:pre-wrap;font:13px/1.5 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}}</style></head><body><div class=\"lettai-preview\">{body}</div></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: &str = "<html><body><h1>清单</h1><script>alert(1)</script>\
        <img src=\"https://evil.test/a.png\" onerror=\"alert(1)\">\
        <a href=\"javascript:alert(1)\">go</a></body></html>";

    #[test]
    fn html_preview_strips_scripts_and_remote_images() {
        let prepared =
            prepare_attachment_preview(HTML.as_bytes(), "清单.html", "text/html").expect("html");
        assert_eq!(prepared.kind(), AttachmentPreviewKind::Html);
        let document = prepared.html_document(true).unwrap();
        assert!(document.contains("清单"));
        assert!(!document.to_ascii_lowercase().contains("<script"));
        assert!(!document.contains("onerror"));
        assert!(!document.contains("javascript:"));
        assert!(!document.contains("src=\"https://"));
        assert!(document.contains("background:#fff"));
    }

    #[test]
    fn bundled_page_keeps_the_unpacker_instead_of_sanitizing_it() {
        let html = "<!doctype html><script type=\"__bundler/manifest\">{}</script>\
            <div id=\"__bundler_loading\">Unpacking...</div><script>unpack()</script>";
        let prepared =
            prepare_attachment_preview(html.as_bytes(), "list.html", "text/html").unwrap();
        assert_eq!(prepared.kind(), AttachmentPreviewKind::Page);
        let document = prepared.html_document(false).unwrap();
        assert!(document.contains("type=\"__bundler/manifest\""));
        assert!(document.contains("unpack()"));
        assert!(!document.contains("lettai-preview"));
    }

    #[test]
    fn pdf_preview_is_drawn_in_app_and_does_not_keep_pdf_javascript() {
        let mut bytes = b"%PDF-1.4\n".to_vec();
        bytes.extend_from_slice(b"<script>alert(1)</script>");
        let prepared = prepare_attachment_preview(&bytes, "notes.pdf", "application/pdf").unwrap();
        let document = prepared.html_document(false).unwrap();
        assert!(document.contains("pdfjsLib.getDocument"));
        assert!(document.contains("isEvalSupported: false"));
        assert!(document.contains("enableScripting: false"));
        assert!(document.contains("JVBERi0"));
        assert!(!document.contains("alert(1)"));
    }

    #[test]
    fn pdf_magic_wins_over_an_html_name_and_a_fake_pdf_is_refused() {
        let pdf = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n%%EOF";
        let sniffed = prepare_attachment_preview(pdf, "report.html", "text/html").unwrap();
        assert_eq!(sniffed.kind(), AttachmentPreviewKind::Pdf);
        assert!(sniffed.html_document(false).is_none());
        assert!(sniffed.pdf_bytes().unwrap().starts_with(b"%PDF-"));

        let disguised = prepare_attachment_preview(HTML.as_bytes(), "notes.pdf", "application/pdf");
        assert_eq!(disguised, Err(PreviewReject::Unsupported));
    }

    #[test]
    fn text_is_escaped_and_binary_or_images_are_refused() {
        let prepared = prepare_attachment_preview(
            b"hello <script>alert(1)</script>",
            "notes.txt",
            "text/plain",
        )
        .unwrap();
        let document = prepared.html_document(true).unwrap();
        assert!(document.contains("&lt;script&gt;"));
        assert!(!document.to_ascii_lowercase().contains("<script>"));
        assert!(document.contains("background:#171717"));

        assert_eq!(
            prepare_attachment_preview(b"hello\0there", "notes.txt", "text/plain"),
            Err(PreviewReject::Unsupported)
        );
        assert_eq!(
            prepare_attachment_preview(b"\x89PNG\r\n", "photo.png", "image/png"),
            Err(PreviewReject::Unsupported)
        );
        assert_eq!(
            prepare_attachment_preview(b"<svg onload=alert(1)></svg>", "x.svg", "image/svg+xml"),
            Err(PreviewReject::Unsupported)
        );
    }

    #[test]
    fn oversized_previews_are_refused_before_parsing() {
        let html = vec![b'a'; MAX_HTML_PREVIEW_BYTES + 1];
        assert_eq!(
            prepare_attachment_preview(&html, "big.html", "text/html"),
            Err(PreviewReject::TooLarge)
        );
        let text = vec![b'a'; MAX_TEXT_PREVIEW_BYTES + 1];
        assert_eq!(
            prepare_attachment_preview(&text, "big.txt", "text/plain"),
            Err(PreviewReject::TooLarge)
        );
        let mut pdf = b"%PDF-".to_vec();
        pdf.resize(MAX_PDF_PREVIEW_BYTES + 1, b' ');
        assert_eq!(
            prepare_attachment_preview(&pdf, "big.pdf", "application/pdf"),
            Err(PreviewReject::TooLarge)
        );
    }
}

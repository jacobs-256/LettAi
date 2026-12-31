//! Read-only view of a cached message's header block.
//!
//! Header sync stores decoded fields, not the original header section. Once the
//! raw message is on this device, the reader can show the bytes before the
//! blank line. Nothing here contacts a server, rewrites the message, or logs
//! the header text.

use serde::{Deserialize, Serialize};

/// How much of a cached raw message is read while looking for the header block.
pub(crate) const HEADER_READ_LIMIT: usize = 256 * 1024;

/// The header section of a cached message, ready to show and copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageHeaders {
    pub text: String,
    /// True when the read stopped before the blank line that ends the headers.
    pub truncated: bool,
}

/// `entire` is true when `prefix` is the whole cached message, not a cut prefix.
pub(crate) fn format_message_headers(prefix: &[u8], entire: bool) -> MessageHeaders {
    let (block, found_end) = split_header_block(prefix);
    let truncated = !found_end && !entire;
    MessageHeaders {
        text: decode_header_block(block),
        truncated,
    }
}

/// Bytes of the header section, including the last header's line break and
/// excluding the blank line and everything after it.
fn split_header_block(bytes: &[u8]) -> (&[u8], bool) {
    let crlf = bytes.windows(4).position(|window| window == b"\r\n\r\n");
    let lf = bytes.windows(2).position(|window| window == b"\n\n");
    match (crlf, lf) {
        (Some(crlf_at), Some(lf_at)) if lf_at < crlf_at => (&bytes[..lf_at + 1], true),
        (Some(at), _) => (&bytes[..at + 2], true),
        (None, Some(at)) => (&bytes[..at + 1], true),
        (None, None) => (bytes, false),
    }
}

/// Keeps the stored header text. Encoded-words stay encoded so a spoofed
/// display name cannot hide the bytes an analyst needs to see.
fn decode_header_block(block: &[u8]) -> String {
    String::from_utf8_lossy(block)
        .replace('\0', "")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_stop_at_the_blank_line_and_keep_encoded_words() {
        let raw = b"From: Ada <ada@example.com>\r\nSubject: =?utf-8?B?5L2g5aW9?=\r\n\
            Authentication-Results: mx.example.com; dkim=pass\r\n\r\nSECRET-BODY\r\n";
        let headers = format_message_headers(raw, true);
        assert!(!headers.truncated);
        assert!(headers.text.contains("From: Ada <ada@example.com>\n"));
        assert!(headers.text.contains("Subject: =?utf-8?B?5L2g5aW9?="));
        assert!(
            headers
                .text
                .contains("Authentication-Results: mx.example.com; dkim=pass\n")
        );
        assert!(!headers.text.contains("SECRET-BODY"));
        assert!(!headers.text.contains("\r"));
    }

    #[test]
    fn lf_only_messages_split_the_same_way() {
        let raw = b"From: a@b\nSubject: Hi\n\nbody line\n";
        let headers = format_message_headers(raw, true);
        assert_eq!(headers.text, "From: a@b\nSubject: Hi\n");
        assert!(!headers.truncated);
    }

    #[test]
    fn a_cut_prefix_without_a_separator_is_truncated() {
        let headers = format_message_headers(b"From: a@b\r\nSubject: still going", false);
        assert!(headers.truncated);
        assert_eq!(headers.text, "From: a@b\nSubject: still going");
    }

    #[test]
    fn a_complete_message_without_a_separator_is_not_truncated() {
        let headers = format_message_headers(b"From: a@b\n", true);
        assert!(!headers.truncated);
        assert_eq!(headers.text, "From: a@b\n");
    }

    #[test]
    fn nul_bytes_are_dropped() {
        let headers = format_message_headers(b"From: a\0@b\r\n\r\nbody", true);
        assert_eq!(headers.text, "From: a@b\n");
    }

    #[tokio::test]
    async fn cached_headers_come_from_the_local_raw_message_only() {
        let raw = b"From: Ada <ada@example.com>\r\nSubject: =?utf-8?B?5L2g5aW9?=\r\n\
            Authentication-Results: mx.example.com; dkim=pass\r\n\r\nSECRET-BODY\r\n";
        let directory = tempfile::TempDir::new().unwrap();
        let (core, ids) = crate::app::LettaiCore::body_test_fixture(
            directory.path(),
            tokio::runtime::Handle::current(),
            &[raw.as_slice()],
        )
        .unwrap();
        let headers = core.message_headers(&ids[0]).unwrap();
        assert!(
            headers
                .text
                .contains("Authentication-Results: mx.example.com; dkim=pass")
        );
        assert!(headers.text.contains("=?utf-8?B?5L2g5aW9?="));
        assert!(!headers.text.contains("SECRET-BODY"));
        assert!(!headers.truncated);

        let missing = core.message_headers("00000000-0000-4000-8000-000000000000");
        assert_eq!(missing.unwrap_err().code, crate::ErrorCode::NotFound);

        let db = rusqlite::Connection::open(directory.path().join("lettai.sqlite3")).unwrap();
        db.execute(
            "UPDATE messages SET body_state = 'missing' WHERE id = ?1",
            [&ids[0]],
        )
        .unwrap();
        assert_eq!(
            core.message_headers(&ids[0]).unwrap_err().code,
            crate::ErrorCode::BodyNotCached
        );
    }
}

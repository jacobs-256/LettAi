//! One saved explanation of a message's header block. The text is untrusted
//! model output; the interface renders it as Markdown without raw HTML.
use rusqlite::{OptionalExtension, params};

use super::Storage;
use crate::AppError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StoredHeaderAnalysis {
    pub text: String,
    pub created_at: String,
}

impl Storage {
    pub(crate) fn header_analysis_put(
        &mut self,
        message_id: &str,
        source_sha256: &str,
        prompt_version: u32,
        text: &str,
    ) -> Result<String, AppError> {
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        self.db.execute(
            "INSERT OR REPLACE INTO message_header_analyses
                (message_id, source_sha256, prompt_version, text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![message_id, source_sha256, prompt_version, text, now],
        )?;
        Ok(now)
    }

    /// The saved explanation when it was made from this header block and prompt.
    /// `None` when absent or stale. Nothing here is written to a log.
    pub(crate) fn header_analysis_get(
        &self,
        message_id: &str,
        source_sha256: &str,
        prompt_version: u32,
    ) -> Result<Option<StoredHeaderAnalysis>, AppError> {
        self.db
            .query_row(
                "SELECT text, created_at FROM message_header_analyses
                 WHERE message_id = ?1 AND source_sha256 = ?2 AND prompt_version = ?3",
                params![message_id, source_sha256, prompt_version],
                |row| {
                    Ok(StoredHeaderAnalysis {
                        text: row.get(0)?,
                        created_at: row.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(AppError::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn open_with_message(id: &str) -> (TempDir, Storage) {
        let directory = TempDir::new().unwrap();
        let store = Storage::open(directory.path()).unwrap();
        store
            .db
            .execute_batch(&format!(
                "INSERT INTO accounts(id, revision, display_name, email_address, mailbox_source_id, created_at, updated_at)
                    VALUES ('account', 1, 'Test', 'test@example.invalid', 'source', 't', 't');
                 INSERT INTO folders(id, account_id, mailbox_source_id, remote_name, name, role, selectable,
                    attributes, unread_count, total_count, synced_at)
                    VALUES ('folder', 'account', 'source', 'INBOX', 'Inbox', 'inbox', 1, '[]', 1, 1, 't');
                 INSERT INTO messages(id, account_id, mailbox_source_id, folder_id, uid_validity, uid,
                    subject, from_address, to_addresses, cc_addresses, reply_to_addresses,
                    received_at, is_read, is_flagged, flags, has_attachment, remote_state, updated_at)
                    VALUES ('{id}', 'account', 'source', 'folder', 10, 1, 'Hello',
                    'a@example.invalid', '[]', '[]', '[]', 't', 0, 0, '[]', 0, 'present', 't');"
            ))
            .unwrap();
        (directory, store)
    }

    #[test]
    fn a_header_explanation_is_replaced_and_ignored_when_stale() {
        let (_directory, mut storage) = open_with_message("m");
        assert!(storage.header_analysis_get("m", "h1", 1).unwrap().is_none());
        storage.header_analysis_put("m", "h1", 1, "First.").unwrap();
        storage
            .header_analysis_put("m", "h1", 1, "Second.")
            .unwrap();
        let kept = storage.header_analysis_get("m", "h1", 1).unwrap().unwrap();
        assert_eq!(kept.text, "Second.");
        assert!(storage.header_analysis_get("m", "h2", 1).unwrap().is_none());
        assert!(storage.header_analysis_get("m", "h1", 2).unwrap().is_none());
    }
}

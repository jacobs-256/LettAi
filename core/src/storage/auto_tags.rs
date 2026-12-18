//! Whether automatic tagging has already considered a message.
//!
//! The row stores no mail text and no model answer. It only stops the same
//! download from asking the model again.
use chrono::{SecondsFormat, Utc};
use rusqlite::OptionalExtension;

use super::Storage;
use crate::error::AppError;

pub(crate) struct AutoTagSource {
    pub account_id: String,
    pub received_at: String,
    pub role: String,
    pub subject: String,
    pub from_name: String,
    pub from_address: String,
    pub plain_text: String,
}

impl Storage {
    /// The message, when its body is ready and tagging has not considered it.
    pub(crate) fn auto_tag_source(&self, id: &str) -> Result<Option<AutoTagSource>, AppError> {
        if id.is_empty() {
            return Ok(None);
        }
        self.db
            .query_row(
                "SELECT m.account_id, m.received_at, f.role, COALESCE(m.subject, ''),
                        COALESCE(m.from_name, ''), COALESCE(m.from_address, ''),
                        COALESCE(b.plain_text, '')
                 FROM messages m
                 JOIN folders f ON f.id = m.folder_id
                 LEFT JOIN message_bodies b ON b.message_id = m.id
                 WHERE m.id = ?1 AND m.body_state = 'ready' AND m.remote_state = 'present'
                   AND NOT EXISTS (
                       SELECT 1 FROM message_auto_tags t WHERE t.message_id = m.id
                   )",
                [id],
                |row| {
                    Ok(AutoTagSource {
                        account_id: row.get(0)?,
                        received_at: row.get(1)?,
                        role: row.get(2)?,
                        subject: row.get(3)?,
                        from_name: row.get(4)?,
                        from_address: row.get(5)?,
                        plain_text: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(AppError::from)
    }

    pub(crate) fn record_auto_tag(&self, id: &str) -> Result<(), AppError> {
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        self.db.execute(
            "INSERT OR IGNORE INTO message_auto_tags (message_id, attempted_at) VALUES (?1, ?2)",
            rusqlite::params![id, now],
        )?;
        Ok(())
    }
}

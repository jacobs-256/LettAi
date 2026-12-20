//! Local retention: disk usage of downloaded mail, and removal of cached mail
//! that is older than the user's cutoff. Nothing here writes to a mail server.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::{params, params_from_iter};

use super::Storage;
use super::bodies::retire_blob_hashes;
use super::messages::SyncTarget;
use crate::mail::{MailStorageAccountUsage, MailStorageUsage};
use crate::{AppError, ErrorCode};

const PURGE_BATCH: usize = 200;
const EVENT_SAMPLE: usize = 500;

/// What one retention pass removed from this device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LocalRetentionPurge {
    pub removed: u32,
    pub bodies: u32,
    pub account_ids: Vec<String>,
    pub email_ids: Vec<String>,
}

struct ExpiredMail {
    id: String,
    account_id: String,
    folder_id: String,
    uid_validity: i64,
    uid: i64,
    received_at: String,
    has_body: bool,
}

fn qmarks(count: usize) -> String {
    let mut out = String::new();
    for index in 0..count {
        if index > 0 {
            out.push(',');
        }
        out.push('?');
    }
    out
}

impl Storage {
    /// Downloaded message bytes. Raw files are counted once per account and once
    /// globally, so a hash shared by two accounts is not added twice to the total.
    /// Rendered text is counted per message. Header-only mail contributes nothing.
    pub(crate) fn mail_storage_usage(&self) -> Result<MailStorageUsage, AppError> {
        let mut statement = self.db.prepare(
            "SELECT m.account_id, b.raw_sha256, b.raw_size,
                    length(CAST(IFNULL(b.plain_text, '') AS BLOB))
                    + length(CAST(IFNULL(b.sanitized_html, '') AS BLOB)),
                    b.upgraded_from_sha256, b.upgraded_from_size
             FROM message_bodies b
             JOIN messages m ON m.id = b.message_id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<i64>>(5)?,
            ))
        })?;
        let mut per_account_blobs: HashMap<String, HashMap<String, u64>> = HashMap::new();
        let mut per_account_text: HashMap<String, u64> = HashMap::new();
        let mut global_blobs: HashMap<String, u64> = HashMap::new();
        let mut text_total = 0u64;
        for row in rows {
            let (account_id, sha, raw_size, text_bytes, upgraded_sha, upgraded_size) = row?;
            let text = u64::try_from(text_bytes).unwrap_or(0);
            *per_account_text.entry(account_id.clone()).or_default() += text;
            text_total = text_total.saturating_add(text);
            remember_blob(
                &mut per_account_blobs,
                &mut global_blobs,
                &account_id,
                &sha,
                raw_size,
            );
            if let Some(sha) = upgraded_sha {
                remember_blob(
                    &mut per_account_blobs,
                    &mut global_blobs,
                    &account_id,
                    &sha,
                    upgraded_size.unwrap_or(0),
                );
            }
        }
        let mut accounts: Vec<MailStorageAccountUsage> = per_account_blobs
            .iter()
            .map(|(account_id, blobs)| MailStorageAccountUsage {
                account_id: account_id.clone(),
                bytes: blobs.values().copied().sum::<u64>()
                    + per_account_text.get(account_id).copied().unwrap_or(0),
            })
            .filter(|row| row.bytes > 0)
            .collect();
        // Text-only rows have no blob map entry yet.
        for (account_id, text) in &per_account_text {
            if *text > 0 && !per_account_blobs.contains_key(account_id) {
                accounts.push(MailStorageAccountUsage {
                    account_id: account_id.clone(),
                    bytes: *text,
                });
            }
        }
        accounts.sort_by(|left, right| {
            right
                .bytes
                .cmp(&left.bytes)
                .then(left.account_id.cmp(&right.account_id))
        });
        let total_bytes = global_blobs
            .values()
            .copied()
            .sum::<u64>()
            .saturating_add(text_total);
        Ok(MailStorageUsage {
            total_bytes,
            accounts,
        })
    }

    /// Deletes cached remote mail older than `cutoff` (`YYYY-MM-DD`) from this
    /// device. Authoritative and pinned copies, local folders, detached mail and
    /// anything with a pending server write stay. Server mailboxes are not touched.
    pub(crate) fn purge_expired_local_mail(
        &mut self,
        account_id: Option<&str>,
        cutoff: &str,
    ) -> Result<LocalRetentionPurge, AppError> {
        if NaiveDate::parse_from_str(cutoff, "%Y-%m-%d").is_err() {
            return Err(AppError::new(ErrorCode::Internal));
        }
        let mut report = LocalRetentionPurge::default();
        let mut seen_accounts = HashSet::new();
        loop {
            let batch = self.expired_batch(account_id, cutoff)?;
            if batch.is_empty() {
                break;
            }
            let removed = self.purge_batch(&batch, &mut report, &mut seen_accounts)?;
            if removed == 0 {
                break;
            }
        }
        report.account_ids = seen_accounts.into_iter().collect();
        report.account_ids.sort();
        Ok(report)
    }

    fn expired_batch(
        &self,
        account_id: Option<&str>,
        cutoff: &str,
    ) -> Result<Vec<ExpiredMail>, AppError> {
        let account_clause = if account_id.is_some() {
            "AND m.account_id = ?2"
        } else {
            ""
        };
        let sql = format!(
            "SELECT m.id, m.account_id, m.folder_id, m.uid_validity, m.uid, m.received_at,
                    EXISTS(SELECT 1 FROM message_bodies b WHERE b.message_id = m.id)
             FROM messages m
             JOIN folders f ON f.id = m.folder_id
             WHERE m.received_at < ?1
               AND m.received_at != ''
               AND m.sync_link_state = 'linked'
               AND m.body_retention = 'cache'
               AND m.body_state != 'fetching'
               AND f.origin = 'remote'
               AND f.role != 'drafts'
               AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
               AND NOT EXISTS (SELECT 1 FROM message_moves mv WHERE mv.message_id = m.id)
               AND NOT EXISTS (
                   SELECT 1 FROM flag_changes fc
                   WHERE fc.message_id = m.id AND fc.state = 'pending'
               )
               {account_clause}
             ORDER BY m.received_at, m.id
             LIMIT {PURGE_BATCH}"
        );
        let mut statement = self.db.prepare(&sql)?;
        let map = |row: &rusqlite::Row<'_>| {
            Ok(ExpiredMail {
                id: row.get(0)?,
                account_id: row.get(1)?,
                folder_id: row.get(2)?,
                uid_validity: row.get(3)?,
                uid: row.get(4)?,
                received_at: row.get(5)?,
                has_body: row.get(6)?,
            })
        };
        let rows = if let Some(account_id) = account_id {
            statement.query_map(params![cutoff, account_id], map)?
        } else {
            statement.query_map(params![cutoff], map)?
        };
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    fn purge_batch(
        &mut self,
        batch: &[ExpiredMail],
        report: &mut LocalRetentionPurge,
        accounts: &mut HashSet<String>,
    ) -> Result<usize, AppError> {
        let ids: Vec<&str> = batch.iter().map(|row| row.id.as_str()).collect();
        let marks = qmarks(ids.len());
        let tx = self.db.transaction()?;
        let hashes = {
            let sql = format!(
                "SELECT raw_sha256 FROM message_bodies WHERE message_id IN ({marks})
                 UNION SELECT upgraded_from_sha256 FROM message_bodies
                  WHERE message_id IN ({marks}) AND upgraded_from_sha256 IS NOT NULL"
            );
            let mut bound = Vec::with_capacity(ids.len() * 2);
            bound.extend(ids.iter().copied());
            bound.extend(ids.iter().copied());
            let mut statement = tx.prepare(&sql)?;
            statement
                .query_map(params_from_iter(bound), |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        let retired_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        retire_blob_hashes(
            &tx,
            hashes.iter().map(String::as_str),
            "local_retention",
            &retired_at,
        )?;
        let mut skip = tx.prepare(
            "INSERT INTO local_retention_skips (folder_id, uid_validity, uid, received_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(folder_id, uid_validity, uid) DO UPDATE SET
               received_at = excluded.received_at",
        )?;
        for row in batch {
            skip.execute(params![
                row.folder_id,
                row.uid_validity,
                row.uid,
                row.received_at
            ])?;
        }
        drop(skip);
        let snooze_sql = format!(
            "DELETE FROM message_snoozes
             WHERE (account_id, mailbox_source_id, archive_key) IN (
                 SELECT m.account_id, m.mailbox_source_id,
                        CASE WHEN COALESCE(m.message_id_header, '') <> ''
                             THEN 'm:' || m.message_id_header ELSE 'i:' || m.id END
                 FROM messages m WHERE m.id IN ({marks})
             )
             AND NOT EXISTS (
                 SELECT 1 FROM messages other
                 WHERE other.account_id = message_snoozes.account_id
                   AND other.mailbox_source_id = message_snoozes.mailbox_source_id
                   AND other.id NOT IN ({marks})
                   AND (CASE WHEN COALESCE(other.message_id_header, '') <> ''
                             THEN 'm:' || other.message_id_header ELSE 'i:' || other.id END)
                       = message_snoozes.archive_key
             )"
        );
        let mut snooze_ids: Vec<&str> = Vec::with_capacity(ids.len() * 2);
        snooze_ids.extend(ids.iter().copied());
        snooze_ids.extend(ids.iter().copied());
        tx.execute(&snooze_sql, params_from_iter(snooze_ids.iter()))?;
        let deleted = tx.execute(
            &format!("DELETE FROM messages WHERE id IN ({marks})"),
            params_from_iter(ids.iter()),
        )?;
        tx.commit()?;
        if deleted == 0 {
            return Ok(0);
        }
        for row in batch.iter().take(deleted) {
            report.removed = report.removed.saturating_add(1);
            if row.has_body {
                report.bodies = report.bodies.saturating_add(1);
            }
            accounts.insert(row.account_id.clone());
            if report.email_ids.len() < EVENT_SAMPLE {
                report.email_ids.push(row.id.clone());
            }
        }
        Ok(deleted)
    }

    pub(crate) fn record_retention_skips(
        &mut self,
        target: &SyncTarget,
        skipped: &[(u32, String)],
    ) -> Result<(), AppError> {
        if skipped.is_empty() {
            return Ok(());
        }
        let folder_exists: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM folders WHERE id = ?1 AND account_id = ?2 AND mailbox_source_id = ?3)",
            params![target.folder_id, target.account_id, target.mailbox_source_id],
            |row| row.get(0),
        )?;
        if !folder_exists {
            return Ok(());
        }
        let tx = self.db.transaction()?;
        let mut statement = tx.prepare(
            "INSERT INTO local_retention_skips (folder_id, uid_validity, uid, received_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(folder_id, uid_validity, uid) DO UPDATE SET
               received_at = excluded.received_at",
        )?;
        for (uid, received_at) in skipped {
            statement.execute(params![
                target.folder_id,
                target.uid_validity,
                uid,
                received_at
            ])?;
        }
        drop(statement);
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn retention_skip_uids(
        &self,
        target: &SyncTarget,
    ) -> Result<HashSet<u32>, AppError> {
        let mut statement = self.db.prepare(
            "SELECT uid FROM local_retention_skips WHERE folder_id = ?1 AND uid_validity = ?2",
        )?;
        let rows = statement.query_map(params![target.folder_id, target.uid_validity], |row| {
            row.get::<_, i64>(0)
        })?;
        let mut uids = HashSet::new();
        for uid in rows {
            if let Ok(uid) = u32::try_from(uid?) {
                uids.insert(uid);
            }
        }
        Ok(uids)
    }

    /// `None` drops every skip. A date drops skips that are now inside the window
    /// (`received_at >= cutoff`), so a longer retention can download them again.
    pub(crate) fn clear_retention_skips(
        &mut self,
        cutoff: Option<NaiveDate>,
    ) -> Result<(), AppError> {
        match cutoff {
            None => {
                self.db.execute("DELETE FROM local_retention_skips", [])?;
            }
            Some(cutoff) => {
                self.db.execute(
                    "DELETE FROM local_retention_skips WHERE received_at = '' OR received_at >= ?1",
                    [cutoff.to_string()],
                )?;
            }
        }
        Ok(())
    }

    /// Unlinks retired raw files that no message, draft or outgoing snapshot still
    /// names. Does not scan for unrelated orphans or reset in-progress downloads.
    pub(crate) fn collect_retired_blobs(&mut self) -> Result<(), AppError> {
        let referenced = {
            let mut statement = self.db.prepare(
                "SELECT raw_sha256 FROM message_bodies
                 UNION SELECT upgraded_from_sha256 FROM message_bodies
                  WHERE upgraded_from_sha256 IS NOT NULL
                 UNION SELECT blob_hash FROM draft_attachments
                 UNION SELECT blob_hash FROM signature_images
                 UNION SELECT blob_hash FROM template_files
                 UNION SELECT snapshot_hash FROM outbox WHERE snapshot_hash IS NOT NULL",
            )?;
            statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<HashSet<_>, _>>()?
        };
        let retired: Vec<String> = {
            let mut statement = self
                .db
                .prepare("SELECT DISTINCT raw_sha256 FROM blob_retirements")?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        if retired.is_empty() {
            return Ok(());
        }
        for hash in &retired {
            if !referenced.contains(hash) {
                self.blobs.unlink_hash(hash)?;
            }
        }
        let tx = self.db.transaction()?;
        {
            let mut delete = tx.prepare("DELETE FROM blob_retirements WHERE raw_sha256 = ?1")?;
            for hash in &retired {
                delete.execute([hash])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn reset_graph_deltas(&mut self) -> Result<(), AppError> {
        let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        self.db.execute(
            "UPDATE graph_folder_cursors SET delta_link = NULL, next_link = NULL, updated_at = ?1",
            [stamp],
        )?;
        Ok(())
    }
}

fn remember_blob(
    per_account: &mut HashMap<String, HashMap<String, u64>>,
    global: &mut HashMap<String, u64>,
    account_id: &str,
    sha: &str,
    size: i64,
) {
    let Ok(size) = u64::try_from(size) else {
        return;
    };
    if sha.len() != 64 {
        return;
    }
    per_account
        .entry(account_id.to_owned())
        .or_default()
        .entry(sha.to_owned())
        .or_insert(size);
    global.entry(sha.to_owned()).or_insert(size);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::LocalRetention;

    fn open() -> (tempfile::TempDir, Storage) {
        let directory = tempfile::TempDir::new().unwrap();
        let storage = Storage::open(directory.path()).unwrap();
        (directory, storage)
    }

    fn seed(storage: &Storage) {
        storage
            .db
            .execute_batch(
                "INSERT INTO accounts(id, revision, display_name, email_address, mailbox_source_id, created_at, updated_at)
                    VALUES ('account', 1, 'Work', 'work@example.invalid', 'source', '2026-01-01', '2026-01-01'),
                           ('other', 1, 'Other', 'other@example.invalid', 'other-source', '2026-01-01', '2026-01-01');
                 INSERT INTO folders(id, account_id, mailbox_source_id, remote_name, name, role, selectable, attributes, unread_count, total_count, synced_at, origin)
                    VALUES ('inbox', 'account', 'source', 'INBOX', 'Inbox', 'inbox', 1, '[]', 0, 0, '2026-01-01', 'remote'),
                           ('local', 'account', 'source', 'Local', 'Local', 'other', 1, '[]', 0, 0, '2026-01-01', 'local'),
                           ('other-inbox', 'other', 'other-source', 'INBOX', 'Inbox', 'inbox', 1, '[]', 0, 0, '2026-01-01', 'remote');
                 INSERT INTO messages(id, account_id, mailbox_source_id, folder_id, uid_validity, uid,
                        subject, from_address, to_addresses, cc_addresses, reply_to_addresses,
                        received_at, is_read, is_flagged, flags, has_attachment, remote_state, updated_at)
                    VALUES
                        ('old', 'account', 'source', 'inbox', 10, 1, 'Old', 'a@example.invalid', '[]', '[]', '[]', '2020-01-01T00:00:00.000Z', 1, 1, '[]', 0, 'present', '2020-01-01'),
                        ('fresh', 'account', 'source', 'inbox', 10, 2, 'Fresh', 'a@example.invalid', '[]', '[]', '[]', '2026-06-01T00:00:00.000Z', 0, 0, '[]', 0, 'present', '2026-06-01'),
                        ('owned', 'account', 'source', 'inbox', 10, 3, 'Owned', 'a@example.invalid', '[]', '[]', '[]', '2019-01-01T00:00:00.000Z', 1, 0, '[]', 0, 'present', '2019-01-01'),
                        ('local-mail', 'account', 'source', 'local', 10, 4, 'Local', 'a@example.invalid', '[]', '[]', '[]', '2018-01-01T00:00:00.000Z', 1, 0, '[]', 0, 'present', '2018-01-01'),
                        ('pending', 'account', 'source', 'inbox', 10, 5, 'Pending', 'a@example.invalid', '[]', '[]', '[]', '2017-01-01T00:00:00.000Z', 0, 0, '[]', 0, 'present', '2017-01-01'),
                        ('shared-old', 'account', 'source', 'inbox', 10, 6, 'Shared old', 'a@example.invalid', '[]', '[]', '[]', '2016-01-01T00:00:00.000Z', 1, 0, '[]', 0, 'present', '2016-01-01'),
                        ('shared-new', 'other', 'other-source', 'other-inbox', 10, 7, 'Shared new', 'b@example.invalid', '[]', '[]', '[]', '2026-06-02T00:00:00.000Z', 1, 0, '[]', 0, 'present', '2026-06-02');
                 UPDATE messages SET body_retention = 'authoritative' WHERE id = 'owned';
                 INSERT INTO flag_changes(message_id, flag, wanted, state, created_at, updated_at)
                    VALUES ('pending', 'seen', 1, 'pending', '2017-01-01T00:00:00.000Z', '2017-01-01T00:00:00.000Z');",
            )
            .unwrap();
    }

    fn insert_body(storage: &Storage, message_id: &str, sha: &str, size: i64, text: &str) {
        storage
            .db
            .execute(
                "INSERT INTO message_bodies(message_id, raw_sha256, raw_size, plain_text, sanitizer_version, links, remote_images_blocked, truncated, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, 1, '[]', 0, 0, '2026-01-01T00:00:00.000Z')",
                params![message_id, sha, size, text],
            )
            .unwrap();
    }

    #[test]
    fn purge_removes_old_cached_mail_and_keeps_what_this_device_must_not_drop() {
        let (_directory, mut storage) = open();
        seed(&storage);
        let old_blob = storage.blobs.put(b"old raw mime").unwrap();
        let shared_blob = storage.blobs.put(b"shared raw mime").unwrap();
        insert_body(
            &storage,
            "old",
            &old_blob.sha256,
            old_blob.size as i64,
            "old text",
        );
        insert_body(
            &storage,
            "shared-old",
            &shared_blob.sha256,
            shared_blob.size as i64,
            "aaaa",
        );
        insert_body(
            &storage,
            "shared-new",
            &shared_blob.sha256,
            shared_blob.size as i64,
            "bb",
        );

        let usage = storage.mail_storage_usage().unwrap();
        let account = usage
            .accounts
            .iter()
            .find(|row| row.account_id == "account")
            .unwrap();
        let other = usage
            .accounts
            .iter()
            .find(|row| row.account_id == "other")
            .unwrap();
        let shared = shared_blob.size;
        let old = old_blob.size;
        // "old text" is 8 bytes and "aaaa" is 4. The shared file is counted once per account.
        assert_eq!(account.bytes, old + shared + 12);
        assert_eq!(other.bytes, shared + 2);
        assert_eq!(usage.total_bytes, old + shared + 14);

        let report = storage
            .purge_expired_local_mail(None, "2026-01-01")
            .unwrap();
        assert!(report.removed >= 2);
        assert!(report.bodies >= 1);
        let left: Vec<String> = storage
            .db
            .prepare("SELECT id FROM messages ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(left.contains(&"fresh".to_owned()));
        assert!(left.contains(&"owned".to_owned()));
        assert!(left.contains(&"local-mail".to_owned()));
        assert!(left.contains(&"pending".to_owned()));
        assert!(left.contains(&"shared-new".to_owned()));
        assert!(!left.iter().any(|id| id == "old" || id == "shared-old"));
        let skips: i64 = storage
            .db
            .query_row(
                "SELECT count(*) FROM local_retention_skips WHERE folder_id = 'inbox'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(skips >= 2);
        storage.collect_retired_blobs().unwrap();
        assert!(storage.blobs.read(&old_blob).is_err());
        assert!(storage.blobs.read(&shared_blob).is_ok());
    }

    #[test]
    fn widening_retention_drops_skips_that_are_inside_the_new_window() {
        let (_directory, mut storage) = open();
        seed(&storage);
        storage
            .db
            .execute_batch(
                "INSERT INTO local_retention_skips(folder_id, uid_validity, uid, received_at) VALUES
                    ('inbox', 10, 40, '2024-06-01T00:00:00.000Z'),
                    ('inbox', 10, 41, '2023-01-01T00:00:00.000Z');",
            )
            .unwrap();
        let cutoff = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        storage.clear_retention_skips(Some(cutoff)).unwrap();
        let left: Vec<i64> = storage
            .db
            .prepare("SELECT uid FROM local_retention_skips ORDER BY uid")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(left, vec![41]);
        storage.clear_retention_skips(None).unwrap();
        let none: i64 = storage
            .db
            .query_row("SELECT count(*) FROM local_retention_skips", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(none, 0);
        assert_eq!(
            LocalRetention::All.history_target(
                crate::settings::SyncWindow::All,
                NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()
            ),
            "all"
        );
    }
}

//! Folder list cache. Rows are scoped to the account's current mailbox source,
//! so a server change never shows folders that belong to the old server.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::messages::{
    archived_sql, blocked_sql, in_main_list_sql, snoozed_sql, verification_code_cutoff,
};
use super::{Storage, encode};
use crate::error::{AppError, ErrorCode};
use crate::mail::{Folder, FolderOrigin, FolderRole, ServerFolderMessages};
use crate::sync::folders::FolderRecord;

pub(crate) struct StoredFolderPath {
    pub account_id: String,
    pub mailbox_source_id: String,
    pub remote_name: String,
    pub delimiter: Option<String>,
    pub origin: String,
}

fn role_text(role: FolderRole) -> &'static str {
    match role {
        FolderRole::Inbox => "inbox",
        FolderRole::Sent => "sent",
        FolderRole::Drafts => "drafts",
        FolderRole::Archive => "archive",
        FolderRole::Junk => "junk",
        FolderRole::Trash => "trash",
        FolderRole::Other => "other",
    }
}

pub(super) fn role_from_text(text: &str) -> FolderRole {
    match text {
        "inbox" => FolderRole::Inbox,
        "sent" => FolderRole::Sent,
        "drafts" => FolderRole::Drafts,
        "archive" => FolderRole::Archive,
        "junk" => FolderRole::Junk,
        "trash" => FolderRole::Trash,
        _ => FolderRole::Other,
    }
}

impl Storage {
    /// Replaces an account's folder list with a fresh server listing.
    ///
    /// Folders keep their local id across syncs when the server name is
    /// unchanged. Returns `false` and writes nothing when the account is gone
    /// or now points at a different server than the listing came from.
    pub fn replace_folders(
        &mut self,
        account_id: &str,
        mailbox_source_id: &str,
        records: &[FolderRecord],
        synced_at: &str,
    ) -> Result<bool, AppError> {
        let tx = self.db.transaction()?;
        let current: Option<String> = tx
            .query_row(
                "SELECT mailbox_source_id FROM accounts WHERE id = ?1",
                [account_id],
                |row| row.get(0),
            )
            .optional()?;
        if current.as_deref() != Some(mailbox_source_id) {
            return Ok(false);
        }

        let mut ids: HashMap<String, String> = {
            let mut query = tx.prepare(
                "SELECT remote_name, id FROM folders
                 WHERE account_id = ?1 AND mailbox_source_id = ?2 AND origin = 'remote'",
            )?;
            query
                .query_map([account_id, mailbox_source_id], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?
                .collect::<Result<_, _>>()?
        };
        for record in records {
            ids.entry(record.remote_name.clone())
                .or_insert_with(|| Uuid::new_v4().to_string());
        }

        super::bodies::retire_folder_blobs_where(
            &tx,
            "f.account_id = ?1 AND f.mailbox_source_id <> ?2 AND f.origin = 'remote'",
            params![account_id, mailbox_source_id],
            "replace_folders_source",
            synced_at,
        )?;
        tx.execute(
            "DELETE FROM folders WHERE account_id = ?1 AND mailbox_source_id <> ?2 AND origin = 'remote'",
            [account_id, mailbox_source_id],
        )?;
        {
            let mut existing = tx.prepare(
                "SELECT remote_name FROM folders
                 WHERE account_id = ?1 AND mailbox_source_id = ?2 AND origin = 'remote'",
            )?;
            let stale: Vec<String> = existing
                .query_map([account_id, mailbox_source_id], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()?
                .into_iter()
                .filter(|name| !records.iter().any(|record| &record.remote_name == name))
                .collect();
            for name in stale {
                super::bodies::retire_folder_blobs_where(
                    &tx,
                    "f.account_id = ?1 AND f.mailbox_source_id = ?2 AND f.remote_name = ?3 AND f.origin = 'remote'",
                    params![account_id, mailbox_source_id, name],
                    "replace_folders_removed",
                    synced_at,
                )?;
                tx.execute(
                    "DELETE FROM folders WHERE account_id = ?1 AND mailbox_source_id = ?2 AND remote_name = ?3 AND origin = 'remote'",
                    params![account_id, mailbox_source_id, name],
                )?;
            }
        }

        let mut upsert = tx.prepare(
            "INSERT INTO folders (id, account_id, mailbox_source_id, remote_name, parent_id, name, delimiter, role, selectable, attributes, unread_count, total_count, uid_next, uid_validity, synced_at, origin)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 'remote')
             ON CONFLICT (account_id, mailbox_source_id, remote_name) DO UPDATE SET
               parent_id = excluded.parent_id, name = excluded.name, delimiter = excluded.delimiter, role = excluded.role,
               selectable = excluded.selectable, attributes = excluded.attributes,
               unread_count = CASE WHEN ?16 THEN excluded.unread_count ELSE folders.unread_count END,
               total_count = CASE WHEN ?16 THEN excluded.total_count ELSE folders.total_count END,
               uid_next = CASE WHEN ?16 THEN excluded.uid_next ELSE folders.uid_next END,
               uid_validity = CASE WHEN ?16 THEN excluded.uid_validity ELSE folders.uid_validity END,
               synced_at = CASE WHEN ?16 THEN excluded.synced_at ELSE folders.synced_at END
             WHERE folders.origin = 'remote'",
        )?;
        for record in records {
            let status = record.status.filter(|_| record.selectable);
            upsert.execute(params![
                ids[&record.remote_name],
                account_id,
                mailbox_source_id,
                record.remote_name,
                record
                    .parent_remote_name
                    .as_ref()
                    .map(|parent| &ids[parent]),
                record.name,
                record.delimiter,
                role_text(record.role),
                record.selectable,
                encode(&record.attributes)?,
                status.map_or(0, |status| status.unseen),
                status.map_or(0, |status| status.messages),
                status.and_then(|status| status.uid_next),
                status.and_then(|status| status.uid_validity),
                // `synced_at` is the last successful counts observation. An
                // empty value marks LIST-only discoveries whose zero storage
                // defaults are not verified server counts. Existing versions
                // only stored selectable folders after STATUS had succeeded.
                if status.is_some() { synced_at } else { "" },
                status.is_some(),
            ])?;
        }
        drop(upsert);
        tx.commit()?;
        Ok(true)
    }

    /// Server path of one stored folder, used when creating a child on that server.
    pub fn stored_folder_path(&self, folder_id: &str) -> Result<StoredFolderPath, AppError> {
        self.db
            .query_row(
                "SELECT account_id, mailbox_source_id, remote_name, delimiter, origin
                 FROM folders WHERE id = ?1",
                [folder_id],
                |row| {
                    Ok(StoredFolderPath {
                        account_id: row.get(0)?,
                        mailbox_source_id: row.get(1)?,
                        remote_name: row.get(2)?,
                        delimiter: row.get(3)?,
                        origin: row.get(4)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound))
    }

    /// Local id of a remote folder with this server name, exact match first.
    pub fn remote_folder_id(
        &self,
        account_id: &str,
        mailbox_source_id: &str,
        remote_name: &str,
    ) -> Result<Option<String>, AppError> {
        let exact: Option<String> = self
            .db
            .query_row(
                "SELECT id FROM folders
                 WHERE account_id = ?1 AND mailbox_source_id = ?2 AND origin = 'remote' AND remote_name = ?3",
                params![account_id, mailbox_source_id, remote_name],
                |row| row.get(0),
            )
            .optional()?;
        if exact.is_some() {
            return Ok(exact);
        }
        self.db
            .query_row(
                "SELECT id FROM folders
                 WHERE account_id = ?1 AND mailbox_source_id = ?2 AND origin = 'remote'
                   AND remote_name = ?3 COLLATE NOCASE",
                params![account_id, mailbox_source_id, remote_name],
                |row| row.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    /// Folders cached for the account's current server, in no particular order.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn mail_folders(&self, account_id: &str) -> Result<Vec<Folder>, AppError> {
        self.mail_folders_with_options(account_id, false)
    }

    /// Like [`Self::mail_folders`]; when `main_list_only` is true, Inbox
    /// `unread_count` excludes folded non-main-list messages.
    pub fn mail_folders_with_options(
        &self,
        account_id: &str,
        main_list_only: bool,
    ) -> Result<Vec<Folder>, AppError> {
        let mut query = self.db.prepare_cached(
            "SELECT f.id, f.parent_id, f.name, f.role, f.selectable, f.unread_count, f.total_count,
             (f.selectable = 1 AND (f.origin = 'local' OR f.synced_at <> '')),
             a.mailbox_source_id,
             f.origin
             FROM folders f JOIN accounts a ON a.id = f.account_id AND a.mailbox_source_id = f.mailbox_source_id
             WHERE f.account_id = ?1",
        )?;
        let rows: Vec<(Folder, String)> = query
            .query_map([account_id], |row| {
                Ok((
                    Folder {
                        id: row.get(0)?,
                        account_id: account_id.to_owned(),
                        parent_id: row.get(1)?,
                        name: row.get(2)?,
                        role: role_from_text(&row.get::<_, String>(3)?),
                        selectable: row.get(4)?,
                        unread_count: row.get(5)?,
                        total_count: row.get(6)?,
                        counts_known: row.get(7)?,
                        archived_count: 0,
                        archived_unread_count: 0,
                        snoozed_count: None,
                        snoozed_unread_count: None,
                        origin: FolderOrigin::from_db_str(&row.get::<_, String>(9)?)
                            .unwrap_or(FolderOrigin::Remote),
                    },
                    row.get(8)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        let has_archives = match rows.first() {
            Some((_, source_id)) => self
                .db
                .prepare_cached(
                    "SELECT EXISTS (SELECT 1 FROM message_archives WHERE account_id = ?1 AND mailbox_source_id = ?2)",
                )?
                .query_row(params![account_id, source_id], |row| row.get::<_, bool>(0))?,
            None => false,
        };
        let has_snoozes = match rows.first() {
            Some((_, source_id)) => self
                .db
                .prepare_cached(
                    "SELECT EXISTS (SELECT 1 FROM message_snoozes WHERE account_id = ?1 AND mailbox_source_id = ?2 AND snoozed_until IS NOT NULL)",
                )?
                .query_row(params![account_id, source_id], |row| row.get::<_, bool>(0))?,
            None => false,
        };
        let has_blocked: bool = self
            .db
            .prepare_cached("SELECT EXISTS (SELECT 1 FROM sender_rules WHERE is_blocked = 1)")?
            .query_row([], |row| row.get(0))?;
        if !has_archives && !has_snoozes && !has_blocked && !main_list_only {
            return Ok(rows.into_iter().map(|(folder, _)| folder).collect());
        }
        let mut archived_counts = if has_archives {
            Some(self.db.prepare_cached(
                "SELECT COUNT(*), COALESCE(SUM(CASE WHEN is_read = 0 THEN 1 ELSE 0 END), 0) FROM (
                   SELECT m.is_read
                   FROM message_archives r
                   CROSS JOIN messages m ON m.account_id = r.account_id
                        AND m.message_id_header = substr(r.archive_key, 3)
                   WHERE r.account_id = ?1 AND r.mailbox_source_id = ?2
                     AND r.archive_key GLOB 'm:*' AND r.archive_key <> 'm:'
                     AND m.mailbox_source_id = r.mailbox_source_id
                     AND m.folder_id = ?3 AND m.remote_state = 'present'
                     AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
                     AND NOT EXISTS (SELECT 1 FROM sender_rules sr WHERE sr.address = lower(m.from_address) AND sr.is_blocked = 1)
                   UNION ALL
                   SELECT m.is_read
                   FROM message_archives r
                   CROSS JOIN messages m ON m.id = substr(r.archive_key, 3)
                   WHERE r.account_id = ?1 AND r.mailbox_source_id = ?2
                     AND r.archive_key GLOB 'i:*'
                     AND COALESCE(m.message_id_header, '') = ''
                     AND m.account_id = r.account_id AND m.mailbox_source_id = r.mailbox_source_id
                     AND m.folder_id = ?3 AND m.remote_state = 'present'
                     AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
                     AND NOT EXISTS (SELECT 1 FROM sender_rules sr WHERE sr.address = lower(m.from_address) AND sr.is_blocked = 1)
                 )",
            )?)
        } else {
            None
        };
        let mut snoozed_counts = if has_snoozes {
            Some(self.db.prepare_cached(
                "SELECT COUNT(*), COALESCE(SUM(CASE WHEN is_read = 0 THEN 1 ELSE 0 END), 0) FROM (
                   SELECT m.is_read
                   FROM message_snoozes s
                   CROSS JOIN messages m ON m.account_id = s.account_id
                        AND m.message_id_header = substr(s.archive_key, 3)
                   WHERE s.account_id = ?1 AND s.mailbox_source_id = ?2
                     AND s.snoozed_until IS NOT NULL
                     AND s.archive_key GLOB 'm:*' AND s.archive_key <> 'm:'
                     AND m.mailbox_source_id = s.mailbox_source_id
                     AND m.folder_id = ?3 AND m.remote_state = 'present'
                     AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
                     AND NOT EXISTS (SELECT 1 FROM message_moves v WHERE v.message_id = m.id)
                     AND NOT EXISTS (SELECT 1 FROM sender_rules sr WHERE sr.address = lower(m.from_address) AND sr.is_blocked = 1)
                   UNION ALL
                   SELECT m.is_read
                   FROM message_snoozes s
                   CROSS JOIN messages m ON m.id = substr(s.archive_key, 3)
                   WHERE s.account_id = ?1 AND s.mailbox_source_id = ?2
                     AND s.snoozed_until IS NOT NULL
                     AND s.archive_key GLOB 'i:*'
                     AND COALESCE(m.message_id_header, '') = ''
                     AND m.account_id = s.account_id AND m.mailbox_source_id = s.mailbox_source_id
                     AND m.folder_id = ?3 AND m.remote_state = 'present'
                     AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
                     AND NOT EXISTS (SELECT 1 FROM message_moves v WHERE v.message_id = m.id)
                     AND NOT EXISTS (SELECT 1 FROM sender_rules sr WHERE sr.address = lower(m.from_address) AND sr.is_blocked = 1)
                 )",
            )?)
        } else {
            None
        };
        let mut blocked_unread_stmt = if has_blocked {
            Some(self.db.prepare_cached(
                "SELECT COUNT(*) FROM messages m
                 WHERE m.account_id = ?1 AND m.mailbox_source_id = ?2
                   AND m.is_read = 0 AND m.remote_state = 'present'
                   AND COALESCE((SELECT v.target_folder_id FROM message_moves v WHERE v.message_id = m.id), m.folder_id) = ?3
                   AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
                   AND EXISTS (SELECT 1 FROM sender_rules sr WHERE sr.address = lower(m.from_address) AND sr.is_blocked = 1)",
            )?)
        } else {
            None
        };
        let code_cutoff = main_list_only.then(verification_code_cutoff);
        let mut folded_unread_stmt = if main_list_only {
            Some(self.db.prepare(&format!(
                "SELECT COUNT(*)
                 FROM messages m
                 JOIN accounts a ON a.id = m.account_id AND a.mailbox_source_id = m.mailbox_source_id
                 JOIN folders f ON f.id = COALESCE((SELECT v.target_folder_id FROM message_moves v WHERE v.message_id = m.id), m.folder_id)
                      AND f.account_id = m.account_id AND f.mailbox_source_id = m.mailbox_source_id
                 WHERE m.account_id = ?1 AND m.mailbox_source_id = ?2
                   AND m.is_read = 0 AND m.remote_state = 'present'
                   AND f.id = ?3 AND f.role = 'inbox'
                   AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
                   AND NOT {}
                   AND NOT {}
                   AND NOT {}
                   AND NOT {}",
                archived_sql!(),
                snoozed_sql!(),
                blocked_sql!(),
                in_main_list_sql!(),
            ))?)
        } else {
            None
        };
        let mut folders = Vec::with_capacity(rows.len());
        for (mut folder, source_id) in rows {
            if folder.role == FolderRole::Inbox {
                if let Some(stmt) = archived_counts.as_mut() {
                    let (archived_count, archived_unread): (u32, u32) = stmt
                        .query_row(params![account_id, source_id, folder.id], |row| {
                            Ok((row.get(0)?, row.get(1)?))
                        })?;
                    folder.archived_count = archived_count;
                    folder.archived_unread_count = archived_unread;
                    folder.unread_count = folder.unread_count.saturating_sub(archived_unread);
                }
                if let Some(stmt) = snoozed_counts.as_mut() {
                    let (snoozed_count, snoozed_unread): (u32, u32) = stmt
                        .query_row(params![account_id, source_id, folder.id], |row| {
                            Ok((row.get(0)?, row.get(1)?))
                        })?;
                    folder.snoozed_count = (snoozed_count > 0).then_some(snoozed_count);
                    folder.snoozed_unread_count = (snoozed_unread > 0).then_some(snoozed_unread);
                    folder.unread_count = folder.unread_count.saturating_sub(snoozed_unread);
                }
            }
            if matches!(
                folder.role,
                FolderRole::Inbox | FolderRole::Archive | FolderRole::Other
            ) && let Some(stmt) = blocked_unread_stmt.as_mut()
            {
                let blocked_unread: u32 =
                    stmt.query_row(params![account_id, source_id, folder.id], |row| row.get(0))?;
                folder.unread_count = folder.unread_count.saturating_sub(blocked_unread);
            }
            if folder.role == FolderRole::Inbox
                && let (Some(stmt), Some(cutoff)) = (folded_unread_stmt.as_mut(), &code_cutoff)
            {
                let folded_unread: u32 = stmt
                    .query_row(params![account_id, source_id, folder.id, cutoff], |row| {
                        row.get(0)
                    })?;
                folder.unread_count = folder.unread_count.saturating_sub(folded_unread);
            }
            folders.push(folder);
        }
        Ok(folders)
    }
}

/// One present message whose UID can be paired with a server `COPYUID`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FolderMessageRef {
    pub id: String,
    pub uid: u32,
}

/// A remote folder that may be deleted, and where its mail can go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ServerFolderDeletePlan {
    pub folder_id: String,
    pub account_id: String,
    pub mailbox_source_id: String,
    pub remote_name: String,
    pub messages: Vec<FolderMessageRef>,
    pub target_folder_id: Option<String>,
    pub target_remote_name: Option<String>,
}

impl Storage {
    /// Checks that a user-created remote folder can be deleted. System folders,
    /// local folders, folders with children, and folders whose mail is already
    /// being deleted or moved are refused. `Empty` is refused when this device
    /// already has messages in the folder; the server is checked again later.
    pub(crate) fn plan_server_folder_delete(
        &self,
        folder_id: &str,
        action: &ServerFolderMessages,
    ) -> Result<ServerFolderDeletePlan, AppError> {
        let folder: Option<(String, String, String, String, i64)> = self
            .db
            .query_row(
                "SELECT account_id, mailbox_source_id, remote_name, role, selectable
                 FROM folders WHERE id = ?1 AND origin = 'remote'",
                [folder_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((account_id, mailbox_source_id, remote_name, role, _selectable)) = folder else {
            return Err(AppError::new(ErrorCode::NotFound));
        };
        if role != "other" {
            return Err(AppError::new(ErrorCode::Unsupported));
        }
        let children: i64 = self.db.query_row(
            "SELECT COUNT(*) FROM folders WHERE parent_id = ?1",
            [folder_id],
            |row| row.get(0),
        )?;
        if children > 0 {
            return Err(AppError::validation("folder.children"));
        }
        let (deleting, moving): (bool, bool) = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM message_deletions d JOIN messages m ON m.id = d.message_id
                            WHERE m.folder_id = ?1),
                    EXISTS(SELECT 1 FROM message_moves v JOIN messages m ON m.id = v.message_id
                            WHERE m.folder_id = ?1)",
            [folder_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if deleting {
            return Err(AppError::new(ErrorCode::AlreadyDeleting));
        }
        if moving {
            return Err(AppError::new(ErrorCode::AlreadyMoving));
        }
        let messages = {
            let mut statement = self.db.prepare(
                "SELECT id, uid FROM messages
                 WHERE folder_id = ?1 AND remote_state = 'present' AND uid > 0",
            )?;
            let rows = statement
                .query_map([folder_id], |row| {
                    Ok(FolderMessageRef {
                        id: row.get(0)?,
                        uid: row.get(1)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        if matches!(action, ServerFolderMessages::Empty) && !messages.is_empty() {
            return Err(AppError::validation("folder.messages"));
        }
        let (target_folder_id, target_remote_name) =
            if let ServerFolderMessages::Move { target_folder_id } = action {
                let target = self.server_move_target(
                    &account_id,
                    &mailbox_source_id,
                    folder_id,
                    target_folder_id,
                )?;
                (Some(target_folder_id.clone()), Some(target))
            } else {
                (None, None)
            };
        Ok(ServerFolderDeletePlan {
            folder_id: folder_id.to_owned(),
            account_id,
            mailbox_source_id,
            remote_name,
            messages,
            target_folder_id,
            target_remote_name,
        })
    }

    /// A selectable remote folder of the same account that is not this folder
    /// and not under it.
    fn server_move_target(
        &self,
        account_id: &str,
        mailbox_source_id: &str,
        folder_id: &str,
        target_folder_id: &str,
    ) -> Result<String, AppError> {
        if target_folder_id == folder_id {
            return Err(AppError::validation("folder.target"));
        }
        let target: Option<(String, String, i64)> = self
            .db
            .query_row(
                "SELECT remote_name, role, selectable FROM folders
                 WHERE id = ?1 AND account_id = ?2 AND mailbox_source_id = ?3 AND origin = 'remote'",
                params![target_folder_id, account_id, mailbox_source_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((remote_name, _role, selectable)) = target else {
            return Err(AppError::validation("folder.target"));
        };
        if selectable == 0 || remote_name.is_empty() {
            return Err(AppError::validation("folder.target"));
        }
        let descendant: bool = self.db.query_row(
            "WITH RECURSIVE sub(id, depth) AS (
                 SELECT ?1, 0
                 UNION ALL
                 SELECT f.id, sub.depth + 1 FROM folders f JOIN sub ON f.parent_id = sub.id
                 WHERE sub.depth < 40
             )
             SELECT EXISTS(SELECT 1 FROM sub WHERE id = ?2)",
            params![folder_id, target_folder_id],
            |row| row.get(0),
        )?;
        if descendant {
            return Err(AppError::validation("folder.target"));
        }
        Ok(remote_name)
    }

    /// Points moved messages at their new folder, then drops the deleted folder
    /// from the local tree. `records` is a fresh `LIST`; when it is missing,
    /// only this folder row is removed. `delete_local` is false when the server
    /// still has the mailbox and only the messages that already moved should
    /// change folders.
    pub(crate) fn finish_server_folder_delete(
        &mut self,
        plan: &ServerFolderDeletePlan,
        moved: &[(u32, u32, u32)],
        records: Option<&[FolderRecord]>,
        delete_local: bool,
    ) -> Result<(), AppError> {
        let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let tx = self.db.transaction()?;
        retarget_moved(&tx, plan, moved, &stamp)?;
        tx.commit()?;
        if let Some(records) = records {
            self.replace_folders(&plan.account_id, &plan.mailbox_source_id, records, &stamp)?;
        }
        if delete_local {
            let still_there: bool = self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE id = ?1 AND account_id = ?2
                               AND mailbox_source_id = ?3 AND origin = 'remote')",
                params![plan.folder_id, plan.account_id, plan.mailbox_source_id],
                |row| row.get(0),
            )?;
            if still_there
                && (records.is_none()
                    || records.is_some_and(|records| {
                        !records
                            .iter()
                            .any(|record| record.remote_name == plan.remote_name)
                    }))
            {
                let tx = self.db.transaction()?;
                super::bodies::retire_folder_blobs_where(
                    &tx,
                    "f.id = ?1",
                    params![plan.folder_id],
                    "server_folder_deleted",
                    &stamp,
                )?;
                tx.execute("DELETE FROM folders WHERE id = ?1", [&plan.folder_id])?;
                tx.commit()?;
            }
        }
        Ok(())
    }
}

fn retarget_moved(
    tx: &rusqlite::Transaction<'_>,
    plan: &ServerFolderDeletePlan,
    moved: &[(u32, u32, u32)],
    stamp: &str,
) -> Result<(), AppError> {
    let Some(target_folder) = plan.target_folder_id.as_deref() else {
        return Ok(());
    };
    let mut by_uid: HashMap<u32, Option<String>> = HashMap::new();
    for message in &plan.messages {
        by_uid
            .entry(message.uid)
            .and_modify(|slot| *slot = None)
            .or_insert_with(|| Some(message.id.clone()));
    }
    let role: Option<String> = tx
        .query_row(
            "SELECT role FROM folders WHERE id = ?1",
            [target_folder],
            |row| row.get(0),
        )
        .optional()?;
    let Some(role) = role else {
        return Ok(());
    };
    let cursor: Option<u32> = tx
        .query_row(
            "SELECT uid_validity FROM folder_sync_cursors WHERE folder_id = ?1",
            [target_folder],
            |row| row.get(0),
        )
        .optional()?;
    let mut used = HashSet::new();
    for &(source_uid, destination_uid, uid_validity) in moved {
        if destination_uid == 0 || !used.insert((uid_validity, destination_uid)) {
            continue;
        }
        if cursor.is_some_and(|known| known != uid_validity) {
            continue;
        }
        let Some(Some(message_id)) = by_uid.get(&source_uid) else {
            continue;
        };
        tx.execute(
            "DELETE FROM messages WHERE folder_id = ?1 AND uid_validity = ?2 AND uid = ?3 AND id <> ?4",
            params![target_folder, uid_validity, destination_uid, message_id],
        )?;
        tx.execute(
            "UPDATE messages SET folder_id = ?2, uid_validity = ?3, uid = ?4,
                    remote_state = 'present', updated_at = ?5
             WHERE id = ?1",
            params![
                message_id,
                target_folder,
                uid_validity,
                destination_uid,
                stamp
            ],
        )?;
        if role == "inbox" {
            super::moves::clear_archive(tx, message_id)?;
        } else {
            super::snoozes::clear_orphaned_for_message(tx, message_id)?;
        }
        super::search_index::refresh_message(tx, message_id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::error::ErrorCode;
    use crate::mail::ServerFolderMessages;

    fn store() -> (TempDir, Storage) {
        let directory = TempDir::new().unwrap();
        let storage = Storage::open(directory.path()).unwrap();
        storage
            .db
            .execute_batch(
                "INSERT INTO accounts (id, revision, display_name, email_address, mailbox_source_id,
                     mail_backend, protocol_kind, created_at, updated_at)
                 VALUES ('acc', 1, 'Work', 'work@example.test', 'src', 'imapSmtp', 'imapSmtp',
                     '2026-11-01T00:00:00.000Z', '2026-11-01T00:00:00.000Z');
                 INSERT INTO folders (id, account_id, mailbox_source_id, remote_name, parent_id, name, delimiter,
                     role, selectable, attributes, unread_count, total_count, synced_at, origin)
                 VALUES
                     ('inbox', 'acc', 'src', 'INBOX', NULL, 'Inbox', '/', 'inbox', 1, '[]', 0, 1, '2026-11-01T00:00:00.000Z', 'remote'),
                     ('custom', 'acc', 'src', 'INBOX/a', 'inbox', 'a', '/', 'other', 1, '[]', 0, 1, '2026-11-01T00:00:00.000Z', 'remote'),
                     ('child', 'acc', 'src', 'INBOX/a/b', 'custom', 'b', '/', 'other', 1, '[]', 0, 0, '2026-11-01T00:00:00.000Z', 'remote');
                 INSERT INTO messages (id, account_id, mailbox_source_id, folder_id, uid_validity, uid,
                     subject, from_address, to_addresses, cc_addresses, reply_to_addresses, received_at,
                     is_read, is_flagged, flags, has_attachment, remote_state, updated_at,
                     sync_link_state, body_retention, body_state)
                 VALUES ('msg', 'acc', 'src', 'custom', 4, 7, 'Hello', 'a@example.test', '[]', '[]', '[]',
                     '2026-11-01T09:00:00.000Z', 0, 0, '[]', 0, 'present', '2026-11-01T09:00:00.000Z',
                     'linked', 'cache', 'missing');",
            )
            .unwrap();
        (directory, storage)
    }

    #[test]
    fn a_system_folder_and_a_folder_with_children_cannot_be_deleted() {
        let (_directory, storage) = store();
        assert_eq!(
            storage
                .plan_server_folder_delete("inbox", &ServerFolderMessages::Empty)
                .unwrap_err()
                .code,
            ErrorCode::Unsupported
        );
        assert_eq!(
            storage
                .plan_server_folder_delete("custom", &ServerFolderMessages::Delete)
                .unwrap_err()
                .field
                .as_deref(),
            Some("folder.children")
        );
    }

    #[test]
    fn emptying_a_folder_that_has_mail_asks_what_to_do_and_a_move_retargets_it() {
        let (_directory, mut storage) = store();
        storage
            .db
            .execute("DELETE FROM folders WHERE id = 'child'", [])
            .unwrap();
        assert_eq!(
            storage
                .plan_server_folder_delete("custom", &ServerFolderMessages::Empty)
                .unwrap_err()
                .field
                .as_deref(),
            Some("folder.messages")
        );
        let plan = storage
            .plan_server_folder_delete(
                "custom",
                &ServerFolderMessages::Move {
                    target_folder_id: "inbox".to_owned(),
                },
            )
            .unwrap();
        assert_eq!(plan.target_remote_name.as_deref(), Some("INBOX"));
        assert_eq!(plan.messages.len(), 1);
        storage
            .finish_server_folder_delete(&plan, &[(7, 40, 9)], None, true)
            .unwrap();
        let (folder, uid, validity): (String, u32, u32) = storage
            .db
            .query_row(
                "SELECT folder_id, uid, uid_validity FROM messages WHERE id = 'msg'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!((folder.as_str(), uid, validity), ("inbox", 40, 9));
        let gone: bool = storage
            .db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM folders WHERE id = 'custom')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!gone);
    }
}

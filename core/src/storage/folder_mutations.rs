use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::{
    AppError,
    mail::{Folder, ServerFolderRemoval},
};

use super::{ServerFolderDeletePlan, Storage};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Create,
    Delete,
}

#[derive(Clone, Debug)]
pub(crate) struct Pending {
    pub id: String,
    pub mailbox_source_id: String,
    pub kind: Kind,
    pub remote_name: String,
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl Storage {
    pub(crate) fn enqueue_create(
        &mut self,
        account_id: &str,
        mailbox_source_id: &str,
        remote_name: &str,
        parent_id: Option<&str>,
        name: &str,
    ) -> Result<Folder, AppError> {
        let id = Uuid::new_v4().to_string();
        let mutation_id = Uuid::new_v4().to_string();
        let stamp = now();
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO server_folder_mutations
             (id, account_id, mailbox_source_id, folder_id, kind, remote_name, parent_id, name, state, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'create', ?5, ?6, ?7, 'pending', ?8, ?8)",
            params![mutation_id, account_id, mailbox_source_id, id, remote_name, parent_id, name, stamp],
        )?;
        tx.execute(
            "INSERT INTO folders
             (id, account_id, mailbox_source_id, remote_name, parent_id, name, delimiter, role,
              selectable, attributes, unread_count, total_count, uid_next, uid_validity, synced_at, origin,
              mutation_id, local_state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, 'other', 1, '[]', 0, 0, NULL, NULL, '', 'remote', ?7, 'pending_create')",
            params![id, account_id, mailbox_source_id, remote_name, parent_id, name, mutation_id],
        )?;
        tx.commit()?;
        self.mail_folders(account_id)?
            .into_iter()
            .find(|folder| folder.id == id)
            .ok_or_else(|| AppError::new(crate::ErrorCode::NotFound))
    }

    pub(crate) fn enqueue_empty_delete(
        &mut self,
        plan: &ServerFolderDeletePlan,
    ) -> Result<ServerFolderRemoval, AppError> {
        let mutation_id = Uuid::new_v4().to_string();
        let stamp = now();
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO server_folder_mutations
             (id, account_id, mailbox_source_id, folder_id, kind, remote_name, name, state, created_at, updated_at)
             SELECT ?1, account_id, mailbox_source_id, id, 'delete', remote_name, name, 'pending', ?2, ?2
             FROM folders WHERE id = ?3",
            params![mutation_id, stamp, plan.folder_id],
        )?;
        tx.execute(
            "UPDATE folders SET mutation_id = ?1, local_state = 'pending_delete' WHERE id = ?2",
            params![mutation_id, plan.folder_id],
        )?;
        tx.commit()?;
        Ok(ServerFolderRemoval {
            folder_id: plan.folder_id.clone(),
            deleted_messages: 0,
            moved_messages: 0,
            target_folder_id: None,
        })
    }

    pub(crate) fn claim(&mut self, account_id: &str) -> Result<Option<Pending>, AppError> {
        let tx = self.db.transaction()?;
        let row: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT id, mailbox_source_id, kind, remote_name
                 FROM server_folder_mutations
                 WHERE account_id = ?1 AND state = 'pending'
                 ORDER BY created_at LIMIT 1",
                [account_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((id, source, kind, remote_name)) = row else {
            return Ok(None);
        };
        tx.execute(
            "UPDATE server_folder_mutations SET state = 'running', attempts = attempts + 1, updated_at = ?1
             WHERE id = ?2 AND state = 'pending'",
            params![now(), id],
        )?;
        tx.commit()?;
        Ok(Some(Pending {
            id,
            mailbox_source_id: source,
            kind: if kind == "create" {
                Kind::Create
            } else {
                Kind::Delete
            },
            remote_name,
        }))
    }

    pub(crate) fn rollback(&mut self, mutation_id: &str, error: &str) -> Result<(), AppError> {
        let tx = self.db.transaction()?;
        let row: Option<String> = tx
            .query_row(
                "SELECT kind FROM server_folder_mutations WHERE id = ?1",
                [mutation_id],
                |row| row.get(0),
            )
            .optional()?;
        let attempts: i64 = tx
            .query_row(
                "SELECT attempts FROM server_folder_mutations WHERE id = ?1",
                [mutation_id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if attempts >= 5 {
            if row.as_deref() == Some("create") {
                tx.execute(
                    "DELETE FROM folders WHERE mutation_id = ?1 AND local_state = 'pending_create'",
                    [mutation_id],
                )?;
            } else if row.as_deref() == Some("delete") {
                tx.execute("UPDATE folders SET mutation_id = NULL, local_state = 'synced' WHERE mutation_id = ?1", [mutation_id])?;
            }
        }
        tx.execute(
            "UPDATE server_folder_mutations SET state = CASE WHEN attempts >= 5 THEN 'failed' ELSE 'pending' END,
             last_error = ?1, updated_at = ?2 WHERE id = ?3",
            params![error, now(), mutation_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn ack(&mut self, mutation_id: &str) -> Result<(), AppError> {
        let tx = self.db.transaction()?;
        let kind: Option<String> = tx
            .query_row(
                "SELECT kind FROM server_folder_mutations WHERE id = ?1 AND state = 'running'",
                [mutation_id],
                |row| row.get(0),
            )
            .optional()?;
        if kind.as_deref() == Some("create") {
            tx.execute("UPDATE folders SET mutation_id = NULL, local_state = 'synced' WHERE mutation_id = ?1", [mutation_id])?;
        } else if kind.as_deref() == Some("delete") {
            tx.execute("DELETE FROM folders WHERE mutation_id = ?1", [mutation_id])?;
        }
        tx.execute(
            "DELETE FROM server_folder_mutations WHERE id = ?1",
            [mutation_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn recover_running(&mut self) -> Result<(), AppError> {
        self.db.execute(
            "UPDATE server_folder_mutations SET state = 'pending' WHERE state = 'running'",
            [],
        )?;
        Ok(())
    }
}

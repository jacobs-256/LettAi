//! Saved mail rules and the moment they act on a message.
//!
//! A rule never runs during the first download of a folder. Sync calls
//! [`Storage::apply_arrived_rules`] only for mail that arrived after that
//! folder already had a watermark. The user can also run one rule on mail
//! already stored.

use chrono::{DateTime, Duration, Utc};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use crate::{
    AppError, ErrorCode,
    accounts::backend::MailBackend,
    mail::{
        MailAddress, MailRule, MailRuleRun, RuleAction, RuleCondition, RuleMatch,
        SaveMailRuleRequest,
        rules::{
            self, MAX_ACTIONS, MAX_CONDITIONS, MAX_RULE_NAME_CHARS, MAX_RULE_VALUE_CHARS,
            MAX_RULES, RuleMail, RuleMailbox,
        },
    },
};

use super::Storage;
use super::messages::SyncTarget;
use super::moves::MoveMode;

// Manual and opt-in historical runs cover every cached message in the rule's
// account scope. `candidate_messages` still receives a bound for the SQL API.
const APPLY_LIMIT: u32 = u32::MAX;
const MAX_COPY_ATTEMPTS: u32 = 5;

/// A copy the write-back worker should `UID COPY` without touching the original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingCopy {
    pub message_id: String,
    pub target_folder_id: String,
    pub folder_remote_name: String,
    pub uid: u32,
    pub target_remote_name: String,
}

impl Storage {
    pub(crate) fn list_mail_rules(&self) -> Result<Vec<MailRule>, AppError> {
        let mut statement = self.db.prepare(
            "SELECT id, name, enabled, match_mode, account_ids, conditions, actions, stop_processing, sort_order
             FROM mail_rules ORDER BY sort_order, created_at",
        )?;
        let rows = statement.query_map([], read_rule)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    pub(crate) fn save_mail_rule(
        &mut self,
        request: &SaveMailRuleRequest,
    ) -> Result<MailRule, AppError> {
        let name = clean_text(&request.name, MAX_RULE_NAME_CHARS, "name")?;
        if request.conditions.is_empty() || request.conditions.len() > MAX_CONDITIONS {
            return Err(AppError::validation("conditions"));
        }
        if request.actions.is_empty() || request.actions.len() > MAX_ACTIONS {
            return Err(AppError::validation("actions"));
        }
        let mut conditions = Vec::with_capacity(request.conditions.len());
        for condition in &request.conditions {
            let value = clean_text(&condition.value, MAX_RULE_VALUE_CHARS, "value")?;
            conditions.push(RuleCondition {
                field: condition.field,
                operator: condition.operator,
                value,
            });
        }
        let mut account_ids = Vec::new();
        for account_id in &request.account_ids {
            crate::accounts::validate_uuid(account_id, "accountIds")?;
            if !account_ids
                .iter()
                .any(|existing: &String| existing == account_id)
            {
                account_ids.push(account_id.clone());
            }
        }
        for account_id in &account_ids {
            let exists: bool = self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM accounts WHERE id = ?1)",
                [account_id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(AppError::validation("accountIds"));
            }
        }
        let mut actions = request.actions.clone();
        for action in &mut actions {
            if let Some(folder_id) = action_folder(action) {
                self.validate_rule_folder(folder_id, &account_ids)?;
                self.anchor_folder(action);
            }
        }
        let now = timestamp();
        let id = match request.id.as_deref() {
            Some(id) => {
                crate::accounts::validate_uuid(id, "id")?;
                let exists: bool = self.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM mail_rules WHERE id = ?1)",
                    [id],
                    |row| row.get(0),
                )?;
                if !exists {
                    return Err(AppError::new(ErrorCode::NotFound));
                }
                id.to_owned()
            }
            None => {
                let count: i64 =
                    self.db
                        .query_row("SELECT COUNT(*) FROM mail_rules", [], |row| row.get(0))?;
                if count as usize >= MAX_RULES {
                    return Err(AppError::validation("rules"));
                }
                Uuid::new_v4().to_string()
            }
        };
        let sort_order: i64 = self
            .db
            .query_row(
                "SELECT sort_order FROM mail_rules WHERE id = ?1",
                [&id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| {
                self.db
                    .query_row(
                        "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM mail_rules",
                        [],
                        |row| row.get(0),
                    )
                    .unwrap_or(0)
            });
        self.db.execute(
            "INSERT INTO mail_rules (id, name, enabled, match_mode, account_ids, conditions, actions, stop_processing, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, enabled = excluded.enabled, match_mode = excluded.match_mode,
                account_ids = excluded.account_ids, conditions = excluded.conditions, actions = excluded.actions,
                stop_processing = excluded.stop_processing,
                updated_at = excluded.updated_at",
            params![
                id,
                name,
                request.enabled,
                match_mode_name(request.match_mode),
                serde_json::to_string(&account_ids).map_err(|_| AppError::new(ErrorCode::Validation))?,
                serde_json::to_string(&conditions).map_err(|_| AppError::new(ErrorCode::Validation))?,
                serde_json::to_string(&actions).map_err(|_| AppError::new(ErrorCode::Validation))?,
                request.stop_processing,
                sort_order,
                now,
            ],
        )?;
        // Replacing the conditions forgets earlier hits, so a corrected rule can run again.
        if request.id.is_some() {
            self.db
                .execute("DELETE FROM mail_rule_hits WHERE rule_id = ?1", [&id])?;
        }
        self.mail_rule(&id)?
            .ok_or_else(|| AppError::new(ErrorCode::StorageIncompatible))
    }

    pub(crate) fn delete_mail_rule(&mut self, id: &str) -> Result<(), AppError> {
        crate::accounts::validate_uuid(id, "id")?;
        let removed = self
            .db
            .execute("DELETE FROM mail_rules WHERE id = ?1", [id])?;
        if removed == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn set_mail_rule_enabled(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<MailRule, AppError> {
        crate::accounts::validate_uuid(id, "id")?;
        let updated = self.db.execute(
            "UPDATE mail_rules SET enabled = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, enabled, timestamp()],
        )?;
        if updated == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        self.mail_rule(id)?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound))
    }

    pub(crate) fn reorder_mail_rules(&mut self, ids: &[String]) -> Result<Vec<MailRule>, AppError> {
        let existing = self.list_mail_rules()?;
        if ids.len() != existing.len()
            || ids
                .iter()
                .any(|id| !existing.iter().any(|rule| rule.id == *id))
        {
            return Err(AppError::validation("ids"));
        }
        let tx = self.db.transaction()?;
        for (index, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE mail_rules SET sort_order = ?2 WHERE id = ?1",
                params![id, index as i64],
            )?;
        }
        tx.commit()?;
        self.list_mail_rules()
    }

    /// Runs one enabled or disabled rule on every matching-scope message already
    /// stored, newest first.
    pub(crate) fn apply_saved_rule(
        &mut self,
        id: &str,
    ) -> Result<(MailRuleRun, Vec<String>), AppError> {
        crate::accounts::validate_uuid(id, "id")?;
        let rule = self
            .mail_rule(id)?
            .ok_or_else(|| AppError::new(ErrorCode::NotFound))?;
        let messages = self.candidate_messages(Some(&rule), APPLY_LIMIT)?;
        let mut matched = 0u32;
        let mut wake = Vec::new();
        for message in &messages {
            if self.apply_rule(&rule, message, &mut wake)?.0 {
                matched = matched.saturating_add(1);
            }
        }
        Ok((
            MailRuleRun {
                rule_id: rule.id,
                considered: u32::try_from(messages.len()).unwrap_or(u32::MAX),
                matched,
            },
            wake,
        ))
    }

    /// Runs the enabled rules on messages just stored in `target`.
    /// `uids` must already be the new arrivals, not a folder's history.
    pub(crate) fn apply_arrived_rules(
        &mut self,
        target: &SyncTarget,
        uids: &[u32],
    ) -> Result<bool, AppError> {
        if uids.is_empty() {
            return Ok(false);
        }
        let rules = self.enabled_rules()?;
        if rules.is_empty() {
            return Ok(false);
        }
        let messages = self.messages_for_uids(target, uids)?;
        let mut wake = Vec::new();
        for message in &messages {
            for rule in &rules {
                if !rule_applies(rule, &message.account_id) {
                    continue;
                }
                let (_matched, left) = self.apply_rule(rule, message, &mut wake)?;
                if left {
                    break;
                }
            }
        }
        Ok(!wake.is_empty())
    }

    pub(crate) fn claim_due_copies(
        &mut self,
        account_id: &str,
        now: DateTime<Utc>,
    ) -> Result<Vec<PendingCopy>, AppError> {
        let due_at = now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let tx = self.db.transaction()?;
        let mut statement = tx.prepare(
            "SELECT c.message_id, c.target_folder_id, src.remote_name, m.uid, dst.remote_name
             FROM message_copies c
             JOIN messages m ON m.id = c.message_id
             JOIN folders src ON src.id = c.folder_id
             JOIN folders dst ON dst.id = c.target_folder_id
             WHERE c.account_id = ?1 AND c.started = 0 AND c.due_at <= ?2
               AND m.remote_state = 'present' AND m.uid = c.uid AND m.uid_validity = c.uid_validity
               AND src.origin = 'remote' AND dst.origin = 'remote' AND dst.selectable = 1
             ORDER BY c.created_at LIMIT 100",
        )?;
        let rows = statement
            .query_map(params![account_id, due_at], |row| {
                Ok(PendingCopy {
                    message_id: row.get(0)?,
                    target_folder_id: row.get(1)?,
                    folder_remote_name: row.get(2)?,
                    uid: row.get(3)?,
                    target_remote_name: row.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        for copy in &rows {
            tx.execute(
                "UPDATE message_copies SET started = 1 WHERE message_id = ?1 AND target_folder_id = ?2",
                params![copy.message_id, copy.target_folder_id],
            )?;
        }
        tx.commit()?;
        Ok(rows)
    }

    pub(crate) fn finish_copies(&mut self, copies: &[PendingCopy]) -> Result<(), AppError> {
        let tx = self.db.transaction()?;
        for copy in copies {
            tx.execute(
                "DELETE FROM message_copies WHERE message_id = ?1 AND target_folder_id = ?2",
                params![copy.message_id, copy.target_folder_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn abandon_copies(&mut self, account_id: &str) -> Result<(), AppError> {
        self.db.execute(
            "DELETE FROM message_copies WHERE account_id = ?1",
            [account_id],
        )?;
        Ok(())
    }

    pub(crate) fn next_copy_due(
        &self,
        account_id: &str,
    ) -> Result<Option<DateTime<Utc>>, AppError> {
        let next: Option<String> = self.db.query_row(
            "SELECT MIN(due_at) FROM message_copies WHERE account_id = ?1 AND started = 0",
            [account_id],
            |row| row.get(0),
        )?;
        next.as_deref()
            .map(|value| {
                DateTime::parse_from_rfc3339(value)
                    .map(|parsed| parsed.with_timezone(&Utc))
                    .map_err(|_| AppError::new(ErrorCode::StorageIncompatible))
            })
            .transpose()
    }

    pub(crate) fn release_copies(&mut self, copies: &[PendingCopy]) -> Result<(), AppError> {
        let tx = self.db.transaction()?;
        for copy in copies {
            tx.execute(
                "UPDATE message_copies SET started = 0, attempts = attempts + 1
                 WHERE message_id = ?1 AND target_folder_id = ?2",
                params![copy.message_id, copy.target_folder_id],
            )?;
            tx.execute(
                "DELETE FROM message_copies WHERE message_id = ?1 AND target_folder_id = ?2 AND attempts >= ?3",
                params![copy.message_id, copy.target_folder_id, MAX_COPY_ATTEMPTS],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn validate_rule_folder(
        &self,
        folder_id: &str,
        account_ids: &[String],
    ) -> Result<(), AppError> {
        crate::accounts::validate_uuid(folder_id, "folderId")?;
        let folder: Option<(String, String, i64)> = self
            .db
            .query_row(
                "SELECT account_id, role, selectable FROM folders WHERE id = ?1",
                [folder_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((account_id, role, selectable)) = folder else {
            return Err(AppError::validation("folder"));
        };
        if selectable == 0 || role == "drafts" {
            return Err(AppError::validation("folder"));
        }
        if !account_ids.is_empty() && !account_ids.iter().any(|id| id == &account_id) {
            return Err(AppError::validation("folder"));
        }
        Ok(())
    }

    fn mail_rule(&self, id: &str) -> Result<Option<MailRule>, AppError> {
        self.db
            .query_row(
            "SELECT id, name, enabled, match_mode, account_ids, conditions, actions, stop_processing, sort_order
                 FROM mail_rules WHERE id = ?1",
                [id],
                read_rule,
            )
            .optional()
            .map_err(AppError::from)
    }

    fn enabled_rules(&self) -> Result<Vec<MailRule>, AppError> {
        Ok(self
            .list_mail_rules()?
            .into_iter()
            .filter(|rule| rule.enabled)
            .collect())
    }

    fn candidate_messages(
        &self,
        rule: Option<&MailRule>,
        limit: u32,
    ) -> Result<Vec<StoredRuleMail>, AppError> {
        let rule_id = rule.map(|rule| rule.id.as_str()).unwrap_or("");
        let accounts = rule
            .filter(|rule| !rule.account_ids.is_empty())
            .map(|rule| serde_json::to_string(&rule.account_ids).unwrap_or_else(|_| "[]".into()))
            .unwrap_or_else(|| "[]".to_owned());
        let mut statement = self.db.prepare(
            "SELECT m.id, m.account_id, COALESCE(m.from_name, ''), COALESCE(m.from_address, ''),
                    m.to_addresses, m.cc_addresses, COALESCE(m.subject, '')
             FROM messages m
             JOIN folders f ON f.id = m.folder_id
             WHERE m.remote_state = 'present'
               AND f.role IN ('inbox', 'other', 'junk', 'archive')
               AND (?2 = '[]' OR m.account_id IN (SELECT value FROM json_each(?2)))
               AND NOT EXISTS (
                   SELECT 1 FROM mail_rule_hits h WHERE h.rule_id = ?3 AND h.message_id = m.id
               )
             ORDER BY m.received_at DESC
             LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit, accounts, rule_id], read_stored)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
    }

    fn messages_for_uids(
        &self,
        target: &SyncTarget,
        uids: &[u32],
    ) -> Result<Vec<StoredRuleMail>, AppError> {
        let mut messages = Vec::new();
        for uid in uids {
            let row = self
                .db
                .query_row(
                    "SELECT m.id, m.account_id, COALESCE(m.from_name, ''), COALESCE(m.from_address, ''),
                            m.to_addresses, m.cc_addresses, COALESCE(m.subject, '')
                     FROM messages m
                     JOIN folders f ON f.id = m.folder_id
                     WHERE m.folder_id = ?1 AND m.uid_validity = ?2 AND m.uid = ?3
                       AND m.remote_state = 'present'
                       AND f.role IN ('inbox', 'other', 'junk', 'archive')",
                    params![target.folder_id, target.uid_validity, uid],
                    read_stored,
                )
                .optional()?;
            if let Some(message) = row {
                messages.push(message);
            }
        }
        Ok(messages)
    }

    /// `(matched, left)`. A previous hit is not a new match. `left` means a move
    /// or delete was queued, so later rules must not also act on it.
    fn apply_rule(
        &mut self,
        rule: &MailRule,
        message: &StoredRuleMail,
        wake: &mut Vec<String>,
    ) -> Result<(bool, bool), AppError> {
        let mail = RuleMail {
            from_name: &message.from_name,
            from_address: &message.from_address,
            to: &message.to,
            cc: &message.cc,
            subject: &message.subject,
        };
        if !rules::rule_matches(rule.match_mode, &rule.conditions, &mail) {
            return Ok((false, false));
        }
        let inserted = self.db.execute(
            "INSERT INTO mail_rule_hits (rule_id, message_id, applied_at) VALUES (?1, ?2, ?3)
             ON CONFLICT DO NOTHING",
            params![rule.id, message.id, timestamp()],
        )?;
        if inserted == 0 {
            return Ok((false, false));
        }
        let (queued, left) = self.perform_actions(&message.id, &message.account_id, &rule.actions);
        if queued && !wake.iter().any(|existing| existing == &message.account_id) {
            wake.push(message.account_id.clone());
        }
        Ok((true, left || rule.stop_processing))
    }

    /// `(queued server work, message left this folder)`.
    fn perform_actions(
        &mut self,
        message_id: &str,
        account_id: &str,
        actions: &[RuleAction],
    ) -> (bool, bool) {
        let mut wake = false;
        let mut left = false;
        for action in actions {
            // A queued move ends filing, not the flags in this rule.
            if left
                && matches!(
                    action,
                    RuleAction::Move { .. } | RuleAction::Copy { .. } | RuleAction::Delete
                )
            {
                continue;
            }
            match action {
                RuleAction::MarkRead => wake |= self.rule_flag(message_id, Some(true), None),
                RuleAction::MarkUnread => wake |= self.rule_flag(message_id, Some(false), None),
                RuleAction::Star => wake |= self.rule_flag(message_id, None, Some(true)),
                RuleAction::Unstar => wake |= self.rule_flag(message_id, None, Some(false)),
                RuleAction::Copy { folder_id, mailbox } => {
                    let Some(target) = self.resolve_folder(account_id, folder_id, mailbox) else {
                        continue;
                    };
                    wake |= self.enqueue_copy(message_id, account_id, &target)
                }
                RuleAction::Move { folder_id, mailbox } => {
                    let Some(target) = self.resolve_folder(account_id, folder_id, mailbox) else {
                        continue;
                    };
                    match self.schedule_move(
                        &[message_id.to_owned()],
                        &target,
                        MoveMode::Partial,
                        Utc::now(),
                        Duration::zero(),
                    ) {
                        Ok(scheduled)
                            if !scheduled.skipped_ids.iter().any(|id| id == message_id) =>
                        {
                            wake = true;
                            left = true;
                        }
                        _ => {}
                    }
                }
                RuleAction::Delete => {
                    match self.schedule_deletion_with_mark_read(
                        &[message_id.to_owned()],
                        false,
                        true,
                        false,
                        false,
                        Utc::now(),
                        Duration::zero(),
                        super::deletions::MAX_DELETION_BATCH,
                    ) {
                        Ok(scheduled)
                            if !scheduled.skipped_ids.iter().any(|id| id == message_id) =>
                        {
                            return (true, true);
                        }
                        _ => {}
                    }
                }
            }
        }
        (wake, left)
    }

    fn rule_flag(
        &mut self,
        message_id: &str,
        is_read: Option<bool>,
        is_starred: Option<bool>,
    ) -> bool {
        self.set_messages_flags(&[message_id.to_owned()], is_read, is_starred)
            .is_ok_and(|outcome| !outcome.wake.is_empty())
    }

    fn enqueue_copy(&mut self, message_id: &str, account_id: &str, folder_id: &str) -> bool {
        if self.folder_account(folder_id).as_deref() != Some(account_id) {
            return false;
        }
        if self
            .account_backend(account_id)
            .ok()
            .filter(|profile| profile.backend == MailBackend::ImapSmtp)
            .is_none()
        {
            return false;
        }
        let row: Option<(String, String, u32, u32, String)> = self
            .db
            .query_row(
                "SELECT m.account_id, m.mailbox_source_id, m.uid_validity, m.uid, m.folder_id
                 FROM messages m
                 JOIN folders src ON src.id = m.folder_id
                 JOIN folders dst ON dst.id = ?2
                 WHERE m.id = ?1 AND m.remote_state = 'present' AND m.uid > 0
                   AND src.origin = 'remote' AND dst.origin = 'remote' AND dst.selectable = 1
                   AND dst.account_id = m.account_id AND dst.id <> m.folder_id",
                params![message_id, folder_id],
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
            .optional()
            .ok()
            .flatten();
        let Some((account_id, source, validity, uid, source_folder)) = row else {
            return false;
        };
        let now = timestamp();
        self.db
            .execute(
                "INSERT INTO message_copies (
                    message_id, target_folder_id, account_id, mailbox_source_id, folder_id,
                    uid_validity, uid, due_at, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
                 ON CONFLICT DO NOTHING",
                params![
                    message_id,
                    folder_id,
                    account_id,
                    source,
                    source_folder,
                    validity,
                    uid,
                    now
                ],
            )
            .is_ok_and(|inserted| inserted > 0)
    }

    /// Fills the portable mailbox path so a backup can retarget the folder.
    fn anchor_folder(&self, action: &mut RuleAction) {
        let Some(folder_id) = action_folder(action).map(str::to_owned) else {
            return;
        };
        let found = self
            .db
            .query_row(
                "SELECT account_id, remote_name FROM folders WHERE id = ?1",
                [folder_id],
                |row| {
                    Ok(RuleMailbox {
                        account_id: row.get(0)?,
                        remote_name: row.get(1)?,
                    })
                },
            )
            .optional();
        let Ok(Some(mailbox)) = found else {
            return;
        };
        match action {
            RuleAction::Move { mailbox: slot, .. } | RuleAction::Copy { mailbox: slot, .. } => {
                *slot = Some(mailbox);
            }
            _ => {}
        }
    }

    /// Prefers the folder id when it still belongs to this account. Otherwise
    /// follows the mailbox path saved for another computer.
    fn resolve_folder(
        &self,
        account_id: &str,
        folder_id: &str,
        mailbox: &Option<RuleMailbox>,
    ) -> Option<String> {
        if self.folder_account(folder_id).as_deref() == Some(account_id) {
            return Some(folder_id.to_owned());
        }
        let mailbox = mailbox.as_ref()?;
        if !mailbox.account_id.is_empty() && mailbox.account_id != account_id {
            return None;
        }
        self.db
            .query_row(
                "SELECT id FROM folders WHERE account_id = ?1 AND remote_name = ?2 LIMIT 1",
                params![account_id, mailbox.remote_name],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub(crate) fn export_portable_mail_rules(&self) -> Result<Vec<MailRule>, AppError> {
        let mut rules = self.list_mail_rules()?;
        for rule in &mut rules {
            for action in &mut rule.actions {
                self.anchor_folder(action);
            }
        }
        Ok(rules)
    }

    pub(crate) fn apply_synced_mail_rule(
        &mut self,
        rule: &MailRule,
        now: &str,
    ) -> Result<(), AppError> {
        let name = clean_text(&rule.name, MAX_RULE_NAME_CHARS, "name")?;
        if rule.conditions.is_empty() || rule.conditions.len() > MAX_CONDITIONS {
            return Err(AppError::new(ErrorCode::SyncCorruptData));
        }
        if rule.actions.is_empty() || rule.actions.len() > MAX_ACTIONS {
            return Err(AppError::new(ErrorCode::SyncCorruptData));
        }
        if Uuid::parse_str(&rule.id).is_err() {
            return Err(AppError::new(ErrorCode::SyncCorruptData));
        }
        for condition in &rule.conditions {
            clean_text(&condition.value, MAX_RULE_VALUE_CHARS, "value")?;
        }
        let created_at: String = self
            .db
            .query_row(
                "SELECT created_at FROM mail_rules WHERE id = ?1",
                [&rule.id],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| now.to_owned());
        self.db.execute(
            "INSERT INTO mail_rules (id, name, enabled, match_mode, account_ids, conditions, actions, stop_processing, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name, enabled = excluded.enabled, match_mode = excluded.match_mode,
                account_ids = excluded.account_ids, conditions = excluded.conditions, actions = excluded.actions,
                stop_processing = excluded.stop_processing,
                sort_order = excluded.sort_order, updated_at = excluded.updated_at",
            params![
                rule.id,
                name,
                rule.enabled,
                match_mode_name(rule.match_mode),
                serde_json::to_string(&rule.account_ids).map_err(|_| AppError::new(ErrorCode::SyncCorruptData))?,
                serde_json::to_string(&rule.conditions).map_err(|_| AppError::new(ErrorCode::SyncCorruptData))?,
                serde_json::to_string(&rule.actions).map_err(|_| AppError::new(ErrorCode::SyncCorruptData))?,
                rule.stop_processing,
                rule.sort_order,
                created_at,
                now,
            ],
        )?;
        Ok(())
    }

    pub(crate) fn delete_synced_mail_rule(&self, id: &str) -> Result<(), AppError> {
        self.db
            .execute("DELETE FROM mail_rules WHERE id = ?1", [id])?;
        Ok(())
    }

    fn folder_account(&self, folder_id: &str) -> Option<String> {
        self.db
            .query_row(
                "SELECT account_id FROM folders WHERE id = ?1",
                [folder_id],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }
}

struct StoredRuleMail {
    id: String,
    account_id: String,
    from_name: String,
    from_address: String,
    to: Vec<MailAddress>,
    cc: Vec<MailAddress>,
    subject: String,
}

fn rule_applies(rule: &MailRule, account_id: &str) -> bool {
    rule.account_ids.is_empty() || rule.account_ids.iter().any(|id| id == account_id)
}

fn action_folder(action: &RuleAction) -> Option<&str> {
    match action {
        RuleAction::Move { folder_id, .. } | RuleAction::Copy { folder_id, .. } => Some(folder_id),
        _ => None,
    }
}

fn match_mode_name(mode: RuleMatch) -> &'static str {
    match mode {
        RuleMatch::Any => "any",
        RuleMatch::All => "all",
    }
}

fn clean_text(value: &str, max_chars: usize, field: &str) -> Result<String, AppError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(|ch| ch.is_control())
    {
        return Err(AppError::validation(field));
    }
    Ok(trimmed.to_owned())
}

fn timestamp() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn read_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<MailRule> {
    let mode: String = row.get(3)?;
    let accounts: String = row.get(4)?;
    let conditions: String = row.get(5)?;
    let actions: String = row.get(6)?;
    Ok(MailRule {
        id: row.get(0)?,
        name: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        match_mode: if mode == "all" {
            RuleMatch::All
        } else {
            RuleMatch::Any
        },
        account_ids: serde_json::from_str(&accounts).unwrap_or_default(),
        conditions: serde_json::from_str(&conditions).unwrap_or_default(),
        actions: serde_json::from_str(&actions).unwrap_or_default(),
        stop_processing: row.get::<_, i64>(7)? != 0,
        sort_order: row.get(8)?,
    })
}

fn read_stored(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredRuleMail> {
    let to: String = row.get(4)?;
    let cc: String = row.get(5)?;
    Ok(StoredRuleMail {
        id: row.get(0)?,
        account_id: row.get(1)?,
        from_name: row.get(2)?,
        from_address: row.get(3)?,
        to: serde_json::from_str(&to).unwrap_or_default(),
        cc: serde_json::from_str(&cc).unwrap_or_default(),
        subject: row.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rusqlite::params;
    use serde_json::json;
    use tempfile::TempDir;
    use uuid::Uuid;

    use super::*;
    use crate::{
        accounts::{AccountService, sync_plan::tests::config},
        imap::FolderStatus,
        mail::{FolderRole, RuleField, RuleOperator},
        secrets::test_support::MemorySecrets,
        sync::{folders::FolderRecord, headers::MessageRecord},
    };

    fn folder(name: &str, role: FolderRole) -> FolderRecord {
        FolderRecord {
            remote_name: name.into(),
            parent_remote_name: None,
            name: name.into(),
            delimiter: Some("/".into()),
            role,
            selectable: true,
            attributes: vec![],
            status: Some(FolderStatus {
                messages: 1,
                unseen: 0,
                uid_next: Some(100),
                uid_validity: Some(10),
            }),
        }
    }

    fn record(uid: u32, from: &str) -> MessageRecord {
        MessageRecord {
            uid,
            message_id_header: Some(format!("message-{uid}@example.test")),
            original_message_id: None,
            sent_identity_policy: crate::providers::for_imap_host("").policy_key(),
            in_reply_to: None,
            references_header: None,
            subject: format!("Subject {uid}"),
            from_name: None,
            from_address: from.into(),
            to_addresses: vec![],
            cc_addresses: vec![],
            reply_to_addresses: vec![],
            received_at: "2026-10-18T09:00:00.000Z".into(),
            sent_at: None,
            size: Some(400),
            is_read: false,
            is_flagged: false,
            flags: vec![],
            has_attachment: false,
            detected_category: crate::mail::MailCategory::Personal,
            is_code_candidate: false,
            list_unsubscribe: None,
        }
    }

    struct Fixture {
        service: AccountService,
        db: rusqlite::Connection,
        inbox: SyncTarget,
        work: String,
        sent: SyncTarget,
        other_account: String,
        _directory: TempDir,
    }

    fn setup() -> Fixture {
        let directory = TempDir::new().unwrap();
        let path = directory.path().to_path_buf();
        let secrets = Arc::new(MemorySecrets::default());
        let mut service = AccountService::open(&path, secrets).unwrap();
        let account = service
            .create(
                serde_json::from_value(json!({
                    "requestId": Uuid::new_v4().to_string(),
                    "config": config(json!({ "kind": "direct" })),
                }))
                .unwrap(),
            )
            .unwrap();
        let mut other_config = config(json!({ "kind": "direct" }));
        other_config["emailAddress"] = json!("other@example.test");
        other_config["displayName"] = json!("Other");
        let other = service
            .create(
                serde_json::from_value(json!({
                    "requestId": Uuid::new_v4().to_string(),
                    "config": other_config,
                }))
                .unwrap(),
            )
            .unwrap();
        service
            .store_folders(
                &account.id,
                &account.mailbox_source_id,
                &[
                    folder("INBOX", FolderRole::Inbox),
                    folder("Work", FolderRole::Other),
                    folder("Sent", FolderRole::Sent),
                ],
            )
            .unwrap();
        let db = rusqlite::Connection::open(path.join("lettai.sqlite3")).unwrap();
        let folder_id = |name: &str| -> String {
            db.query_row(
                "SELECT id FROM folders WHERE remote_name = ?1 AND account_id = ?2",
                params![name, account.id],
                |row| row.get(0),
            )
            .unwrap()
        };
        let target = |name: &str| SyncTarget {
            account_id: account.id.clone(),
            mailbox_source_id: account.mailbox_source_id.clone(),
            folder_id: folder_id(name),
            uid_validity: 10,
        };
        let inbox = target("INBOX");
        let sent = target("Sent");
        let work = folder_id("Work");
        service.ensure_generation(&inbox, "2026-09-18").unwrap();
        service.ensure_generation(&sent, "2026-09-18").unwrap();
        Fixture {
            service,
            db,
            inbox,
            work,
            sent,
            other_account: other.id,
            _directory: directory,
        }
    }

    fn hits(db: &rusqlite::Connection, rule_id: &str) -> i64 {
        db.query_row(
            "SELECT COUNT(*) FROM mail_rule_hits WHERE rule_id = ?1",
            [rule_id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn moves(db: &rusqlite::Connection) -> i64 {
        db.query_row("SELECT COUNT(*) FROM message_moves", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_new_arrival_is_moved_once_and_a_repeat_does_not_queue_another_move() {
        let mut fixture = setup();
        let rule = fixture
            .service
            .storage_mut()
            .save_mail_rule(&SaveMailRuleRequest {
                id: None,
                name: "商店".into(),
                enabled: true,
                match_mode: RuleMatch::Any,
                account_ids: vec![],
                conditions: vec![RuleCondition {
                    field: RuleField::From,
                    operator: RuleOperator::Contains,
                    value: "shopify.com".into(),
                }],
                actions: vec![RuleAction::Move {
                    folder_id: fixture.work.clone(),
                    mailbox: None,
                }],
                stop_processing: true,
            })
            .unwrap();
        fixture
            .service
            .ensure_generation(&fixture.inbox, "2026-09-18")
            .unwrap();
        fixture
            .service
            .store_message_batch(&fixture.inbox, &[record(1, "mailer@shopify.com")], 1)
            .unwrap();
        assert!(
            fixture
                .service
                .apply_arrived_rules(&fixture.inbox, &[1])
                .unwrap()
        );
        assert_eq!(moves(&fixture.db), 1);
        assert_eq!(hits(&fixture.db, &rule.id), 1);
        assert!(
            !fixture
                .service
                .apply_arrived_rules(&fixture.inbox, &[1])
                .unwrap()
        );
        assert_eq!(moves(&fixture.db), 1);
    }

    #[test]
    fn moving_mail_keeps_later_read_and_star_actions_in_the_same_rule() {
        for flags_first in [false, true] {
            let mut fixture = setup();
            let movement = RuleAction::Move {
                folder_id: fixture.work.clone(),
                mailbox: None,
            };
            let actions = if flags_first {
                vec![RuleAction::MarkRead, RuleAction::Star, movement]
            } else {
                vec![movement, RuleAction::MarkRead, RuleAction::Star]
            };
            let rule = fixture
                .service
                .storage_mut()
                .save_mail_rule(&SaveMailRuleRequest {
                    id: None,
                    name: "Move and mark".into(),
                    enabled: true,
                    match_mode: RuleMatch::Any,
                    account_ids: vec![],
                    conditions: vec![RuleCondition {
                        field: RuleField::From,
                        operator: RuleOperator::Contains,
                        value: "shopify.com".into(),
                    }],
                    actions,
                    stop_processing: true,
                })
                .unwrap();
            fixture
                .service
                .store_message_batch(&fixture.inbox, &[record(1, "mailer@shopify.com")], 1)
                .unwrap();
            fixture
                .service
                .apply_arrived_rules(&fixture.inbox, &[1])
                .unwrap();
            assert_eq!(moves(&fixture.db), 1);
            assert_eq!(hits(&fixture.db, &rule.id), 1);
            let flags: (bool, bool) = fixture
                .db
                .query_row(
                    "SELECT is_read, is_flagged FROM messages WHERE folder_id = ?1 AND uid = 1",
                    [&fixture.inbox.folder_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(flags, (true, true), "flags_first={flags_first}");
            let pending: i64 = fixture
                .db
                .query_row(
                    "SELECT COUNT(*) FROM flag_changes WHERE wanted = 1 AND state = 'pending'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(pending, 2);
        }
    }

    #[test]
    fn sent_mail_and_another_account_are_left_alone() {
        let mut fixture = setup();
        fixture
            .service
            .storage_mut()
            .save_mail_rule(&SaveMailRuleRequest {
                id: None,
                name: "只要这个账号".into(),
                enabled: true,
                match_mode: RuleMatch::All,
                account_ids: vec![fixture.other_account.clone()],
                conditions: vec![RuleCondition {
                    field: RuleField::From,
                    operator: RuleOperator::Contains,
                    value: "shopify.com".into(),
                }],
                actions: vec![RuleAction::MarkRead],
                stop_processing: true,
            })
            .unwrap();
        fixture
            .service
            .store_message_batch(&fixture.inbox, &[record(2, "mailer@shopify.com")], 2)
            .unwrap();
        fixture
            .service
            .store_message_batch(&fixture.sent, &[record(3, "mailer@shopify.com")], 3)
            .unwrap();
        assert!(
            !fixture
                .service
                .apply_arrived_rules(&fixture.inbox, &[2])
                .unwrap()
        );
        fixture
            .service
            .storage_mut()
            .save_mail_rule(&SaveMailRuleRequest {
                id: None,
                name: "已发送除外".into(),
                enabled: true,
                match_mode: RuleMatch::Any,
                account_ids: vec![],
                conditions: vec![RuleCondition {
                    field: RuleField::From,
                    operator: RuleOperator::Contains,
                    value: "shopify.com".into(),
                }],
                actions: vec![RuleAction::MarkRead],
                stop_processing: true,
            })
            .unwrap();
        assert!(
            !fixture
                .service
                .apply_arrived_rules(&fixture.sent, &[3])
                .unwrap()
        );
        assert_eq!(
            fixture
                .db
                .query_row("SELECT COUNT(*) FROM mail_rule_hits", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn applying_a_saved_rule_scans_more_than_the_old_batch_size() {
        let mut fixture = setup();
        let rule = fixture
            .service
            .storage_mut()
            .save_mail_rule(&SaveMailRuleRequest {
                id: None,
                name: "全部历史邮件".into(),
                enabled: true,
                match_mode: RuleMatch::Any,
                account_ids: vec![],
                conditions: vec![RuleCondition {
                    field: RuleField::From,
                    operator: RuleOperator::Contains,
                    value: "shopify.com".into(),
                }],
                actions: vec![RuleAction::Star],
                stop_processing: true,
            })
            .unwrap();
        let messages: Vec<_> = (1..=501)
            .map(|uid| record(uid, "mailer@shopify.com"))
            .collect();
        fixture
            .service
            .store_message_batch(&fixture.inbox, &messages, 501)
            .unwrap();

        let (run, _) = fixture.service.apply_saved_rule(&rule.id).unwrap();
        assert_eq!(run.considered, 501);
        assert_eq!(run.matched, 501);
        assert_eq!(hits(&fixture.db, &rule.id), 501);
    }
}

use crate::{
    AppError,
    mail::{MailRule, MailRuleRun, SaveMailRuleRequest},
    storage::messages::SyncTarget,
};

use super::AccountService;

impl AccountService {
    pub(crate) fn list_mail_rules(&self) -> Result<Vec<MailRule>, AppError> {
        self.storage().list_mail_rules()
    }

    pub(crate) fn save_mail_rule(
        &mut self,
        request: &SaveMailRuleRequest,
    ) -> Result<MailRule, AppError> {
        self.storage_mut().save_mail_rule(request)
    }

    pub(crate) fn delete_mail_rule(&mut self, id: &str) -> Result<(), AppError> {
        self.storage_mut().delete_mail_rule(id)
    }

    pub(crate) fn set_mail_rule_enabled(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<MailRule, AppError> {
        self.storage_mut().set_mail_rule_enabled(id, enabled)
    }

    pub(crate) fn reorder_mail_rules(&mut self, ids: &[String]) -> Result<Vec<MailRule>, AppError> {
        self.storage_mut().reorder_mail_rules(ids)
    }

    pub(crate) fn apply_saved_rule(
        &mut self,
        id: &str,
    ) -> Result<(MailRuleRun, Vec<String>), AppError> {
        self.storage_mut().apply_saved_rule(id)
    }

    pub(crate) fn apply_arrived_rules(
        &mut self,
        target: &SyncTarget,
        uids: &[u32],
    ) -> Result<bool, AppError> {
        self.storage_mut().apply_arrived_rules(target, uids)
    }

    pub(crate) fn claim_due_copies(
        &mut self,
        account_id: &str,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<crate::storage::mail_rules::PendingCopy>, AppError> {
        self.storage_mut().claim_due_copies(account_id, now)
    }

    pub(crate) fn finish_copies(
        &mut self,
        copies: &[crate::storage::mail_rules::PendingCopy],
    ) -> Result<(), AppError> {
        self.storage_mut().finish_copies(copies)
    }

    pub(crate) fn release_copies(
        &mut self,
        copies: &[crate::storage::mail_rules::PendingCopy],
    ) -> Result<(), AppError> {
        self.storage_mut().release_copies(copies)
    }

    pub(crate) fn abandon_copies(&mut self, account_id: &str) -> Result<(), AppError> {
        self.storage_mut().abandon_copies(account_id)
    }

    pub(crate) fn next_copy_due(
        &self,
        account_id: &str,
    ) -> Result<Option<chrono::DateTime<chrono::Utc>>, AppError> {
        self.storage().next_copy_due(account_id)
    }
}

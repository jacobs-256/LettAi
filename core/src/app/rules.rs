use crate::{
    AppError,
    mail::{MailRule, MailRuleRun, SaveMailRuleRequest},
};

use super::LettaiCore;

impl LettaiCore {
    pub fn list_mail_rules(&self) -> Result<Vec<MailRule>, AppError> {
        self.accounts()?.list_mail_rules()
    }

    pub fn save_mail_rule(&self, request: &SaveMailRuleRequest) -> Result<MailRule, AppError> {
        self.accounts()?.save_mail_rule(request)
    }

    pub fn delete_mail_rule(&self, id: &str) -> Result<(), AppError> {
        self.accounts()?.delete_mail_rule(id)
    }

    pub fn set_mail_rule_enabled(&self, id: &str, enabled: bool) -> Result<MailRule, AppError> {
        self.accounts()?.set_mail_rule_enabled(id, enabled)
    }

    pub fn reorder_mail_rules(&self, ids: &[String]) -> Result<Vec<MailRule>, AppError> {
        self.accounts()?.reorder_mail_rules(ids)
    }

    /// Runs one rule on mail already stored here. At most 500 messages are
    /// considered. Moves and deletes already carried out are not undone.
    pub fn apply_mail_rule(&self, id: &str) -> Result<MailRuleRun, AppError> {
        let (report, accounts) = self.accounts()?.apply_saved_rule(id)?;
        for account_id in accounts {
            self.sync.changes_waiting(&account_id);
        }
        Ok(report)
    }
}

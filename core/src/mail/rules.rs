//! Local mail rules: which messages they match, and what they ask to do.
//!
//! Matching is a pure comparison of the headers LettAi already stored. Moving,
//! copying and deleting happen in storage, on the account that owns the message.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::MailAddress;

pub(crate) const MAX_RULES: usize = 100;
pub(crate) const MAX_CONDITIONS: usize = 20;
pub(crate) const MAX_ACTIONS: usize = 10;
pub(crate) const MAX_RULE_NAME_CHARS: usize = 120;
pub(crate) const MAX_RULE_VALUE_CHARS: usize = 200;

/// Whether every condition must match, or any one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RuleMatch {
    Any,
    All,
}

/// The header a condition looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RuleField {
    From,
    To,
    Cc,
    ToOrCc,
    Subject,
}

/// How the header is compared with the condition's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RuleOperator {
    Contains,
    NotContains,
    Is,
    IsNot,
    BeginsWith,
    EndsWith,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleCondition {
    pub field: RuleField,
    pub operator: RuleOperator,
    pub value: String,
}

/// A folder named by the account and the server mailbox path, so a backup can
/// find the same folder on another computer after that computer syncs mail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleMailbox {
    pub account_id: String,
    pub remote_name: String,
}

/// One thing a matching message should have done to it.
///
/// `move` and `copy` name a folder. A folder from another account is ignored
/// when the rule runs, so one rule can name a destination per account.
/// `mailbox` is the portable path used when `folder_id` belongs to another
/// computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RuleAction {
    #[serde(rename_all = "camelCase")]
    Move {
        folder_id: String,
        #[ts(optional)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mailbox: Option<RuleMailbox>,
    },
    #[serde(rename_all = "camelCase")]
    Copy {
        folder_id: String,
        #[ts(optional)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mailbox: Option<RuleMailbox>,
    },
    Delete,
    MarkRead,
    MarkUnread,
    Star,
    Unstar,
}

/// A saved rule, in the order the user arranged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub match_mode: RuleMatch,
    pub account_ids: Vec<String>,
    pub conditions: Vec<RuleCondition>,
    pub actions: Vec<RuleAction>,
    #[serde(default = "default_stop_processing")]
    pub stop_processing: bool,
    #[ts(type = "number")]
    pub sort_order: i64,
}

/// Creating or replacing a rule. `id` is omitted for a new one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveMailRuleRequest {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub enabled: bool,
    pub match_mode: RuleMatch,
    pub account_ids: Vec<String>,
    pub conditions: Vec<RuleCondition>,
    pub actions: Vec<RuleAction>,
    #[serde(default = "default_stop_processing")]
    pub stop_processing: bool,
}

fn default_stop_processing() -> bool {
    true
}

/// How many stored messages a manual run looked at, and how many matched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailRuleRun {
    pub rule_id: String,
    #[ts(type = "number")]
    pub considered: u32,
    #[ts(type = "number")]
    pub matched: u32,
}

/// The headers a rule can see. Addresses are already parsed.
pub(crate) struct RuleMail<'a> {
    pub from_name: &'a str,
    pub from_address: &'a str,
    pub to: &'a [MailAddress],
    pub cc: &'a [MailAddress],
    pub subject: &'a str,
}

pub(crate) fn rule_matches(
    mode: RuleMatch,
    conditions: &[RuleCondition],
    mail: &RuleMail<'_>,
) -> bool {
    if conditions.is_empty() {
        return false;
    }
    match mode {
        RuleMatch::Any => conditions
            .iter()
            .any(|condition| condition_matches(condition, mail)),
        RuleMatch::All => conditions
            .iter()
            .all(|condition| condition_matches(condition, mail)),
    }
}

fn condition_matches(condition: &RuleCondition, mail: &RuleMail<'_>) -> bool {
    let value = condition.value.trim();
    if value.is_empty() {
        return false;
    }
    let fields = match condition.field {
        RuleField::From => vec![
            mail.from_address.to_owned(),
            mail.from_name.to_owned(),
            format!("{} {}", mail.from_name, mail.from_address),
        ],
        RuleField::To => address_fields(mail.to),
        RuleField::Cc => address_fields(mail.cc),
        RuleField::ToOrCc => {
            let mut fields = address_fields(mail.to);
            fields.extend(address_fields(mail.cc));
            fields
        }
        RuleField::Subject => vec![mail.subject.to_owned()],
    };
    compare(condition.operator, &fields, value)
}

fn address_fields(addresses: &[MailAddress]) -> Vec<String> {
    let mut fields = Vec::new();
    for address in addresses {
        fields.push(address.address.clone());
        if let Some(name) = address.name.as_deref() {
            fields.push(name.to_owned());
        }
        fields.push(format!(
            "{} {}",
            address.name.as_deref().unwrap_or(""),
            address.address
        ));
    }
    fields
}

fn compare(operator: RuleOperator, fields: &[String], value: &str) -> bool {
    let value = value.to_lowercase();
    let normalized: Vec<String> = fields
        .iter()
        .map(|field| field.trim().to_lowercase())
        .collect();
    match operator {
        RuleOperator::Contains => normalized.iter().any(|field| field.contains(&value)),
        RuleOperator::NotContains => normalized.iter().all(|field| !field.contains(&value)),
        RuleOperator::Is => normalized.iter().any(|field| field == &value),
        RuleOperator::IsNot => normalized.iter().all(|field| field != &value),
        RuleOperator::BeginsWith => normalized.iter().any(|field| field.starts_with(&value)),
        RuleOperator::EndsWith => normalized.iter().any(|field| field.ends_with(&value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample<'a>(to: &'a [MailAddress], cc: &'a [MailAddress]) -> RuleMail<'a> {
        RuleMail {
            from_name: "Shopify",
            from_address: "mailer@shopify.com",
            to,
            cc,
            subject: "Your order shipped",
        }
    }

    #[test]
    fn from_contains_matches_the_address_without_the_display_name() {
        let to = vec![MailAddress {
            name: None,
            address: "me@example.com".into(),
        }];
        let mail = sample(&to, &[]);
        let condition = RuleCondition {
            field: RuleField::From,
            operator: RuleOperator::Contains,
            value: "shopify.com".into(),
        };
        assert!(rule_matches(RuleMatch::All, &[condition], &mail));
    }

    #[test]
    fn all_mode_fails_when_one_condition_misses() {
        let to = vec![MailAddress {
            name: Some("Me".into()),
            address: "me@example.com".into(),
        }];
        let mail = sample(&to, &[]);
        let conditions = vec![
            RuleCondition {
                field: RuleField::From,
                operator: RuleOperator::Is,
                value: "mailer@shopify.com".into(),
            },
            RuleCondition {
                field: RuleField::Subject,
                operator: RuleOperator::Contains,
                value: "invoice".into(),
            },
        ];
        assert!(!rule_matches(RuleMatch::All, &conditions, &mail));
        assert!(rule_matches(RuleMatch::Any, &conditions, &mail));
    }

    #[test]
    fn not_contains_is_true_when_the_header_is_absent() {
        let mail = sample(&[], &[]);
        let condition = RuleCondition {
            field: RuleField::Cc,
            operator: RuleOperator::NotContains,
            value: "boss@example.com".into(),
        };
        assert!(condition_matches(&condition, &mail));
        let _ = mail;
    }
}

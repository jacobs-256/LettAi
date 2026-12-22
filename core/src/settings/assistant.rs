//! The built-in assistant's settings (`docs/ai-runtime/README.md` section 7).
//!
//! Changed through the normal settings patch like every other section. The
//! consent is the only field the assistant service also writes (when the host
//! grants or revokes it).
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use super::AiConsent;
use crate::{AppError, ai::AiModelRef};

/// Custom instructions, in characters.
pub const MAX_INSTRUCTIONS_CHARS: usize = 2000;
const MAX_EXCLUDED_ACCOUNTS: usize = 64;
/// Senders whose mail is always summarized.
pub const MAX_SUMMARY_SENDERS: usize = 500;
const MAX_ADDRESS_CHARS: usize = 320;

/// How an action category the assistant may do on its own is handled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AssistantMode {
    /// Run without asking.
    #[default]
    Direct,
    /// Ask the user for every call.
    Ask,
}

/// How sending (and cancelling a queued send) is handled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AssistantSendMode {
    /// Ask the user for every send.
    #[default]
    Confirm,
    /// Send without asking.
    Direct,
}

/// How long an email summary is (`docs/architecture/ai-chat-ui.md` section 5.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SummaryStyle {
    /// One or two sentences.
    #[default]
    Brief,
    /// A short paragraph.
    Detailed,
    /// Bullet points, then what the reader needs to do.
    Points,
}

impl SummaryStyle {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Brief => "brief",
            Self::Detailed => "detailed",
            Self::Points => "points",
        }
    }
}

/// The language an email summary is written in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "mode",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SummaryLanguage {
    /// The interface language.
    #[default]
    Interface,
    /// The language the email is written in.
    Original,
    /// One of the translation target codes (`translate::languages::TARGETS`).
    Fixed { code: String },
}

impl SummaryLanguage {
    fn valid(&self) -> bool {
        match self {
            Self::Fixed { code } => crate::translate::languages::is_target(code),
            Self::Interface | Self::Original => true,
        }
    }
}

/// When a summary is made without the user asking. Off by default: each
/// summary sends the message to the model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EmailSummaryWhen {
    /// Only when the user asks, or the sender is marked always.
    #[default]
    Off,
    /// When the user opens an email whose text is long enough.
    Open,
    /// After a new message's contents are downloaded.
    Receive,
}

impl EmailSummaryWhen {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "open" => Some(Self::Open),
            "receive" => Some(Self::Receive),
            _ => None,
        }
    }
}

/// Accepts the current names and the boolean this field used to be
/// (`true` summarized on open, `false` was off).
fn deserialize_summary_when<'de, D>(deserializer: D) -> Result<EmailSummaryWhen, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::Bool(true) => EmailSummaryWhen::Open,
        serde_json::Value::Bool(false) => EmailSummaryWhen::Off,
        serde_json::Value::String(text) => {
            EmailSummaryWhen::parse(&text).unwrap_or(EmailSummaryWhen::Off)
        }
        _ => EmailSummaryWhen::Off,
    })
}

fn resolved_summary_since(when: EmailSummaryWhen, since: Option<String>) -> Option<String> {
    if when != EmailSummaryWhen::Receive {
        return None;
    }
    if let Some(since) = since.filter(|value| {
        let value = value.trim();
        !value.is_empty() && chrono::DateTime::parse_from_rfc3339(value).is_ok()
    }) {
        return Some(since.trim().to_owned());
    }
    Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Email summaries in the reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct EmailSummarySettings {
    /// When a summary is made without the user asking.
    #[serde(default, deserialize_with = "deserialize_summary_when")]
    pub auto: EmailSummaryWhen,
    /// Lowercased sender addresses whose mail is always summarized, whatever
    /// `auto` says.
    pub senders: Vec<String>,
    /// The style the panel last used.
    pub style: SummaryStyle,
    /// The language the panel last used.
    pub language: SummaryLanguage,
    /// The summary card shows only its first line.
    pub collapsed: bool,
    /// Messages received before this instant are left alone when `auto` is
    /// `receive`, so turning that on does not summarize mail already here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub since: Option<String>,
}

/// How often the automatic period summary runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PeriodDigestCadence {
    /// The 24 hours ending at the chosen time. Due every day.
    #[default]
    Daily,
    /// The 7 days ending at the chosen time. Due on Monday.
    Weekly,
    /// The previous calendar month, ending on the 1st at the chosen time.
    Monthly,
}

impl PeriodDigestCadence {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "daily" => Some(Self::Daily),
            "weekly" => Some(Self::Weekly),
            "monthly" => Some(Self::Monthly),
            _ => None,
        }
    }
}

/// Automatic summary of the mail from one day, week, or month.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct PeriodDigestSettings {
    /// Off by default: turning it on sends the period's mail to the model.
    pub enabled: bool,
    pub cadence: PeriodDigestCadence,
    /// Local time `HH:MM`, from 00:00 through 23:59.
    pub time: String,
}

impl Default for PeriodDigestSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            cadence: PeriodDigestCadence::Daily,
            time: "08:00".to_owned(),
        }
    }
}

/// `HH:MM`, or `HH:MM:SS` from a time input, as hours and minutes.
pub(crate) fn parse_digest_time(value: &str) -> Option<(u32, u32)> {
    let value = value.trim();
    let value = if value.len() == 8 && value.as_bytes().get(5) == Some(&b':') {
        &value[..5]
    } else {
        value
    };
    let (hour, minute) = value.split_once(':')?;
    if hour.len() != 2 || minute.len() != 2 {
        return None;
    }
    let hour = hour.parse::<u32>().ok()?;
    let minute = minute.parse::<u32>().ok()?;
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

fn canonical_digest_time(value: &str) -> Option<String> {
    parse_digest_time(value).map(|(hour, minute)| format!("{hour:02}:{minute:02}"))
}

impl PeriodDigestSettings {
    fn normalized(self) -> Result<Self, AppError> {
        let time = canonical_digest_time(&self.time)
            .ok_or_else(|| AppError::validation("assistant.periodDigest.time"))?;
        Ok(Self { time, ..self })
    }

    fn sanitized(self) -> Self {
        Self {
            time: canonical_digest_time(&self.time).unwrap_or_else(|| "08:00".to_owned()),
            ..self
        }
    }
}

/// AI action-item (calendar event / task) extraction in the reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ActionItemSettings {
    /// Automatically extract events and tasks when L1 local rules hit. Off by default.
    pub auto_extract: bool,
    /// User chose "Do not ask again" on the first-hit guidance banner.
    pub prompt_dismissed: bool,
}

pub(super) fn canonical_address(address: &str) -> Option<String> {
    let address = address.trim().to_lowercase();
    let (local, domain) = address.split_once('@')?;
    (!local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && address.chars().count() <= MAX_ADDRESS_CHARS
        && !address.chars().any(|c| c.is_whitespace() || c.is_control()))
    .then_some(address)
}

impl EmailSummarySettings {
    fn normalized(self) -> Result<Self, AppError> {
        let mut seen = HashSet::new();
        let mut senders = Vec::with_capacity(self.senders.len());
        for sender in &self.senders {
            let sender = canonical_address(sender)
                .ok_or_else(|| AppError::validation("assistant.summary.senders"))?;
            if seen.insert(sender.clone()) {
                senders.push(sender);
            }
        }
        if senders.len() > MAX_SUMMARY_SENDERS {
            return Err(AppError::validation("assistant.summary.senders"));
        }
        if !self.language.valid() {
            return Err(AppError::validation("assistant.summary.language"));
        }
        let since = resolved_summary_since(self.auto, self.since);
        Ok(Self {
            senders,
            since,
            ..self
        })
    }

    fn sanitized(self) -> Self {
        let mut seen = HashSet::new();
        let senders = self
            .senders
            .iter()
            .filter_map(|sender| canonical_address(sender))
            .filter(|sender| seen.insert(sender.clone()))
            .take(MAX_SUMMARY_SENDERS)
            .collect();
        let language = if self.language.valid() {
            self.language
        } else {
            SummaryLanguage::Interface
        };
        Self {
            senders,
            language,
            since: resolved_summary_since(self.auto, self.since),
            ..self
        }
    }

    /// Whether mail from `address` is always summarized.
    pub fn always_for(&self, address: &str) -> bool {
        let address = address.trim().to_lowercase();
        self.senders.contains(&address)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct AssistantSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reasoning: Option<std::collections::BTreeMap<String, crate::ai::ThinkingLevel>>,
    /// Per-model thinking level for summaries, action items and compose assist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub summary_reasoning: Option<std::collections::BTreeMap<String, crate::ai::ThinkingLevel>>,
    /// Off: no run starts, whatever asks for it.
    pub enabled: bool,
    /// `None` follows `ai.defaultModel`.
    pub model: Option<AiModelRef>,
    /// Model for summaries, Now summary, action items and compose assist;
    /// `None` follows `assistant.model`, else `ai.defaultModel`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub summary_model: Option<AiModelRef>,
    /// The connection and base URL the user agreed to send mail content to.
    pub consented: Option<AiConsent>,
    /// Consent for `summary_model` when it uses a different connection from `model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub summary_consented: Option<AiConsent>,
    /// Account ids the assistant cannot see.
    pub excluded_accounts: Vec<String>,
    /// Flags, archive and refresh.
    pub organize: AssistantMode,
    /// Changes to drafts the assistant created itself.
    pub ai_drafts: AssistantMode,
    pub send: AssistantSendMode,
    /// Appended to the system prompt, at most 2000 characters.
    pub instructions: String,
    /// Keep chat conversations on this device so they can be reopened.
    /// Turning it off stops saving new turns; what is already saved stays
    /// until the user deletes it.
    pub save_history: bool,
    /// Let the assistant read a mail's HTML structure (headings, lists,
    /// tables, links) instead of its plain text only. Off by default: it sends
    /// far more of the message, including markup other people wrote.
    pub read_html: bool,
    /// Email summaries in the reader.
    pub summary: EmailSummarySettings,
    /// A saved summary of one day, week, or month.
    pub period_digest: PeriodDigestSettings,
    /// Calendar event and task extraction in the reader.
    pub action_items: ActionItemSettings,
    /// After a new message's content is downloaded, add matching tags the user
    /// already created. Off by default: it sends each new message to the model.
    pub auto_tag: bool,
    /// Messages received before this instant are left alone, so turning the
    /// switch on does not label mail that was already here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub auto_tag_since: Option<String>,
}

impl Default for AssistantSettings {
    fn default() -> Self {
        Self {
            reasoning: None,
            summary_reasoning: None,
            enabled: true,
            model: None,
            summary_model: None,
            consented: None,
            summary_consented: None,
            excluded_accounts: Vec::new(),
            organize: AssistantMode::Direct,
            ai_drafts: AssistantMode::Direct,
            send: AssistantSendMode::Confirm,
            instructions: String::new(),
            save_history: true,
            read_html: false,
            summary: EmailSummarySettings::default(),
            period_digest: PeriodDigestSettings::default(),
            action_items: ActionItemSettings::default(),
            auto_tag: false,
            auto_tag_since: None,
        }
    }
}

fn resolved_auto_tag_since(auto_tag: bool, since: Option<String>) -> Option<String> {
    if !auto_tag {
        return None;
    }
    if let Some(since) = since.filter(|value| {
        let value = value.trim();
        !value.is_empty() && chrono::DateTime::parse_from_rfc3339(value).is_ok()
    }) {
        return Some(since.trim().to_owned());
    }
    Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn canonical_accounts(ids: &[String]) -> Option<Vec<String>> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let id = Uuid::parse_str(id).ok()?.to_string();
        if seen.insert(id.clone()) {
            out.push(id);
        }
    }
    (out.len() <= MAX_EXCLUDED_ACCOUNTS).then_some(out)
}

impl AssistantSettings {
    /// Validates client input and returns its canonical form.
    pub(crate) fn normalized(self) -> Result<Self, AppError> {
        let model = match self.model {
            Some(model) => Some(
                model
                    .normalized()
                    .ok_or_else(|| AppError::validation("assistant.model"))?,
            ),
            None => None,
        };
        let summary_model = match self.summary_model {
            Some(model) => Some(
                model
                    .normalized()
                    .ok_or_else(|| AppError::validation("assistant.summaryModel"))?,
            ),
            None => None,
        };
        let consented = match self.consented {
            Some(consent) => Some(
                consent
                    .normalized()
                    .ok_or_else(|| AppError::validation("assistant.consented"))?,
            ),
            None => None,
        };
        let summary_consented = match self.summary_consented {
            Some(consent) => Some(
                consent
                    .normalized()
                    .ok_or_else(|| AppError::validation("assistant.summaryConsented"))?,
            ),
            None => None,
        };
        let excluded_accounts = canonical_accounts(&self.excluded_accounts)
            .ok_or_else(|| AppError::validation("assistant.excludedAccounts"))?;
        let instructions = self.instructions.trim().to_owned();
        if instructions.chars().count() > MAX_INSTRUCTIONS_CHARS {
            return Err(AppError::validation("assistant.instructions"));
        }
        let summary = self.summary.normalized()?;
        let period_digest = self.period_digest.normalized()?;
        let auto_tag_since = resolved_auto_tag_since(self.auto_tag, self.auto_tag_since);
        Ok(Self {
            model,
            summary_model,
            consented,
            summary_consented,
            excluded_accounts,
            instructions,
            summary,
            period_digest,
            auto_tag_since,
            ..self
        })
    }

    /// For stored files: keeps what is usable and truncates what is too long.
    pub(crate) fn sanitized(self) -> Self {
        let mut seen = HashSet::new();
        let excluded_accounts = self
            .excluded_accounts
            .iter()
            .filter_map(|id| Uuid::parse_str(id).ok())
            .map(|id| id.to_string())
            .filter(|id| seen.insert(id.clone()))
            .take(MAX_EXCLUDED_ACCOUNTS)
            .collect();
        Self {
            model: self.model.and_then(AiModelRef::normalized),
            summary_model: self.summary_model.and_then(AiModelRef::normalized),
            consented: self.consented.and_then(AiConsent::normalized),
            summary_consented: self.summary_consented.and_then(AiConsent::normalized),
            excluded_accounts,
            instructions: self
                .instructions
                .trim()
                .chars()
                .take(MAX_INSTRUCTIONS_CHARS)
                .collect::<String>()
                .trim()
                .to_owned(),
            summary: self.summary.sanitized(),
            period_digest: self.period_digest.sanitized(),
            auto_tag_since: resolved_auto_tag_since(self.auto_tag, self.auto_tag_since.clone()),
            ..self
        }
    }
}

/// Drops fields of the wrong type or with unknown values, so a hand-edited
/// file loses only that field.
pub(super) fn repair_assistant(value: &mut serde_json::Value) {
    let Some(section) = value.as_object_mut() else {
        return;
    };
    section.retain(|key, v| match key.as_str() {
        "reasoning" | "summaryReasoning" => {
            v.is_null()
                || serde_json::from_value::<
                    std::collections::BTreeMap<String, crate::ai::ThinkingLevel>,
                >(v.clone())
                .is_ok()
        }
        "enabled" | "saveHistory" | "readHtml" | "autoTag" => v.is_boolean(),
        "autoTagSince" => v.is_null() || v.is_string(),
        "model" | "summaryModel" => {
            v.is_null() || serde_json::from_value::<AiModelRef>(v.clone()).is_ok()
        }
        "consented" | "summaryConsented" => {
            v.is_null() || serde_json::from_value::<AiConsent>(v.clone()).is_ok()
        }
        "excludedAccounts" => v
            .as_array()
            .is_some_and(|a| a.iter().all(serde_json::Value::is_string)),
        "organize" | "aiDrafts" => serde_json::from_value::<AssistantMode>(v.clone()).is_ok(),
        "send" => serde_json::from_value::<AssistantSendMode>(v.clone()).is_ok(),
        "instructions" => v.is_string(),
        "summary" => repair_summary(v),
        "periodDigest" => repair_period_digest(v),
        "actionItems" => repair_action_items(v),
        _ => true,
    });
}

fn repair_period_digest(value: &mut serde_json::Value) -> bool {
    let Some(section) = value.as_object_mut() else {
        return false;
    };
    section.retain(|key, v| match key.as_str() {
        "enabled" => v.is_boolean(),
        "cadence" => serde_json::from_value::<PeriodDigestCadence>(v.clone()).is_ok(),
        "time" => v
            .as_str()
            .is_some_and(|time| parse_digest_time(time).is_some()),
        _ => true,
    });
    true
}

fn repair_action_items(value: &mut serde_json::Value) -> bool {
    let Some(section) = value.as_object_mut() else {
        return false;
    };
    section.retain(|key, v| match key.as_str() {
        "autoExtract" | "promptDismissed" => v.is_boolean(),
        _ => true,
    });
    true
}

/// Keeps a usable `summary` section, dropping its broken fields; `false`
/// drops the whole section.
fn repair_summary(value: &mut serde_json::Value) -> bool {
    let Some(section) = value.as_object_mut() else {
        return false;
    };
    section.retain(|key, v| match key.as_str() {
        "auto" => {
            v.is_boolean()
                || v.as_str()
                    .is_some_and(|text| EmailSummaryWhen::parse(text).is_some())
        }
        "collapsed" => v.is_boolean(),
        "since" => v.is_null() || v.is_string(),
        "senders" => v
            .as_array()
            .is_some_and(|a| a.iter().all(serde_json::Value::is_string)),
        "style" => serde_json::from_value::<SummaryStyle>(v.clone()).is_ok(),
        "language" => serde_json::from_value::<SummaryLanguage>(v.clone()).is_ok(),
        _ => true,
    });
    true
}

#[cfg(test)]
mod tests;

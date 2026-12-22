//! After a message body is downloaded, summarize it when the user asked for
//! summaries as mail arrives.
//!
//! One worker, one message at a time. A failure only leaves a diagnostic:
//! reading the message never depends on this. Mail received before the choice
//! was turned on, Junk, Trash, very short messages, and mailboxes the assistant
//! cannot see are not sent to the model. The same minimum length as the reader
//! (`AUTO_SUMMARY_MIN_CHARS` in the interface) applies here.
use std::{sync::Weak, time::Duration};

use chrono::DateTime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use super::{Assistant, AssistantPurpose, Gate, Inner, RunKind, StartRun};
use crate::{ErrorCode, diagnostics::DiagnosticEvent, storage::summaries::AutoSummarySource};

const MIN_TEXT_CHARS: usize = 200;
const BUSY_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Do not ask, and a later download of this message need not ask either.
    Skip,
    Ask,
}

pub(super) async fn run(
    inner: Weak<Inner>,
    tx: UnboundedSender<String>,
    mut incoming: UnboundedReceiver<String>,
) {
    while let Some(email_id) = incoming.recv().await {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        if let Err(code) = consider(&inner, &tx, &email_id).await
            && let Some(sink) = inner.events.diagnostics()
        {
            sink(DiagnosticEvent::AutoSummaryFailed { code });
        }
    }
}

async fn consider(
    inner: &std::sync::Arc<Inner>,
    tx: &UnboundedSender<String>,
    email_id: &str,
) -> Result<(), ErrorCode> {
    let snapshot = inner.settings.get().map_err(|error| error.code)?;
    let settings = snapshot.settings.assistant;
    if !settings.enabled || settings.summary.auto != crate::settings::EmailSummaryWhen::Receive {
        return Ok(());
    }
    let Some(since) = settings.summary.since.clone() else {
        return Ok(());
    };
    let ready = match inner.gate(AssistantPurpose::Summary).await {
        Ok(Gate::Ready(ready)) => ready,
        Ok(Gate::NeedsConsent) => return Ok(()),
        Err(error) if quiet(error.code) => return Ok(()),
        Err(error) => return Err(error.code),
    };
    let email_id_owned = email_id.to_owned();
    let source = inner
        .with_store(move |service| service.storage().auto_summary_source(&email_id_owned))
        .await
        .map_err(|error| error.code)?;
    let Some(source) = source else {
        return Ok(());
    };
    let excluded = ready
        .settings
        .excluded_accounts
        .iter()
        .any(|id| id == &source.account_id);
    if step(&source, &since, excluded) == Step::Skip {
        return Ok(());
    }
    let assistant = Assistant {
        inner: std::sync::Arc::clone(inner),
    };
    match assistant
        .start(StartRun {
            kind: RunKind::EmailSummary {
                email_id: email_id.to_owned(),
                style: None,
                language: None,
                fresh: None,
            },
        })
        .await
    {
        Ok(_) => Ok(()),
        Err(error) if error.code == ErrorCode::AssistantBusy => {
            tokio::time::sleep(BUSY_WAIT).await;
            let _ = tx.send(email_id.to_owned());
            Ok(())
        }
        Err(error)
            if quiet(error.code)
                || matches!(error.code, ErrorCode::NotFound | ErrorCode::BodyNotCached) =>
        {
            Ok(())
        }
        Err(error) => Err(error.code),
    }
}

fn quiet(code: ErrorCode) -> bool {
    matches!(
        code,
        ErrorCode::AssistantDisabled | ErrorCode::AiNotConfigured
    )
}

fn step(source: &AutoSummarySource, since: &str, excluded: bool) -> Step {
    if excluded
        || matches!(source.role.as_str(), "junk" | "trash")
        || received_before(source, since)
        || source.plain_text.trim().chars().count() < MIN_TEXT_CHARS
    {
        Step::Skip
    } else {
        Step::Ask
    }
}

fn received_before(source: &AutoSummarySource, since: &str) -> bool {
    let Ok(received) = DateTime::parse_from_rfc3339(&source.received_at) else {
        return true;
    };
    let Ok(since) = DateTime::parse_from_rfc3339(since) else {
        return true;
    };
    received < since
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(role: &str, received_at: &str, text: &str) -> AutoSummarySource {
        AutoSummarySource {
            account_id: "a".into(),
            received_at: received_at.into(),
            role: role.into(),
            plain_text: text.into(),
        }
    }

    #[test]
    fn only_new_long_mail_outside_junk_is_summarized() {
        let since = "2026-12-01T00:00:00Z";
        let long = "会议安排如下。".repeat(40);
        assert_eq!(
            step(
                &source("inbox", "2026-12-02T00:00:00Z", &long),
                since,
                false
            ),
            Step::Ask
        );
        assert_eq!(
            step(
                &source("inbox", "2026-11-01T00:00:00Z", &long),
                since,
                false
            ),
            Step::Skip
        );
        assert_eq!(
            step(&source("junk", "2026-12-02T00:00:00Z", &long), since, false),
            Step::Skip
        );
        assert_eq!(
            step(
                &source("trash", "2026-12-02T00:00:00Z", &long),
                since,
                false
            ),
            Step::Skip
        );
        assert_eq!(
            step(
                &source("inbox", "2026-12-02T00:00:00Z", "short"),
                since,
                false
            ),
            Step::Skip
        );
        assert_eq!(
            step(&source("inbox", "2026-12-02T00:00:00Z", &long), since, true),
            Step::Skip
        );
    }
}

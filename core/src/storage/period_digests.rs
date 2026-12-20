//! Saved automatic summaries of one day, week, or month.
//!
//! A row is the record for one period. Linked messages are the ones the
//! summary called out. Nothing here is written back to a mail server, and the
//! tables are not part of end-to-end sync.
use std::collections::HashSet;

use rusqlite::{OptionalExtension, params, params_from_iter};

use super::Storage;
use crate::error::AppError;

pub(crate) struct PeriodDigestSource {
    pub email_id: String,
    pub account_id: String,
    pub received_at: String,
    pub subject: String,
    pub sender: String,
    pub plain_text: String,
}

pub(crate) struct NewPeriodDigestMail {
    pub email_id: String,
    pub account_id: String,
    pub subject: String,
    pub sender: String,
    pub note: String,
    /// Which saved section this message belongs to. `0` when the summary is one block.
    pub section_index: i64,
}

pub(crate) struct NewPeriodDigestSection {
    pub heading: String,
    pub body: String,
}

pub(crate) struct NewPeriodDigest {
    pub id: String,
    pub cadence: String,
    pub period_key: String,
    pub range_start: String,
    pub range_end: String,
    pub created_at: String,
    pub title: String,
    pub body: String,
    pub sections: Vec<NewPeriodDigestSection>,
    pub mails: Vec<NewPeriodDigestMail>,
}

#[derive(Clone, Debug)]
pub(crate) struct StoredPeriodDigestMail {
    pub email_id: String,
    pub account_id: String,
    pub subject: String,
    pub sender: String,
    pub note: String,
}

#[derive(Clone, Debug)]
pub(crate) struct StoredPeriodDigestSection {
    pub heading: String,
    pub body: String,
    pub mails: Vec<StoredPeriodDigestMail>,
}

#[derive(Clone, Debug)]
pub(crate) struct StoredPeriodDigest {
    pub id: String,
    pub cadence: String,
    pub range_start: String,
    pub range_end: String,
    pub created_at: String,
    pub title: String,
    pub body: String,
    pub sections: Vec<StoredPeriodDigestSection>,
    pub mails: Vec<StoredPeriodDigestMail>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct SectionText {
    heading: String,
    body: String,
}

impl Storage {
    pub(crate) fn period_digest_exists(&self, period_key: &str) -> Result<bool, AppError> {
        Ok(self
            .db
            .query_row(
                "SELECT 1 FROM period_digests WHERE period_key = ?1",
                [period_key],
                |_| Ok(1),
            )
            .optional()?
            .is_some())
    }

    /// Keys already saved for one cadence (`daily`, `weekly`, or `monthly`).
    pub(crate) fn period_digest_keys(&self, cadence: &str) -> Result<HashSet<String>, AppError> {
        let mut statement = self
            .db
            .prepare("SELECT period_key FROM period_digests WHERE cadence = ?1")?;
        let rows = statement.query_map([cadence], |row| row.get(0))?;
        let mut keys = HashSet::new();
        for row in rows {
            keys.insert(row?);
        }
        Ok(keys)
    }

    /// Messages present in the half-open window `[start, end)`, newest first.
    /// Trash, Junk, and Drafts stay out. `hidden` accounts are left out.
    pub(crate) fn period_digest_sources(
        &self,
        start: &str,
        end: &str,
        hidden: &[String],
        limit: u32,
    ) -> Result<(u32, Vec<PeriodDigestSource>), AppError> {
        let mut sql = String::from(
            "FROM messages m
             JOIN folders f ON f.id = m.folder_id
             LEFT JOIN message_bodies b ON b.message_id = m.id
             WHERE m.remote_state = 'present'
               AND m.received_at >= ?1 AND m.received_at < ?2
               AND f.role NOT IN ('trash', 'junk', 'drafts')",
        );
        let mut values: Vec<String> = vec![start.to_owned(), end.to_owned()];
        if !hidden.is_empty() {
            sql.push_str(" AND m.account_id NOT IN (");
            for (index, id) in hidden.iter().enumerate() {
                if index > 0 {
                    sql.push(',');
                }
                sql.push('?');
                sql.push_str(&(values.len() + 1).to_string());
                values.push(id.clone());
            }
            sql.push(')');
        }
        let total: i64 = self.db.query_row(
            &format!("SELECT COUNT(*) {sql}"),
            params_from_iter(values.iter()),
            |row| row.get(0),
        )?;
        let listed = format!(
            "SELECT m.id, m.account_id, m.received_at, COALESCE(m.subject, ''),
                    COALESCE(NULLIF(m.from_name, ''), m.from_address, ''),
                    COALESCE(b.plain_text, '')
             {sql}
             ORDER BY m.received_at DESC, m.id DESC
             LIMIT {limit}"
        );
        let mut statement = self.db.prepare(&listed)?;
        let rows = statement.query_map(params_from_iter(values.iter()), |row| {
            Ok(PeriodDigestSource {
                email_id: row.get(0)?,
                account_id: row.get(1)?,
                received_at: row.get(2)?,
                subject: row.get(3)?,
                sender: row.get(4)?,
                plain_text: row.get(5)?,
            })
        })?;
        let mut sources = Vec::new();
        for row in rows {
            sources.push(row?);
        }
        Ok((u32::try_from(total).unwrap_or(u32::MAX), sources))
    }

    pub(crate) fn period_digest_insert(
        &mut self,
        digest: &NewPeriodDigest,
    ) -> Result<(), AppError> {
        let tx = self.db.transaction()?;
        let sections = serde_json::to_string(
            &digest
                .sections
                .iter()
                .map(|section| SectionText {
                    heading: section.heading.clone(),
                    body: section.body.clone(),
                })
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| "[]".to_owned());
        tx.execute(
            "INSERT INTO period_digests(
                id, cadence, period_key, range_start, range_end, created_at, title, body, sections
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                digest.id,
                digest.cadence,
                digest.period_key,
                digest.range_start,
                digest.range_end,
                digest.created_at,
                digest.title,
                digest.body,
                sections,
            ],
        )?;
        for (position, mail) in digest.mails.iter().enumerate() {
            tx.execute(
                "INSERT INTO period_digest_mails(
                    digest_id, position, email_id, account_id, subject, sender, note, section_index
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    digest.id,
                    i64::try_from(position).unwrap_or(i64::MAX),
                    mail.email_id,
                    mail.account_id,
                    mail.subject,
                    mail.sender,
                    mail.note,
                    mail.section_index,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn period_digest_list(
        &self,
        limit: u32,
    ) -> Result<Vec<StoredPeriodDigest>, AppError> {
        let mut statement = self.db.prepare(
            "SELECT id, cadence, range_start, range_end, created_at, title, body, sections
             FROM period_digests
             ORDER BY range_end DESC, created_at DESC
             LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit], |row| {
            let body: String = row.get(6)?;
            let raw: String = row.get(7)?;
            Ok(StoredPeriodDigest {
                id: row.get(0)?,
                cadence: row.get(1)?,
                range_start: row.get(2)?,
                range_end: row.get(3)?,
                created_at: row.get(4)?,
                title: row.get(5)?,
                body: body.clone(),
                sections: section_texts(&raw, &body),
                mails: Vec::new(),
            })
        })?;
        let mut digests = Vec::new();
        for row in rows {
            digests.push(row?);
        }
        let mut mails = self.db.prepare(
            "SELECT email_id, account_id, subject, sender, note, section_index
             FROM period_digest_mails
             WHERE digest_id = ?1
             ORDER BY position ASC",
        )?;
        for digest in &mut digests {
            let rows = mails.query_map([&digest.id], |row| {
                Ok((
                    StoredPeriodDigestMail {
                        email_id: row.get(0)?,
                        account_id: row.get(1)?,
                        subject: row.get(2)?,
                        sender: row.get(3)?,
                        note: row.get(4)?,
                    },
                    row.get::<_, i64>(5)?,
                ))
            })?;
            for row in rows {
                let (mail, index) = row?;
                let index = usize::try_from(index).unwrap_or(0);
                if digest.sections.is_empty() {
                    digest.sections.push(StoredPeriodDigestSection {
                        heading: String::new(),
                        body: digest.body.clone(),
                        mails: Vec::new(),
                    });
                }
                let index = index.min(digest.sections.len() - 1);
                digest.sections[index].mails.push(mail.clone());
                digest.mails.push(mail);
            }
        }
        Ok(digests)
    }
}

fn section_texts(raw: &str, body: &str) -> Vec<StoredPeriodDigestSection> {
    let parsed = serde_json::from_str::<Vec<SectionText>>(raw).unwrap_or_default();
    let parsed = if parsed.is_empty() && !body.trim().is_empty() {
        vec![SectionText {
            heading: String::new(),
            body: body.to_owned(),
        }]
    } else {
        parsed
    };
    parsed
        .into_iter()
        .map(|section| StoredPeriodDigestSection {
            heading: section.heading,
            body: section.body,
            mails: Vec::new(),
        })
        .collect()
}

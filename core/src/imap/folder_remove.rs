//! Deletes one IMAP mailbox after the caller has decided what happens to its mail.
//!
//! An empty mailbox is examined, released, then `DELETE`d. Mail the user chose
//! to discard is expunged when the server has `UIDPLUS`, then the mailbox is
//! deleted (which also removes anything the expunge did not). Mail the user
//! chose to keep is `UID MOVE`d, or copied and expunged, and only then is the
//! mailbox deleted. A server with neither `MOVE` nor `UIDPLUS` cannot move
//! mail out of the way.

use super::{ImapError, Session};

/// How the messages in the mailbox should be treated before it is deleted.
pub(crate) enum RemoveKind<'a> {
    /// Refuse when the server still reports any message.
    Empty,
    /// Expunge what is there, then delete the mailbox.
    DeleteMessages,
    /// Move every message into `target`, then delete the mailbox.
    Move { target: &'a str },
}

/// A mailbox that was deleted, or one that was not empty when it had to be.
pub(crate) struct MailboxRemoved {
    pub not_empty: bool,
    pub deleted_count: u32,
    /// `(source uid, destination uid, destination UIDVALIDITY)`.
    pub moved: Vec<(u32, u32, u32)>,
}

/// The mailbox is still there, but some messages may already have been moved.
#[derive(Debug)]
pub(crate) struct RemoveFailure {
    pub error: ImapError,
    pub moved: Vec<(u32, u32, u32)>,
}

const CHUNK: usize = 200;

pub(crate) async fn remove_mailbox(
    session: &mut Session,
    name: &str,
    kind: RemoveKind<'_>,
) -> Result<MailboxRemoved, RemoveFailure> {
    match kind {
        RemoveKind::Empty => remove_empty(session, name).await,
        RemoveKind::DeleteMessages => remove_with_messages(session, name).await,
        RemoveKind::Move { target } => move_then_remove(session, name, target).await,
    }
}

async fn remove_empty(session: &mut Session, name: &str) -> Result<MailboxRemoved, RemoveFailure> {
    let info = session.examine(name).await.map_err(fail)?;
    // A missing EXISTS is not proof the mailbox is empty.
    if info.exists.unwrap_or(1) > 0 {
        session.release_mailbox().await.map_err(fail)?;
        return Ok(MailboxRemoved {
            not_empty: true,
            deleted_count: 0,
            moved: Vec::new(),
        });
    }
    session.release_mailbox().await.map_err(fail)?;
    delete_mailbox(session, name, Vec::new()).await
}

async fn remove_with_messages(
    session: &mut Session,
    name: &str,
) -> Result<MailboxRemoved, RemoveFailure> {
    let mailbox = session.select(name).await.map_err(fail)?;
    if mailbox.read_only {
        let _ = session.release_mailbox().await;
        return Err(fail(ImapError::Mailbox("mailbox is read-only".into())));
    }
    let uids = session.search_all_uids().await.map_err(fail)?;
    if !uids.is_empty() && session.supports("UIDPLUS") {
        for chunk in uids.chunks(CHUNK) {
            session.mark_deleted(chunk).await.map_err(fail)?;
            session.uid_expunge(chunk).await.map_err(fail)?;
        }
    }
    session.release_mailbox().await.map_err(fail)?;
    let mut removed = delete_mailbox(session, name, Vec::new()).await?;
    removed.deleted_count = u32::try_from(uids.len()).unwrap_or(u32::MAX);
    Ok(removed)
}

async fn move_then_remove(
    session: &mut Session,
    name: &str,
    target: &str,
) -> Result<MailboxRemoved, RemoveFailure> {
    let can_move = session.supports("MOVE");
    let expunges = session.supports("UIDPLUS");
    if !can_move && !expunges {
        return Err(fail(ImapError::Unsupported("MOVE".into())));
    }
    session.examine(target).await.map_err(fail)?;
    let mailbox = session.select(name).await.map_err(fail)?;
    if mailbox.read_only {
        let _ = session.release_mailbox().await;
        return Err(fail(ImapError::Mailbox("mailbox is read-only".into())));
    }
    let uids = session.search_all_uids().await.map_err(fail)?;
    let mut moved = Vec::new();
    for chunk in uids.chunks(CHUNK) {
        let copied = if can_move {
            session.uid_move(chunk, target).await
        } else {
            match session.uid_copy(chunk, target).await {
                Ok(copied) => {
                    if let Err(error) = session.mark_deleted(chunk).await {
                        return Err(fail_moved(error, moved));
                    }
                    if let Err(error) = session.uid_expunge(chunk).await {
                        return Err(fail_moved(error, moved));
                    }
                    Ok(copied)
                }
                Err(error) => Err(error),
            }
        };
        match copied {
            Ok(Some(copy)) => {
                let validity = copy.uid_validity;
                for uid in chunk {
                    if let Some(destination) = copy.destination(*uid) {
                        moved.push((*uid, destination, validity));
                    }
                }
            }
            Ok(None) => {}
            Err(error) => return Err(fail_moved(error, moved)),
        }
    }
    if let Err(error) = session.release_mailbox().await {
        return Err(fail_moved(error, moved));
    }
    delete_mailbox(session, name, moved).await
}

async fn delete_mailbox(
    session: &mut Session,
    name: &str,
    moved: Vec<(u32, u32, u32)>,
) -> Result<MailboxRemoved, RemoveFailure> {
    if let Err(error) = session.delete_mailbox(name).await {
        return Err(fail_moved(error, moved));
    }
    // The mailbox is gone. A rejected UNSUBSCRIBE, or a dead session after
    // the delete, does not put it back.
    if let Err(error) = session.unsubscribe_mailbox(name).await
        && !error.session_usable()
    {
        return Ok(MailboxRemoved {
            not_empty: false,
            deleted_count: 0,
            moved,
        });
    }
    Ok(MailboxRemoved {
        not_empty: false,
        deleted_count: 0,
        moved,
    })
}

fn fail(error: ImapError) -> RemoveFailure {
    fail_moved(error, Vec::new())
}

fn fail_moved(error: ImapError, moved: Vec<(u32, u32, u32)>) -> RemoveFailure {
    RemoveFailure { error, moved }
}

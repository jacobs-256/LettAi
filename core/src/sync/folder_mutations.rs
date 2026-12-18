use std::sync::{Arc, Mutex};

use crate::{
    accounts::{AccountService, lock_service},
    imap::{self, folder_remove::RemoveKind},
};

/// Runs one persisted server-folder mutation. Folder creation and empty-folder
/// deletion are intentionally idempotent at the ledger level: a failed round
/// leaves a failed record and restores the local projection for the next retry.
pub(crate) async fn run_round(
    service: &Arc<Mutex<AccountService>>,
    account_id: &str,
) -> Option<bool> {
    let Some(mutation) = (|| {
        let mut service = lock_service(service);
        service
            .claim_server_folder_mutation(account_id)
            .ok()
            .flatten()
    })() else {
        return None;
    };
    let plan = match lock_service(service).sync_plan(account_id) {
        Ok(plan) if plan.mailbox_source_id == mutation.mailbox_source_id => plan,
        Ok(_) => {
            let _ = lock_service(service)
                .rollback_server_folder_mutation(&mutation.id, "account changed");
            return Some(false);
        }
        Err(error) => {
            let _ = lock_service(service)
                .rollback_server_folder_mutation(&mutation.id, &format!("{error:?}"));
            return Some(false);
        }
    };
    let mut session = match imap::open_session(&plan.route, &plan.login).await {
        Ok(session) => session,
        Err(error) => {
            let _ = lock_service(service)
                .rollback_server_folder_mutation(&mutation.id, &error.to_string());
            return Some(false);
        }
    };
    let result = match mutation.kind {
        crate::storage::folder_mutations::Kind::Create => {
            match session.create_mailbox(&mutation.remote_name).await {
                Err(error) => Err(format!("{error:?}")),
                Ok(()) => match session.subscribe_mailbox(&mutation.remote_name).await {
                    Ok(()) | Err(crate::imap::ImapError::Rejected) => Ok(()),
                    Err(error) => Err(format!("{error:?}")),
                },
            }
        }
        crate::storage::folder_mutations::Kind::Delete => {
            crate::imap::folder_remove::remove_mailbox(
                &mut session,
                &mutation.remote_name,
                RemoveKind::Empty,
            )
            .await
            .map_err(|error| format!("{error:?}"))
            .and_then(|removal| {
                if removal.not_empty {
                    Err("folder is not empty".to_owned())
                } else {
                    Ok(())
                }
            })
        }
    };
    let _ = session.logout().await;
    match result {
        Ok(()) => {
            let _ = lock_service(service).ack_server_folder_mutation(&mutation.id);
            Some(true)
        }
        Err(error) => {
            let _ = lock_service(service).rollback_server_folder_mutation(&mutation.id, &error);
            Some(false)
        }
    }
}

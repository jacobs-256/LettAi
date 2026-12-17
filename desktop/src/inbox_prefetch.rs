use lettai_core::{AccountSyncState, LettaiCore, SyncPhase};
use tauri::{AppHandle, Emitter, EventTarget, Manager};

use crate::{state::DesktopState, window_chrome::MAIN_WINDOW};

pub(crate) fn after_sync(app: &AppHandle, sync: &AccountSyncState) {
    if sync.phase == SyncPhase::Idle
        && sync.last_synced_at.is_some()
        && let Some(state) = app.try_state::<DesktopState>()
        && let Ok(core) = state.core()
    {
        request(app, &core, sync.account_id.clone());
    }
}

pub(crate) fn start_synced_accounts(app: &AppHandle, core: &LettaiCore) {
    for sync in core.sync_states() {
        if sync.phase == SyncPhase::Idle && sync.last_synced_at.is_some() {
            request(app, core, sync.account_id);
        }
    }
}

fn request(app: &AppHandle, core: &LettaiCore, account_id: String) {
    let app = app.clone();
    core.request_inbox_prefetch(account_id, move |ids| {
        let _ = app.emit_to(
            EventTarget::webview_window(MAIN_WINDOW),
            "lettai://inbox-bodies-cached",
            ids,
        );
    });
}

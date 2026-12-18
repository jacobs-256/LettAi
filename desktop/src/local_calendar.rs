//! Reads the macOS calendar into the single local source. Other systems report
//! that the action is unsupported and do not create a source.
use std::time::Duration;

use lettai_core::{ApiResult, AppError, ErrorCode};
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

use crate::{
    commands::{self, EmptyArgs},
    eventkit::{self, CalendarAccess, NativeAddOutcome},
    state::DesktopState,
};

fn parse_empty(body: &tauri::ipc::InvokeBody) -> Result<(), AppError> {
    let tauri::ipc::InvokeBody::Json(value) = body else {
        return Err(AppError::validation("request"));
    };
    serde_json::from_value::<EmptyArgs>(value.clone())
        .map(|_| ())
        .map_err(|_| AppError::validation("request"))
}

#[tauri::command]
pub(crate) async fn schedules_import_macos(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<NativeAddOutcome>, ()> {
    let args = commands::authorize(&window, "schedules_import_macos")
        .and_then(|_| parse_empty(request.body()));
    Ok(commands::respond(
        async {
            args?;
            if !cfg!(target_os = "macos") {
                return Ok(NativeAddOutcome::Unsupported);
            }
            let (tx, rx) = std::sync::mpsc::channel();
            window
                .run_on_main_thread(move || eventkit::begin_calendar_read_access(tx))
                .map_err(|_| AppError::new(ErrorCode::Internal))?;
            let access = rx
                .recv_timeout(Duration::from_secs(120))
                .map_err(|_| AppError::new(ErrorCode::Internal))?;
            if access != CalendarAccess::Granted {
                if let Some(url) =
                    eventkit::privacy_settings_url(lettai_core::ActionItemKind::Event)
                {
                    let _ = app.opener().open_url(url, None::<&str>);
                }
                let _ = state.core()?.note_macos_calendar_error();
                return Ok(NativeAddOutcome::PermissionDenied);
            }
            let read = tokio::task::spawn_blocking(eventkit::read_local_calendar)
                .await
                .map_err(|_| AppError::new(ErrorCode::Internal))?;
            match read {
                Ok(events) => {
                    state.core()?.import_macos_calendar(events)?;
                    Ok(NativeAddOutcome::Added)
                }
                Err(outcome) => {
                    if outcome == NativeAddOutcome::PermissionDenied {
                        if let Some(url) =
                            eventkit::privacy_settings_url(lettai_core::ActionItemKind::Event)
                        {
                            let _ = app.opener().open_url(url, None::<&str>);
                        }
                        let _ = state.core()?.note_macos_calendar_error();
                    }
                    Ok(outcome)
                }
            }
        }
        .await,
    ))
}

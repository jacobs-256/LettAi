//! Main-window close policy. Window visibility never owns the Rust mail workers.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use lettai_core::{
    ApiResult, AppError, CloseBehavior, ErrorCode, SettingsSnapshot, SupportedLocale,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewWindow};
use tauri_plugin_window_state::AppHandleExt;

use crate::commands::{authorize, parse, respond};
use crate::state::DesktopState;
use crate::window_chrome::{self, MAIN_WINDOW, Platform};

const EVENT: &str = "lettai://lifecycle";
const DESKTOP_ACTION_EVENT: &str = "lettai://desktop-action";
const MAX_PENDING_MAILTO: usize = 8;

/// How long after the main window exists its page may take to make its first
/// call. Past this a page that still has not is treated as blank: no close
/// prompt can be answered, so the window is closed directly.
const PAGE_BOOT_GRACE: Duration = Duration::from_secs(5);

/// How often to check that a fullscreen window has left its Space. The exit
/// animation finishes in well under a second; the cap is only a backstop.
const FULLSCREEN_HIDE_INTERVAL: Duration = Duration::from_millis(50);
const FULLSCREEN_HIDE_ATTEMPTS: u32 = 80;
/// Polls with the native fullscreen style mask already clear before hiding
/// without `windowDidExitFullScreen`. The mask can drop at the start of the
/// transition, so this wait is long enough for that animation to finish.
const FULLSCREEN_HIDE_FALLBACK_POLLS: u32 = 16;
/// Hides after the Space is gone. AppKit orders the window back on screen
/// while restoring the title bar and a previously maximized frame, which is
/// why one hide only leaves fullscreen.
const FULLSCREEN_REHIDE_DELAYS_MS: [u64; 4] = [0, 150, 500, 1200];

pub(crate) struct LifecycleState(Mutex<Inner>);

struct Inner {
    policy: CloseBehavior,
    release_ui_in_background: bool,
    settings_revision: u64,
    locale: SupportedLocale,
    show_menu_bar_icon: bool,
    #[cfg(target_os = "macos")]
    hide_dock: Option<bool>,
    background_available: bool,
    background_checked: bool,
    desktop_ready: bool,
    main_ready: bool,
    /// When the main window was created. A page that has not called back this
    /// long after it exists is blank, not booting.
    main_created_at: Option<Instant>,
    pending: Option<u64>,
    resolving: bool,
    /// Generation waiting for the main window to flush inline drafts before
    /// destroying the WebView to enter background.
    releasing: Option<u64>,
    /// True while the main window has been intentionally destroyed (or skipped
    /// on a silent login start) so only the Rust core stays resident.
    main_released: bool,
    /// An open arrived after destroy was queued but before its Destroyed event.
    reopen_after_destroy: bool,
    /// True during a login launch while startup preferences are still loading
    /// before deciding whether to create the main window.
    login_deferred: bool,
    /// One-shot guard set right before destroying the last window on purpose so
    /// Tauri's `ExitRequested { code: None }` does not quit the background core.
    expect_empty_exit: bool,
    pending_desktop_action: Option<serde_json::Value>,
    pending_mailto: std::collections::VecDeque<String>,
    pending_open_request: Option<crate::notifications::OpenRequest>,
    generation: u64,
    revision: u64,
    quit_timed_out: bool,
    recovery_pending: bool,
    /// Some((silent, release_ui)) waits for the first tray-host probe before
    /// deciding whether to leave a login-launched app without a visible window.
    startup_silent: Option<(bool, bool)>,
    /// Last issued fullscreen-hide generation. Never reused, so a poller from
    /// an earlier close cannot act on a later one.
    fullscreen_hide_generation: u64,
    /// Non-zero while macOS must leave fullscreen before the window is hidden.
    /// Matches [`Self::fullscreen_hide_generation`] for the wait that is armed.
    hide_after_fullscreen: u64,
    /// Generation whose `windowDidExitFullScreen` notification has arrived.
    fullscreen_exit_seen: u64,
    /// Generation whose post-exit hide sequence has started.
    fullscreen_hide_started: u64,
}

impl Default for LifecycleState {
    fn default() -> Self {
        Self(Mutex::new(Inner {
            policy: CloseBehavior::Ask,
            release_ui_in_background: false,
            settings_revision: 0,
            locale: crate::locale::system_locale(),
            // Keep the native tray hidden until persisted settings load. This
            // avoids briefly showing it for users who explicitly turned it off.
            show_menu_bar_icon: false,
            #[cfg(target_os = "macos")]
            hide_dock: None,
            background_available: cfg!(target_os = "macos"),
            background_checked: false,
            desktop_ready: false,
            main_ready: false,
            main_created_at: None,
            pending: None,
            resolving: false,
            releasing: None,
            main_released: false,
            reopen_after_destroy: false,
            login_deferred: false,
            expect_empty_exit: false,
            pending_desktop_action: None,
            pending_mailto: std::collections::VecDeque::new(),
            pending_open_request: None,
            generation: 0,
            revision: 0,
            quit_timed_out: false,
            recovery_pending: false,
            startup_silent: None,
            fullscreen_hide_generation: 0,
            hide_after_fullscreen: 0,
            fullscreen_exit_seen: 0,
            fullscreen_hide_started: 0,
        }))
    }
}

impl LifecycleState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    platform: Platform,
    background_available: bool,
    /// This platform can show the unread number on the app icon.
    badge_available: bool,
    /// The tray icon can flash for new mail (Windows).
    tray_flash_available: bool,
    close_request_id: Option<u64>,
    release_request_id: Option<u64>,
    quitting: bool,
    quit_request_id: Option<u64>,
    quit_timed_out: bool,
    revision: u64,
}

fn snapshot(app: &AppHandle, state: &LifecycleState) -> Snapshot {
    let inner = state.lock();
    Snapshot {
        platform: window_chrome::current_platform(),
        background_available: inner.background_available,
        badge_available: crate::badge::SUPPORTED,
        tray_flash_available: cfg!(target_os = "windows"),
        close_request_id: inner.pending,
        release_request_id: inner.releasing,
        quitting: crate::compose::is_quitting(app),
        quit_request_id: crate::compose::quit_generation(app),
        quit_timed_out: inner.quit_timed_out,
        revision: inner.revision,
    }
}

pub(crate) fn publish(app: &AppHandle) {
    let Some(state) = app.try_state::<LifecycleState>() else {
        return;
    };
    {
        let mut inner = state.lock();
        inner.revision += 1;
        if crate::compose::is_quitting(app) {
            inner.quit_timed_out = false;
            inner.pending = None;
            inner.resolving = false;
            inner.releasing = None;
        }
    }
    let _ = app.emit_to(
        EventTarget::webview_window(MAIN_WINDOW),
        EVENT,
        snapshot(app, &state),
    );
    crate::tray::refresh(app);
}

pub(crate) fn quit_timed_out(app: &AppHandle) {
    if let Some(state) = app.try_state::<LifecycleState>() {
        state.lock().quit_timed_out = true;
        window_chrome::focus_main_window(app);
        publish(app);
    }
}

/// None means the user must choose, including when a remembered tray choice
/// cannot be fulfilled in the current desktop session.
fn close_action(policy: CloseBehavior, background_available: bool) -> Option<CloseBehavior> {
    match policy {
        CloseBehavior::Ask => None,
        CloseBehavior::Background if !background_available => None,
        other => Some(other),
    }
}

/// A page that never loaded cannot render the close prompt, so closing it
/// through the page would leave the window ignoring every close until the
/// process is killed. Only a window that has been on screen longer than
/// [`PAGE_BOOT_GRACE`] without a single call from its page qualifies; a page
/// still booting keeps the normal prompt.
fn close_bypasses_page(main_ready: bool, created: Option<Instant>, now: Instant) -> bool {
    !main_ready
        && created.is_some_and(|created| now.saturating_duration_since(created) >= PAGE_BOOT_GRACE)
}

/// Whether a close must bypass the page, recording it so a blank window is
/// visible in diagnostics.
pub(crate) fn close_without_page(app: &AppHandle) -> bool {
    let bypass = app.try_state::<LifecycleState>().is_some_and(|state| {
        let inner = state.lock();
        close_bypasses_page(inner.main_ready, inner.main_created_at, Instant::now())
    });
    if bypass {
        crate::diagnostics::record(
            app,
            lettai_core::diagnostics::DiagnosticEvent::CloseWithoutUi,
        );
    }
    bypass
}

pub(crate) fn close_main_requested(app: &AppHandle) {
    if crate::compose::is_quitting(app) {
        return;
    }
    // A second close during the fullscreen exit must not hide the window out
    // from under a new prompt. Background re-arms the wait itself.
    cancel_fullscreen_background_hide(app);
    let Some(state) = app.try_state::<LifecycleState>() else {
        return;
    };
    let action = {
        let mut inner = state.lock();
        if inner.pending.is_some() || inner.resolving || inner.releasing.is_some() {
            return;
        }
        let action = close_action(inner.policy, inner.background_available);
        if action.is_none() {
            inner.generation += 1;
            inner.pending = Some(inner.generation);
        }
        action
    };
    match action {
        Some(CloseBehavior::Background) => {
            if enter_background(app).is_err() {
                ask_again(app);
            }
        }
        Some(CloseBehavior::Quit) => crate::compose::request_quit(app),
        _ => {
            window_chrome::focus_main_window(app);
            publish(app);
        }
    }
}

fn ask_again(app: &AppHandle) {
    if let Some(state) = app.try_state::<LifecycleState>() {
        let mut inner = state.lock();
        inner.generation += 1;
        inner.pending = Some(inner.generation);
        inner.resolving = false;
        inner.releasing = None;
        drop(inner);
        window_chrome::focus_main_window(app);
        publish(app);
    }
}

/// Whether hiding must wait until the window has left its fullscreen Space.
/// Ordering a fullscreen window out on macOS leaves that Space on screen, with
/// the webview painted black, so the window looks closed but is not.
fn background_hides_after_fullscreen_exit(fullscreen: bool) -> bool {
    cfg!(target_os = "macos") && fullscreen
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FullscreenHide {
    /// The fullscreen Space is still up.
    Wait,
    /// The Space is gone; start hiding.
    Hide,
    /// A hide sequence is already running. Leave its generation armed.
    Busy,
    /// The wait was cancelled, or the app is quitting.
    Stop,
}

/// One poll while a fullscreen window is waiting to hide into the background.
///
/// `space_gone` is AppKit's `windowDidExitFullScreen`, or the native style
/// mask having stayed clear for [`FULLSCREEN_HIDE_FALLBACK_POLLS`]. Tauri's
/// `is_fullscreen` cannot be used: `set_fullscreen(false)` clears it before
/// `toggleFullScreen:` runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FullscreenExit {
    armed: bool,
    quitting: bool,
    space_gone: bool,
    started: bool,
}

fn fullscreen_hide_step(exit: FullscreenExit) -> FullscreenHide {
    if !exit.armed || exit.quitting {
        FullscreenHide::Stop
    } else if exit.started {
        FullscreenHide::Busy
    } else if exit.space_gone {
        FullscreenHide::Hide
    } else {
        FullscreenHide::Wait
    }
}

/// `None` when the native window cannot be read. That is not "still in the
/// Space": a failed lookup must not block a normal hide, and must not be
/// treated as permission to order a fullscreen window out.
fn native_fullscreen_space(window: &tauri::WebviewWindow) -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        macos_fullscreen_space(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        Some(false)
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn macos_fullscreen_space(window: &tauri::WebviewWindow) -> Option<bool> {
    let ptr = window.ns_window().ok()?;
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ns_window()` is the live NSWindow for this webview. The caller
    // is on the main thread, which is where AppKit reads the style mask, and
    // the window was just retrieved so the pointer is still valid.
    let ns_window: &objc2_app_kit::NSWindow = unsafe { &*ptr.cast() };
    Some(
        ns_window
            .styleMask()
            .contains(objc2_app_kit::NSWindowStyleMask::FullScreen),
    )
}

fn enter_background(app: &AppHandle) -> Result<(), AppError> {
    let state = app.state::<LifecycleState>();
    if !state.lock().background_available {
        return Err(AppError::validation("backgroundUnavailable"));
    }
    let window = app
        .get_webview_window(MAIN_WINDOW)
        .ok_or_else(|| AppError::new(ErrorCode::Internal))?;
    let tauri_fullscreen = window.is_fullscreen().unwrap_or(false);
    let native_fullscreen = native_fullscreen_space(&window) == Some(true);
    if background_hides_after_fullscreen_exit(tauri_fullscreen || native_fullscreen) {
        let generation = {
            let mut inner = state.lock();
            let mut next = inner.fullscreen_hide_generation.wrapping_add(1);
            if next == 0 {
                next = 1;
            }
            inner.fullscreen_hide_generation = next;
            inner.hide_after_fullscreen = next;
            inner.fullscreen_exit_seen = 0;
            inner.fullscreen_hide_started = 0;
            next
        };
        // Listen before toggling. With Reduce Motion the exit notification
        // can arrive before `set_fullscreen` returns.
        #[cfg(target_os = "macos")]
        register_fullscreen_exit_observer(app, &window, generation);
        let exited = if tauri_fullscreen {
            window
                .set_fullscreen(false)
                .map_err(|_| AppError::new(ErrorCode::Internal))
        } else {
            toggle_native_fullscreen(&window);
            Ok(())
        };
        if let Err(error) = exited {
            cancel_fullscreen_background_hide(app);
            return Err(error);
        }
        schedule_fullscreen_background_hide(app.clone(), generation);
        return Ok(());
    }
    finish_background_hide(app, &window)
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn toggle_native_fullscreen(window: &tauri::WebviewWindow) {
    let Ok(ptr) = window.ns_window() else {
        return;
    };
    if ptr.is_null() {
        return;
    }
    // SAFETY: same main-thread NSWindow as `macos_fullscreen_space`. Tao's
    // fullscreen flag is already clear, so `set_fullscreen(false)` would
    // not toggle a Space the green button opened without updating that flag.
    let ns_window: &objc2_app_kit::NSWindow = unsafe { &*ptr.cast() };
    ns_window.toggleFullScreen(None);
}

#[cfg(not(target_os = "macos"))]
fn toggle_native_fullscreen(window: &tauri::WebviewWindow) {
    let _ = window;
}

/// Hide the main window and, when background power saving is on, ask the page
/// to flush its drafts before the WebView is destroyed.
fn finish_background_hide(app: &AppHandle, window: &tauri::WebviewWindow) -> Result<(), AppError> {
    hide_main_for_background(app, window, true)
}

/// `finish` releases the hidden page. A fullscreen exit hides several times
/// first, because AppKit shows the window again after the first `orderOut:`.
fn hide_main_for_background(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    finish: bool,
) -> Result<(), AppError> {
    window
        .hide()
        .map_err(|_| AppError::new(ErrorCode::Internal))?;
    #[cfg(target_os = "macos")]
    crate::tray::background(app);
    if !finish {
        return Ok(());
    }
    // Keep the hidden page alive until it acknowledges its saves. A page still
    // starting up will pick up the same generation in app_get_lifecycle.
    let release = {
        let state = app.state::<LifecycleState>();
        let mut inner = state.lock();
        inner.hide_after_fullscreen = 0;
        inner.fullscreen_exit_seen = 0;
        inner.fullscreen_hide_started = 0;
        if inner.release_ui_in_background {
            inner.generation += 1;
            inner.releasing = Some(inner.generation);
        }
        inner.release_ui_in_background
    };
    if release {
        publish(app);
    }
    window_chrome::refresh_activity(app);
    Ok(())
}

/// Poll until the fullscreen Space is gone, then hide more than once.
fn schedule_fullscreen_background_hide(app: AppHandle, generation: u64) {
    tauri::async_runtime::spawn(async move {
        for poll in 1..=FULLSCREEN_HIDE_ATTEMPTS {
            tokio::time::sleep(FULLSCREEN_HIDE_INTERVAL).await;
            let (tx, rx) = tokio::sync::oneshot::channel();
            let handle = app.clone();
            if app
                .run_on_main_thread(move || {
                    let _ = tx.send(poll_fullscreen_background_hide(&handle, generation, poll));
                })
                .is_err()
            {
                return;
            }
            match rx.await {
                Ok(FullscreenHide::Wait) => continue,
                Ok(FullscreenHide::Hide) => {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if begin_fullscreen_hide_sequence(&handle, generation) {
                            spawn_fullscreen_rehides(handle, generation);
                        }
                    });
                    return;
                }
                _ => return,
            }
        }
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let still_waiting = handle.try_state::<LifecycleState>().is_some_and(|state| {
                let inner = state.lock();
                inner.hide_after_fullscreen == generation && inner.fullscreen_hide_started == 0
            });
            if still_waiting {
                cancel_fullscreen_background_hide(&handle);
                // Leaving fullscreen did not finish. Ask again instead of
                // ordering the window out of a Space that is still on screen.
                ask_again(&handle);
            }
        });
    });
}

fn poll_fullscreen_background_hide(app: &AppHandle, generation: u64, poll: u32) -> FullscreenHide {
    let Some(state) = app.try_state::<LifecycleState>() else {
        return FullscreenHide::Stop;
    };
    let (armed, exit_seen, started) = {
        let inner = state.lock();
        (
            inner.hide_after_fullscreen == generation,
            inner.fullscreen_exit_seen == generation,
            inner.fullscreen_hide_started == generation,
        )
    };
    let quitting = crate::compose::is_quitting(app);
    // A failed lookup is not "the Space is gone". Only a mask that is present
    // and clear, or the exit notification, may start the hide.
    let mask_clear = app
        .get_webview_window(MAIN_WINDOW)
        .and_then(|window| native_fullscreen_space(&window))
        == Some(false);
    fullscreen_hide_step(FullscreenExit {
        armed,
        quitting,
        space_gone: exit_seen || (mask_clear && poll >= FULLSCREEN_HIDE_FALLBACK_POLLS),
        started,
    })
}

fn begin_fullscreen_hide_sequence(app: &AppHandle, generation: u64) -> bool {
    let Some(state) = app.try_state::<LifecycleState>() else {
        return false;
    };
    let mut inner = state.lock();
    if inner.hide_after_fullscreen != generation
        || inner.fullscreen_hide_started == generation
        || crate::compose::is_quitting(app)
    {
        return false;
    }
    inner.fullscreen_hide_started = generation;
    true
}

fn spawn_fullscreen_rehides(app: AppHandle, generation: u64) {
    tauri::async_runtime::spawn(async move {
        let mut elapsed = 0u64;
        let last = FULLSCREEN_REHIDE_DELAYS_MS.len().saturating_sub(1);
        for (index, at) in FULLSCREEN_REHIDE_DELAYS_MS.into_iter().enumerate() {
            let wait = at.saturating_sub(elapsed);
            if wait > 0 {
                tokio::time::sleep(Duration::from_millis(wait)).await;
            }
            elapsed = at;
            let finish = index == last;
            let (tx, rx) = tokio::sync::oneshot::channel();
            let handle = app.clone();
            if app
                .run_on_main_thread(move || {
                    let still = handle.try_state::<LifecycleState>().is_some_and(|state| {
                        state.lock().hide_after_fullscreen == generation
                            && !crate::compose::is_quitting(&handle)
                    });
                    if !still {
                        let _ = tx.send(false);
                        return;
                    }
                    if let Some(window) = handle.get_webview_window(MAIN_WINDOW) {
                        let _ = hide_main_for_background(&handle, &window, finish);
                    } else if finish {
                        if let Some(state) = handle.try_state::<LifecycleState>() {
                            let mut inner = state.lock();
                            if inner.hide_after_fullscreen == generation {
                                inner.hide_after_fullscreen = 0;
                                inner.fullscreen_exit_seen = 0;
                                inner.fullscreen_hide_started = 0;
                            }
                        }
                    }
                    if finish {
                        #[cfg(target_os = "macos")]
                        clear_fullscreen_exit_observer();
                    }
                    let _ = tx.send(true);
                })
                .is_err()
            {
                return;
            }
            if !matches!(rx.await, Ok(true)) {
                return;
            }
        }
    });
}

/// Dock, Finder, or another close click arrived before the window stayed
/// hidden. Do not hide afterwards.
pub(crate) fn cancel_fullscreen_background_hide(app: &AppHandle) {
    if let Some(state) = app.try_state::<LifecycleState>() {
        let mut inner = state.lock();
        inner.hide_after_fullscreen = 0;
        inner.fullscreen_exit_seen = 0;
        inner.fullscreen_hide_started = 0;
    }
    #[cfg(target_os = "macos")]
    clear_fullscreen_exit_observer();
}

fn note_fullscreen_exited(app: &AppHandle, generation: u64) {
    let Some(state) = app.try_state::<LifecycleState>() else {
        return;
    };
    let mut inner = state.lock();
    if inner.hide_after_fullscreen == generation {
        inner.fullscreen_exit_seen = generation;
    }
}

#[cfg(target_os = "macos")]
fn register_fullscreen_exit_observer(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    generation: u64,
) {
    macos_fullscreen_exit::register(app, window, generation);
}

#[cfg(target_os = "macos")]
fn clear_fullscreen_exit_observer() {
    macos_fullscreen_exit::clear();
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos_fullscreen_exit {
    use std::cell::RefCell;
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
    use objc2_app_kit::NSWindowDidExitFullScreenNotification;
    use objc2_foundation::{NSNotification, NSNotificationCenter};
    use tauri::AppHandle;

    use super::{begin_fullscreen_hide_sequence, note_fullscreen_exited, spawn_fullscreen_rehides};

    thread_local! {
        static OBSERVER: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
            const { RefCell::new(None) };
    }

    pub(super) fn clear() {
        let Some(observer) = OBSERVER.with(|slot| slot.borrow_mut().take()) else {
            return;
        };
        // SAFETY: the token came from `addObserverForName` on this thread, and
        // the center still holds it until `removeObserver`. The pointer is the
        // observer object itself.
        unsafe {
            let object = &*Retained::as_ptr(&observer).cast::<AnyObject>();
            NSNotificationCenter::defaultCenter().removeObserver(object);
        }
    }

    pub(super) fn register(app: &AppHandle, window: &tauri::WebviewWindow, generation: u64) {
        clear();
        let Ok(ptr) = window.ns_window() else {
            return;
        };
        if ptr.is_null() {
            return;
        }
        // SAFETY: main-thread NSWindow for this webview, valid while the
        // window exists. The center copies the block and retains the token.
        let ns_window: &objc2_app_kit::NSWindow = unsafe { &*ptr.cast() };
        let app = app.clone();
        let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
            note_fullscreen_exited(&app, generation);
            if begin_fullscreen_hide_sequence(&app, generation) {
                spawn_fullscreen_rehides(app.clone(), generation);
            }
        });
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWindowDidExitFullScreenNotification),
                Some(ns_window.as_ref()),
                None,
                &block,
            )
        };
        OBSERVER.with(|slot| *slot.borrow_mut() = Some(observer));
    }
}

fn destroy_main_for_background(app: &AppHandle) -> Result<(), AppError> {
    if crate::compose::is_quitting(app) {
        return Ok(());
    }
    let state = app.state::<LifecycleState>();
    if !state.lock().background_available {
        return Err(AppError::validation("backgroundUnavailable"));
    }
    let _ = app.save_window_state(window_chrome::WINDOW_STATE_FLAGS);
    let window = app.get_webview_window(MAIN_WINDOW);
    let (prev_main_ready, prev_desktop_ready) = {
        let mut inner = state.lock();
        let previous = (inner.main_ready, inner.desktop_ready);
        inner.main_ready = false;
        inner.desktop_ready = false;
        inner.releasing = None;
        inner.pending = None;
        inner.resolving = false;
        inner.main_released = true;
        previous
    };
    if let Some(window) = window
        && window.destroy().is_err()
    {
        let mut inner = state.lock();
        inner.main_ready = prev_main_ready;
        inner.desktop_ready = prev_desktop_ready;
        inner.main_released = false;
        return Err(AppError::new(ErrorCode::Internal));
    }
    if let Some(protocol) = app.try_state::<std::sync::Arc<crate::body_protocol::BodyProtocol>>() {
        protocol.revoke_all();
    }
    if let Some(inline) = app.try_state::<crate::compose::InlineComposerDraft>() {
        inline.clear();
    }
    window_chrome::refresh_activity(app);
    crate::tray::refresh(app);
    Ok(())
}

pub(crate) fn settings_changed(app: &AppHandle, snapshot: &SettingsSnapshot) {
    if let Some(state) = app.try_state::<LifecycleState>() {
        let mut inner = state.lock();
        if snapshot.revision < inner.settings_revision {
            return;
        }
        inner.settings_revision = snapshot.revision;
        inner.policy = snapshot.settings.general.close_behavior;
        inner.release_ui_in_background = snapshot.settings.general.release_ui_in_background;
        inner.locale = snapshot.effective_locale;
        inner.show_menu_bar_icon = snapshot.settings.general.show_menu_bar_icon;
        #[cfg(target_os = "macos")]
        {
            inner.hide_dock = Some(snapshot.settings.general.hide_dock_in_background);
        }
        drop(inner);
        crate::tray::refresh(app);
    }
}

pub(crate) fn main_ready(app: &AppHandle) -> bool {
    app.try_state::<LifecycleState>()
        .is_some_and(|state| state.lock().main_ready)
}

pub(crate) fn desktop_ready(app: &AppHandle) -> bool {
    app.try_state::<LifecycleState>()
        .is_some_and(|state| state.lock().desktop_ready)
}

pub(crate) fn can_dispatch_desktop_action(app: &AppHandle) -> bool {
    let core_ready = app
        .try_state::<DesktopState>()
        .is_some_and(|state| state.core().is_ok());
    app.try_state::<LifecycleState>().is_some_and(|state| {
        let inner = state.lock();
        inner.desktop_ready || (inner.main_released && core_ready)
    })
}

pub(crate) fn is_main_released(app: &AppHandle) -> bool {
    app.try_state::<LifecycleState>()
        .is_some_and(|state| state.lock().main_released)
}

pub(crate) fn can_recreate_main_window(app: &AppHandle) -> bool {
    app.try_state::<LifecycleState>().is_some_and(|state| {
        let inner = state.lock();
        inner.main_released || inner.login_deferred
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn hide_background_dock(app: &AppHandle) -> Option<bool> {
    app.state::<LifecycleState>().lock().hide_dock
}

pub(crate) fn set_login_startup_deferred(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    crate::tray::background(app);
    if let Some(state) = app.try_state::<LifecycleState>() {
        state.lock().login_deferred = true;
    }
}

pub(crate) fn mark_main_created(app: &AppHandle) {
    if let Some(state) = app.try_state::<LifecycleState>() {
        let mut inner = state.lock();
        inner.main_released = false;
        inner.login_deferred = false;
        inner.releasing = None;
        inner.expect_empty_exit = false;
        inner.main_created_at = Some(Instant::now());
    }
}

pub(crate) fn cancel_releasing(app: &AppHandle) {
    let cancelled = app.try_state::<LifecycleState>().is_some_and(|state| {
        let mut inner = state.lock();
        inner.releasing.take().is_some()
    });
    if cancelled {
        publish(app);
    }
}

/// Called on the UI thread before showing an existing main window.
pub(crate) fn reopen_after_queued_destroy(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<LifecycleState>() else {
        return false;
    };
    let main_exists = app.get_webview_window(MAIN_WINDOW).is_some();
    let mut inner = state.lock();
    if inner.main_released && main_exists {
        inner.reopen_after_destroy = true;
        return true;
    }
    false
}

pub(crate) fn finish_main_destroy(app: &AppHandle) {
    let state = app.state::<LifecycleState>();
    let reopen = {
        let mut inner = state.lock();
        inner.main_ready = false;
        inner.main_created_at = None;
        std::mem::take(&mut inner.reopen_after_destroy)
    };
    if reopen {
        window_chrome::focus_main_window(app);
    }
}

pub(crate) fn expect_window_empty_exit(app: &AppHandle) {
    if let Some(state) = app.try_state::<LifecycleState>() {
        state.lock().expect_empty_exit = true;
    }
}

pub(crate) fn take_expected_window_empty_exit(app: &AppHandle) -> bool {
    app.try_state::<LifecycleState>().is_some_and(|state| {
        let mut inner = state.lock();
        let expected = inner.expect_empty_exit;
        inner.expect_empty_exit = false;
        expected
    })
}

pub(crate) fn dispatch_desktop_action(app: &AppHandle, payload: serde_json::Value) {
    let immediate = app.get_webview_window(MAIN_WINDOW).is_some() && desktop_ready(app);
    window_chrome::focus_main_window(app);
    if immediate {
        let _ = app.emit_to(
            EventTarget::webview_window(MAIN_WINDOW),
            DESKTOP_ACTION_EVENT,
            payload,
        );
    } else if let Some(state) = app.try_state::<LifecycleState>() {
        state.lock().pending_desktop_action = Some(payload);
    }
}

pub(crate) fn dispatch_mailto_to_main(app: &AppHandle, url: String) {
    let immediate = app.get_webview_window(MAIN_WINDOW).is_some() && desktop_ready(app);
    window_chrome::focus_main_window(app);
    if immediate {
        let _ = app.emit_to(
            EventTarget::webview_window(MAIN_WINDOW),
            DESKTOP_ACTION_EVENT,
            serde_json::json!({ "mailto": url }),
        );
    } else if let Some(state) = app.try_state::<LifecycleState>() {
        let mut inner = state.lock();
        if inner.pending_mailto.len() < MAX_PENDING_MAILTO {
            inner.pending_mailto.push_back(url);
        }
    }
}

pub(crate) fn dispatch_open_request(app: &AppHandle, request: crate::notifications::OpenRequest) {
    let immediate = app.get_webview_window(MAIN_WINDOW).is_some() && desktop_ready(app);
    if immediate {
        let _ = app.emit_to(
            EventTarget::webview_window(MAIN_WINDOW),
            crate::notifications::OPEN_EVENT,
            request,
        );
    } else if let Some(state) = app.try_state::<LifecycleState>() {
        state.lock().pending_open_request = Some(request);
    }
}

pub(crate) fn tray_options(app: &AppHandle) -> (SupportedLocale, bool, bool) {
    let core_ready = app
        .try_state::<DesktopState>()
        .is_some_and(|state| state.core().is_ok());
    let state = app.state::<LifecycleState>();
    let inner = state.lock();
    let actions_ready = inner.desktop_ready || (inner.main_released && core_ready);
    (inner.locale, inner.show_menu_bar_icon, actions_ready)
}

/// Called on the UI thread after the native tray and its host are checked.
pub(crate) fn set_background_available(app: &AppHandle, available: bool, checked: bool) {
    let state = app.state::<LifecycleState>();
    let changed = {
        let mut inner = state.lock();
        let changed = inner.background_available != available;
        if inner.background_available && !available {
            inner.recovery_pending = true;
            inner.releasing = None;
        }
        if available {
            inner.recovery_pending = false;
        }
        inner.background_available = available;
        inner.background_checked = checked;
        changed
    };
    let recover = state.lock().recovery_pending && !crate::tray::session_locked(app);
    resolve_startup_visibility(app);
    if recover && !crate::compose::is_quitting(app) {
        if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
            if !window.is_visible().unwrap_or(true) {
                // Restore discoverability without stealing focus from another app.
                if window.show().is_ok() {
                    state.lock().recovery_pending = false;
                }
                window_chrome::refresh_activity(app);
            }
        } else if is_main_released(app) {
            state.lock().recovery_pending = false;
            window_chrome::focus_main_window(app);
        }
    }
    if !changed {
        return;
    }
    // Do not recurse through tray::refresh.
    state.lock().revision += 1;
    let _ = app.emit_to(
        EventTarget::webview_window(MAIN_WINDOW),
        EVENT,
        snapshot(app, &state),
    );
}

pub(crate) fn startup_prepared(app: &AppHandle, silent: bool, release_ui: bool) {
    app.state::<LifecycleState>().lock().startup_silent = Some((silent, release_ui));
    resolve_startup_visibility(app);
}

fn startup_visibility(silent: bool, checked: bool, available: bool) -> Option<bool> {
    if !silent {
        Some(true)
    } else if checked {
        Some(!available)
    } else {
        None
    }
}

fn resolve_startup_visibility(app: &AppHandle) {
    let state = app.state::<LifecycleState>();
    let activated = crate::autostart::user_activated(app);
    let main_exists = app.get_webview_window(MAIN_WINDOW).is_some();
    let decision = {
        let mut inner = state.lock();
        let Some((silent, release_ui)) = inner.startup_silent else {
            return;
        };
        let Some(show) =
            startup_visibility(silent, inner.background_checked, inner.background_available)
        else {
            return;
        };
        inner.startup_silent = None;
        if !show && release_ui && !activated && !main_exists {
            inner.login_deferred = false;
            inner.main_released = true;
        }
        (show, release_ui)
    };
    let (show, release_ui) = decision;
    if show || activated {
        window_chrome::focus_main_window(app);
    } else if !release_ui && app.get_webview_window(MAIN_WINDOW).is_none() {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if handle.get_webview_window(MAIN_WINDOW).is_none() {
                let _ = window_chrome::create_main_window(&handle, false);
            }
        });
    }
    window_chrome::refresh_activity(app);
    crate::tray::refresh(app);
}

pub(crate) fn setup(app: &AppHandle) {
    crate::tray::setup(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<DesktopState>().inner().clone();
        if let Ok(snapshot) = state.settings(|store| store.get()).await {
            settings_changed(&app, &snapshot);
        } else {
            // A failed settings read during login must still leave the Dock available.
            #[cfg(target_os = "macos")]
            {
                app.state::<LifecycleState>()
                    .lock()
                    .hide_dock
                    .get_or_insert(false);
                crate::tray::refresh(&app);
            }
        }
    });
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum CloseChoice {
    Background,
    Quit,
    Cancel,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResolveArgs {
    request_id: u64,
    action: CloseChoice,
    remember: bool,
}

#[tauri::command]
pub(crate) fn app_get_lifecycle(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<Snapshot>, ()> {
    let result = authorize(&window, "app_get_lifecycle")
        .and_then(|_| parse::<EmptyArgs>(request.body()))
        .map(|_| {
            let state = window.state::<LifecycleState>();
            let first = {
                let mut inner = state.lock();
                let first = !inner.main_ready;
                inner.main_ready = true;
                first
            };
            // The interface is running: a blank window never reaches this.
            if first && window.label() == MAIN_WINDOW {
                crate::diagnostics::record(
                    window.app_handle(),
                    lettai_core::diagnostics::DiagnosticEvent::UiBoot,
                );
            }
            snapshot(window.app_handle(), &state)
        });
    Ok(respond(result))
}

#[tauri::command]
pub(crate) async fn app_resolve_close(
    window: WebviewWindow,
    desktop: State<'_, DesktopState>,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<()>, ()> {
    let args =
        authorize(&window, "app_resolve_close").and_then(|_| parse::<ResolveArgs>(request.body()));
    let result = async {
        let args = args?;
        let app = window.app_handle();
        let state = app.state::<LifecycleState>();
        {
            let mut inner = state.lock();
            if inner.pending != Some(args.request_id)
                || inner.resolving
                || crate::compose::is_quitting(app)
            {
                return Err(AppError::new(ErrorCode::Conflict));
            }
            if args.action == CloseChoice::Background && !inner.background_available {
                return Err(AppError::validation("backgroundUnavailable"));
            }
            inner.resolving = true;
        }
        let resolved = async {
            if args.remember && args.action != CloseChoice::Cancel {
                let choice = if args.action == CloseChoice::Background {
                    CloseBehavior::Background
                } else {
                    CloseBehavior::Quit
                };
                let snapshot = desktop
                    .settings(move |store| store.set_close_behavior(choice))
                    .await?;
                settings_changed(app, &snapshot);
                crate::commands::emit_settings_changed(app, &snapshot);
            }
            // A tray host can disappear or a menu quit can arrive while saving.
            if crate::compose::is_quitting(app) || state.lock().pending != Some(args.request_id) {
                return Ok(());
            }
            if args.action == CloseChoice::Background {
                // Order the hide and its release generation with native reopens.
                let (tx, rx) = tokio::sync::oneshot::channel();
                let handle = app.clone();
                app.run_on_main_thread(move || {
                    let current = handle.state::<LifecycleState>().lock().pending;
                    let result = if current == Some(args.request_id)
                        && !crate::compose::is_quitting(&handle)
                    {
                        enter_background(&handle)
                    } else {
                        Ok(())
                    };
                    let _ = tx.send(result);
                })
                .map_err(|_| AppError::new(ErrorCode::Internal))?;
                rx.await.map_err(|_| AppError::new(ErrorCode::Internal))??;
            }
            {
                let mut inner = state.lock();
                inner.pending = None;
                inner.resolving = false;
            }
            if args.action == CloseChoice::Quit {
                crate::compose::request_quit(app);
            }
            Ok(())
        }
        .await;
        {
            let mut inner = state.lock();
            if inner.pending == Some(args.request_id) {
                inner.resolving = false;
            }
        }
        publish(app);
        resolved
    }
    .await;
    Ok(respond(result))
}

#[tauri::command]
pub(crate) fn app_quit(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<()>, ()> {
    Ok(respond(
        authorize(&window, "app_quit")
            .and_then(|_| parse::<EmptyArgs>(request.body()))
            .map(|_| crate::compose::request_quit(window.app_handle())),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelQuitArgs {
    #[serde(default)]
    generation: Option<u64>,
}

#[tauri::command]
pub(crate) fn app_cancel_quit(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<()>, ()> {
    Ok(respond(
        authorize(&window, "app_cancel_quit")
            .and_then(|_| parse::<CancelQuitArgs>(request.body()))
            .map(|args| match args.generation {
                Some(generation) => {
                    crate::compose::cancel_quit_generation(window.app_handle(), generation)
                }
                None => crate::compose::cancel_quit(window.app_handle()),
            }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmQuitArgs {
    generation: u64,
}

#[tauri::command]
pub(crate) fn app_confirm_quit(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<()>, ()> {
    Ok(respond(
        authorize(&window, "app_confirm_quit")
            .and_then(|_| parse::<ConfirmQuitArgs>(request.body()))
            .and_then(|args| {
                crate::compose::confirm_main_quit(window.app_handle(), args.generation)
            }),
    ))
}

#[tauri::command]
pub(crate) fn app_confirm_background_release(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<()>, ()> {
    let result = authorize(&window, "app_confirm_background_release")
        .and_then(|_| parse::<ConfirmQuitArgs>(request.body()))
        .and_then(|args| {
            let app = window.app_handle();
            let state = app.state::<LifecycleState>();
            {
                let inner = state.lock();
                if inner.releasing != Some(args.generation) || crate::compose::is_quitting(app) {
                    return Err(AppError::new(ErrorCode::Conflict));
                }
            }
            // Also protect a window restored directly by the native platform.
            if window
                .is_visible()
                .map_err(|_| AppError::new(ErrorCode::Internal))?
            {
                cancel_releasing(app);
                return Ok(());
            }
            destroy_main_for_background(app)
        });
    Ok(respond(result))
}

#[tauri::command]
pub(crate) fn app_cancel_background_release(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<()>, ()> {
    let result = authorize(&window, "app_cancel_background_release")
        .and_then(|_| parse::<CancelQuitArgs>(request.body()))
        .map(|args| {
            let app = window.app_handle();
            let cancelled = {
                let state = app.state::<LifecycleState>();
                let mut inner = state.lock();
                let matches = match args.generation {
                    Some(generation) => inner.releasing == Some(generation),
                    None => inner.releasing.is_some(),
                };
                if matches {
                    inner.releasing = None;
                    true
                } else {
                    false
                }
            };
            if cancelled {
                publish(app);
            }
        });
    Ok(respond(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadyArgs {
    ready: bool,
}

#[tauri::command]
pub(crate) fn app_desktop_ready(
    window: WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<ApiResult<()>, ()> {
    Ok(respond(
        authorize(&window, "app_desktop_ready")
            .and_then(|_| parse::<ReadyArgs>(request.body()))
            .map(|args| {
                let app = window.app_handle();
                let (pending_action, pending_mailto, pending_open) = {
                    let state = app.state::<LifecycleState>();
                    let mut inner = state.lock();
                    inner.desktop_ready = args.ready;
                    if args.ready {
                        (
                            inner.pending_desktop_action.take(),
                            std::mem::take(&mut inner.pending_mailto),
                            inner.pending_open_request.take(),
                        )
                    } else {
                        (None, std::collections::VecDeque::new(), None)
                    }
                };
                crate::tray::refresh(app);
                if let Some(action) = pending_action {
                    let _ = app.emit_to(
                        EventTarget::webview_window(MAIN_WINDOW),
                        DESKTOP_ACTION_EVENT,
                        action,
                    );
                }
                for url in pending_mailto {
                    let _ = app.emit_to(
                        EventTarget::webview_window(MAIN_WINDOW),
                        DESKTOP_ACTION_EVENT,
                        serde_json::json!({ "mailto": url }),
                    );
                }
                if let Some(open) = pending_open {
                    let _ = app.emit_to(
                        EventTarget::webview_window(MAIN_WINDOW),
                        crate::notifications::OPEN_EVENT,
                        open,
                    );
                }
            }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::ipc::InvokeBody;

    #[test]
    fn silent_login_startup_waits_for_a_probe_and_falls_back_to_a_visible_window() {
        assert_eq!(startup_visibility(false, false, false), Some(true));
        assert_eq!(startup_visibility(true, false, false), None);
        assert_eq!(startup_visibility(true, true, false), Some(true));
        assert_eq!(startup_visibility(true, true, true), Some(false));
    }

    fn armed_exit() -> FullscreenExit {
        FullscreenExit {
            armed: true,
            quitting: false,
            space_gone: false,
            started: false,
        }
    }

    #[test]
    fn fullscreen_background_hides_only_after_the_space_is_gone() {
        // Tauri's fullscreen flag is already false here. Until AppKit says the
        // Space is gone, hiding would be undone and the window would only
        // leave fullscreen.
        assert_eq!(fullscreen_hide_step(armed_exit()), FullscreenHide::Wait);
        assert_eq!(
            fullscreen_hide_step(FullscreenExit {
                space_gone: true,
                ..armed_exit()
            }),
            FullscreenHide::Hide
        );
        // The hide sequence owns the generation. A later poll must not cancel it.
        assert_eq!(
            fullscreen_hide_step(FullscreenExit {
                space_gone: true,
                started: true,
                ..armed_exit()
            }),
            FullscreenHide::Busy
        );
        assert_eq!(
            fullscreen_hide_step(FullscreenExit {
                armed: false,
                space_gone: true,
                ..armed_exit()
            }),
            FullscreenHide::Stop
        );
        assert_eq!(
            fullscreen_hide_step(FullscreenExit {
                quitting: true,
                space_gone: true,
                ..armed_exit()
            }),
            FullscreenHide::Stop
        );
        assert!(!background_hides_after_fullscreen_exit(false));
        assert_eq!(
            background_hides_after_fullscreen_exit(true),
            cfg!(target_os = "macos")
        );
    }

    #[test]
    fn remembered_background_requires_a_recovery_entry_but_quit_does_not() {
        for available in [false, true] {
            assert_eq!(close_action(CloseBehavior::Ask, available), None);
            assert_eq!(
                close_action(CloseBehavior::Quit, available),
                Some(CloseBehavior::Quit)
            );
        }
        assert_eq!(close_action(CloseBehavior::Background, false), None);
        assert_eq!(
            close_action(CloseBehavior::Background, true),
            Some(CloseBehavior::Background)
        );
    }

    #[test]
    fn close_choice_is_explicit_and_rejects_extra_fields() {
        let body = |value| InvokeBody::Json(value);
        assert!(
            parse::<ResolveArgs>(&body(
                serde_json::json!({"requestId":1,"action":"cancel","remember":true})
            ))
            .is_ok()
        );
        for value in [
            serde_json::json!({"requestId":1,"action":"quit"}),
            serde_json::json!({"requestId":1,"action":"hide","remember":true}),
            serde_json::json!({"requestId":1,"action":"quit","remember":false,"caller":"main"}),
        ] {
            assert!(parse::<ResolveArgs>(&body(value)).is_err());
        }
    }

    #[test]
    fn a_close_bypasses_a_page_that_never_booted() {
        let created = Instant::now();
        let booting = created + Duration::from_secs(1);
        let blank = created + PAGE_BOOT_GRACE + Duration::from_secs(1);
        // Still booting: the page may yet answer, so keep the prompt.
        assert!(!close_bypasses_page(false, Some(created), booting));
        // Long past the grace period with no call: the window must close.
        assert!(close_bypasses_page(false, Some(created), blank));
        // A page that reported itself is never bypassed, however long it runs.
        assert!(!close_bypasses_page(true, Some(created), blank));
        // No window means nothing to bypass.
        assert!(!close_bypasses_page(false, None, blank));
    }

    #[test]
    fn expected_empty_exit_is_consumed_once() {
        let state = LifecycleState::default();
        assert!(!state.lock().expect_empty_exit);
        state.lock().expect_empty_exit = true;
        let first = {
            let mut inner = state.lock();
            let expected = inner.expect_empty_exit;
            inner.expect_empty_exit = false;
            expected
        };
        let second = state.lock().expect_empty_exit;
        assert!(first);
        assert!(!second);
    }

    #[test]
    fn pending_mailto_queue_is_bounded_and_independent_of_desktop_action() {
        let state = LifecycleState::default();
        {
            let mut inner = state.lock();
            inner.pending_desktop_action = Some(serde_json::json!("settings"));
            for i in 0..12 {
                if inner.pending_mailto.len() < MAX_PENDING_MAILTO {
                    inner
                        .pending_mailto
                        .push_back(format!("mailto:u{i}@example.com"));
                }
            }
        }
        let inner = state.lock();
        assert_eq!(
            inner.pending_desktop_action,
            Some(serde_json::json!("settings"))
        );
        assert_eq!(inner.pending_mailto.len(), MAX_PENDING_MAILTO);
        assert_eq!(
            inner.pending_mailto.front().map(String::as_str),
            Some("mailto:u0@example.com")
        );
        assert_eq!(
            inner.pending_mailto.back().map(String::as_str),
            Some("mailto:u7@example.com")
        );
    }
}

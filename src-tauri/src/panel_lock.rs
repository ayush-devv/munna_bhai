//! Option+P: keep the answer panel on the primary monitor until unlocked.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

use crate::ipc::AppState;
use crate::{ensure_panel, PANEL};

static LOCK_WATCHDOG: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Serialize)]
pub struct PanelLockChanged {
    pub locked: bool,
}

pub fn is_locked(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .and_then(|s| s.panel_locked.lock().ok().map(|g| *g))
        .unwrap_or(false)
}

fn start_watchdog_if_needed(app: &AppHandle) {
    if LOCK_WATCHDOG
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(200));
        loop {
            tick.tick().await;
            if !is_locked(&handle) {
                LOCK_WATCHDOG.store(false, Ordering::SeqCst);
                break;
            }
            refresh_locked_presence(&handle);
        }
    });
}

pub fn refresh_locked_presence(app: &AppHandle) {
    if !is_locked(app) {
        return;
    }
    let outer = app.clone();
    let inner = outer.clone();
    let _ = outer.run_on_main_thread(move || {
        refresh_locked_presence_on_main(&inner);
    });
}

fn refresh_locked_presence_on_main(app: &AppHandle) {
    if !is_locked(app) {
        return;
    }
    crate::panel_presence::reassert_presence_on_main(app);
    if let Some(w) = app.get_webview_window(PANEL) {
        if !w.is_visible().unwrap_or(true) {
            let _ = w.show();
        }
    }
}

/// Flip lock state; returns new `locked`. UI work is scheduled on the main thread.
pub fn toggle(app: &AppHandle) -> bool {
    let locked = {
        let state = app.state::<AppState>();
        let mut g = state.panel_locked.lock().unwrap_or_else(|e| e.into_inner());
        *g = !*g;
        *g
    };
    let label = crate::panel_ui_label(app);
    let _ = app.emit_to(label, "panel-lock-changed", PanelLockChanged { locked });
    if label != crate::PANEL {
        let _ = app.emit_to(crate::PANEL, "panel-lock-changed", PanelLockChanged { locked });
    }
    let outer = app.clone();
    let inner = outer.clone();
    let _ = outer.run_on_main_thread(move || {
        apply_lock_ui(&inner, locked);
        if locked {
            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::NSWorkspace;
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    crate::panel_nspanel::note_workspace_activated_app(running.processIdentifier());
                }
                crate::panel_nspanel::reassert_with_mode(&inner, "app_activated");
            }
        }
    });
    tracing::info!(locked, "panel lock toggled");
    locked
}


#[cfg(target_os = "macos")]
fn apply_lock_presence(app: &AppHandle, w: &WebviewWindow) {
    use tauri_nspanel::ManagerExt;
    if app.get_webview_panel(crate::PANEL).is_ok() {
        // NSPanel configured in setup; touching NSWindow masks here aborts the process.
        return;
    }
    crate::panel_presence::apply_sticky(w);
}

#[cfg(not(target_os = "macos"))]
fn apply_lock_presence(_app: &AppHandle, w: &WebviewWindow) {
    crate::panel_presence::apply_sticky(w);
}

fn apply_lock_ui(app: &AppHandle, locked: bool) {
    ensure_panel(app);
    if let Some(w) = app.get_webview_window(PANEL) {
        if locked {
            apply_lock_presence(app, &w);
            start_watchdog_if_needed(app);
        } else {
            #[cfg(feature = "proctor-lab")]
            crate::panel_presence::restore_lab_stealth(&w);
        }
        #[cfg(target_os = "macos")]
        let skip_pin_when_nspanel = {
            use tauri_nspanel::ManagerExt;
            app.get_webview_panel(crate::PANEL).is_ok()
        };
        #[cfg(not(target_os = "macos"))]
        let skip_pin_when_nspanel = false;
        if !skip_pin_when_nspanel {
            crate::panel_pin::pin_panel_to_primary(app, &w);
        }
        #[cfg(target_os = "macos")]
        {
            use tauri_nspanel::ManagerExt;
            if let Ok(panel) = app.get_webview_panel(crate::PANEL) {
                panel.show();
            } else {
                let _ = w.show();
                crate::panel_presence::elevate_panel(&w);
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = w.show();
            crate::panel_presence::elevate_panel(&w);
        }
        if !locked {
            let _ = w.set_focus();
        }
    }
}

pub fn enforce_if_locked(app: &AppHandle, window: &WebviewWindow) {
    if is_locked(app) {
        apply_lock_presence(app, window);
        crate::panel_pin::pin_panel_to_primary(app, window);
    }
}

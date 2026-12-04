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
    let _ = app.emit_to(
        "panel",
        "panel-lock-changed",
        PanelLockChanged { locked },
    );
    let outer = app.clone();
    let inner = outer.clone();
    let _ = outer.run_on_main_thread(move || {
        apply_lock_ui(&inner, locked);
    });
    tracing::info!(locked, "panel lock toggled");
    locked
}

fn apply_lock_ui(app: &AppHandle, locked: bool) {
    ensure_panel(app);
    if let Some(w) = app.get_webview_window(PANEL) {
        if locked {
            crate::panel_presence::apply_sticky(&w);
            start_watchdog_if_needed(app);
        } else {
            #[cfg(feature = "proctor-lab")]
            crate::panel_presence::restore_lab_stealth(&w);
        }
        crate::panel_pin::pin_panel_to_primary(app, &w);
        let _ = w.show();
        crate::panel_presence::elevate_panel(&w);
        if !locked {
            let _ = w.set_focus();
        }
    }
}

pub fn enforce_if_locked(app: &AppHandle, window: &WebviewWindow) {
    if is_locked(app) {
        crate::panel_presence::apply_sticky(window);
        crate::panel_pin::pin_panel_to_primary(app, window);
    }
}

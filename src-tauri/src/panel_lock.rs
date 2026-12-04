//! Option+P: keep the answer panel on the primary monitor until unlocked.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindow};

use crate::ipc::AppState;
use crate::{ensure_panel, PANEL};

static LOCK_WATCHDOG: AtomicBool = AtomicBool::new(false);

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
        let mut tick = tokio::time::interval(Duration::from_secs(2));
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
    ensure_panel(app);
    if let Some(w) = app.get_webview_window(PANEL) {
        crate::panel_presence::apply_when_locked(&w);
        crate::panel_pin::pin_panel_to_primary(app, &w);
        if !w.is_visible().unwrap_or(true) {
            let _ = w.show();
        }
    }
}

/// Toggle lock; when on, panel is shown on the main display and re-snapped if moved.
pub fn toggle(app: &AppHandle) {
    let locked = {
        let state = app.state::<AppState>();
        let mut g = state.panel_locked.lock().unwrap_or_else(|e| e.into_inner());
        *g = !*g;
        *g
    };
    ensure_panel(app);
    if let Some(w) = app.get_webview_window(PANEL) {
        if locked {
            crate::panel_presence::apply_when_locked(&w);
            start_watchdog_if_needed(app);
        } else {
            #[cfg(feature = "proctor-lab")]
            crate::panel_presence::restore_lab_stealth(&w);
        }
        crate::panel_pin::pin_panel_to_primary(app, &w);
        let _ = w.set_always_on_top(true);
        let _ = w.show();
        let _ = w.set_focus();
    }
    tracing::info!(locked, "panel lock toggled");
}

pub fn enforce_if_locked(app: &AppHandle, window: &WebviewWindow) {
    if is_locked(app) {
        crate::panel_presence::apply_when_locked(window);
        crate::panel_pin::pin_panel_to_primary(app, window);
    }
}

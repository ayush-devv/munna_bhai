//! Option+P: keep the answer panel on the primary monitor until unlocked.

use tauri::{AppHandle, Manager, WebviewWindow};

use crate::ipc::AppState;
use crate::{ensure_panel, PANEL};

pub fn is_locked(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .and_then(|s| s.panel_locked.lock().ok().map(|g| *g))
        .unwrap_or(false)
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
        crate::panel_pin::pin_panel_to_primary(app, &w);
        let _ = w.set_always_on_top(true);
        #[cfg(not(feature = "proctor-lab"))]
        if locked {
            let _ = w.set_visible_on_all_workspaces(true);
        }
        let _ = w.show();
        let _ = w.set_focus();
    }
    tracing::info!(locked, "panel lock toggled");
}

pub fn enforce_if_locked(app: &AppHandle, window: &WebviewWindow) {
    if is_locked(app) {
        crate::panel_pin::pin_panel_to_primary(app, window);
    }
}
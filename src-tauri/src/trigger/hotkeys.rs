use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Monitor};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tracing::warn;

use crate::assist_mode::AssistMode;
use crate::capture::{CaptureTarget, DisplayRef};
use crate::ipc::AppState;
use crate::orchestrator::messages::OrchMsg;

const DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    ActiveWindow,
    Display,
    Verify,
    Region,
    Mcq,
    Hld,
    Lld,
    Dsa,
    TogglePanelLock,
}

const BINDINGS: [(Code, HotkeyAction); 9] = [
    (Code::KeyA, HotkeyAction::ActiveWindow),
    (Code::KeyB, HotkeyAction::Display),
    (Code::KeyV, HotkeyAction::Verify),
    (Code::KeyR, HotkeyAction::Region),
    (Code::KeyM, HotkeyAction::Mcq),
    (Code::KeyH, HotkeyAction::Hld),
    (Code::KeyL, HotkeyAction::Lld),
    (Code::KeyD, HotkeyAction::Dsa),
    (Code::KeyP, HotkeyAction::TogglePanelLock),
];

impl HotkeyAction {
    /// Mode hotkeys hide the panel and wait before capture so nothing from this app appears on screen.
    pub fn stealth_capture(self) -> bool {
        matches!(
            self,
            HotkeyAction::Mcq | HotkeyAction::Hld | HotkeyAction::Lld | HotkeyAction::Dsa
        )
    }
}

static LAST_FIRE: Mutex<Option<HashMap<HotkeyAction, Instant>>> = Mutex::new(None);

/// Per-action debounce: ⌥A then ⌥S quickly both fire; a bouncing ⌥A doesn't fire twice.
fn debounced(action: HotkeyAction, now: Instant) -> bool {
    let mut guard = LAST_FIRE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if map
        .get(&action)
        .is_some_and(|t| now.duration_since(*t) < DEBOUNCE)
    {
        return false;
    }
    map.insert(action, now);
    true
}


fn register_panel_lock_hotkey(app: &AppHandle) -> Result<(), String> {
    let action = HotkeyAction::TogglePanelLock;
    let shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyP);
    app.global_shortcut()
        .on_shortcut(shortcut, move |app, _s, event| {
            if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                dispatch(app, action);
            }
        })
        .map_err(|e| format!("⌥P panel lock: {e}"))
}

pub fn register(app: &AppHandle) -> Result<(), String> {
    register_panel_lock_hotkey(app)?;
    #[cfg(feature = "proctor-lab")]
    if crate::ldb_guard::lockdown_active() {
        warn!("capture hotkeys deferred (proctor/lockdown app); ⌥P panel lock still works");
        return Ok(());
    }
    let mut failed = Vec::new();
    for (code, action) in BINDINGS {
        if matches!(action, HotkeyAction::TogglePanelLock) {
            continue;
        }
        let shortcut = Shortcut::new(Some(Modifiers::ALT), code);
        let r = app
            .global_shortcut()
            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    dispatch(app, action);
                }
            });
        if let Err(e) = r {
            warn!(?action, %e, "hotkey registration failed (taken by another app?)");
            failed.push(format!("{action:?}"));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Some hotkeys are in use by another app: {}",
            failed.join(", ")
        ))
    }
}
pub fn dispatch(app: &AppHandle, action: HotkeyAction) {
    if matches!(action, HotkeyAction::TogglePanelLock) {
        crate::panel_lock::toggle(app);
        return;
    }
    let state = app.state::<AppState>();
    let display = cursor_display(app);
    let msg = match action {
        HotkeyAction::ActiveWindow => OrchMsg::Trigger {
            target: CaptureTarget::ActiveWindow { fallback: display },
            verify: false,
            mode: AssistMode::Default,
        },
        HotkeyAction::Display => OrchMsg::Trigger {
            target: CaptureTarget::Display(display),
            verify: false,
            mode: AssistMode::Default,
        },
        HotkeyAction::Verify => OrchMsg::Trigger {
            target: CaptureTarget::Display(display),
            verify: true,
            mode: AssistMode::Default,
        },

        HotkeyAction::Mcq => OrchMsg::Trigger {
            target: CaptureTarget::Display(display),
            verify: false,
            mode: AssistMode::Mcq,
        },
        HotkeyAction::Hld => OrchMsg::Trigger {
            target: CaptureTarget::Display(display),
            verify: false,
            mode: AssistMode::Hld,
        },
        HotkeyAction::Lld => OrchMsg::Trigger {
            target: CaptureTarget::Display(display),
            verify: false,
            mode: AssistMode::Lld,
        },
        HotkeyAction::TogglePanelLock => unreachable!(),
        HotkeyAction::Dsa => OrchMsg::Trigger {
            target: CaptureTarget::Display(display),
            verify: false,
            mode: AssistMode::Dsa,
        },
        HotkeyAction::Region => {
            let _ = state.send(OrchMsg::Cancel);
            if let Err(e) = crate::trigger::region::open_all(app) {
                warn!(%e, "could not open region selector");
            }
            return;
        }
    };
    let stealth = action.stealth_capture();
    if stealth {
        crate::hide_panel(app);
    }
    if let Err(e) = state.send(msg) {
        warn!(%e, "hotkey ignored");
    }
    if !stealth {
        crate::ensure_panel(app);
    }
}

/// The monitor under the mouse cursor.
pub fn cursor_display(app: &AppHandle) -> Option<DisplayRef> {
    let pos = app.cursor_position().ok()?;
    let monitor = app.monitor_from_point(pos.x, pos.y).ok().flatten()?;
    Some(display_ref(&monitor))
}

pub fn display_ref(m: &Monitor) -> DisplayRef {
    let (pos, size, scale) = (m.position(), m.size(), m.scale_factor().max(0.1));
    let cx = pos.x as f64 + size.width as f64 / 2.0;
    let cy = pos.y as f64 + size.height as f64 / 2.0;
    DisplayRef {
        logical_center: (cx / scale, cy / scale),
        physical_center: (cx.round() as i32, cy.round() as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounce_is_per_action() {
        let t0 = Instant::now();
        assert!(debounced(HotkeyAction::Verify, t0));
        assert!(!debounced(
            HotkeyAction::Verify,
            t0 + Duration::from_millis(100)
        ));
        assert!(debounced(
            HotkeyAction::Region,
            t0 + Duration::from_millis(100)
        ));
        assert!(debounced(
            HotkeyAction::Verify,
            t0 + Duration::from_millis(400)
        ));
    }
}

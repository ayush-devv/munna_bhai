use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Monitor};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tracing::{info, warn};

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
    ShowPanel,
    FocusFollowUp,
    ScrollPanelUp,
    ScrollPanelDown,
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
static HOTKEYS_OK: AtomicBool = AtomicBool::new(false);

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

/// Dispatch a hotkey on the macOS main thread.
///
/// The shortcut callback fires on a background thread. The capture path calls
/// `cursor_display` (NSScreen / cursor queries) and panel show/hide; once the panel is an
/// all-Spaces NSPanel these windowing calls deadlock off the main thread, so `dispatch` would
/// hang before it ever sent the `OrchMsg` — the assistant showed no action. Hopping to the
/// main thread first keeps every AppKit call on the thread AppKit requires. `dispatch` only
/// sends a message and toggles window visibility, so it returns to the event loop immediately.
fn run_on_main(app: &AppHandle, action: HotkeyAction) {
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || dispatch(&handle, action)) {
        warn!(?action, %e, "could not dispatch hotkey on main thread");
    }
}

fn bind_capture_shortcut(
    app: &AppHandle,
    code: Code,
    action: HotkeyAction,
    mods: Modifiers,
) -> Result<(), String> {
    let shortcut = Shortcut::new(Some(mods), code);
    app.global_shortcut()
        .on_shortcut(shortcut, move |app, _s, event| {
            if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                run_on_main(app, action);
            }
        })
        .map_err(|e| format!("{action:?} {mods:?}: {e}"))
}

fn register_scroll_panel_hotkeys(app: &AppHandle) {
    // ⌥K/⌥J are reliable on macOS; arrow keys are often taken by the OS or other apps.
    let bindings = [
        (Code::KeyK, HotkeyAction::ScrollPanelUp),
        (Code::KeyJ, HotkeyAction::ScrollPanelDown),
        (Code::ArrowUp, HotkeyAction::ScrollPanelUp),
        (Code::ArrowDown, HotkeyAction::ScrollPanelDown),
    ];
    for (code, action) in bindings {
        for mods in [Modifiers::ALT, Modifiers::ALT | Modifiers::CONTROL] {
            let shortcut = Shortcut::new(Some(mods), code);
            if let Err(e) = app.global_shortcut().on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    run_on_main(app, action);
                }
            }) {
                warn!(?action, ?code, %e, "scroll panel hotkey not registered");
            }
        }
    }
}

fn register_focus_followup_hotkey(app: &AppHandle) -> Result<(), String> {
    let action = HotkeyAction::FocusFollowUp;
    for mods in [Modifiers::ALT, Modifiers::ALT | Modifiers::CONTROL] {
        let shortcut = Shortcut::new(Some(mods), Code::KeyF);
        app.global_shortcut()
            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    run_on_main(app, action);
                }
            })
            .map_err(|e| format!("focus follow-up {mods:?}: {e}"))?;
    }
    Ok(())
}

fn register_show_panel_hotkey(app: &AppHandle) -> Result<(), String> {
    let action = HotkeyAction::ShowPanel;
    for mods in [Modifiers::ALT, Modifiers::ALT | Modifiers::CONTROL] {
        let shortcut = Shortcut::new(Some(mods), Code::KeyO);
        app.global_shortcut()
            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    run_on_main(app, action);
                }
            })
            .map_err(|e| format!("show panel {mods:?}: {e}"))?;
    }
    Ok(())
}

fn register_panel_lock_hotkey(app: &AppHandle) -> Result<(), String> {
    let action = HotkeyAction::TogglePanelLock;
    for mods in [Modifiers::ALT, Modifiers::ALT | Modifiers::CONTROL] {
        let shortcut = Shortcut::new(Some(mods), Code::KeyP);
        app.global_shortcut()
            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    run_on_main(app, action);
                }
            })
            .map_err(|e| format!("panel lock {mods:?}: {e}"))?;
    }
    Ok(())
}

pub fn register(app: &AppHandle) -> Result<(), String> {
    info!("hotkeys: registering (⌥P ⌥O + capture keys)");
    if let Ok(exe) = std::env::current_exe() {
        info!(path = %exe.display(), "hotkeys: add Input Monitoring for this binary if shortcuts never fire");
    }
    let _ = app.global_shortcut().unregister_all();
    register_panel_lock_hotkey(app)?;
    register_show_panel_hotkey(app)?;
    register_focus_followup_hotkey(app)?;
    register_scroll_panel_hotkeys(app);
    #[cfg(feature = "proctor-lab")]
    {
        crate::lockdown_phase::refresh_from_process_scan(crate::ldb_guard::scan_lockdown_processes());
        if crate::lockdown_phase::should_defer_capture_hotkeys() {
            warn!("capture hotkeys deferred (proctor/lockdown app); ⌥P panel lock still works");
            return Ok(());
        }
    }
    let mut failed = Vec::new();
    for (code, action) in BINDINGS {
        if matches!(action, HotkeyAction::TogglePanelLock) {
            continue;
        }
        let alt = bind_capture_shortcut(app, code, action, Modifiers::ALT);
        let ctrl_alt = bind_capture_shortcut(
            app,
            code,
            action,
            Modifiers::ALT | Modifiers::CONTROL,
        );
        if alt.is_err() && ctrl_alt.is_err() {
            if let Err(e) = &alt {
                warn!(?action, %e, "hotkey ⌥ registration failed");
            }
            if let Err(e) = &ctrl_alt {
                warn!(?action, %e, "hotkey ⌃⌥ registration failed");
            }
            failed.push(format!("{action:?}"));
        }
    }
    if failed.is_empty() {
        info!(
            "capture hotkeys registered (⌥/⌃⌥ + A B V R M H L D O F; panel ⌥O; follow-up ⌥F; scroll ⌥K/⌥J; pin ⌥P — use ⌃⌥ when maximized app owns ⌥)"
        );
        HOTKEYS_OK.store(true, Ordering::SeqCst);
        Ok(())
    } else {
        Err(format!(
            "Some hotkeys are in use by another app: {}",
            failed.join(", ")
        ))
    }
}

/// macOS can drop global shortcuts after Space / fullscreen changes; re-register if needed.
pub fn ensure_registered(app: &AppHandle) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let probe = Shortcut::new(Some(Modifiers::ALT), Code::KeyA);
    if HOTKEYS_OK.load(Ordering::SeqCst) && app.global_shortcut().is_registered(probe) {
        return;
    }
    warn!("hotkeys missing after focus/Space change; re-registering");
    if register(app).is_err() {
        HOTKEYS_OK.store(false, Ordering::SeqCst);
    }
}

pub fn dispatch(app: &AppHandle, action: HotkeyAction) {
    info!(?action, "hotkey fired");
    if matches!(action, HotkeyAction::TogglePanelLock) {
        crate::panel_lock::toggle(app);
        return;
    }
    if matches!(action, HotkeyAction::ShowPanel) {
        crate::show_panel(app);
        return;
    }
    if matches!(action, HotkeyAction::FocusFollowUp) {
        crate::focus_followup_input(app);
        return;
    }
    if matches!(action, HotkeyAction::ScrollPanelUp) {
        crate::scroll_panel_content(app, -120);
        return;
    }
    if matches!(action, HotkeyAction::ScrollPanelDown) {
        crate::scroll_panel_content(app, 120);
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
        HotkeyAction::TogglePanelLock
        | HotkeyAction::ShowPanel
        | HotkeyAction::FocusFollowUp
        | HotkeyAction::ScrollPanelUp
        | HotkeyAction::ScrollPanelDown => unreachable!(),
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
    // Note: stealth modes (MCQ/HLD/LLD/DSA) used to hide the panel during capture, but the
    // panel is already excluded from screen capture (NSWindowSharingType::None), so hiding is
    // redundant — and with a multi-second capture + LLM call it made the panel appear to
    // "crash"/vanish. Keep it visible so the user sees progress and the answer.
    if let Err(e) = state.send(msg) {
        warn!(%e, "hotkey ignored");
    }
    crate::ensure_panel(app);
    #[cfg(target_os = "macos")]
    if crate::panel_lock::is_locked(app) {
        crate::panel_nspanel::reassert_with_mode(app, "hotkey");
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

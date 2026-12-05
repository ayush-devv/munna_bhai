#!/usr/bin/env python3
from pathlib import Path

hk = Path(__file__).parent / "src/trigger/hotkeys.rs"
t = hk.read_text()

helper = '''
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
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    dispatch(&app, action);
                });
            }
        })
        .map_err(|e| format!("{action:?} {mods:?}: {e}"))
}

'''

if "fn bind_capture_shortcut" not in t:
    t = t.replace("fn register_panel_lock_hotkey", helper + "fn register_panel_lock_hotkey")

old_loop = """    let mut failed = Vec::new();
    for (code, action) in BINDINGS {
        if matches!(action, HotkeyAction::TogglePanelLock) {
            continue;
        }
        let shortcut = Shortcut::new(Some(Modifiers::ALT), code);
        let r = app
            .global_shortcut()
            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        dispatch(&app, action);
                    });
                }
            });
        if let Err(e) = r {
            warn!(?action, %e, "hotkey registration failed (taken by another app?)");
            failed.push(format!("{action:?}"));
        }
    }
    if failed.is_empty() {
        info!("capture hotkeys registered (⌥A ⌥B ⌥V ⌥R ⌥M ⌥H ⌥L ⌥D)");
"""

new_loop = """    let mut failed = Vec::new();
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
            "capture hotkeys registered (⌥ or ⌃⌥ + A B V R M H L D) — use ⌃⌥ when maximized app owns ⌥"
        );
"""

if "⌃⌥ when maximized" not in t:
    t = t.replace(old_loop, new_loop)

t = t.replace(
    """    if !stealth {
        crate::ensure_panel(app);
    }
}""",
    """    if !stealth {
        crate::ensure_panel(app);
        #[cfg(target_os = "macos")]
        if crate::panel_lock::is_locked(app) {
            crate::panel_nspanel::reassert_with_mode(app, "hotkey");
        }
    }
}""",
)

hk.write_text(t)
print("ok")
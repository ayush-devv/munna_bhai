#!/usr/bin/env python3
"""Add show-panel hotkey, Ctrl+Option+P, fix show_panel when pinned."""
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def patch_hotkeys(text: str) -> str:
    if "ShowPanel" in text:
        return text
    text = text.replace(
        "    TogglePanelLock,\n}",
        "    TogglePanelLock,\n    ShowPanel,\n}",
    )
    text = text.replace(
        "fn register_panel_lock_hotkey(app: &AppHandle) -> Result<(), String> {\n"
        "    let action = HotkeyAction::TogglePanelLock;\n"
        "    let shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyP);\n"
        "    app.global_shortcut()\n"
        "        .on_shortcut(shortcut, move |app, _s, event| {\n"
        "            if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {\n"
        "                let app = app.clone();\n"
        "                tauri::async_runtime::spawn(async move {\n"
        "                    dispatch(&app, action);\n"
        "                });\n"
        "            }\n"
        "        })\n"
        "        .map_err(|e| format!(\"⌥P panel lock: {e}\"))\n"
        "}",
        "fn register_panel_lock_hotkey(app: &AppHandle) -> Result<(), String> {\n"
        "    let action = HotkeyAction::TogglePanelLock;\n"
        "    for mods in [Modifiers::ALT, Modifiers::ALT | Modifiers::CONTROL] {\n"
        "        let shortcut = Shortcut::new(Some(mods), Code::KeyP);\n"
        "        app.global_shortcut()\n"
        "            .on_shortcut(shortcut, move |app, _s, event| {\n"
        "                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {\n"
        "                    let app = app.clone();\n"
        "                    tauri::async_runtime::spawn(async move {\n"
        "                        dispatch(&app, action);\n"
        "                    });\n"
        "                }\n"
        "            })\n"
        "            .map_err(|e| format!(\"panel lock {mods:?}: {e}\"))?;\n"
        "    }\n"
        "    Ok(())\n"
        "}",
    )
    insert_after = "    register_panel_lock_hotkey(app)?;\n"
    block = (
        "    register_show_panel_hotkey(app)?;\n"
    )
    if "register_show_panel_hotkey" not in text:
        text = text.replace(insert_after, insert_after + block)

    if "fn register_show_panel_hotkey" not in text:
        anchor = "fn register_panel_lock_hotkey(app: &AppHandle)"
        show_fn = '''fn register_show_panel_hotkey(app: &AppHandle) -> Result<(), String> {
    let action = HotkeyAction::ShowPanel;
    for mods in [Modifiers::ALT, Modifiers::ALT | Modifiers::CONTROL] {
        let shortcut = Shortcut::new(Some(mods), Code::KeyO);
        app.global_shortcut()
            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        dispatch(&app, action);
                    });
                }
            })
            .map_err(|e| format!("show panel {mods:?}: {e}"))?;
    }
    Ok(())
}

'''
        text = text.replace(anchor, show_fn + anchor)

    text = text.replace(
        'info!("hotkeys: registering (⌥P + capture keys)");',
        'info!("hotkeys: registering (⌥P ⌥O + capture keys)");\n'
        "    if let Ok(exe) = std::env::current_exe() {\n"
        '        info!(path = %exe.display(), "hotkeys: add Input Monitoring for this binary if shortcuts never fire");\n'
        "    }",
    )
    text = text.replace(
        "    if matches!(action, HotkeyAction::TogglePanelLock) {\n"
        "        crate::panel_lock::toggle(app);\n"
        "        return;\n"
        "    }",
        "    if matches!(action, HotkeyAction::TogglePanelLock) {\n"
        "        crate::panel_lock::toggle(app);\n"
        "        return;\n"
        "    }\n"
        "    if matches!(action, HotkeyAction::ShowPanel) {\n"
        "        crate::show_panel(app);\n"
        "        return;\n"
        "    }",
    )
    text = text.replace(
        '"capture hotkeys registered (⌥ or ⌃⌥ + A B V R M H L D) — use ⌃⌥ when maximized app owns ⌥"',
        '"capture hotkeys registered (⌥/⌃⌥ + A B V R M H L D O; pin ⌥P — use ⌃⌥ when maximized app owns ⌥)"',
    )
    return text


def patch_lib(text: str) -> str:
    old = """pub(crate) fn show_panel(app: &AppHandle) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        panel_nspanel::reassert_with_mode(app, "show");
        // Pin on: visibility is owned by panel-hud when another app is frontmost.
        if panel_lock::is_locked(app) {
            return;
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        panel_pin::pin_panel_to_primary(app, &w);
        panel_lock::enforce_if_locked(app, &w);
        let _ = w.show();
        panel_presence::apply_sticky(&w);
        if !panel_lock::is_locked(app) {
            let _ = w.set_focus();
        }
    }
}"""
    new = """pub(crate) fn show_panel(app: &AppHandle) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        panel_nspanel::reassert_with_mode(app, "show");
        if panel_lock::is_locked(app) {
            if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
                if hud.is_visible() {
                    hud.show();
                    panel_nspanel::reassert_with_mode(app, "show");
                    return;
                }
            }
            if let Ok(panel) = app.get_webview_panel(PANEL) {
                panel.show();
                panel_nspanel::reassert_with_mode(app, "show");
            }
            return;
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        panel_pin::pin_panel_to_primary(app, &w);
        panel_lock::enforce_if_locked(app, &w);
        let _ = w.show();
        panel_presence::apply_sticky(&w);
        if !panel_lock::is_locked(app) {
            let _ = w.set_focus();
        }
    }
}"""
    if old in text:
        text = text.replace(old, new)
    return text


def patch_panel_lock(text: str) -> str:
    old = '''    let _ = app.emit_to(
        "panel",
        "panel-lock-changed",
        PanelLockChanged { locked },
    );'''
    new = '''    let label = crate::panel_ui_label(app);
    let _ = app.emit_to(label, "panel-lock-changed", PanelLockChanged { locked });
    if label != crate::PANEL {
        let _ = app.emit_to(crate::PANEL, "panel-lock-changed", PanelLockChanged { locked });
    }'''
    if old in text:
        text = text.replace(old, new)
    return text


def main() -> None:
    hotkeys = ROOT / "src/trigger/hotkeys.rs"
    lib = ROOT / "src/lib.rs"
    lock = ROOT / "src/panel_lock.rs"
    hotkeys.write_text(patch_hotkeys(hotkeys.read_text()))
    lib.write_text(patch_lib(lib.read_text()))
    lock.write_text(patch_panel_lock(lock.read_text()))
    print("patched hotkeys, lib show_panel, panel_lock emit")


if __name__ == "__main__":
    main()
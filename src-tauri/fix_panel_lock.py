from pathlib import Path

p = Path(__file__).parent / "src/panel_lock.rs"
t = p.read_text()

helper = '''
#[cfg(target_os = "macos")]
fn apply_lock_presence(app: &AppHandle, w: &WebviewWindow) {
    use tauri_nspanel::ManagerExt;
    if let Ok(panel) = app.get_webview_panel(crate::PANEL) {
        crate::panel_nspanel::apply_panel_presence(app, &panel);
        return;
    }
    crate::panel_presence::apply_sticky(w);
}

#[cfg(not(target_os = "macos"))]
fn apply_lock_presence(_app: &AppHandle, w: &WebviewWindow) {
    crate::panel_presence::apply_sticky(w);
}

'''

if "fn apply_lock_presence" not in t:
    t = t.replace("fn apply_lock_ui", helper + "fn apply_lock_ui")

t = t.replace(
    "            crate::panel_presence::apply_sticky(&w);\n            start_watchdog_if_needed(app);",
    "            apply_lock_presence(app, &w);\n            start_watchdog_if_needed(app);",
)

t = t.replace(
    "        crate::panel_presence::apply_sticky(window);\n        crate::panel_pin::pin_panel_to_primary(app, window);",
    "        apply_lock_presence(app, window);\n        crate::panel_pin::pin_panel_to_primary(app, window);",
)

p.write_text(t)
print("panel_lock ok")
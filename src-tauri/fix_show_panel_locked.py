#!/usr/bin/env python3
"""When pinned, show_panel must not resurrect main over maximized apps — HUD/reassert only."""
from pathlib import Path

lib = Path(__file__).parent / "src/lib.rs"
t = lib.read_text()

old = """pub(crate) fn show_panel(app: &AppHandle) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        panel_nspanel::reassert_with_mode(app, "show");
        use tauri_nspanel::ManagerExt;
        if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
            if hud.is_visible() {
                return;
            }
        }
    }"""

new = """pub(crate) fn show_panel(app: &AppHandle) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        panel_nspanel::reassert_with_mode(app, "show");
        // Pin on: visibility is owned by panel-hud when another app is frontmost.
        if panel_lock::is_locked(app) {
            return;
        }
    }"""

if "Pin on: visibility is owned" not in t:
    t = t.replace(old, new)
    lib.write_text(t)
    print("show_panel locked ok")
else:
    print("already")
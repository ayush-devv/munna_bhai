from pathlib import Path

p = Path(__file__).parent / "src/panel_pin.rs"
t = p.read_text()

old = """pub fn pin_panel_to_primary(app: &AppHandle, window: &WebviewWindow) {
    pin_geometry(app, window);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        if app.get_webview_panel(crate::PANEL).is_ok() {
            return;
        }
    }
    crate::panel_presence::elevate_panel(window);
    crate::panel_presence::apply_space_sticky(window);
}"""

new = """pub fn pin_panel_to_primary(app: &AppHandle, window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        if let Ok(panel) = app.get_webview_panel(crate::PANEL) {
            if let Some(w) = panel.to_window() {
                pin_geometry(app, &w);
            }
            return;
        }
    }
    pin_geometry(app, window);
    crate::panel_presence::elevate_panel(window);
    crate::panel_presence::apply_space_sticky(window);
}"""

if old in t:
    p.write_text(t.replace(old, new))
else:
    # retry prior version without early return block
    old2 = """pub fn pin_panel_to_primary(app: &AppHandle, window: &WebviewWindow) {
    pin_geometry(app, window);
    crate::panel_presence::elevate_panel(window);
    
    crate::panel_presence::apply_space_sticky(window);
}"""
    p.write_text(t.replace(old2, new))

lock = Path(__file__).parent / "src/panel_lock.rs"
lt = lock.read_text()
if "skip_pin_when_nspanel" not in lt:
    lt = lt.replace(
        "        crate::panel_pin::pin_panel_to_primary(app, &w);\n        #[cfg(target_os = \"macos\")]",
        """        #[cfg(target_os = \"macos\")]
        let skip_pin_when_nspanel = {
            use tauri_nspanel::ManagerExt;
            app.get_webview_panel(crate::PANEL).is_ok()
        };
        #[cfg(not(target_os = \"macos\"))]
        let skip_pin_when_nspanel = false;
        if !skip_pin_when_nspanel {
            crate::panel_pin::pin_panel_to_primary(app, &w);
        }
        #[cfg(target_os = \"macos\")]""",
    )
    lock.write_text(lt)

print("pin2 ok")
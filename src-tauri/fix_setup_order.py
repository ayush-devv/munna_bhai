from pathlib import Path

lib = Path(__file__).parent / "src/lib.rs"
t = lib.read_text()

# Remove NSWindow presence calls after nspanel convert in setup
old = """            #[cfg(target_os = \"macos\")]
            {
                panel_nspanel::ensure_nspanel(&handle);
                let _ = panel_nspanel::convert_webview_to_panel(&handle);
            }
            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                panel_presence::apply_sticky(&panel);
                #[cfg(target_os = \"macos\")]
                {
                    panel_presence::configure_fullscreen_overlay(&panel);
                    if let Ok(p) = tauri_nspanel::ManagerExt::get_webview_panel(&handle, PANEL) {
                        panel_nspanel::apply_panel_presence(&handle, &p);
                    }
                }"""

new = """            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                #[cfg(target_os = \"macos\")]
                {
                    let _ = panel_nspanel::convert_webview_to_panel(&handle);
                    if let Ok(p) = tauri_nspanel::ManagerExt::get_webview_panel(&handle, PANEL) {
                        panel_nspanel::apply_panel_presence(&handle, &p);
                        p.show();
                    }
                }
                #[cfg(not(target_os = \"macos\"))]
                {
                    panel_presence::apply_sticky(&panel);
                }"""

if old in t:
    lib.write_text(t.replace(old, new, 1))
    print("setup order fixed")
else:
    print("setup block not found, manual check needed")
    if "apply_sticky(&panel)" in t.split("setup")[1][:2500]:
        print("still has apply_sticky in setup")
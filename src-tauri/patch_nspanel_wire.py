from pathlib import Path

lib = Path(__file__).parent / "src/lib.rs"
t = lib.read_text()
if "mod panel_nspanel" not in t:
    t = t.replace("mod panel_presence;", "#[cfg(target_os = \"macos\")]\nmod panel_nspanel;\nmod panel_presence;")
if "tauri_nspanel::init" not in t:
    t = t.replace(
        "tauri::Builder::default()\n        .plugin(tauri_plugin_global_shortcut::Builder::new().build())",
        "tauri::Builder::default()\n        .plugin(tauri_nspanel::init())\n        .plugin(tauri_plugin_global_shortcut::Builder::new().build())",
    )
old_setup = """            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                panel_presence::apply_sticky(&panel);
                #[cfg(target_os = \"macos\")]
                panel_presence::configure_fullscreen_overlay(&panel);"""
new_setup = """            #[cfg(target_os = \"macos\")]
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
if old_setup in t:
    t = t.replace(old_setup, new_setup)
lib.write_text(t)

presence = Path(__file__).parent / "src/panel_presence.rs"
pt = presence.read_text()
old_maintain = """    #[cfg(target_os = \"macos\")]
    if locked {
        macos::ensure_on_active_fullscreen_space(&w);
        if reason == \"tick\" {
            macos::order_front(&w);
        } else {
            macos::order_front_regardless(&w);
        }
    } else if reason != \"tick\" {
        macos::order_front_regardless(&w);
    }"""
new_maintain = """    #[cfg(target_os = \"macos\")]
    {
        panel_nspanel::ensure_nspanel(app);
        panel_nspanel::reassert(app);
    }"""
if old_maintain in pt:
    pt = pt.replace(old_maintain, new_maintain)
presence.write_text(pt)
print("wired nspanel")
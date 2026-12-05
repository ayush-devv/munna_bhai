from pathlib import Path

lib = Path(__file__).parent / "src/lib.rs"
t = lib.read_text()

old = """            build_tray(&handle)?;
            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                #[cfg(target_os = "macos")]
                {
                    panel_nspanel::bootstrap_from_scratch(&handle);
                }
                #[cfg(not(target_os = "macos"))]
                {
                    panel_presence::apply_sticky(&panel);
                }
                #[cfg(feature = "proctor-lab")]
                if !panel_lock::is_locked(&handle) {
                    panel_lock::toggle(&handle);
                }
                panel_presence::install_workspace_observers(&handle);
                panel_presence::start_stack_maintainer(&handle);
                let h = handle.clone();
                panel.on_window_event(move |event| {
                    use tauri::WindowEvent;
                    if matches!(event, WindowEvent::Moved { .. } | WindowEvent::Resized { .. }) {
                        if let Some(w) = h.get_webview_window(PANEL) {
                            panel_lock::enforce_if_locked(&h, &w);
                            panel_presence::on_active_space_changed_on_main(&h);
                        }
                    }
                });
            }"""

new = """            build_tray(&handle)?;
            #[cfg(target_os = "macos")]
            {
                panel_nspanel::bootstrap_from_scratch(&handle);
            }
            #[cfg(not(target_os = "macos"))]
            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                panel_presence::apply_sticky(&panel);
            }
            #[cfg(feature = "proctor-lab")]
            if !panel_lock::is_locked(&handle) {
                panel_lock::toggle(&handle);
            }
            panel_presence::install_workspace_observers(&handle);
            panel_presence::start_stack_maintainer(&handle);
            if let Some(panel) = app.get_webview_window(PANEL) {
                let h = handle.clone();
                panel.on_window_event(move |event| {
                    use tauri::WindowEvent;
                    if matches!(event, WindowEvent::Moved { .. } | WindowEvent::Resized { .. }) {
                        if let Some(w) = h.get_webview_window(PANEL) {
                            panel_lock::enforce_if_locked(&h, &w);
                            panel_presence::on_active_space_changed_on_main(&h);
                        }
                    }
                });
            }"""

if "panel_nspanel::bootstrap_from_scratch(&handle);\n            }\n            #[cfg(not(target_os" not in t:
    if old in t:
        lib.write_text(t.replace(old, new))
        print("setup fixed")
    else:
        print("setup pattern missing")
else:
    print("already fixed")
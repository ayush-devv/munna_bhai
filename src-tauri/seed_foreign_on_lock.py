from pathlib import Path
p = Path(__file__).parent / "src/panel_lock.rs"
t = p.read_text()
needle = """    let _ = outer.run_on_main_thread(move || {
        apply_lock_ui(&inner, locked);
    });"""
repl = """    let _ = outer.run_on_main_thread(move || {
        apply_lock_ui(&inner, locked);
        if locked {
            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::NSWorkspace;
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    crate::panel_nspanel::note_workspace_activated_app(running.processIdentifier());
                }
                crate::panel_nspanel::reassert_with_mode(&inner, "app_activated");
            }
        }
    });"""
if "note_workspace_activated_app" not in t:
    p.write_text(t.replace(needle, repl))
    print("seed ok")
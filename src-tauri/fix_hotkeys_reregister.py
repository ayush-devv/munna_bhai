#!/usr/bin/env python3
from pathlib import Path

hk = Path(__file__).parent / "src/trigger/hotkeys.rs"
t = hk.read_text()

if "ensure_registered" not in t:
    t = t.replace(
        "use std::collections::HashMap;\nuse std::sync::Mutex;",
        "use std::collections::HashMap;\nuse std::sync::atomic::{AtomicBool, Ordering};\nuse std::sync::Mutex;",
    )
    t = t.replace(
        "static LAST_FIRE: Mutex<Option<HashMap<HotkeyAction, Instant>>> = Mutex::new(None);",
        "static LAST_FIRE: Mutex<Option<HashMap<HotkeyAction, Instant>>> = Mutex::new(None);\nstatic HOTKEYS_OK: AtomicBool = AtomicBool::new(false);",
    )
    t = t.replace(
        "pub fn register(app: &AppHandle) -> Result<(), String> {\n    register_panel_lock_hotkey(app)?;",
        "pub fn register(app: &AppHandle) -> Result<(), String> {\n    let _ = app.global_shortcut().unregister_all();\n    register_panel_lock_hotkey(app)?;",
    )
    t = t.replace(
        '        info!("capture hotkeys registered (⌥A ⌥B ⌥V ⌥R ⌥M ⌥H ⌥L ⌥D)");\n        Ok(())',
        '        info!("capture hotkeys registered (⌥A ⌥B ⌥V ⌥R ⌥M ⌥H ⌥L ⌥D)");\n        HOTKEYS_OK.store(true, Ordering::SeqCst);\n        Ok(())',
    )
    insert = '''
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

'''
    t = t.replace("pub fn dispatch(app: &AppHandle, action: HotkeyAction) {", insert + "pub fn dispatch(app: &AppHandle, action: HotkeyAction) {")

pp = Path(__file__).parent / "src/panel_presence.rs"
pt = pp.read_text()
needle = "crate::panel_nspanel::note_workspace_activated_app(running.processIdentifier());\n                }\n                super::bring_panel_forward_if_visible(&act_app);"
repl = needle + "\n                crate::trigger::hotkeys::ensure_registered(&act_app);"
if "hotkeys::ensure_registered" not in pt:
    pt = pt.replace(needle, repl)
    pp.write_text(pt)

hk.write_text(t)
print("ok")
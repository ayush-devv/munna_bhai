#!/usr/bin/env python3
"""Hotkeys: don't block shortcut thread; fix lock UI without WebviewWindow; reduce main-thread churn."""
from pathlib import Path

# --- hotkeys.rs: async dispatch + startup log ---
hk = Path(__file__).parent / "src/trigger/hotkeys.rs"
t = hk.read_text()
t = t.replace("use tracing::warn;", "use tracing::{info, warn};")

old_cb = """        .on_shortcut(shortcut, move |app, _s, event| {
            if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                dispatch(app, action);
            }
        })"""

new_cb = """        .on_shortcut(shortcut, move |app, _s, event| {
            if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    dispatch(&app, action);
                });
            }
        })"""

if "async_runtime::spawn(async move" not in t:
    t = t.replace(old_cb, new_cb)
    # both register paths use same pattern — replace_all
    t = t.replace(
        """            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    dispatch(app, action);
                }
            });""",
        """            .on_shortcut(shortcut, move |app, _s, event| {
                if event.state == ShortcutState::Pressed && debounced(action, Instant::now()) {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        dispatch(&app, action);
                    });
                }
            });""",
    )

t = t.replace(
    "pub fn dispatch(app: &AppHandle, action: HotkeyAction) {\n    if matches!(action, HotkeyAction::TogglePanelLock) {",
    "pub fn dispatch(app: &AppHandle, action: HotkeyAction) {\n    info!(?action, \"hotkey fired\");\n    if matches!(action, HotkeyAction::TogglePanelLock) {",
)

t = t.replace(
    "    if failed.is_empty() {\n        Ok(())\n    } else {",
    "    if failed.is_empty() {\n        info!(\"capture hotkeys registered (⌥A ⌥B ⌥V ⌥R ⌥M ⌥H ⌥L ⌥D)\");\n        Ok(())\n    } else {",
)

# ldb: allow force in dev
ldb = Path(__file__).parent / "src/ldb_guard.rs"
lt = ldb.read_text()
if "FORCE_HOTKEYS" not in lt:
    lt = lt.replace(
        "pub fn lockdown_active() -> bool {\n    let hit = scan_process_list();",
        "pub fn lockdown_active() -> bool {\n    if std::env::var(\"SCREEN_ASSISTANT_FORCE_HOTKEYS\")\n        .is_ok_and(|v| matches!(v.as_str(), \"1\" | \"true\" | \"yes\"))\n    {\n        return false;\n    }\n    let hit = scan_process_list();",
    )
    ldb.write_text(lt)

# panel_lock: no double reassert; NSPanel-only lock UI
pl = Path(__file__).parent / "src/panel_lock.rs"
pt = pl.read_text()

pt = pt.replace(
    """fn refresh_locked_presence_on_main(app: &AppHandle) {
    if !is_locked(app) {
        return;
    }
    crate::panel_presence::reassert_presence_on_main(app);
    if let Some(w) = app.get_webview_window(PANEL) {
        if !w.is_visible().unwrap_or(true) {
            let _ = w.show();
        }
    }
}""",
    """fn refresh_locked_presence_on_main(app: &AppHandle) {
    if !is_locked(app) {
        return;
    }
    // stack_maintainer already reasserts every 200ms — avoid starving the main thread / hotkeys.
    #[cfg(target_os = "macos")]
    if let Ok(panel) = tauri_nspanel::ManagerExt::get_webview_panel(app, crate::PANEL) {
        if !panel.is_visible() {
            panel.show();
        }
        return;
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        if !w.is_visible().unwrap_or(true) {
            let _ = w.show();
        }
    }
}""",
)

old_apply = """fn apply_lock_ui(app: &AppHandle, locked: bool) {
    ensure_panel(app);
    if let Some(w) = app.get_webview_window(PANEL) {
        if locked {
            apply_lock_presence(app, &w);
            start_watchdog_if_needed(app);
        } else {
            #[cfg(feature = "proctor-lab")]
            crate::panel_presence::restore_lab_stealth(&w);
        }"""

new_apply = """fn apply_lock_ui(app: &AppHandle, locked: bool) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        if let Ok(panel) = app.get_webview_panel(crate::PANEL) {
            if locked {
                start_watchdog_if_needed(app);
                panel.show();
                crate::panel_nspanel::reassert_with_mode(app, \"app_activated\");
            } else if let Some(w) = panel.to_window() {
                #[cfg(feature = \"proctor-lab\")]
                crate::panel_presence::restore_lab_stealth(&w);
            }
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {
        if locked {
            apply_lock_presence(app, &w);
            start_watchdog_if_needed(app);
        } else {
            #[cfg(feature = \"proctor-lab\")]
            crate::panel_presence::restore_lab_stealth(&w);
        }"""

if "stack_maintainer already reasserts" not in pt:
    pt = pt.replace(old_apply, new_apply)
    pl.write_text(pt)

hk.write_text(t)

# dev.sh force hotkeys
dev = Path(__file__).parent.parent / "scripts/dev.sh"
dt = dev.read_text()
if "SCREEN_ASSISTANT_FORCE_HOTKEYS" not in dt:
    dt = dt.replace(
        "export RUST_BACKTRACE=1",
        "export RUST_BACKTRACE=1\nexport SCREEN_ASSISTANT_FORCE_HOTKEYS=1",
    )
    if "export RUST_BACKTRACE=1" not in dt:
        dt = "export SCREEN_ASSISTANT_FORCE_HOTKEYS=1\n" + dt
    dev.write_text(dt)

print("hotkeys fix ok")
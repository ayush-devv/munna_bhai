use std::sync::Mutex;
use std::time::Instant;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::send_hotkey_action;
use crate::AppState;

static LAST_FIRE: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Debug, Clone, Copy)]
pub enum HotkeyAction {
    ActiveWindow,
    Display,
    Verify,
    Region,
}

fn debounced() -> bool {
    let now = Instant::now();
    let mut guard = LAST_FIRE.lock().expect("debounce lock");
    if let Some(last) = *guard {
        if now.duration_since(last) < std::time::Duration::from_millis(300) {
            return false;
        }
    }
    *guard = Some(now);
    true
}

pub fn register_hotkeys(app: &AppHandle) -> tauri::Result<()> {
    let a = Shortcut::new(Some(Modifiers::ALT), Code::KeyA);
    let s = Shortcut::new(Some(Modifiers::ALT), Code::KeyS);
    let v = Shortcut::new(Some(Modifiers::ALT), Code::KeyV);
    let r = Shortcut::new(Some(Modifiers::ALT), Code::KeyR);

    let app_a = app.clone();
    app.global_shortcut().on_shortcut(a, move |_app, _shortcut, event| {
        if event.state != ShortcutState::Pressed || !debounced() { return; }
        send_hotkey_action(&app_a.state::<AppState>(), HotkeyAction::ActiveWindow);
    })?;

    let app_s = app.clone();
    app.global_shortcut().on_shortcut(s, move |_app, _shortcut, event| {
        if event.state != ShortcutState::Pressed || !debounced() { return; }
        send_hotkey_action(&app_s.state::<AppState>(), HotkeyAction::Display);
    })?;

    let app_v = app.clone();
    app.global_shortcut().on_shortcut(v, move |_app, _shortcut, event| {
        if event.state != ShortcutState::Pressed || !debounced() { return; }
        send_hotkey_action(&app_v.state::<AppState>(), HotkeyAction::Verify);
    })?;

    let app_r = app.clone();
    app.global_shortcut().on_shortcut(r, move |_app, _shortcut, event| {
        if event.state != ShortcutState::Pressed || !debounced() { return; }
        let _ = crate::trigger::region::RegionController::open_window(&app_r);
    })?;

    Ok(())
}

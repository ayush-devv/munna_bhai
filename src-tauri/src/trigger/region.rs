//! One selector overlay per monitor. Each window's label maps to the display it covers, so the
//! display is never taken from the webview payload.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::ipc::AppState;
use crate::trigger::hotkeys::display_ref;
use crate::window_exclude::exclude_from_screen_share;

pub const LABEL_PREFIX: &str = "selector-";

pub fn open_all(app: &AppHandle) -> tauri::Result<()> {
    close_all(app);
    let monitors = app.available_monitors()?;
    let state = app.state::<AppState>();
    let mut map = state.selectors.lock().unwrap_or_else(|e| e.into_inner());
    map.clear();
    for (i, m) in monitors.iter().enumerate() {
        let label = format!("{LABEL_PREFIX}{i}");
        let scale = m.scale_factor().max(0.1);
        let pos = m.position().to_logical::<f64>(scale);
        let size = m.size().to_logical::<f64>(scale);
        let window =
            WebviewWindowBuilder::new(app, &label, WebviewUrl::App("selector/index.html".into()))
                .title("Select region")
                .position(pos.x, pos.y)
                .inner_size(size.width, size.height)
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .shadow(false)
                .focused(true)
                .build()?;
        exclude_from_screen_share(&window);
        map.insert(label, display_ref(m));
    }
    Ok(())
}

pub fn close_all(app: &AppHandle) {
    for (label, w) in app.webview_windows() {
        if label.starts_with(LABEL_PREFIX) {
            let _ = w.close();
        }
    }
    if let Ok(mut m) = app.state::<AppState>().selectors.lock() {
        m.clear();
    }
}
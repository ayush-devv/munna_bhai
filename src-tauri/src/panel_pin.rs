//! Keep the answer panel on the primary (main) display so other monitors / windows can change underneath.

use tauri::{AppHandle, LogicalPosition, Position, WebviewWindow};

const MARGIN_LOGICAL: f64 = 16.0;

/// Top-right of the monitor, inset by [`MARGIN_LOGICAL`].
pub fn pin_position(
    monitor_origin: (f64, f64),
    monitor_size: (f64, f64),
    window_size: (f64, f64),
) -> (f64, f64) {
    let x = monitor_origin.0 + monitor_size.0 - window_size.0 - MARGIN_LOGICAL;
    let y = monitor_origin.1 + MARGIN_LOGICAL;
    (x.max(monitor_origin.0), y.max(monitor_origin.1))
}

pub fn pin_panel_to_primary(app: &AppHandle, window: &WebviewWindow) {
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
}

pub fn pin_geometry(app: &AppHandle, window: &WebviewWindow) {
    let Some(monitor) = primary_monitor(app) else {
        return;
    };
    let scale = monitor.scale_factor().max(0.1);
    let origin = monitor.position().to_logical::<f64>(scale);
    let mon_size = monitor.size().to_logical::<f64>(scale);
    let win_size = window
        .outer_size()
        .ok()
        .or_else(|| window.inner_size().ok())
        .map(|s| s.to_logical::<f64>(scale))
        .unwrap_or_else(|| tauri::LogicalSize::new(440.0, 640.0));
    let (x, y) = pin_position(
        (origin.x, origin.y),
        (mon_size.width, mon_size.height),
        (win_size.width, win_size.height),
    );
    let _ = window.set_position(Position::Logical(LogicalPosition::new(x, y)));
}

fn primary_monitor(app: &AppHandle) -> Option<tauri::Monitor> {
    app.primary_monitor()
        .ok()
        .flatten()
        .or_else(|| {
            app.available_monitors()
                .ok()
                .and_then(|ms| ms.into_iter().next())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_right_with_margin() {
        let (x, y) = pin_position((100.0, 200.0), (1920.0, 1080.0), (440.0, 640.0));
        assert!((x - (100.0 + 1920.0 - 440.0 - 16.0)).abs() < f64::EPSILON);
        assert!((y - 216.0).abs() < f64::EPSILON);
    }
}

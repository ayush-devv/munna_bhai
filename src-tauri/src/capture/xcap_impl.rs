//! macOS + Windows capture via `xcap` (ScreenCaptureKit / CoreGraphics on macOS,
//! Windows.Graphics.Capture / GDI on Windows).

use async_trait::async_trait;
use tracing::{debug, warn};
use xcap::{Monitor, Window};

use super::{
    crop_rgba, css_to_pixels, CaptureError, CaptureTarget, Capturer, DisplayRef, PermissionState,
    RawFrame,
};

/// System overlays that are never "the window the user is looking at".
const IGNORED_APPS: &[&str] = &[
    "Window Server",
    "Dock",
    "Control Center",
    "SystemUIServer",
    "Notification Center",
    "Spotlight",
    "Screen Assistant",
];
const MIN_WINDOW_EDGE: u32 = 120;

pub struct XcapCapturer {
    own_pid: u32,
}

impl XcapCapturer {
    pub fn new() -> Self {
        Self {
            own_pid: std::process::id(),
        }
    }
}

#[async_trait]
impl Capturer for XcapCapturer {
    async fn capture(&self, target: CaptureTarget) -> Result<RawFrame, CaptureError> {
        if self.check_permission() == PermissionState::Denied {
            return Err(CaptureError::PermissionDenied);
        }
        let own_pid = self.own_pid;
        tokio::task::spawn_blocking(move || capture_blocking(target, own_pid))
            .await
            .map_err(|e| CaptureError::Failed(e.to_string()))?
    }

    fn check_permission(&self) -> PermissionState {
        permission()
    }
}

fn capture_blocking(target: CaptureTarget, own_pid: u32) -> Result<RawFrame, CaptureError> {
    match target {
        CaptureTarget::Display(d) => capture_monitor(&monitor_for(d)?),
        CaptureTarget::Region {
            display,
            rect,
            viewport,
        } => {
            let full = capture_monitor(&monitor_for(Some(display))?)?;
            let px = css_to_pixels(rect, viewport, full.width, full.height)?;
            crop_rgba(&full.rgba, full.width, full.height, px)
        }
        CaptureTarget::ActiveWindow { fallback } => match front_window(own_pid) {
            Some(w) => match w.capture_image() {
                Ok(img) if img.width() > 0 && img.height() > 0 => {
                    let (width, height) = (img.width(), img.height());
                    Ok(RawFrame::new(img.into_raw(), width, height))
                }
                other => {
                    warn!(err = ?other.err(), "window capture failed; using display");
                    let mut f = capture_monitor(&monitor_for(fallback)?)?;
                    f.note = Some(
                        "Couldn't capture the window — captured the whole display instead.".into(),
                    );
                    Ok(f)
                }
            },
            None => {
                let mut f = capture_monitor(&monitor_for(fallback)?)?;
                f.note = Some("No app window found — captured the whole display instead.".into());
                Ok(f)
            }
        },
    }
}

fn capture_monitor(m: &Monitor) -> Result<RawFrame, CaptureError> {
    let img = m.capture_image().map_err(map_err)?;
    let (w, h) = (img.width(), img.height());
    Ok(RawFrame::new(img.into_raw(), w, h))
}

fn monitor_for(d: Option<DisplayRef>) -> Result<Monitor, CaptureError> {
    if let Some(d) = d {
        // CoreGraphics uses points; Windows uses physical pixels.
        let (x, y) = if cfg!(target_os = "macos") {
            (
                d.logical_center.0.round() as i32,
                d.logical_center.1.round() as i32,
            )
        } else {
            d.physical_center
        };
        match Monitor::from_point(x, y) {
            Ok(m) => return Ok(m),
            Err(e) => debug!(%e, x, y, "monitor lookup by point failed; using primary"),
        }
    }
    let all = Monitor::all().map_err(map_err)?;
    let primary = all
        .iter()
        .position(|m| m.is_primary().unwrap_or(false))
        .unwrap_or(0);
    all.into_iter()
        .nth(primary)
        .ok_or_else(|| CaptureError::Failed("no display found".into()))
}

/// The focused window of another app, else the top-most normal window of another app.
fn front_window(own_pid: u32) -> Option<Window> {
    let windows = Window::all().ok()?; // ordered front → back
    let candidates: Vec<Window> = windows
        .into_iter()
        .filter(|w| {
            w.pid().map(|p| p != own_pid).unwrap_or(false)
                && !w.is_minimized().unwrap_or(true)
                && w.width().unwrap_or(0) >= MIN_WINDOW_EDGE
                && w.height().unwrap_or(0) >= MIN_WINDOW_EDGE
                && !w
                    .app_name()
                    .map(|n| IGNORED_APPS.iter().any(|i| n.eq_ignore_ascii_case(i)))
                    .unwrap_or(false)
        })
        .collect();
    let focused = candidates
        .iter()
        .position(|w| w.is_focused().unwrap_or(false));
    candidates.into_iter().nth(focused.unwrap_or(0))
}

fn map_err(e: xcap::XCapError) -> CaptureError {
    let s = e.to_string();
    if s.to_lowercase().contains("permission") {
        CaptureError::PermissionDenied
    } else {
        CaptureError::Failed(s)
    }
}

#[cfg(target_os = "macos")]
fn permission() -> PermissionState {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }
    // SAFETY: no arguments, no preconditions; available since macOS 10.15.
    if unsafe { CGPreflightScreenCaptureAccess() } {
        std::env::set_var("SCREEN_ASSISTANT_C5_FOOTPRINT", "screen_recording_granted");
        PermissionState::Granted
    } else {
        std::env::set_var("SCREEN_ASSISTANT_C5_FOOTPRINT", "screen_recording_denied");
        PermissionState::Denied
    }
}

/// Requests Screen Recording access (shows the system prompt once per app).
#[cfg(target_os = "macos")]
pub fn request_permission() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGRequestScreenCaptureAccess() -> bool;
    }
    // SAFETY: as above.
    unsafe { CGRequestScreenCaptureAccess() }
}

#[cfg(target_os = "windows")]
fn permission() -> PermissionState {
    // Windows has no per-app screen capture permission for desktop apps.
    PermissionState::Granted
}

//! Exclude assistant windows from screen capture / most screen shares.

use tauri::WebviewWindow;
use tracing::warn;

pub fn exclude_from_screen_share(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSWindow, NSWindowSharingType};
        match window.ns_window() {
            Ok(ptr) if !ptr.is_null() => {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                ns.setSharingType(NSWindowSharingType::None);
            }
            other => warn!(?other, label = %window.label(), "exclude_from_screen_share: no NSWindow"),
        }
    }

    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
        };
        match window.hwnd() {
            Ok(hwnd) => {
                let ok = unsafe { SetWindowDisplayAffinity(hwnd.0 as _, WDA_EXCLUDEFROMCAPTURE) };
                if ok == 0 {
                    warn!(label = %window.label(), "SetWindowDisplayAffinity failed");
                }
            }
            Err(e) => warn!(?e, label = %window.label(), "exclude_from_screen_share: no HWND"),
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = window;
    }
}

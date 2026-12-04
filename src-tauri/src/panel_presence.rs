//! Keep the panel visible across Spaces and fullscreen apps when locked.

use tauri::WebviewWindow;

/// macOS: join all Spaces + overlay on fullscreen; always use Tauri cross-workspace flag when locked.
pub fn apply_when_locked(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
        if let Ok(ptr) = window.ns_window() {
            if !ptr.is_null() {
                let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
                let mut behavior = ns.collectionBehavior();
                behavior |= NSWindowCollectionBehavior::CanJoinAllSpaces;
                behavior |= NSWindowCollectionBehavior::FullScreenAuxiliary;
                behavior &= !NSWindowCollectionBehavior::MoveToActiveSpace;
                ns.setCollectionBehavior(behavior);
            }
        }
    }
    let _ = window.set_visible_on_all_workspaces(true);
    let _ = window.set_always_on_top(true);
}

#[cfg(feature = "proctor-lab")]
pub fn restore_lab_stealth(window: &WebviewWindow) {
    let _ = window.set_visible_on_all_workspaces(false);
}

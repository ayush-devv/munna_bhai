//! Keep the system arrow visible over the panel webview while typing in text fields.

#[cfg(target_os = "macos")]
pub fn show_arrow_cursor() {
    use objc2_app_kit::NSCursor;

    // SAFETY: AppKit cursor APIs; called from main thread via Tauri command handler.
    unsafe {
        NSCursor::setHiddenUntilMouseMoves(false);
        NSCursor::unhide();
        NSCursor::arrowCursor().set();
    }
}

#[cfg(not(target_os = "macos"))]
pub fn show_arrow_cursor() {}
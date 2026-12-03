//! Research-only mitigations when built with `--features proctor-lab`.
//! Not for production exam use.

use tauri::WebviewWindow;
use tracing::info;

use crate::window_exclude::exclude_from_screen_share;

pub fn apply(window: &WebviewWindow) {
    exclude_from_screen_share(window);
    let _ = window.set_title(" ");
    let _ = window.set_skip_taskbar(true);
    std::env::set_var("SCREEN_ASSISTANT_EXCLUDE_APPLIED", "1");
    std::env::set_var("SCREEN_ASSISTANT_LAB_STEALTH", "1");
    info!(label = %window.label(), "proctor-lab stealth applied");
}

pub fn wrap(window: &WebviewWindow) {
    exclude_from_screen_share(window);
    #[cfg(feature = "proctor-lab")]
    apply(window);
}
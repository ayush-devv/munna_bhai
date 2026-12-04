//! Research mitigations (`--features proctor-lab`). Not for production exam evasion.

use tauri::{Manager, WebviewWindow};
use tracing::info;

use crate::window_exclude::exclude_from_screen_share;

pub fn harden_window(window: &WebviewWindow) {
    exclude_from_screen_share(window);
    #[cfg(feature = "proctor-lab")]
    {
        let _ = window.set_title(" ");
        let _ = window.set_skip_taskbar(true);
        let app = window.app_handle();
        if !crate::panel_lock::is_locked(&app)
            && !window.is_visible().unwrap_or(false)
        {
            let _ = window.set_visible_on_all_workspaces(false);
        }
        std::env::set_var("SCREEN_ASSISTANT_EXCLUDE_APPLIED", "1");
        std::env::set_var("SCREEN_ASSISTANT_LAB_STEALTH", "1");
        std::env::set_var("SCREEN_ASSISTANT_C2_MITIGATION", "affinity");
        std::env::set_var("SCREEN_ASSISTANT_C3_MITIGATION", "blank_title,skip_taskbar");
        info!(label = %window.label(), "proctor-lab stealth applied");
    }
}

pub fn mark_startup_lab_mode() {
    #[cfg(feature = "proctor-lab")]
    {
        std::env::set_var("SCREEN_ASSISTANT_PROCTOR_LAB_BUILD", "1");
        std::env::set_var("SCREEN_ASSISTANT_C4_MITIGATION", "mock_llm_no_egress");
        if crate::ldb_guard::lockdown_active() {
            std::env::set_var("SCREEN_ASSISTANT_C7_MITIGATION", "hotkeys_deferred");
        } else {
            std::env::set_var("SCREEN_ASSISTANT_C7_MITIGATION", "none");
        }
    }
}
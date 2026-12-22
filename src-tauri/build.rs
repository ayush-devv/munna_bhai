fn main() {
    // Declaring the app's commands makes Tauri generate `allow-<cmd>` / `deny-<cmd>` permissions
    // and enforce them per window: a command is only callable from windows whose capability
    // grants it (see capabilities/panel.json and capabilities/selector.json).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_app_status",
            "ask_followup",
            "feedback",
            "cancel_request",
            "get_history",
            "set_api_key",
            "clear_api_key",
            "request_permission",
            "open_permission_settings",
            "relaunch_app",
            "show_arrow_cursor",
            "get_panel_size",
            "resize_panel",
            "toggle_panel_lock",
            "dev_trigger",
            "region_selected",
            "region_cancel",
        ]),
    ))
    .expect("failed to run tauri-build");
}

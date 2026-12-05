//! macOS activation policy for floating over other apps' fullscreen Spaces.

#[cfg(all(target_os = "macos", feature = "proctor-lab"))]
pub fn init_before_tauri() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use tracing::{info, warn};

    let Some(mtm) = MainThreadMarker::new() else {
        warn!("macos: init_before_tauri skipped — not on main thread (Accessory policy not set yet)");
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    info!("macos: NSApplicationActivationPolicyAccessory applied before Tauri");
}

#[cfg(not(all(target_os = "macos", feature = "proctor-lab")))]
pub fn init_before_tauri() {}

#[cfg(all(target_os = "macos", feature = "proctor-lab"))]
pub fn reinforce_from_tauri(app: &tauri::AppHandle) {
    use tracing::info;
    if app
        .set_activation_policy(tauri::ActivationPolicy::Accessory)
        .is_ok()
    {
        info!("macos: Tauri ActivationPolicy::Accessory reinforced in setup");
    }
}

#[cfg(not(all(target_os = "macos", feature = "proctor-lab")))]
pub fn reinforce_from_tauri(_app: &tauri::AppHandle) {}
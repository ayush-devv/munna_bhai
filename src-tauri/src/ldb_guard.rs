//! Detect common lockdown-browser / proctor client processes (lab + defensive).

use tracing::info;

const MARKERS: &[&str] = &[
    "respondus",
    "lockdown",
    "honorlock",
    "examsoft",
    "safeexambrowser",
    "proctorio",
    "proctortrack",
    "mettl",
    "psi bridge",
    "bluebook",
];

/// True when a known lockdown / proctor client appears to be running.
pub fn lockdown_active() -> bool {
    if std::env::var("SCREEN_ASSISTANT_FORCE_HOTKEYS")
        .is_ok_and(|v| matches!(v.as_str(), "1" | "true" | "yes"))
    {
        return false;
    }
    let hit = scan_process_list();
    if hit {
        std::env::set_var("SCREEN_ASSISTANT_LDB_ACTIVE", "1");
        std::env::set_var("SCREEN_ASSISTANT_HOTKEYS_DEFERRED", "1");
        info!("lockdown browser process detected; hotkeys deferred");
    }
    hit
}

fn scan_process_list() -> bool {
    let blob = process_list_blob().to_lowercase();
    MARKERS.iter().any(|m| blob.contains(m))
}

fn process_list_blob() -> String {
    #[cfg(target_os = "macos")]
    {
        return std::process::Command::new("ps")
            .args(["-ax", "-o", "comm="])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
    }
    #[cfg(target_os = "windows")]
    {
        return std::process::Command::new("tasklist")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        String::new()
    }
}
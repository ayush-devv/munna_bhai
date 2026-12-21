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

/// Scan running processes for known lockdown / proctor clients.
pub fn scan_lockdown_processes() -> bool {
    let blob = process_list_blob().to_lowercase();
    MARKERS.iter().any(|m| blob.contains(m))
}

/// True when a known lockdown / proctor client appears to be running.
pub fn lockdown_active() -> bool {
    let hit = scan_lockdown_processes();
    crate::lockdown_phase::refresh_from_process_scan(hit);
    if hit {
        info!("lockdown browser process detected; hotkeys deferred if not partner allowlist");
    }
    hit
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

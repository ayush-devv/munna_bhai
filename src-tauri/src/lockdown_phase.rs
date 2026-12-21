//! Lockdown phase + operation mode (lab + degraded companion path).

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;
use tracing::info;

use crate::partner_allowlist;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LockdownPhase {
    Normal,
    LockdownActive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationMode {
    /// Panel + hotkeys + local capture.
    Full,
    /// Local capture hotkeys deferred; use companion API on another device.
    CompanionPreferred,
}

const PHASE_NORMAL: u8 = 0;
const PHASE_LOCKDOWN: u8 = 1;

static PHASE: AtomicU8 = AtomicU8::new(PHASE_NORMAL);

pub fn phase() -> LockdownPhase {
    match PHASE.load(Ordering::SeqCst) {
        PHASE_LOCKDOWN => LockdownPhase::LockdownActive,
        _ => LockdownPhase::Normal,
    }
}

pub fn operation_mode() -> OperationMode {
    if phase() == LockdownPhase::LockdownActive && !partner_allowlist::partner_mode_active() {
        OperationMode::CompanionPreferred
    } else {
        OperationMode::Full
    }
}

/// True when capture hotkeys should not register (lockdown, unless partner allowlist or force).
pub fn should_defer_capture_hotkeys() -> bool {
    if std::env::var("SCREEN_ASSISTANT_FORCE_HOTKEYS")
        .is_ok_and(|v| matches!(v.as_str(), "1" | "true" | "yes"))
    {
        return false;
    }
    phase() == LockdownPhase::LockdownActive && !partner_allowlist::partner_mode_active()
}

pub fn refresh_from_process_scan(hit: bool) -> LockdownPhase {
    let next = if hit {
        LockdownPhase::LockdownActive
    } else {
        LockdownPhase::Normal
    };
    let prev = phase();
    let byte = match next {
        LockdownPhase::Normal => PHASE_NORMAL,
        LockdownPhase::LockdownActive => PHASE_LOCKDOWN,
    };
    PHASE.store(byte, Ordering::SeqCst);
    if hit {
        std::env::set_var("SCREEN_ASSISTANT_LDB_ACTIVE", "1");
        std::env::set_var(
            "SCREEN_ASSISTANT_HOTKEYS_DEFERRED",
            if should_defer_capture_hotkeys() {
                "1"
            } else {
                "0"
            },
        );
        std::env::set_var("SCREEN_ASSISTANT_LOCKDOWN_PHASE", "lockdown_active");
    } else {
        std::env::remove_var("SCREEN_ASSISTANT_LDB_ACTIVE");
        std::env::remove_var("SCREEN_ASSISTANT_HOTKEYS_DEFERRED");
        std::env::set_var("SCREEN_ASSISTANT_LOCKDOWN_PHASE", "normal");
    }
    std::env::set_var(
        "SCREEN_ASSISTANT_OPERATION_MODE",
        match operation_mode() {
            OperationMode::Full => "full",
            OperationMode::CompanionPreferred => "companion_preferred",
        },
    );
    if prev != next {
        info!(?prev, ?next, mode = ?operation_mode(), "lockdown phase changed");
    }
    next
}

/// Poll process list on an interval (proctor may start after the app).
pub fn start_poller(app: AppHandle) {
    if std::env::var("SCREEN_ASSISTANT_LOCKDOWN_POLL")
        .is_ok_and(|v| matches!(v.as_str(), "0" | "false" | "no"))
    {
        return;
    }
    let secs = std::env::var("SCREEN_ASSISTANT_LOCKDOWN_POLL_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(45);
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(secs));
        loop {
            interval.tick().await;
            let hit = crate::ldb_guard::scan_lockdown_processes();
            let _ = refresh_from_process_scan(hit);
            crate::companion_server::maybe_start(&app);
        }
    });
}

pub fn companion_wanted() -> bool {
    let mode = std::env::var("SCREEN_ASSISTANT_COMPANION").unwrap_or_default();
    match mode.as_str() {
        "1" | "true" | "yes" | "on" => true,
        "auto" => phase() == LockdownPhase::LockdownActive || cfg!(feature = "proctor-lab"),
        "0" | "false" | "no" | "off" => false,
        "" => phase() == LockdownPhase::LockdownActive,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_transitions() {
        let _ = refresh_from_process_scan(false);
        assert_eq!(phase(), LockdownPhase::Normal);
        let _ = refresh_from_process_scan(true);
        assert_eq!(phase(), LockdownPhase::LockdownActive);
        assert_eq!(operation_mode(), OperationMode::CompanionPreferred);
        let _ = refresh_from_process_scan(false);
        assert_eq!(phase(), LockdownPhase::Normal);
    }
}

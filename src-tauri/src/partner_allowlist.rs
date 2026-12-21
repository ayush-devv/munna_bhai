//! Vendor / institution allowlist hooks (signed bundle contract — not stealth).

/// When set, treat this install as partner-allowlisted: full local mode even if LDB is running.
/// Value is an opaque partner id for telemetry/lab logs only.
pub fn partner_mode_active() -> bool {
    std::env::var("SCREEN_ASSISTANT_PARTNER_ALLOWLIST")
        .map(|v| {
            let v = v.trim();
            !v.is_empty() && !matches!(v, "0" | "false" | "no")
        })
        .unwrap_or(false)
}

pub fn partner_id() -> Option<String> {
    std::env::var("SCREEN_ASSISTANT_PARTNER_ALLOWLIST")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|s| !s.is_empty() && !matches!(s.as_str(), "0" | "false" | "no"))
}

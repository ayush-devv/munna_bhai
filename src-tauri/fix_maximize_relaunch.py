#!/usr/bin/env python3
from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

t = t.replace(
    """fn pinned_level() -> i64 {
    PanelLevel::PopUpMenu.value()
}""",
    """fn pinned_level() -> i64 {
    // Above zoom-maximized app windows; still below menu bar+1 on some setups.
    PanelLevel::ScreenSaver.value()
}""",
)

t = t.replace(
    """fn frontmost_is_foreign() -> bool {
    use objc2_app_kit::NSWorkspace;
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return false;
    };
    let bid = app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default();
    !bid.is_empty() && bid != \"com.screenassistant.app\"
}""",
    """fn our_bundle_id() -> String {
    use objc2_foundation::NSBundle;
    NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|s| s.to_string())
        .unwrap_or_else(|| \"com.screenassistant.app\".to_string())
}

fn frontmost_is_foreign() -> bool {
    use objc2_app_kit::NSWorkspace;
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return false;
    };
    let bid = app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default();
    let ours = our_bundle_id();
    !bid.is_empty() && bid != ours
}""",
)

# apply presence + maximize overlay on every locked tick
old = """        if reason == \"tick\" {
            raise_pinned_zorder(&panel);
        }"""
new = """        if reason == \"tick\" {
            apply_panel_presence(app, &panel);
            raise_pinned_zorder(&panel);
            if frontmost_is_foreign() && panel.as_panel().isOnActiveSpace() {
                raise_pinned_zorder(&panel);
            }
        }"""
if "if frontmost_is_foreign() && panel.as_panel()" not in t:
    t = t.replace(old, new)

# HUD builder level
t = t.replace("PanelLevel::PopUpMenu", "PanelLevel::ScreenSaver")

p.write_text(t)
print("ok")
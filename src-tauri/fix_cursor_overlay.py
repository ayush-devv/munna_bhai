#!/usr/bin/env python3
"""Remember last non-Screen-Assistant app (Cursor etc.) so HUD isn't torn down after raise."""
from pathlib import Path

pn = Path(__file__).parent / "src/panel_nspanel.rs"
t = pn.read_text()

if "FOREIGN_FOCUS_PID" not in t:
    insert = """
use std::sync::atomic::{AtomicI32, Ordering};

/// Last frontmost app that is not Screen Assistant (set from NSWorkspace activate).
static FOREIGN_FOCUS_PID: AtomicI32 = AtomicI32::new(0);

#[cfg(target_os = "macos")]
pub fn note_workspace_activated_app(pid: i32) {
    let ours = std::process::id() as i32;
    if pid == ours {
        FOREIGN_FOCUS_PID.store(0, Ordering::SeqCst);
    } else {
        FOREIGN_FOCUS_PID.store(pid, Ordering::SeqCst);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn note_workspace_activated_app(_pid: i32) {}

fn need_side_overlay() -> bool {
    FOREIGN_FOCUS_PID.load(Ordering::SeqCst) != 0 || frontmost_is_foreign()
}

"""
    t = t.replace(
        "use std::sync::atomic::{AtomicBool, Ordering};",
        "use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};" + insert,
    )

t = t.replace(
    "    let foreign = frontmost_is_foreign();\n    if !foreign {",
    "    let foreign = need_side_overlay();\n    if !foreign {",
)

t = t.replace(
        "        Err(e) => warn!(%e, \"panel-nspanel: panel-hud build failed\"),\n    }\n}",
        """        Err(e) => {
            warn!(%e, "panel-nspanel: panel-hud build failed; falling back to main panel");
            main.show();
            bump_pinned_above_apps(main);
        }
    }
}""",
)

pp = Path(__file__).parent / "src/panel_presence.rs"
pt = pp.read_text()
old_block = """            let act_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                super::bring_panel_forward_if_visible(&act_app);
            });"""
new_block = """            let act_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    let pid = running.processIdentifier();
                    crate::panel_nspanel::note_workspace_activated_app(pid);
                }
                super::bring_panel_forward_if_visible(&act_app);
            });"""
if "note_workspace_activated_app" not in pt:
    pt = pt.replace(old_block, new_block)
    pp.write_text(pt)

# tick: keep HUD bumped when foreign focus remembered
if "if foreign && hud_showing" not in t:
    t = t.replace(
        """    if locked {
        sync_fullscreen_hud(app, &panel, reason);
    }
}""",
        """    if locked {
        sync_fullscreen_hud(app, &panel, reason);
        if need_side_overlay() {
            if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
                if hud.is_visible() && reason == "tick" {
                    refresh_pinned_level(&hud);
                    bump_maximize_if_due(&hud);
                }
            }
        }
    }
}""",
    )

pn.write_text(t)
print("cursor overlay ok")
#!/usr/bin/env python3
from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

old = """    if !panel.is_visible() {
        panel.show();
    }"""

new = """    let hud_showing = app
        .get_webview_panel(PANEL_HUD)
        .map(|h| h.is_visible())
        .unwrap_or(false);
    if !panel.is_visible() && !hud_showing {
        panel.show();
    }"""

if "let hud_showing" not in t:
    t = t.replace(old, new)

# Log foreign + HUD for one repro trace
if "foreign_frontmost_while_pinned" not in t:
    t = t.replace(
        '    warn!("panel-nspanel: spawning panel-hud (foreign app frontmost while pinned)");',
        '''    info!(
        ours = %our_bundle_id(),
        "panel-nspanel: spawning panel-hud (foreign app frontmost while pinned)"
    );''',
    )

p.write_text(t)
print("show-fight fixed")
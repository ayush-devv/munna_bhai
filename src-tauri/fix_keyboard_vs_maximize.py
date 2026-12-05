#!/usr/bin/env python3
"""Split pinned raise: level every tick, orderFront only on events + rate-limited maximize."""
from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

old_raise = """fn raise_pinned_zorder(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    panel.set_level(pinned_level());
    panel.set_hides_on_deactivate(false);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
}"""

new_raise = """static LAST_MAXIMIZE_BUMP: Mutex<Option<Instant>> = Mutex::new(None);

fn refresh_pinned_level(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    panel.set_level(pinned_level());
    panel.set_hides_on_deactivate(false);
}

/// orderFrontRegardless can steal key focus; use only on Space/app changes or rate-limited maximize.
fn bump_pinned_above_apps(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    refresh_pinned_level(panel);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
}

fn bump_maximize_if_due(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let mut last = LAST_MAXIMIZE_BUMP.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_millis(900))
        .unwrap_or(false)
    {
        refresh_pinned_level(panel);
        return;
    }
    *last = Some(now);
    bump_pinned_above_apps(panel);
}"""

if "fn refresh_pinned_level" not in t:
    t = t.replace(old_raise, new_raise)
    t = t.replace(
        "static LAST_JOIN: Mutex<Option<Instant>> = Mutex::new(None);\n\n\nstatic LAST_MAXIMIZE_BUMP",
        "static LAST_JOIN: Mutex<Option<Instant>> = Mutex::new(None);\n\nstatic LAST_MAXIMIZE_BUMP",
    )

old_tick = """        if reason == \"tick\" {
            apply_panel_presence(app, &panel);
            raise_pinned_zorder(&panel);
            if frontmost_is_foreign() && panel.as_panel().isOnActiveSpace() {
                raise_pinned_zorder(&panel);
            }
        }
        if reason != \"tick\" {
            apply_panel_presence(app, &panel);
            if !panel.as_panel().isOnActiveSpace() {
                join_fullscreen_space(&panel);
            }
            panel.order_front_regardless();
            release_keyboard_if_key(&panel);
        }"""

new_tick = """        if reason == \"tick\" {
            apply_panel_presence(app, &panel);
            refresh_pinned_level(&panel);
            if frontmost_is_foreign() && panel.as_panel().isOnActiveSpace() {
                bump_maximize_if_due(&panel);
            }
        }
        if reason != \"tick\" {
            apply_panel_presence(app, &panel);
            if !panel.as_panel().isOnActiveSpace() {
                join_fullscreen_space(&panel);
            }
            bump_pinned_above_apps(&panel);
        }"""

if "bump_maximize_if_due" not in t.split("reassert_with_mode")[1][:1200]:
    t = t.replace(old_tick, new_tick)

t = t.replace("sync_fullscreen_hud(app, &panel);", "sync_fullscreen_hud(app, &panel, reason);")
t = t.replace(
    "fn sync_fullscreen_hud(app: &AppHandle, main: &tauri_nspanel::PanelHandle<tauri::Wry>) {",
    "fn sync_fullscreen_hud(\n    app: &AppHandle,\n    main: &tauri_nspanel::PanelHandle<tauri::Wry>,\n    reason: &'static str,\n) {",
)

t = t.replace(
    """    if on_active && foreign {
        // Zoom/maximize: same Space, raise z-order (HUD would duplicate UI).
        raise_pinned_zorder(main);
        return;
    }""",
    """    if on_active && foreign {
        refresh_pinned_level(main);
        if reason != \"tick\" {
            bump_pinned_above_apps(main);
        } else {
            bump_maximize_if_due(main);
        }
        return;
    }""",
)

# HUD paths: use bump not raw order_front
t = t.replace(
    "        hud.order_front_regardless();\n        release_keyboard_if_key(&hud);",
    "        bump_pinned_above_apps(&hud);",
)
t = t.replace(
    """            hud.show();
            hud.order_front_regardless();
            release_keyboard_if_key(&hud);
            if hud.as_panel().isOnActiveSpace() {""",
    """            hud.show();
            bump_pinned_above_apps(&hud);
            if hud.as_panel().isOnActiveSpace() {""",
)

t = t.replace("raise_pinned_zorder", "bump_pinned_above_apps")

p.write_text(t)
print("patched keyboard vs maximize split")
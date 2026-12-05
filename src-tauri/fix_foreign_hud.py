#!/usr/bin/env python3
from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

old_sync = '''fn sync_fullscreen_hud(
    app: &AppHandle,
    main: &tauri_nspanel::PanelHandle<tauri::Wry>,
    reason: &'static str,
) {
    let on_active = main.as_panel().isOnActiveSpace();
    let foreign = frontmost_is_foreign();
    if on_active && !foreign {
        destroy_fullscreen_hud(app);
        return;
    }
    if on_active && foreign {
        refresh_pinned_level(main);
        if reason != "tick" {
            bump_pinned_above_apps(main);
        } else {
            bump_maximize_if_due(main);
        }
        return;
    }
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {'''

new_sync = '''fn sync_fullscreen_hud(
    app: &AppHandle,
    main: &tauri_nspanel::PanelHandle<tauri::Wry>,
    reason: &'static str,
) {
    let foreign = frontmost_is_foreign();
    if !foreign {
        destroy_fullscreen_hud(app);
        if !main.is_visible() {
            main.show();
            refresh_pinned_level(main);
        }
        return;
    }
    let _ = reason;
    // Foreign app frontmost while pinned: use PanelBuilder HUD (swizzled main cannot stay above maximize).
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {'''

if "Foreign app frontmost while pinned" not in t:
    assert old_sync in t, "sync block not found"
    t = t.replace(old_sync, new_sync)

t = t.replace(
    """        bump_pinned_above_apps(&hud);
        if hud.as_panel().isOnActiveSpace() {
            main.hide();
        }
        return;
    }
    warn!("panel-nspanel: spawning panel-hud (main stuck off active Space)");""",
    """        bump_pinned_above_apps(&hud);
        main.hide();
        return;
    }
    warn!("panel-nspanel: spawning panel-hud (foreign app frontmost while pinned)");""",
)

old_tick = """        if reason == "tick" {
            apply_panel_presence(app, &panel);
            refresh_pinned_level(&panel);
            if frontmost_is_foreign() && panel.as_panel().isOnActiveSpace() {
                bump_maximize_if_due(&panel);
            }
        }"""

new_tick = """        if reason == "tick" {
            apply_panel_presence(app, &panel);
            if !frontmost_is_foreign() {
                refresh_pinned_level(&panel);
            }
        }"""

if "if !frontmost_is_foreign() {\n                refresh_pinned_level" not in t:
    t = t.replace(old_tick, new_tick)

old_nontick = """        if reason != "tick" {
            apply_panel_presence(app, &panel);
            if !panel.as_panel().isOnActiveSpace() {
                join_fullscreen_space(&panel);
            }
            bump_pinned_above_apps(&panel);
        }"""

new_nontick = """        if reason != "tick" {
            apply_panel_presence(app, &panel);
            if !panel.as_panel().isOnActiveSpace() {
                join_fullscreen_space(&panel);
            }
            if !frontmost_is_foreign() {
                bump_pinned_above_apps(&panel);
            }
        }"""

if "if !frontmost_is_foreign() {\n                bump_pinned_above_apps" not in t:
    t = t.replace(old_nontick, new_nontick)

# HUD create success: always hide main
t = t.replace(
    """            bump_pinned_above_apps(&hud);
            if hud.as_panel().isOnActiveSpace() {
                main.hide();
                info!("panel-nspanel: panel-hud created on active Space");
            } else {
                warn!("panel-nspanel: panel-hud built but not on active Space; keeping main visible");
            }""",
    """            bump_pinned_above_apps(&hud);
            main.hide();
            info!("panel-nspanel: panel-hud created (foreign frontmost)");""",
)

p.write_text(t)
print("ok")
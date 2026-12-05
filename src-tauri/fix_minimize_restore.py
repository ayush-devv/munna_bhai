#!/usr/bin/env python3
"""Restore pinned panel after minimize → maximize (visibility without Space change)."""
from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

# Stop tearing down HUD on every space_refresh (left panel hidden after minimize cycle).
t = t.replace(
    """    if reason == "space_refresh" {
        // New Space (green fullscreen): recreate HUD so it is born on the active tile.
        destroy_fullscreen_hud(app);
    }
    let show_hud = need_side_overlay()""",
    """    let show_hud = need_side_overlay()""",
)

old_recreate = """pub fn recreate_on_active_space_if_needed(app: &AppHandle, reason: &'static str) {
    if reason != "space_refresh" || !panel_lock::is_locked(app) {
        return;
    }
    let mut last = LAST_SPACE_REBUILD.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_millis(800))
        .unwrap_or(false)
    {
        return;
    }
    let on_active = app
        .get_webview_panel(PANEL)
        .map(|p| p.as_panel().isOnActiveSpace())
        .unwrap_or(false);
    if on_active {
        return;
    }
    *last = Some(now);
    info!("panel-nspanel: green fullscreen Space — rebuilding panel on active tile");
    teardown_panel(app);
    build_native_panel(app);
}"""

new_recreate = """pub fn recreate_on_active_space_if_needed(app: &AppHandle, reason: &'static str) {
    if !panel_lock::is_locked(app) {
        return;
    }
  if reason != "space_refresh" && reason != "app_activated" && reason != "tick" {
        return;
    }
    let mut last = LAST_SPACE_REBUILD.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_millis(500))
        .unwrap_or(false)
    {
        return;
    }

    let panel_visible = app
        .get_webview_panel(PANEL)
        .map(|p| p.is_visible())
        .unwrap_or(false);
    let hud_visible = app
        .get_webview_panel(PANEL_HUD)
        .map(|h| h.is_visible())
        .unwrap_or(false);
    let on_active = app
        .get_webview_panel(PANEL)
        .map(|p| p.as_panel().isOnActiveSpace())
        .unwrap_or(false);

    // Minimize → maximize again: often same Space but panel was ordered out.
    if (reason == "app_activated" || reason == "tick") && !panel_visible && !hud_visible {
        *last = Some(now);
        info!("panel-nspanel: restoring pinned panel after hide (minimize/maximize)");
        if let Ok(panel) = app.get_webview_panel(PANEL) {
            apply_panel_presence(app, &panel);
            panel.show();
            join_fullscreen_space(&panel);
            bump_pinned_above_apps(&panel);
        } else {
            build_native_panel(app);
        }
        return;
    }

    if reason != "space_refresh" {
        return;
    }
    if on_active && (panel_visible || hud_visible) {
        return;
    }
    *last = Some(now);
    info!("panel-nspanel: green fullscreen Space — rebuilding panel on active tile");
    teardown_panel(app);
    build_native_panel(app);
}"""

if "restoring pinned panel after hide" not in t:
    t = t.replace(old_recreate, new_recreate)

# After sync_fullscreen_hud, ensure something is visible when pinned + foreign
if "fn ensure_pinned_surface" not in t:
    tail = """
fn ensure_pinned_surface(app: &AppHandle, main: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    if !panel_lock::is_locked(app) {
        return;
    }
    let hud = app
        .get_webview_panel(PANEL_HUD)
        .map(|h| h.is_visible())
        .unwrap_or(false);
    if hud {
        return;
    }
    if !main.is_visible() {
        main.show();
    }
    join_fullscreen_space(main);
    refresh_pinned_level(main);
    bump_maximize_if_due(main);
}
"""
    t = t.rstrip() + tail
    t = t.replace(
        """    if locked {
        sync_fullscreen_hud(app, &panel, reason);
        if need_side_overlay() || !panel.as_panel().isOnActiveSpace() {""",
        """    if locked {
        sync_fullscreen_hud(app, &panel, reason);
        ensure_pinned_surface(app, &panel);
        if need_side_overlay() || !panel.as_panel().isOnActiveSpace() {""",
    )

# Workspace: app un-minimized / re-focused
pp = Path(__file__).parent / "src/panel_presence.rs"
pt = pp.read_text()
if "DidUnhideApplicationNotification" not in pt:
    pt = pt.replace(
        "NSWorkspaceDidActivateApplicationNotification,\n    };",
        "NSWorkspaceDidActivateApplicationNotification,\n        NSWorkspaceDidUnhideApplicationNotification,\n    };",
    )
    pt = pt.replace(
        """            unsafe {
                subscribe_global(NSWorkspaceDidActivateApplicationNotification, act_block);
            }""",
        """            unsafe {
                subscribe_global(NSWorkspaceDidActivateApplicationNotification, act_block);
            }
            let unhide_app = app.clone();
            let unhide_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    crate::panel_nspanel::note_workspace_activated_app(running.processIdentifier());
                }
                super::bring_panel_forward_if_visible(&unhide_app);
            });
            unsafe {
                subscribe_global(NSWorkspaceDidUnhideApplicationNotification, unhide_block);
            }""",
    )
    pp.write_text(pt)

p.write_text(t)
print("minimize restore ok")
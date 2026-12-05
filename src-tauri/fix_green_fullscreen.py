#!/usr/bin/env python3
"""Green fullscreen (new Space): force HUD recreate on space change + join with MoveToActiveSpace."""
from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

# join dance: include MoveToActiveSpace
t = t.replace(
    """    let join = CollectionBehavior::new()
        .can_join_all_spaces()
        .full_screen_auxiliary();""",
    """    let join = CollectionBehavior::new()
        .can_join_all_spaces()
        .move_to_active_space()
        .full_screen_auxiliary();""",
)

# sync: show HUD when foreign OR main off active Space (green fullscreen)
old_entry = """    let foreign = need_side_overlay();
    if !foreign {
        destroy_fullscreen_hud(app);
        if !main.is_visible() {
            main.show();
            refresh_pinned_level(main);
        }
        return;
    }
    let _ = reason;"""

new_entry = """    if reason == "space_refresh" {
        // New Space (green fullscreen): recreate HUD so it is born on the active tile.
        destroy_fullscreen_hud(app);
    }
    let show_hud = need_side_overlay() || !main.as_panel().isOnActiveSpace();
    if !show_hud {
        destroy_fullscreen_hud(app);
        if !main.is_visible() {
            main.show();
            refresh_pinned_level(main);
        }
        return;
    }"""

if "let show_hud = need_side_overlay()" not in t:
    t = t.replace(old_entry, new_entry)

t = t.replace(
    '"panel-nspanel: spawning panel-hud (foreign app frontmost while pinned)"',
    '"panel-nspanel: spawning panel-hud (green fullscreen / foreign app while pinned)"',
)

# space_refresh on main: always try join + prefer HUD path via sync at end
old_nontick_join = """        if reason != "tick" {
            apply_panel_presence(app, &panel);
            if !panel.as_panel().isOnActiveSpace() {
                join_fullscreen_space(&panel);
            }
            if !frontmost_is_foreign() {
                bump_pinned_above_apps(&panel);
            }
        }"""

new_nontick_join = """        if reason != "tick" {
            apply_panel_presence(app, &panel);
            join_fullscreen_space(&panel);
            if !need_side_overlay() && main.as_panel().isOnActiveSpace() {
                bump_pinned_above_apps(&panel);
            }
        }"""

if "join_fullscreen_space(&panel);\n            if !need_side_overlay()" not in t:
    t = t.replace(old_nontick_join, new_nontick_join)

# HUD maintenance on space_refresh: always join + bump
old_hud_tail = """        if need_side_overlay() {
            if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
                if hud.is_visible() && reason == "tick" {
                    refresh_pinned_level(&hud);
                    bump_maximize_if_due(&hud);
                }
            }
        }"""

new_hud_tail = """        if show_hud || need_side_overlay() || !panel.as_panel().isOnActiveSpace() {
            if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
                if hud.is_visible() {
                    if !hud.as_panel().isOnActiveSpace() {
                        join_fullscreen_space(&hud);
                    }
                    refresh_pinned_level(&hud);
                    if reason != "tick" {
                        bump_pinned_above_apps(&hud);
                    } else {
                        bump_maximize_if_due(&hud);
                    }
                }
            }
        }"""

# fix: show_hud not in scope in reassert - use inline condition
new_hud_tail = """        if need_side_overlay() || !panel.as_panel().isOnActiveSpace() {
            if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
                if hud.is_visible() {
                    if !hud.as_panel().isOnActiveSpace() {
                        join_fullscreen_space(&hud);
                    }
                    refresh_pinned_level(&hud);
                    if reason != "tick" {
                        bump_pinned_above_apps(&hud);
                    } else {
                        bump_maximize_if_due(&hud);
                    }
                }
            }
        }"""

if "if reason != \"tick\" {\n                        bump_pinned_above_apps(&hud)" not in t:
    t = t.replace(old_hud_tail, new_hud_tail)

# note frontmost on space change
pp = Path(__file__).parent / "src/panel_presence.rs"
pt = pp.read_text()
old_space = """            let space_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                super::on_active_space_changed(&space_app);
            });"""
new_space = """            let space_block = RcBlock::new(move |_n: NonNull<NSNotification>| {
                if let Some(running) = NSWorkspace::sharedWorkspace().frontmostApplication() {
                    crate::panel_nspanel::note_workspace_activated_app(running.processIdentifier());
                }
                super::on_active_space_changed(&space_app);
            });"""
if "note_workspace_activated_app" not in pt.split("space_block")[1][:200]:
    pt = pt.replace(old_space, new_space)
    pp.write_text(pt)

p.write_text(t)
print("green fullscreen patch ok")
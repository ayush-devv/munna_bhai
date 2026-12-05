#!/usr/bin/env python3
"""Fix pinned fullscreen: keep CanJoinAllSpaces, raise z-order, safer HUD."""
from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

old_pin = """fn pinned_behavior() -> CollectionBehavior {
    CollectionBehavior::new()
        .move_to_active_space()
        .full_screen_auxiliary()
        .ignores_cycle()
}"""

new_pin = """fn pinned_level() -> i64 {
    PanelLevel::PopUpMenu.value()
}

fn pinned_behavior() -> CollectionBehavior {
    // CanJoinAllSpaces + MoveToActiveSpace: required for foreign-app green fullscreen.
    CollectionBehavior::new()
        .can_join_all_spaces()
        .move_to_active_space()
        .full_screen_auxiliary()
        .ignores_cycle()
}"""

if old_pin in t:
    t = t.replace(old_pin, new_pin)

t = t.replace(
    "panel.set_level(PanelLevel::MainMenu.value());",
    "panel.set_level(pinned_level());",
)

t = t.replace(
    ".level(PanelLevel::MainMenu)\n        .add_style_mask(style_nonactivating())\n        .collection_behavior(behavior)",
    ".level(PanelLevel::PopUpMenu)\n        .add_style_mask(style_nonactivating())\n        .collection_behavior(behavior)",
)

# HUD builder level
t = t.replace(
    """        .becomes_key_only_if_needed(true)
        .level(PanelLevel::MainMenu)
        .add_style_mask(style_nonactivating())
        .collection_behavior(pinned_behavior())
        .build()
    {
        Ok(hud) => {""",
    """        .becomes_key_only_if_needed(true)
        .level(PanelLevel::PopUpMenu)
        .add_style_mask(style_nonactivating())
        .collection_behavior(pinned_behavior())
        .build()
    {
        Ok(hud) => {""",
)

raise_fn = '''
fn raise_pinned_zorder(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    panel.set_level(pinned_level());
    panel.set_hides_on_deactivate(false);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
}

'''

if "fn raise_pinned_zorder" not in t:
    t = t.replace("fn try_join_on_tick(", raise_fn + "fn try_join_on_tick(")

# After pin_geometry in locked branch, raise on tick too
old_locked_tail = """        if let Some(w) = panel.to_window() {
            panel_pin::pin_geometry(app, &w);
        }
        if reason != "tick\" {"""
new_locked_tail = """        if let Some(w) = panel.to_window() {
            panel_pin::pin_geometry(app, &w);
        }
        if reason == "tick" {
            raise_pinned_zorder(&panel);
        }
        if reason != "tick\" {"""

if "reason == \"tick\" {\n            raise_pinned_zorder" not in t:
    t = t.replace(old_locked_tail, new_locked_tail)

# Join dance: keep auxiliary join behavior if still off active space
old_join_end = """    panel.set_collection_behavior(pinned_behavior().into());
    panel.set_hides_on_deactivate(false);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
    let ns = panel.as_panel();
    if ns.isOnActiveSpace() {
        info!(\"panel-nspanel: joined active fullscreen Space\");
    } else {
        warn!(
            visible = ns.isVisible(),
            behavior = ns.collectionBehavior().0,
            \"panel-nspanel: still not on active Space after join dance\"
        );
    }
}"""

new_join_end = """    let ns = panel.as_panel();
    if ns.isOnActiveSpace() {
        panel.set_collection_behavior(pinned_behavior().into());
        info!(\"panel-nspanel: joined active fullscreen Space\");
    } else {
        // Stay joinable until a later tick/HUD can land on the fullscreen tile.
        panel.set_collection_behavior(join.into());
        warn!(
            visible = ns.isVisible(),
            behavior = ns.collectionBehavior().0,
            on_active = ns.isOnActiveSpace(),
            \"panel-nspanel: still not on active Space after join dance\"
        );
    }
    panel.set_hides_on_deactivate(false);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
}"""

if "Stay joinable until" not in t:
    t = t.replace(old_join_end, new_join_end)

# Safer HUD: only hide main after HUD is on active space
old_hud_ok = """            join_fullscreen_space(&hud);
            main.hide();
            hud.show();
            hud.order_front_regardless();
            release_keyboard_if_key(&hud);
            info!(\"panel-nspanel: panel-hud created on active Space\");"""

new_hud_ok = """            join_fullscreen_space(&hud);
            hud.show();
            hud.order_front_regardless();
            release_keyboard_if_key(&hud);
            if hud.as_panel().isOnActiveSpace() {
                main.hide();
                info!(\"panel-nspanel: panel-hud created on active Space\");
            } else {
                warn!(\"panel-nspanel: panel-hud built but not on active Space; keeping main visible\");
            }"""

if "keeping main visible" not in t:
    t = t.replace(old_hud_ok, new_hud_ok)

old_hud_exist = """        main.hide();
        hud.show();
        hud.order_front_regardless();
        release_keyboard_if_key(&hud);
        return;
    }
    warn!(\"panel-nspanel: spawning panel-hud"""

new_hud_exist = """        hud.show();
        hud.order_front_regardless();
        release_keyboard_if_key(&hud);
        if hud.as_panel().isOnActiveSpace() {
            main.hide();
        }
        return;
    }
    warn!(\"panel-nspanel: spawning panel-hud"""

if "if hud.as_panel().isOnActiveSpace() {\n            main.hide();\n        }\n        return;" not in t:
    t = t.replace(old_hud_exist, new_hud_exist)

# HUD path: also spawn when join failed but isOnActiveSpace true (stale swizzle) — use last join warn flag
# Simpler: spawn HUD whenever locked+foreign frontmost after failed visibility probe
hud_cond = """fn sync_fullscreen_hud(app: &AppHandle, main: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    if main.as_panel().isOnActiveSpace() {
        destroy_fullscreen_hud(app);
        return;
    }"""

hud_cond_new = """fn frontmost_is_foreign() -> bool {
    use objc2_app_kit::NSWorkspace;
    let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
        return false;
    };
    let bid = app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default();
    !bid.is_empty() && bid != \"com.screenassistant.app\"
}

fn sync_fullscreen_hud(app: &AppHandle, main: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let on_active = main.as_panel().isOnActiveSpace();
    let foreign = frontmost_is_foreign();
    if on_active && !foreign {
        destroy_fullscreen_hud(app);
        return;
    }
    if on_active && foreign {
        // Zoom/maximize: same Space, raise z-order (HUD would duplicate UI).
        raise_pinned_zorder(main);
        return;
    }"""

if "fn frontmost_is_foreign" not in t:
    t = t.replace(hud_cond, hud_cond_new)

p.write_text(t)
print("patched", p)
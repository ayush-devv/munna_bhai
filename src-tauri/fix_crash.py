from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

t = t.replace(
    """    panel.set_collection_behavior(behavior.into());
    if locked {
        join_fullscreen_space(panel);
    }
}""",
    """    panel.set_collection_behavior(behavior.into());
}""",
)

old_join = """pub fn join_fullscreen_space(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let ns = panel.as_panel();
    if ns.isOnActiveSpace() {
        return;
    }
    let join = CollectionBehavior::new()
        .can_join_all_spaces()
        .full_screen_auxiliary();
    panel.set_collection_behavior(join.into());
    panel.order_front_regardless();
    panel.set_collection_behavior(pinned_behavior().into());
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
    if ns.isOnActiveSpace() {
        info!("panel-nspanel: joined active fullscreen Space");
    } else {
        warn!(
            visible = ns.isVisible(),
            behavior = ns.collectionBehavior().0,
            "panel-nspanel: still not on active Space after join"
        );
    }
}"""

new_join = """pub fn join_fullscreen_space(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let ns = panel.as_panel();
    if ns.isOnActiveSpace() {
        return;
    }
  warn!("panel-nspanel: off active Space; applying pinned behavior (no orderFront dance)");
    panel.set_collection_behavior(pinned_behavior().into());
    panel.set_hides_on_deactivate(false);
    if ns.isOnActiveSpace() {
        info!("panel-nspanel: joined active fullscreen Space");
    } else {
        warn!(
            visible = ns.isVisible(),
            behavior = ns.collectionBehavior().0,
            "panel-nspanel: still not on active Space after behavior update"
        );
    }
}"""

if old_join in t:
    t = t.replace(old_join, new_join)

# Don't call release_keyboard if it might run on bad state at startup — keep in reassert only

p.write_text(t)
print("crash fix written")
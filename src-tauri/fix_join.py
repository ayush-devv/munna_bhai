from pathlib import Path
import re

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()

new_join = '''pub fn join_fullscreen_space(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let ns = panel.as_panel();
    if ns.isOnActiveSpace() {
        return;
    }
    warn!("panel-nspanel: off active Space; fullscreen join dance");
    let join = CollectionBehavior::new()
        .can_join_all_spaces()
        .full_screen_auxiliary();
    panel.set_collection_behavior(join.into());
    panel.order_front_regardless();
    panel.set_collection_behavior(pinned_behavior().into());
    panel.set_hides_on_deactivate(false);
    panel.order_front_regardless();
    release_keyboard_if_key(panel);
    let ns = panel.as_panel();
    if ns.isOnActiveSpace() {
        info!("panel-nspanel: joined active fullscreen Space");
    } else {
        warn!(
            visible = ns.isVisible(),
            behavior = ns.collectionBehavior().0,
            "panel-nspanel: still not on active Space after join dance"
        );
    }
}'''

t = re.sub(r"pub fn join_fullscreen_space\(panel:.*?\n\}", new_join, t, count=1, flags=re.S)

# On space change, always run join before order front (even if tick skipped order)
old = """        if !panel.as_panel().isOnActiveSpace() {
            join_fullscreen_space(&panel);
        }
        if let Some(w) = panel.to_window() {
            panel_pin::pin_geometry(app, &w);
        }
        // ponytail: tick must not orderFront/key-steal every 200ms — that breaks fullscreen app typing.
        if reason != "tick" {
            apply_panel_presence(app, &panel);
            panel.order_front_regardless();
            release_keyboard_if_key(&panel);
        }"""

new = """        if reason != "tick" && !panel.as_panel().isOnActiveSpace() {
            join_fullscreen_space(&panel);
        } else if reason == "tick" && !panel.as_panel().isOnActiveSpace() {
            // Rate-limited join attempt on tick (see LAST_JOIN).
            try_join_on_tick(&panel);
        }
        if let Some(w) = panel.to_window() {
            panel_pin::pin_geometry(app, &w);
        }
        if reason != "tick" {
            apply_panel_presence(app, &panel);
            if !panel.as_panel().isOnActiveSpace() {
                join_fullscreen_space(&panel);
            }
            panel.order_front_regardless();
            release_keyboard_if_key(&panel);
        }"""

if old in t:
    t = t.replace(old, new)

if "try_join_on_tick" not in t:
    insert = '''
use std::sync::Mutex;
use std::time::{Duration, Instant};

static LAST_JOIN: Mutex<Option<Instant>> = Mutex::new(None);

fn try_join_on_tick(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let mut last = LAST_JOIN.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_secs(2))
        .unwrap_or(false)
    {
        return;
    }
    *last = Some(now);
    join_fullscreen_space(panel);
}

'''
    t = t.replace("use std::sync::atomic::{AtomicBool, Ordering};", "use std::sync::atomic::{AtomicBool, Ordering};" + insert)

p.write_text(t)
print("join restored")
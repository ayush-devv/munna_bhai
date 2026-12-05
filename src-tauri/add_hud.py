from pathlib import Path

lib = Path(__file__).parent / "src/lib.rs"
t = lib.read_text()
if "PANEL_HUD" not in t:
    t = t.replace('pub const PANEL: &str = "panel";', 'pub const PANEL: &str = "panel";\npub const PANEL_HUD: &str = "panel-hud";')
    lib.write_text(t)

pn = Path(__file__).parent / "src/panel_nspanel.rs")
t = pn.read_text()

if "pub const PANEL_HUD" not in t:
    t = t.replace("use crate::{dev_ui,", "pub use crate::PANEL_HUD;\n\nuse crate::{dev_ui,")

# fix - PANEL_HUD should be in lib only, panel_nspanel uses crate::PANEL_HUD

t = t.replace("pub use crate::PANEL_HUD;\n\n", "")

if "fn sync_fullscreen_hud" not in t:
    hud = '''

/// When the main panel cannot join the fullscreen Space, show a second NSPanel born on the active tile.
pub fn sync_fullscreen_hud(app: &AppHandle) {
    use crate::PANEL_HUD;
    if !panel_lock::is_locked(app) {
        destroy_fullscreen_hud(app);
        return;
    }
    let Ok(main) = app.get_webview_panel(PANEL) else {
        return;
    };
    if main.as_panel().isOnActiveSpace() {
        destroy_fullscreen_hud(app);
        return;
    }
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        if !hud.as_panel().isOnActiveSpace() {
            join_fullscreen_space(&hud);
        }
        if let Some(w) = hud.to_window() {
            panel_pin::pin_geometry(app, &w);
        }
        hud.show();
        hud.order_front_regardless();
        release_keyboard_if_key(&hud);
        return;
    }
    warn!("panel-nspanel: spawning panel-hud for active fullscreen Space");
    match PanelBuilder::<_, AssistantPanel>::new(app, PANEL_HUD)
        .url(dev_ui::panel_url())
        .title("Screen Assistant")
        .size(tauri::Size::Logical(tauri::LogicalSize {
            width: 440.0,
            height: 640.0,
        }))
        .resizable(true)
        .floating(true)
        .hides_on_deactivate(false)
        .no_activate(true)
        .becomes_key_only_if_needed(true)
        .level(PanelLevel::MainMenu)
        .add_style_mask(style_nonactivating())
        .collection_behavior(pinned_behavior())
        .build()
    {
        Ok(hud) => {
            if let Some(w) = hud.to_window() {
                lab_stealth::harden_window(&w);
                panel_pin::pin_geometry(app, &w);
            }
            join_fullscreen_space(&hud);
            hud.show();
            hud.order_front_regardless();
            release_keyboard_if_key(&hud);
            info!("panel-nspanel: panel-hud created");
        }
        Err(e) => warn!(%e, "panel-nspanel: panel-hud build failed"),
    }
}

fn destroy_fullscreen_hud(app: &AppHandle) {
    use crate::PANEL_HUD;
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        hud.hide();
        if let Some(w) = hud.to_window() {
            let _ = w.close();
        }
        let _ = app.remove_webview_panel(PANEL_HUD);
        info!("panel-nspanel: panel-hud destroyed");
    }
}
'''
    t = t.rstrip() + hud

# call sync at end of reassert_with_mode
needle = "    } else if reason != \"tick\" {\n        apply_panel_presence(app, &panel);\n        panel.order_front_regardless();\n    }\n}"
replace = "    } else if reason != \"tick\" {\n        apply_panel_presence(app, &panel);\n        panel.order_front_regardless();\n    }\n    if locked {\n        sync_fullscreen_hud(app);\n    }\n}"
if needle in t and "sync_fullscreen_hud(app)" not in t.split("reassert_with_mode")[1][:2500]:
    t = t.replace(needle, replace)

# log on tick when off space
if "off_space_tick_log" not in t:
    t = t.replace(
        "        } else if reason == \"tick\" && !panel.as_panel().isOnActiveSpace() {",
        """        } else if reason == \"tick\" && !panel.as_panel().isOnActiveSpace() {
            tracing::debug!("panel-nspanel: main off active Space (tick)");""",
    )

pn.write_text(t)
print("hud added")
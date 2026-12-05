#!/usr/bin/env python3
"""Stop swizzling tauri.conf NSWindow — PanelBuilder-only panel for green fullscreen."""
import json
from pathlib import Path

ROOT = Path(__file__).parent

# 1) No pre-created panel window in tauri.conf
conf = ROOT / "tauri.conf.json"
data = json.loads(conf.read_text())
data["app"]["windows"] = []
conf.write_text(json.dumps(data, indent=2) + "\n")

# 2) panel_nspanel: teardown + bootstrap + recreate on space
pn = ROOT / "src/panel_nspanel.rs"
t = pn.read_text()

if "pub fn teardown_panel" not in t:
    insert = '''
pub fn teardown_panel(app: &AppHandle) {
    destroy_fullscreen_hud(app);
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        let _ = hud;
    }
    if let Ok(panel) = app.get_webview_panel(PANEL) {
        panel.hide();
        if let Some(w) = panel.to_window() {
            let _ = w.close();
        }
    }
    let _ = app.remove_webview_panel(PANEL);
    if let Some(w) = app.get_webview_window(PANEL) {
        let _ = w.close();
    }
}

fn build_native_panel(app: &AppHandle) {
    let locked = panel_lock::is_locked(app);
    let behavior = if locked {
        pinned_behavior()
    } else {
        roaming_behavior()
    };
    match PanelBuilder::<_, AssistantPanel>::new(app, PANEL)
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
        .level(PanelLevel::ScreenSaver)
        .add_style_mask(style_nonactivating())
        .collection_behavior(behavior)
        .build()
    {
        Ok(panel) => {
            if let Some(w) = panel.to_window() {
                lab_stealth::harden_window(&w);
                panel_pin::pin_panel_to_primary(app, &w);
            }
            apply_panel_presence(app, &panel);
            join_fullscreen_space(&panel);
            panel.show();
            bump_pinned_above_apps(&panel);
            info!("panel-nspanel: native NSPanel built (no swizzle)");
        }
        Err(e) => warn!(%e, "panel-nspanel: native PanelBuilder failed"),
    }
}

/// macOS setup: only PanelBuilder path (green fullscreen needs real NSPanel from birth).
pub fn bootstrap_from_scratch(app: &AppHandle) {
    teardown_panel(app);
    build_native_panel(app);
}

static LAST_SPACE_REBUILD: Mutex<Option<Instant>> = Mutex::new(None);

pub fn recreate_on_active_space_if_needed(app: &AppHandle, reason: &'static str) {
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
}

'''
    t = t.replace("static LAST_JOIN: Mutex<Option<Instant>>", insert + "\nstatic LAST_JOIN: Mutex<Option<Instant>>")

old_ensure = """pub fn ensure_nspanel(app: &AppHandle) {
    if app.get_webview_panel(PANEL).is_ok() {
        return;
    }
    if app.get_webview_window(PANEL).is_some() {
        if SWIZZLE_ATTEMPTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = convert_webview_to_panel(app);
        return;
    }
    let locked = panel_lock::is_locked(app);
    let behavior = if locked {
        pinned_behavior()
    } else {
        roaming_behavior()
    };
    match PanelBuilder::<_, AssistantPanel>::new(app, PANEL)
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
        .level(PanelLevel::ScreenSaver)
        .add_style_mask(style_nonactivating())
        .collection_behavior(behavior)
        .build()
    {
        Ok(panel) => {
            if let Some(w) = panel.to_window() {
                lab_stealth::harden_window(&w);
                panel_pin::pin_panel_to_primary(app, &w);
            }
            panel.show();
            info!("panel-nspanel: built fresh NSPanel label=panel");
        }
        Err(e) => warn!(%e, "panel-nspanel: PanelBuilder failed"),
    }
}"""

new_ensure = """pub fn ensure_nspanel(app: &AppHandle) {
    if app.get_webview_panel(PANEL).is_ok() {
        return;
    }
    if app.get_webview_window(PANEL).is_some() {
        teardown_panel(app);
    }
    build_native_panel(app);
}"""

if "build_native_panel(app)" not in t.split("pub fn ensure_nspanel")[1][:200]:
    t = t.replace(old_ensure, new_ensure)

if "recreate_on_active_space_if_needed" not in t.split("reassert_with_mode")[1][:400]:
    t = t.replace(
        "    let locked = panel_lock::is_locked(app);\n    if !locked {",
        "    recreate_on_active_space_if_needed(app, reason);\n    let locked = panel_lock::is_locked(app);\n    if !locked {",
    )

pn.write_text(t)

# 3) lib.rs setup — bootstrap not swizzle
lib = ROOT / "src/lib.rs"
lt = lib.read_text()
old_setup = """            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                #[cfg(target_os = "macos")]
                {
                    let _ = panel_nspanel::convert_webview_to_panel(&handle);
                    if let Ok(p) = tauri_nspanel::ManagerExt::get_webview_panel(&handle, PANEL) {
                        panel_nspanel::apply_panel_presence(&handle, &p);
                        p.show();
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    panel_presence::apply_sticky(&panel);
                }"""

new_setup = """            #[cfg(target_os = "macos")]
            {
                panel_nspanel::bootstrap_from_scratch(&handle);
            }
            #[cfg(not(target_os = "macos"))]
            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);
                panel_presence::apply_sticky(&panel);
            }
            if let Some(panel) = app.get_webview_window(PANEL) {
                lab_stealth::harden_window(&panel);
                panel_pin::pin_panel_to_primary(&handle, &panel);"""

# The rest of setup block continues with proctor-lab lock - need careful merge
# Simpler: replace only macos convert block

lt2 = lt.replace(
    """                #[cfg(target_os = "macos")]
                {
                    let _ = panel_nspanel::convert_webview_to_panel(&handle);
                    if let Ok(p) = tauri_nspanel::ManagerExt::get_webview_panel(&handle, PANEL) {
                        panel_nspanel::apply_panel_presence(&handle, &p);
                        p.show();
                    }
                }""",
    """                #[cfg(target_os = "macos")]
                {
                    panel_nspanel::bootstrap_from_scratch(&handle);
                }""",
)

if lt2 == lt:
    # already replaced or structure changed — prepend bootstrap before if let
    if "bootstrap_from_scratch" not in lt:
        lt2 = lt.replace(
            "            dev_ui::sync_panel_to_vite(&handle);\n            start(&handle);",
            "            dev_ui::sync_panel_to_vite(&handle);\n            start(&handle);\n            #[cfg(target_os = \"macos\")]\n            panel_nspanel::bootstrap_from_scratch(&handle);",
        )
lib.write_text(lt2)

# 4) ensure_panel macOS early return after nspanel
old_ep = """pub fn ensure_panel(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    panel_nspanel::ensure_nspanel(app);
    if let Some(w) = app.get_webview_window(PANEL) {"""

new_ep = """pub fn ensure_panel(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        panel_nspanel::ensure_nspanel(app);
        if let Ok(p) = tauri_nspanel::ManagerExt::get_webview_panel(app, PANEL) {
            if let Some(w) = p.to_window() {
                panel_pin::pin_panel_to_primary(app, &w);
                panel_lock::enforce_if_locked(app, &w);
            }
            return;
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {"""

if "get_webview_panel(app, PANEL)" not in lt2.split("ensure_panel")[1][:300]:
    lt2 = lt2.replace(old_ep, new_ep)
    lib.write_text(lt2)

print("bootstrap native panel done")
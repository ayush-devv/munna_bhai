#!/usr/bin/env python3
"""Add panel-hud fullscreen fallback + event label routing."""
from pathlib import Path

ROOT = Path(__file__).parent
SRC = ROOT / "src"


def patch_lib(text: str) -> str:
    if "PANEL_HUD" not in text:
        text = text.replace(
            'pub const PANEL: &str = "panel";',
            'pub const PANEL: &str = "panel";\npub const PANEL_HUD: &str = "panel-hud";',
        )
    return text


def patch_ipc(text: str) -> str:
    old = '        let _ = self.0.emit_to("panel", ev.name(), &ev);'
    new = """        let label = crate::panel_ui_label(&self.0);
        let _ = self.0.emit_to(label, ev.name(), &ev);"""
    if old in text:
        text = text.replace(old, new)
    return text


def patch_panel_nspanel(text: str) -> str:
    if "fn sync_fullscreen_hud" in text:
        return text

    text = text.replace(
        "use crate::{dev_ui, lab_stealth, panel_lock, panel_pin, PANEL};",
        "use crate::{dev_ui, lab_stealth, panel_lock, panel_pin, PANEL, PANEL_HUD};",
    )

    if "pub fn panel_ui_label" not in text:
        label_fn = '''
/// Which webview label receives orchestrator UI events (HUD when it owns the active Space).
pub fn panel_ui_label(app: &AppHandle) -> &'static str {
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        if hud.is_visible() && hud.as_panel().isOnActiveSpace() {
            return PANEL_HUD;
        }
    }
    PANEL
}

'''
        text = text.replace("pub fn ensure_nspanel(app: &AppHandle) {", label_fn + "pub fn ensure_nspanel(app: &AppHandle) {")

    needle = """    } else if reason != \"tick\" {
        apply_panel_presence(app, &panel);
        panel.order_front_regardless();
    }
}"""
    replace = """    } else if reason != \"tick\" {
        apply_panel_presence(app, &panel);
        panel.order_front_regardless();
    }
    if locked {
        sync_fullscreen_hud(app, &panel);
    }
}"""
    if needle in text:
        text = text.replace(needle, replace)

    hud = '''

fn sync_fullscreen_hud(app: &AppHandle, main: &tauri_nspanel::PanelHandle<tauri::Wry>) {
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
        main.hide();
        hud.show();
        hud.order_front_regardless();
        release_keyboard_if_key(&hud);
        return;
    }
    warn!("panel-nspanel: spawning panel-hud (main stuck off active Space)");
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
            main.hide();
            hud.show();
            hud.order_front_regardless();
            release_keyboard_if_key(&hud);
            info!("panel-nspanel: panel-hud created on active Space");
        }
        Err(e) => warn!(%e, "panel-nspanel: panel-hud build failed"),
    }
}

pub fn destroy_fullscreen_hud(app: &AppHandle) {
    if app.get_webview_panel(PANEL_HUD).is_err() {
        return;
    }
    if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
        hud.hide();
        if let Some(w) = hud.to_window() {
            let _ = w.close();
        }
    }
    let _ = app.remove_webview_panel(PANEL_HUD);
    if let Ok(main) = app.get_webview_panel(PANEL) {
        if !main.is_visible() {
            main.show();
            join_fullscreen_space(&main);
            main.order_front_regardless();
        }
    }
    info!("panel-nspanel: panel-hud destroyed");
}
'''
    return text.rstrip() + hud + "\n"


def patch_show_panel(text: str) -> str:
    needle = """pub(crate) fn show_panel(app: &AppHandle) {
    ensure_panel(app);
    if let Some(w) = app.get_webview_window(PANEL) {"""
    insert = """pub(crate) fn show_panel(app: &AppHandle) {
    ensure_panel(app);
    #[cfg(target_os = "macos")]
    {
        panel_nspanel::reassert_with_mode(app, "show");
        use tauri_nspanel::ManagerExt;
        if let Ok(hud) = app.get_webview_panel(PANEL_HUD) {
            if hud.is_visible() {
                return;
            }
        }
    }
    if let Some(w) = app.get_webview_window(PANEL) {"""
    if needle in text and "panel-hud" not in text.split("show_panel")[1][:400]:
        text = text.replace(needle, insert)
    # panel_ui_label wrapper in lib for ipc
    if "pub fn panel_ui_label" not in text:
        wrapper = '''
#[cfg(target_os = "macos")]
pub fn panel_ui_label(app: &AppHandle) -> &'static str {
    panel_nspanel::panel_ui_label(app)
}

#[cfg(not(target_os = "macos"))]
pub fn panel_ui_label(_app: &AppHandle) -> &'static str {
    PANEL
}

'''
        text = text.replace("pub fn hide_panel(app: &AppHandle) {", wrapper + "pub fn hide_panel(app: &AppHandle) {")
    return text


def main() -> None:
    import json

    lib = SRC / "lib.rs"
    lib.write_text(patch_lib(lib.read_text()))

    ipc = SRC / "ipc.rs"
    ipc.write_text(patch_ipc(ipc.read_text()))

    lib.write_text(patch_show_panel(lib.read_text()))

    pn = SRC / "panel_nspanel.rs"
    pn.write_text(patch_panel_nspanel(pn.read_text()))

    cap = ROOT / "capabilities" / "panel.json"
    data = json.loads(cap.read_text())
    if "panel-hud" not in data["windows"]:
        data["windows"].append("panel-hud")
        cap.write_text(json.dumps(data, indent=2) + "\n")

    print("patched fullscreen hud")


if __name__ == "__main__":
    main()
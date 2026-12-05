from pathlib import Path
p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()
old = """pub fn apply_panel_presence(app: &AppHandle, panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let locked = panel_lock::is_locked(app);
    let behavior = if locked {
        pinned_behavior()
    } else {
        roaming_behavior()
    };
    panel.set_hides_on_deactivate(false);
    panel.set_floating_panel(true);
    panel.set_becomes_key_only_if_needed(true);
    panel.set_level(PanelLevel::MainMenu.value());
    if !PANEL_STYLE_APPLIED.swap(true, Ordering::SeqCst) {
        let _ = catch_style_mask_exception(|| {
            let _ = panel.add_style_mask(style_nonactivating().into());
        });
    }
    panel.set_collection_behavior(behavior.into());
}"""
new = """pub fn apply_panel_presence(app: &AppHandle, panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let locked = panel_lock::is_locked(app);
    let behavior = if locked {
        pinned_behavior()
    } else {
        roaming_behavior()
    };
    panel.set_hides_on_deactivate(false);
    panel.set_becomes_key_only_if_needed(true);
    panel.set_level(PanelLevel::MainMenu.value());
    panel.set_collection_behavior(behavior.into());
}"""
if old in t:
    p.write_text(t.replace(old, new))
    print("minimal apply")
else:
    print("apply block mismatch")
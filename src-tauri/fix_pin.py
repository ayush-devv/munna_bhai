from pathlib import Path

p = Path(__file__).parent / "src/panel_pin.rs"
t = p.read_text()

old = """pub fn pin_panel_to_primary(app: &AppHandle, window: &WebviewWindow) {
    pin_geometry(app, window);
    crate::panel_presence::elevate_panel(window);
    
    crate::panel_presence::apply_space_sticky(window);
}"""

new = """pub fn pin_panel_to_primary(app: &AppHandle, window: &WebviewWindow) {
    pin_geometry(app, window);
    #[cfg(target_os = "macos")]
    {
        use tauri_nspanel::ManagerExt;
        if app.get_webview_panel(crate::PANEL).is_ok() {
            return;
        }
    }
    crate::panel_presence::elevate_panel(window);
    crate::panel_presence::apply_space_sticky(window);
}"""

if old in t:
    p.write_text(t.replace(old, new))
    print("pin fixed")
else:
    print("pin block not found")

pn = Path(__file__).parent / "src/panel_nspanel.rs"
pt = pn.read_text()
pt = pt.replace(
    """    let panel = window.to_panel::<AssistantPanel>()?;
    apply_panel_presence(app, &panel);
    panel.show();
    info!("panel-nspanel: swizzled WebviewWindow -> NSPanel");""",
    """    let panel = window.to_panel::<AssistantPanel>()?;
    let _ = panel;
    info!("panel-nspanel: swizzled WebviewWindow -> NSPanel");""",
)
pn.write_text(pt)
print("convert minimal")
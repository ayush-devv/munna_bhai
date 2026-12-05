from pathlib import Path

p = Path(__file__).parent / "src/panel_lock.rs"
t = p.read_text()

t = t.replace(
    """    if let Ok(panel) = app.get_webview_panel(crate::PANEL) {
        crate::panel_nspanel::apply_panel_presence(app, &panel);
        return;
    }""",
    """    if app.get_webview_panel(crate::PANEL).is_ok() {
        // NSPanel configured in setup; touching NSWindow masks here aborts the process.
        return;
    }""",
)

p.write_text(t)
print("minimal apply_lock_presence")
from pathlib import Path
p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()
old = """        if hud.is_visible() && hud.as_panel().isOnActiveSpace() {
            return PANEL_HUD;
        }"""
new = """        if hud.is_visible() {
            return PANEL_HUD;
        }"""
if old in t:
    p.write_text(t.replace(old, new))
    print("panel_ui_label ok")
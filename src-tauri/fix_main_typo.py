from pathlib import Path
p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()
t = t.replace(
    "if !need_side_overlay() && main.as_panel().isOnActiveSpace() {",
    "if !need_side_overlay() && panel.as_panel().isOnActiveSpace() {",
)
p.write_text(t)
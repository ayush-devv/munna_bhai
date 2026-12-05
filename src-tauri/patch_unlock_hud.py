from pathlib import Path

p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()
needle = "    let locked = panel_lock::is_locked(app);\n    if !panel.is_visible() {"
ins = "    let locked = panel_lock::is_locked(app);\n    if !locked {\n        destroy_fullscreen_hud(app);\n    }\n    if !panel.is_visible() {"
if "destroy_fullscreen_hud(app);" not in t.split("reassert_with_mode")[1][:600]:
    if needle in t:
        t = t.replace(needle, ins)
        p.write_text(t)
        print("ok")
    else:
        print("needle missing")
else:
    print("already")
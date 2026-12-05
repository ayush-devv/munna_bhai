from pathlib import Path
p = Path(__file__).parent / "src/panel_presence.rs"
t = p.read_text()
t = t.replace(
    "                let ms = if crate::panel_lock::is_locked(&handle) {\n                    200",
    "                let ms = if crate::panel_lock::is_locked(&handle) {\n                    350",
)
p.write_text(t)
print("ok")
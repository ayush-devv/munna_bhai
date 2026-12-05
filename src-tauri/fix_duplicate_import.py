from pathlib import Path
p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()
t = t.replace(
    "use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};\nuse std::sync::atomic::{AtomicI32, Ordering};",
    "use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};",
)
p.write_text(t)
print("fixed")
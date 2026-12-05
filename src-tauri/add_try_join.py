from pathlib import Path
p = Path(__file__).parent / "src/panel_nspanel.rs"
t = p.read_text()
if "fn try_join_on_tick" in t:
    print("exists")
    exit(0)
header = """use std::sync::Mutex;
use std::time::{Duration, Instant};

static LAST_JOIN: Mutex<Option<Instant>> = Mutex::new(None);

fn try_join_on_tick(panel: &tauri_nspanel::PanelHandle<tauri::Wry>) {
    let mut last = LAST_JOIN.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last
        .map(|t| now.duration_since(t) < Duration::from_secs(2))
        .unwrap_or(false)
    {
        return;
    }
    *last = Some(now);
    join_fullscreen_space(panel);
}

"""
t = t.replace(
    "use std::sync::atomic::{AtomicBool, Ordering};\n\nstatic PANEL_STYLE_APPLIED",
    "use std::sync::atomic::{AtomicBool, Ordering};\nuse std::sync::Mutex;\nuse std::time::{Duration, Instant};\n\nstatic PANEL_STYLE_APPLIED",
)
if "static LAST_JOIN" not in t:
    t = t.replace("fn release_keyboard_if_key", header + "fn release_keyboard_if_key")
p.write_text(t)
print("added try_join")
#!/usr/bin/env python3
"""Register hotkeys before panel bootstrap; log result clearly."""
from pathlib import Path

lib = Path(__file__).parent / "src/lib.rs"
t = lib.read_text()

old = """            build_tray(&handle)?;
            #[cfg(target_os = "macos")]
            {
                panel_nspanel::bootstrap_from_scratch(&handle);
            }"""

new = """            build_tray(&handle)?;
            match trigger::hotkeys::register(&handle) {
                Ok(()) => tracing::info!("hotkeys: registration finished OK"),
                Err(e) => tracing::warn!(%e, "hotkeys: registration failed"),
            }
            #[cfg(target_os = "macos")]
            {
                panel_nspanel::bootstrap_from_scratch(&handle);
            }"""

if "hotkeys: registration finished OK" not in t:
    t = t.replace(old, new)
    t = t.replace(
        """            if let Err(e) = trigger::hotkeys::register(&handle) {
                warn!(%e, "hotkeys");
            }
            Ok(())""",
        "            Ok(())",
    )
    lib.write_text(t)

hk = Path(__file__).parent / "src/trigger/hotkeys.rs"
ht = hk.read_text()
if "hotkeys: registering" not in ht:
    ht = ht.replace(
        "pub fn register(app: &AppHandle) -> Result<(), String> {",
        'pub fn register(app: &AppHandle) -> Result<(), String> {\n    info!("hotkeys: registering (⌥P + capture keys)");',
    )
    hk.write_text(ht)

print("ok")
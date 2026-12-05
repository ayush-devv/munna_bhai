#!/usr/bin/env python3
from pathlib import Path

p = Path(__file__).parent / "dev.sh"
t = p.read_text()
# Shebang must be first
if t.startswith("export SCREEN_ASSISTANT_FORCE_HOTKEYS"):
    t = t.replace(
        "export SCREEN_ASSISTANT_FORCE_HOTKEYS=1\n#!/usr/bin/env bash",
        "#!/usr/bin/env bash",
        1,
    )
    if "SCREEN_ASSISTANT_FORCE_HOTKEYS" not in t:
        t = t.replace(
            "set -euo pipefail\n",
            "set -euo pipefail\n\nexport SCREEN_ASSISTANT_FORCE_HOTKEYS=1\n",
            1,
        )

t = t.replace(
    '  exec cargo "${TAURI_CMD[@]}" "${CARGO_EXTRA[@]}"\nfi\nexec npx --yes @tauri-apps/cli@2 "${TAURI_CMD[@]}" "${CARGO_EXTRA[@]}"',
    """  if ((${#CARGO_EXTRA[@]} > 0)); then
    exec cargo "${TAURI_CMD[@]}" "${CARGO_EXTRA[@]}"
  else
    exec cargo "${TAURI_CMD[@]}"
  fi
fi
if ((${#CARGO_EXTRA[@]} > 0)); then
  exec npx --yes @tauri-apps/cli@2 "${TAURI_CMD[@]}" "${CARGO_EXTRA[@]}"
else
  exec npx --yes @tauri-apps/cli@2 "${TAURI_CMD[@]}"
fi""",
)

p.write_text(t)
print("dev.sh fixed")
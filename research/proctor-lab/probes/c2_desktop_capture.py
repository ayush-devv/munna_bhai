"""C2: Full-display capture (mss) — lab proxy for DXGI/desktop duplication."""

from __future__ import annotations

import os

from .c2_screenshot import run as c2_strip_heuristic


def run() -> dict:
    base = c2_strip_heuristic()
    mitigated = os.environ.get("SCREEN_ASSISTANT_C2_MITIGATION") == "affinity"
    base["id"] = "C2_desktop_capture"
    base["pass"] = base.get("pass", False) and mitigated
    if not mitigated:
        base["detail"] = f"{base.get('detail')}; missing C2 mitigation env (run proctor-lab build)"
    return base

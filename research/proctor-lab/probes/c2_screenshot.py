"""C2: Full display grab — heuristic that a large always-on-top blocker is visible."""

from __future__ import annotations

import platform

try:
    import mss
    from PIL import Image
except ImportError:
    mss = None


def run() -> dict:
    if mss is None:
        return {"id": "C2_display_screenshot", "pass": False, "detail": "mss not installed"}
    with mss.mss() as sct:
        shot = sct.grab(sct.monitors[1])
        img = Image.frombytes("RGB", shot.size, shot.bgra, "raw", "BGRX")  # mss BGRA
        w, h = img.size
        # Sample top-right strip (panel often docks there)
        strip = img.crop((max(0, w - 480), 0, w, min(640, h)))
        pixels = list(strip.getdata())
        if not pixels:
            return {"id": "C2_display_screenshot", "pass": True, "detail": "empty strip"}
        # High average luminance + variance can indicate a solid UI chrome; threshold is loose.
        avg = sum(sum(p) for p in pixels) / (len(pixels) * 3)
        var = sum((sum(p) / 3 - avg) ** 2 for p in pixels) / len(pixels)
        # ponytail: lab heuristic only — tune on golden captures.
        suspicious = avg > 40 and var > 200 and platform.system() == "Darwin"
        return {
            "id": "C2_display_screenshot",
            "pass": not suspicious,
            "detail": f"avg={avg:.1f} var={var:.1f} suspicious={suspicious}",
        }
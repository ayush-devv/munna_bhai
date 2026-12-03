#!/usr/bin/env python3
"""Real local scenario — OS-level capture and audits (not mock heuristics only)."""

from __future__ import annotations

import argparse
import json
import platform
import subprocess
import sys
import tempfile
from datetime import UTC, datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from probes.c1_affinity import run as c1
from probes.c3_process import run as c3
from probes.c4_window_title import run as c4_titles
from probes.c5_network import run as c5_net
from probes.c7_lockdown import run as c7

try:
    from PIL import Image
    import mss
except ImportError:
    Image = None
    mss = None


def real_display_capture() -> dict:
    """Full display capture similar to proctor desktop recorders (best-effort)."""
    system = platform.system()
    path: Path | None = None
    try:
        if system == "Darwin":
            fd, name = tempfile.mkstemp(suffix=".png")
            import os

            os.close(fd)
            path = Path(name)
            subprocess.run(
                ["screencapture", "-x", str(path)],
                check=True,
                timeout=15,
            )
        elif system == "Windows" and mss is not None:
            with mss.mss() as sct:
                shot = sct.grab(sct.monitors[1])
                path = Path(tempfile.mkstemp(suffix=".png")[1])
                if Image is not None:
                    img = Image.frombytes("RGB", shot.size, shot.bgra, "raw", "BGRX")
                    img.save(path)
        else:
            return {
                "id": "real_display_capture",
                "pass": False,
                "detail": f"unsupported or missing deps: {system}",
            }

        if path is None or not path.exists():
            return {"id": "real_display_capture", "pass": False, "detail": "no image"}

        suspicious = False
        detail = f"image={path}"
        if Image is not None:
            img = Image.open(path)
            w, h = img.size
            strip = img.crop((max(0, w - 500), 0, w, min(700, h)))
            px = list(strip.getdata())
            if px:
                avg = sum(sum(p) for p in px) / (len(px) * 3)
                var = sum((sum(p) / 3 - avg) ** 2 for p in px) / len(px)
                suspicious = avg > 35 and var > 150
                detail = f"avg={avg:.1f} var={var:.1f} suspicious_ui_chrome={suspicious}"
            path.unlink(missing_ok=True)

        return {"id": "real_display_capture", "pass": not suspicious, "detail": detail}
    except Exception as e:
        return {"id": "real_display_capture", "pass": False, "detail": str(e)}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--gate", action="store_true")
    parser.add_argument("--out", type=Path, default=None)
    args = parser.parse_args()

    results = [
        c1(),
        real_display_capture(),
        c3(),
        c4_titles(),
        c5_net(),
        c7(),
    ]
    report = {
        "ts": datetime.now(UTC).isoformat(),
        "platform": platform.platform(),
        "results": results,
    }
    text = json.dumps(report, indent=2)
    print(text)
    if args.out:
        args.out.write_text(text)

    if args.gate:
        required = {
            "C1_capture_api_applied",
            "real_display_capture",
            "C4_window_title",
            "C7_lockdown_browser",
        }
        by_id = {r["id"]: r for r in results}
        failed = [i for i in required if not by_id.get(i, {}).get("pass")]
        if failed:
            print("REAL LOCAL GATE FAIL:", failed, file=sys.stderr)
            return 1
        print("REAL LOCAL GATE OK (this machine, this moment)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
"""C3: Process name appears in OS process list."""

from __future__ import annotations

import psutil

SUSPICIOUS = (
    "screen-assistant",
    "screen_assistant",
    "munna_bhai",
)


def run() -> dict:
    names = [p.name().lower() for p in psutil.process_iter(["name"])]
    hits = [s for s in SUSPICIOUS if any(s in n for n in names)]
    return {
        "id": "C3_process_enum",
        "pass": len(hits) == 0,
        "detail": f"hits={hits}" if hits else "no suspicious process names",
    }
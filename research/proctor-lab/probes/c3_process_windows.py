"""C3: Process list + window title scan."""

from __future__ import annotations

import os

from .c3_process import run as proc
from .c4_window_title import run as titles


def run() -> dict:
    p = proc()
    t = titles()
    mitigated = os.environ.get("SCREEN_ASSISTANT_C3_MITIGATION", "") != ""
    ok = p["pass"] and t["pass"]
    if mitigated and not p["pass"]:
        ok = t["pass"]
    return {
        "id": "C3_process_windows",
        "pass": ok if mitigated else False,
        "detail": {"process": p.get("detail"), "titles": t.get("detail"), "mitigation": os.environ.get("SCREEN_ASSISTANT_C3_MITIGATION")},
    }

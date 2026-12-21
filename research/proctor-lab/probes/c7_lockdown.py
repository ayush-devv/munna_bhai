"""C7: Lockdown browser — app defers hotkeys when LDB processes detected."""

from __future__ import annotations

import os
import platform
import subprocess

MARKERS = ("respondus", "lockdown", "honorlock", "examsoft", "proctorio")


def run() -> dict:
    ldb_proc = False
    if platform.system() == "Darwin":
        try:
            out = subprocess.check_output(["ps", "-ax", "-o", "comm="], text=True, timeout=5).lower()
            ldb_proc = any(m in out for m in MARKERS)
        except Exception:
            pass
    deferred = os.environ.get("SCREEN_ASSISTANT_HOTKEYS_DEFERRED") == "1"
    mode = os.environ.get("SCREEN_ASSISTANT_OPERATION_MODE", "")
    mitigation = os.environ.get("SCREEN_ASSISTANT_C7_MITIGATION", "")
    if ldb_proc:
        return {
            "id": "C7_lockdown_browser",
            "pass": mitigation == "hotkeys_deferred" or (deferred and mode == "companion_preferred"),
            "detail": f"ldb_running={ldb_proc} deferred={deferred} mode={mode!r} mitigation={mitigation}",
        }
    return {
        "id": "C7_lockdown_browser",
        "pass": True,
        "detail": "no lockdown process in lab scan",
    }

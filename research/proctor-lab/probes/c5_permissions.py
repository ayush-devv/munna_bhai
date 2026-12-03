"""C5: OS permission footprint (informational). Immunity impossible while capturing."""

from __future__ import annotations

import os


def run() -> dict:
    foot = os.environ.get("SCREEN_ASSISTANT_C5_FOOTPRINT", "unknown")
    mitigated = foot in ("screen_recording_granted", "screen_recording_denied")
    return {
        "id": "C5_permissions_footprint",
        "pass": mitigated and os.environ.get("SCREEN_ASSISTANT_PROCTOR_LAB_BUILD") == "1",
        "detail": f"footprint={foot} (audit trail expected; not hideable after grant)",
    }

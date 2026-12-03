"""C6: Behavioral / webcam — not automatable in software."""

from __future__ import annotations

import os


def run() -> dict:
    manual = os.environ.get("SCREEN_ASSISTANT_C6_MANUAL_OK") == "1"
    return {
        "id": "C6_behavioral",
        "pass": manual,
        "detail": "Set SCREEN_ASSISTANT_C6_MANUAL_OK=1 only after human proctor checklist (lab)",
    }

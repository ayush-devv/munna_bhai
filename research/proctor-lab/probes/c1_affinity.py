"""C1: App advertises capture exclusion (env set by proctor-lab feature at startup)."""

from __future__ import annotations

import os


def run() -> dict:
    applied = os.environ.get("SCREEN_ASSISTANT_EXCLUDE_APPLIED", "").lower() in (
        "1",
        "true",
        "yes",
    )
    return {
        "id": "C1_capture_api_applied",
        "pass": applied,
        "detail": "Set SCREEN_ASSISTANT_EXCLUDE_APPLIED=1 when proctor-lab build runs",
    }
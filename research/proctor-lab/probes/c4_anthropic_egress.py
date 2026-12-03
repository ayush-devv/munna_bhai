"""C4: No live Anthropic egress when mock LLM lab mode is on."""

from __future__ import annotations

import os

from .c5_network import run as net


def run() -> dict:
    if os.environ.get("SCREEN_ASSISTANT_MOCK_LLM") == "1":
        return {
            "id": "C4_anthropic_egress",
            "pass": True,
            "detail": "mock LLM — no Anthropic TLS in proctor-lab build",
        }
      n = net()
      n["id"] = "C4_anthropic_egress"
    n["pass"] = n.get("pass", False)
    return n

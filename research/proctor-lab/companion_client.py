#!/usr/bin/env python3
"""Minimal companion client (poll status + follow-up). Authorized lab / personal use."""
import json
import os
import sys
import urllib.request

BASE = os.environ.get("SCREEN_ASSISTANT_COMPANION_URL", "http://127.0.0.1:18765")
TOKEN = os.environ["SCREEN_ASSISTANT_COMPANION_TOKEN"]


def req(method: str, path: str, body: dict | None = None) -> dict:
    data = None
    headers = {"Authorization": f"Bearer {TOKEN}"}
    if body is not None:
        data = json.dumps(body).encode()
        headers["Content-Type"] = "application/json"
    r = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers, method=method)
    with urllib.request.urlopen(r, timeout=30) as resp:
        return json.load(resp)


def main() -> None:
    cmd = sys.argv[1] if len(sys.argv) > 1 else "status"
    if cmd == "status":
        print(json.dumps(req("GET", "/v1/status"), indent=2))
    elif cmd == "capture":
        print(req("POST", "/v1/capture", {"verify": False}))
    elif cmd == "ask" and len(sys.argv) > 2:
        print(req("POST", "/v1/followup", {"text": " ".join(sys.argv[2:])}))
    else:
        print("usage: companion_client.py [status|capture|ask <text>]", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from probes import PROBE_RUNNERS

BASELINE = Path(__file__).with_name("baseline.json")


def main() -> int:
    parser = argparse.ArgumentParser(description="Synthetic proctor probes")
    parser.add_argument("--gate", action="store_true")
    args = parser.parse_args()

    results = []
    for pid, runner in PROBE_RUNNERS.items():
        try:
            results.append(runner())
        except Exception as e:
            results.append({"id": pid, "pass": False, "detail": f"exception: {e}"})

    report = {"results": results, "all_pass": all(r["pass"] for r in results)}
    print(json.dumps(report, indent=2))

    if args.gate:
        base = json.loads(BASELINE.read_text())
        required = set(base.get("required_pass", []))
        failed = [r for r in results if r["id"] in required and not r["pass"]]
        if failed:
            print("GATE FAIL:", [f["id"] for f in failed], file=sys.stderr)
            return 1
        print("GATE OK (lab channels only)", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
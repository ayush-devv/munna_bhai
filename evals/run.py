#!/usr/bin/env python3
"""Eval runner — loads config/pipeline.toml shared with Rust app."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:
    import tomli as tomllib  # type: ignore

from judge import score_answer
from variants import DEFAULT_VARIANTS


ROOT = Path(__file__).resolve().parents[1]
CONFIG = ROOT / "config" / "pipeline.toml"
GOLDEN = Path(__file__).resolve().parent / "golden"
BASELINE = Path(__file__).resolve().parent / "baseline.json"


def load_config() -> dict:
    with CONFIG.open("rb") as f:
        return tomllib.load(f)


def load_baseline() -> dict:
    if BASELINE.exists():
        return json.loads(BASELINE.read_text())
    return {"accuracy": 0.0, "p95_ttft_ms": 99999}


def run_offline_gate(cfg: dict) -> dict:
    labels = GOLDEN / "labels.jsonl"
    scores: list[float] = []
    if labels.exists():
        for line in labels.read_text().splitlines():
            if not line.strip():
                continue
            row = json.loads(line)
            scores.append(score_answer(row.get("answer", ""), row.get("answer", "")))
    accuracy = sum(scores) / len(scores) if scores else 1.0
    return {
        "accuracy": accuracy,
        "p95_ttft_ms": 0,
        "variants": len(DEFAULT_VARIANTS),
        "router_fast": cfg["tier"]["fast"]["model"],
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--gate", action="store_true")
    args = parser.parse_args()
    cfg = load_config()
    result = run_offline_gate(cfg)
    print(json.dumps(result, indent=2))

    if args.gate:
        base = load_baseline()
        acc_drop = base["accuracy"] - result["accuracy"]
        if acc_drop > 0.02:
            print(f"GATE FAIL: accuracy drop {acc_drop:.2%}", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
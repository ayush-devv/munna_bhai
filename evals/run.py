#!/usr/bin/env python3
"""Eval runner + regression gate for screen-assistant.

Routing and request bodies come from the Rust `sa-eval` binary (single implementation);
this script only sends those bodies to the Anthropic API, scores the answers and gates.

    uv run python run.py                     # run golden set, print summary
    uv run python run.py --variants          # + scale/crop/invert variants
    uv run python run.py --gate              # exit 1 on regression vs baseline.json
    uv run python run.py --update-baseline   # record a new baseline (review results first)

Env:
    ANTHROPIC_API_KEY   required (exit 2 if missing)
    SA_EVAL_CMD         overrides the sa-eval command prefix (shell-split); the runner
                        appends `--golden <abs dir> --config <abs pipeline.toml>`.
"""

from __future__ import annotations

import argparse
import collections
import datetime as dt
import hashlib
import json
import math
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))  # sibling modules also under `python -I`
import variants as variants_mod  # noqa: E402
from judge import JudgeFn, make_llm_judge, score_item  # noqa: E402

EVALS = Path(__file__).resolve().parent
ROOT = EVALS.parent
DEFAULT_CONFIG = ROOT / "config" / "pipeline.toml"
DEFAULT_GOLDEN = EVALS / "golden"
DEFAULT_BASELINE = EVALS / "baseline.json"
DEFAULT_OUT = EVALS / "out"
DEFAULT_SA_EVAL = ["cargo", "run", "--quiet", "--manifest-path", str(ROOT / "src-tauri" / "Cargo.toml"), "--bin", "sa-eval", "--"]

MAX_ACCURACY_DROP = 0.02
MAX_P95_TTFT_REGRESSION = 0.15
MIN_TIER_ACCURACY = 0.90
TIERS = ("Fast", "Balanced", "Deep")
BASELINE_NUMBERS = ("accuracy", "p95_ttft_ms", "p50_ttft_ms", "tier_accuracy", "n")
CONFIG_CHANGED = "pipeline.toml changed — re-run with --update-baseline after reviewing results"

# Top-level Messages API params the SDK takes as kwargs; anything else in a body goes via extra_body.
SDK_PARAMS = {"model", "max_tokens", "system", "messages", "metadata", "stop_sequences", "temperature", "top_p", "top_k",
              "thinking", "tools", "tool_choice", "service_tier"}

ApiFn = Callable[[dict], dict]


class EvalError(RuntimeError):
    pass


# ---------------------------------------------------------------- inputs


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def load_labels(path: Path) -> dict[str, dict]:
    if not path.exists():
        return {}
    labels: dict[str, dict] = {}
    for n, line in enumerate(path.read_text().splitlines(), 1):
        if not line.strip():
            continue
        row = json.loads(line)
        missing = [k for k in ("id", "expected", "expected_tier") if not row.get(k)]
        if missing:
            raise EvalError(f"{path}:{n}: label missing {missing}")
        if row["expected_tier"] not in TIERS:
            raise EvalError(f"{path}:{n}: expected_tier must be one of {TIERS}")
        labels[row["id"]] = row
    return labels


def load_baseline(path: Path) -> dict | None:
    try:
        return json.loads(path.read_text())
    except (OSError, json.JSONDecodeError):
        return None


def baseline_problems(baseline: dict | None) -> list[str]:
    if baseline is None:
        return ["baseline.json missing or unreadable — run with --update-baseline"]
    bad = [k for k in BASELINE_NUMBERS if not isinstance(baseline.get(k), (int, float)) or isinstance(baseline.get(k), bool)]
    if bad or not isinstance(baseline.get("config_sha"), str):
        return [f"baseline.json has no real numbers ({', '.join(bad + ([] if isinstance(baseline.get('config_sha'), str) else ['config_sha']))}) — run with --update-baseline"]
    return []


def precheck(labels: dict, images: list[Path], baseline: dict | None, config_sha: str, *, gate: bool) -> list[str]:
    """Checks that need no API calls. Any failure here means the gate cannot pass."""
    fails: list[str] = []
    if not labels:
        fails.append("labels.jsonl is empty or missing")
    if not images:
        fails.append("no golden *.png images")
    ids = {p.stem for p in images}
    if no_label := sorted(ids - set(labels)):
        fails.append(f"images without labels: {no_label}")
    if no_image := sorted(set(labels) - ids):
        fails.append(f"labels without images: {no_image}")
    if gate:
        probs = baseline_problems(baseline)
        fails += probs
        if not probs and baseline["config_sha"] != config_sha:
            fails.append(CONFIG_CHANGED)
    return fails


# ---------------------------------------------------------------- sa-eval


def sa_eval_cmd() -> list[str]:
    override = os.environ.get("SA_EVAL_CMD")
    return shlex.split(override) if override else list(DEFAULT_SA_EVAL)


def run_sa_eval(golden_dir: Path, config_path: Path) -> list[dict]:
    cmd = sa_eval_cmd() + ["--golden", str(golden_dir.resolve()), "--config", str(config_path.resolve())]
    try:
        proc = subprocess.run(cmd, cwd=EVALS, stdout=subprocess.PIPE, stderr=None, text=True)
    except FileNotFoundError as e:
        raise EvalError(f"cannot run sa-eval ({cmd[0]}): {e}") from e
    if proc.returncode != 0:
        raise EvalError(f"sa-eval exited {proc.returncode}: {shlex.join(cmd)}")
    rows = []
    for n, line in enumerate(proc.stdout.splitlines(), 1):
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except json.JSONDecodeError as e:
            raise EvalError(f"sa-eval stdout line {n} is not JSON: {line[:120]!r}") from e
        missing = [k for k in ("id", "tier", "reason", "model", "body") if k not in row]
        if missing:
            raise EvalError(f"sa-eval row {n} missing {missing}")
        rows.append(row)
    return rows


# ---------------------------------------------------------------- API


def body_to_kwargs(body: dict) -> dict:
    params = {k: v for k, v in body.items() if k != "stream"}
    extra = {k: params.pop(k) for k in list(params) if k not in SDK_PARAMS}
    if extra:
        params["extra_body"] = extra
    return params


def make_api_fn(client: Any, stream_retries: int = 2, backoff_s: float = 2.0) -> ApiFn:
    """Stream one body. The SDK retries 408/429/5xx before the stream opens; an error event *inside*
    the stream (e.g. overloaded) is retried here only if no text has arrived yet — same rule as the app."""
    import anthropic

    def call(body: dict) -> dict:
        kwargs = body_to_kwargs(body)
        for attempt in range(stream_retries + 1):
            t0 = time.perf_counter()
            ttft = None
            parts: list[str] = []
            try:
                with client.messages.stream(**kwargs) as stream:
                    for text in stream.text_stream:
                        if ttft is None and text:
                            ttft = (time.perf_counter() - t0) * 1000
                        parts.append(text)
                    final = stream.get_final_message()
            except anthropic.APIError as e:
                status = getattr(e, "status_code", None)
                client_err = status is not None and 400 <= status < 500 and status not in (408, 409, 429)
                if not parts and attempt < stream_retries and not client_err:
                    time.sleep(backoff_s * 2**attempt)
                    continue
                return {"error": f"{type(e).__name__}: {e}", "text": "".join(parts), "attempts": attempt + 1}
            return {
                "text": "".join(parts),
                "ttft_ms": ttft,
                "total_ms": (time.perf_counter() - t0) * 1000,
                "usage": final.usage.model_dump(exclude_none=True),
                "stop_reason": final.stop_reason,
                "attempts": attempt + 1,
            }
        raise AssertionError("unreachable")

    return call


# ---------------------------------------------------------------- metrics


def percentile(values: list[float], p: float) -> float | None:
    """Nearest-rank percentile."""
    if not values:
        return None
    s = sorted(values)
    return s[max(0, math.ceil(p / 100 * len(s)) - 1)]


def summarize(results: list[dict], with_variants: bool) -> dict:
    base = [r for r in results if not r["variant"]]
    var = [r for r in results if r["variant"]]
    ttfts = [r["ttft_ms"] for r in results if r.get("ttft_ms") is not None]
    totals = [r["total_ms"] for r in results if r.get("total_ms") is not None]
    tokens: dict[str, int] = {}
    for r in results:
        for k, v in (r.get("usage") or {}).items():
            if isinstance(v, int):
                tokens[k] = tokens.get(k, 0) + v

    def tier_acc(rows: list[dict]) -> float | None:
        return sum(r["tier"] == r["expected_tier"] for r in rows) / len(rows) if rows else None

    return {
        "n": len(results),
        "n_base": len(base),
        "variants": with_variants,
        "accuracy": sum(r["score"] for r in results) / len(results) if results else 0.0,
        "accuracy_base": sum(r["score"] for r in base) / len(base) if base else 0.0,
        "tier_accuracy": tier_acc(base) or 0.0,
        "tier_accuracy_variants": tier_acc(var),
        "p50_ttft_ms": percentile(ttfts, 50),
        "p95_ttft_ms": percentile(ttfts, 95),
        "p50_total_ms": percentile(totals, 50),
        "p95_total_ms": percentile(totals, 95),
        "errors": sum(1 for r in results if r.get("error")),
        "tokens": tokens,
        "tiers": {t: sum(r["tier"] == t for r in base) for t in TIERS},
        "stop_reasons": dict(sorted(collections.Counter(str(r.get("stop_reason")) for r in results).items())),
    }


def evaluate_gate(summary: dict, baseline: dict | None, config_sha: str) -> list[str]:
    fails = baseline_problems(baseline)
    if fails:
        return fails
    assert baseline is not None
    if baseline["config_sha"] != config_sha:
        fails.append(CONFIG_CHANGED)
    if summary["n"] == 0:
        fails.append("no results")
    if summary["n"] != baseline["n"] or bool(summary.get("variants")) != bool(baseline.get("variants", False)):
        fails.append(f"sample differs from baseline (n={summary['n']} variants={summary.get('variants')} vs "
                     f"n={baseline['n']} variants={baseline.get('variants', False)}) — run without --limit / with the same --variants")
    if summary["errors"]:
        fails.append(f"{summary['errors']} API request(s) failed — results incomplete")
    drop = baseline["accuracy"] - summary["accuracy"]
    if drop > MAX_ACCURACY_DROP:
        fails.append(f"accuracy dropped {drop:.3f} ({baseline['accuracy']:.3f} → {summary['accuracy']:.3f}; max {MAX_ACCURACY_DROP})")
    p95 = summary.get("p95_ttft_ms")
    if p95 is None:
        fails.append("no TTFT measurements")
    elif baseline["p95_ttft_ms"] > 0 and p95 > baseline["p95_ttft_ms"] * (1 + MAX_P95_TTFT_REGRESSION):
        fails.append(f"p95 TTFT regressed {p95 / baseline['p95_ttft_ms'] - 1:+.0%} ({baseline['p95_ttft_ms']:.0f} → {p95:.0f} ms; max +{MAX_P95_TTFT_REGRESSION:.0%})")
    if summary["tier_accuracy"] < MIN_TIER_ACCURACY:
        fails.append(f"tier routing accuracy {summary['tier_accuracy']:.3f} < {MIN_TIER_ACCURACY}")
    return fails


def make_baseline(summary: dict, config_sha: str, cfg: dict) -> dict:
    return {
        "accuracy": round(summary["accuracy"], 4),
        "p95_ttft_ms": round(summary["p95_ttft_ms"], 1),
        "p50_ttft_ms": round(summary["p50_ttft_ms"], 1),
        "tier_accuracy": round(summary["tier_accuracy"], 4),
        "n": summary["n"],
        "variants": summary["variants"],
        "config_sha": config_sha,
        "models": {t: cfg["tier"][t]["model"] for t in ("fast", "balanced", "deep")},
        "date": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"),
    }


def fmt(v: Any, spec: str = ".3f") -> str:
    return "—" if v is None else format(v, spec)


def print_summary(summary: dict, results: list[dict], baseline: dict | None) -> None:
    b = baseline if not baseline_problems(baseline) else {}
    print("\nid                                          tier      exp       reason   ocr_w  score  ttft_ms  stop        verdict / problems")
    for r in sorted(results, key=lambda r: r["id"]):
        note = r.get("error") or r.get("verdict") or "; ".join(r.get("deterministic_problems") or [])
        mark = " " if r["tier"] == r["expected_tier"] else "!"
        print(f"{r['id'][:43]:<43} {r['tier']:<9}{mark}{r['expected_tier']:<9} {str(r.get('reason')):<8} {fmt(r.get('ocr_words'), 'd'):>5}"
              f"  {r['score']:>5.2f}  {fmt(r.get('ttft_ms'), '7.0f'):>7}  {str(r.get('stop_reason'))[:10]:<10}  {str(note)[:50]}")
    print("\nmetric            current    baseline")
    for key, spec in (("accuracy", ".3f"), ("tier_accuracy", ".3f"), ("p50_ttft_ms", ".0f"), ("p95_ttft_ms", ".0f")):
        print(f"{key:<17} {fmt(summary.get(key), spec):>9}  {fmt(b.get(key), spec):>9}")
    print(f"{'p95_total_ms':<17} {fmt(summary.get('p95_total_ms'), '.0f'):>9}")
    if summary.get("tier_accuracy_variants") is not None:
        print(f"{'tier_acc_variants':<17} {fmt(summary['tier_accuracy_variants']):>9}  (informational)")
    print(f"n={summary['n']} (base {summary['n_base']})  errors={summary['errors']}  tiers={summary['tiers']}  stop_reasons={summary['stop_reasons']}")
    print("tokens: " + ", ".join(f"{k}={v}" for k, v in sorted(summary["tokens"].items())))


# ---------------------------------------------------------------- main


def evaluate_rows(rows: list[dict], labels: dict, api_fn: ApiFn, judge_fn: JudgeFn, concurrency: int) -> list[dict]:
    def one(row: dict) -> dict:
        label = labels[variants_mod.base_id(row["id"])]
        res = api_fn(row["body"])
        out = {
            "id": row["id"], "variant": variants_mod.is_variant(row["id"]),
            "tier": row["tier"], "expected_tier": label["expected_tier"], "reason": row["reason"], "model": row["model"],
            "expected": label["expected"], "answer": res.get("text", ""),
            "ttft_ms": res.get("ttft_ms"), "total_ms": res.get("total_ms"), "usage": res.get("usage"),
            "stop_reason": res.get("stop_reason"), "error": res.get("error"), "attempts": res.get("attempts"),
            # optional sa-eval diagnostics (useful when a tier is misrouted: OCR timeout → 0 words → Fast)
            **{k: row[k] for k in ("ocr_words", "encode_ms", "ocr_ms") if k in row},
        }
        if out["error"]:
            out.update(score=0.0, deterministic_ok=None, deterministic_problems=[], verdict=None, judge_reason=None)
        else:
            out.update(score_item(out["answer"], label, judge_fn))
        return out

    with ThreadPoolExecutor(max_workers=max(1, concurrency)) as pool:
        return list(pool.map(one, rows))


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--gate", action="store_true", help="exit 1 on regression vs baseline")
    mode.add_argument("--update-baseline", action="store_true", help="write baseline.json from this run")
    p.add_argument("--limit", type=int, default=None, help="only the first N golden images (sorted)")
    p.add_argument("--concurrency", type=int, default=4)
    p.add_argument("--variants", action="store_true", help="also run scale/crop/invert variants")
    p.add_argument("--golden", type=Path, default=DEFAULT_GOLDEN)
    p.add_argument("--config", type=Path, default=DEFAULT_CONFIG)
    p.add_argument("--baseline", type=Path, default=DEFAULT_BASELINE)
    p.add_argument("--out", type=Path, default=DEFAULT_OUT)
    return p.parse_args(argv)


def main(argv: list[str] | None = None, *, api_fn: ApiFn | None = None, judge_fn: JudgeFn | None = None) -> int:
    args = parse_args(argv)
    if api_fn is None and not os.environ.get("ANTHROPIC_API_KEY"):
        print("error: ANTHROPIC_API_KEY is not set — the eval calls the real Anthropic API and cannot run (or gate) without it.",
              file=sys.stderr)
        return 2

    try:
        config_bytes = args.config.read_bytes()
        cfg = tomllib.loads(config_bytes.decode())
        labels = load_labels(args.golden / "labels.jsonl")
    except (OSError, tomllib.TOMLDecodeError, EvalError, json.JSONDecodeError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    config_sha = hashlib.sha256(config_bytes).hexdigest()
    images = sorted(args.golden.glob("*.png"))
    baseline = load_baseline(args.baseline)

    fails = precheck(labels, images, baseline, config_sha, gate=args.gate)
    if fails:
        print("GATE FAIL:" if args.gate else "error:", file=sys.stderr)
        for f in fails:
            print(f"  - {f}", file=sys.stderr)
        return 1

    if args.limit is not None:
        images = images[: args.limit]

    if api_fn is None or judge_fn is None:
        import anthropic

        client = anthropic.Anthropic(max_retries=4, timeout=120.0)
        api_fn = api_fn or make_api_fn(client)
        judge_fn = judge_fn or make_llm_judge(client, cfg["tier"]["balanced"]["model"])

    with tempfile.TemporaryDirectory(prefix="sa-eval-") as tmp:
        stage = Path(tmp)
        for img in images:
            shutil.copy2(img, stage / img.name)
        if args.variants:
            variants_mod.generate(images, stage)
        expected_ids = sorted(p.stem for p in stage.glob("*.png"))
        try:
            rows = run_sa_eval(stage, args.config)
        except EvalError as e:
            print(f"error: {e}", file=sys.stderr)
            return 1
    got_ids = sorted(r["id"] for r in rows)
    if got_ids != expected_ids:
        print(f"error: sa-eval ids don't match staged images (missing={sorted(set(expected_ids) - set(got_ids))}, "
              f"extra={sorted(set(got_ids) - set(expected_ids))})", file=sys.stderr)
        return 1

    results = evaluate_rows(rows, labels, api_fn, judge_fn, args.concurrency)
    summary = summarize(results, args.variants)

    args.out.mkdir(parents=True, exist_ok=True)
    out_file = args.out / f"{dt.datetime.now().strftime('%Y%m%dT%H%M%S')}.jsonl"
    with out_file.open("w") as fh:
        for r in results:
            fh.write(json.dumps(r, ensure_ascii=False) + "\n")
        fh.write(json.dumps({"summary": summary, "config_sha": config_sha}) + "\n")

    print_summary(summary, results, baseline)
    print(f"results: {out_file}")

    if args.update_baseline:
        if summary["errors"] or summary["p95_ttft_ms"] is None:
            print(f"error: refusing to write a baseline from a run with {summary['errors']} failed request(s)", file=sys.stderr)
            return 1
        if args.limit is not None:
            print("note: baseline recorded with --limit; the gate must use the same --limit", file=sys.stderr)
        args.baseline.write_text(json.dumps(make_baseline(summary, config_sha, cfg), indent=2) + "\n")
        print(f"baseline written: {args.baseline}")
        return 0

    if args.gate:
        fails = evaluate_gate(summary, baseline, config_sha)
        if fails:
            print("\nGATE FAIL:", file=sys.stderr)
            for f in fails:
                print(f"  - {f}", file=sys.stderr)
            return 1
        print("\nGATE PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

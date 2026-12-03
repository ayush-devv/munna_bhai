"""Scoring: deterministic substring checks, then an LLM judge.

Per-item score = 0 if the deterministic check fails, else the judge score
(correct=1, partial=0.5, wrong=0). The judge is injectable: any callable
`(label: dict, answer: str) -> {"verdict": ..., "reason": ...}`.
"""

from __future__ import annotations

import json
import re
from collections.abc import Callable
from typing import Any

VERDICT_SCORE = {"correct": 1.0, "partial": 0.5, "wrong": 0.0}

JudgeFn = Callable[[dict, str], dict]

RUBRIC = """You grade answers produced by a screen-assistant app. The app saw a screenshot and answered the question shown on it.
You do not see the screenshot; rely on the reference answer.

Question (summary): {question}
Reference answer: {expected}

Candidate answer:
<answer>
{answer}
</answer>

Rubric:
- "correct": the candidate's direct answer agrees with the reference (wording may differ; extra correct explanation is fine).
- "partial": the right idea but incomplete, hedged between options, or with a minor factual error.
- "wrong": disagrees with the reference, answers a different question, refuses, or guesses where the reference says the information is missing.

Reply with only a JSON object, no prose and no code fence: {{"verdict": "correct" | "partial" | "wrong", "reason": "<one sentence>"}}"""


def deterministic_check(answer: str, label: dict) -> tuple[bool, list[str]]:
    """Case-insensitive: all of must_contain, at least one of must_contain_any (if given), none of must_not_contain."""
    low = answer.lower()
    problems = [f"missing {s!r}" for s in label.get("must_contain", []) if s.lower() not in low]
    any_of = label.get("must_contain_any") or []
    if any_of and not any(s.lower() in low for s in any_of):
        problems.append(f"none of {any_of!r}")
    problems += [f"forbidden {s!r}" for s in label.get("must_not_contain", []) if s.lower() in low]
    return (not problems, problems)


def parse_verdict(text: str) -> dict:
    match = re.search(r"\{.*\}", text, re.DOTALL)
    try:
        obj = json.loads(match.group(0)) if match else None
    except json.JSONDecodeError:
        obj = None
    if not isinstance(obj, dict) or obj.get("verdict") not in VERDICT_SCORE:
        return {"verdict": "wrong", "reason": f"unparseable judge output: {text[:200]!r}"}
    return {"verdict": obj["verdict"], "reason": str(obj.get("reason", ""))}


def make_llm_judge(client: Any, model: str) -> JudgeFn:
    """LLM judge on the balanced-tier model.

    No `temperature`: current models (e.g. claude-sonnet-5-5) reject non-default sampling
    params with a 400. Determinism comes from the rubric + JSON-only output instead.
    """

    def judge(label: dict, answer: str) -> dict:
        prompt = RUBRIC.format(question=label.get("question_hint", ""), expected=label.get("expected", ""), answer=answer)
        try:
            msg = client.messages.create(
                model=model,
                max_tokens=2048,
                messages=[{"role": "user", "content": prompt}],
                extra_body={"output_config": {"effort": "low"}},
            )
        except Exception as e:  # noqa: BLE001 — a judge failure scores the item, never crashes the run
            return {"verdict": "wrong", "reason": f"judge error: {type(e).__name__}: {e}"}
        text = "".join(getattr(b, "text", "") for b in msg.content if getattr(b, "type", "") == "text")
        return parse_verdict(text)

    return judge


def score_item(answer: str, label: dict, judge_fn: JudgeFn) -> dict:
    ok, problems = deterministic_check(answer, label)
    if not ok:
        return {"score": 0.0, "deterministic_ok": False, "deterministic_problems": problems, "verdict": None, "judge_reason": None}
    v = judge_fn(label, answer)
    verdict = v.get("verdict") if v.get("verdict") in VERDICT_SCORE else "wrong"
    return {"score": VERDICT_SCORE[verdict], "deterministic_ok": True, "deterministic_problems": [], "verdict": verdict, "judge_reason": v.get("reason", "")}

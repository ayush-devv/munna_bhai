"""Rubric-based judge stub — plug Anthropic judge when API key present."""

from __future__ import annotations


def score_answer(expected: str, actual: str) -> float:
    if not expected or expected == "n/a":
        return 1.0 if actual.strip() else 0.0
    exp = expected.strip().lower()
    act = actual.strip().lower()
    if exp == act:
        return 1.0
    return 1.0 if exp in act or act in exp else 0.0
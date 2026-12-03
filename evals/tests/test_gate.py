"""Gate / scoring tests. No network: sa-eval is mocked via SA_EVAL_CMD, the API and judge are injected."""

from __future__ import annotations

import hashlib
import json
import shlex
import sys
from pathlib import Path

import pytest
from PIL import Image

import run
import variants
from judge import deterministic_check, parse_verdict, score_item

FAKE = Path(__file__).with_name("fake_sa_eval.py")
CONFIG = """[tier.fast]
model = "model-fast"
[tier.balanced]
model = "model-balanced"
[tier.deep]
model = "model-deep"
"""


def label(id_, expected="42", tier="Fast", **kw):
    return {"id": id_, "question_hint": "q", "expected": expected, "must_contain": kw.pop("must_contain", [expected]),
            "must_not_contain": kw.pop("must_not_contain", []), "expected_tier": tier, **kw}


class Env:
    def __init__(self, tmp: Path, monkeypatch: pytest.MonkeyPatch):
        self.tmp = tmp
        self.golden = tmp / "golden"
        self.golden.mkdir()
        self.config = tmp / "pipeline.toml"
        self.config.write_text(CONFIG)
        self.baseline = tmp / "baseline.json"
        self.out = tmp / "out"
        self.tiers_file = tmp / "tiers.json"
        self.answers: dict[str, str] = {}
        self.ttft: dict[str, float] = {}
        self.judge_calls: list[str] = []
        monkeypatch.setenv("SA_EVAL_CMD", f"{shlex.quote(sys.executable)} {shlex.quote(str(FAKE))}")
        monkeypatch.setenv("FAKE_SA_TIERS", str(self.tiers_file))
        monkeypatch.delenv("FAKE_SA_EXIT", raising=False)
        self.tiers_file.write_text("{}")

    @property
    def sha(self) -> str:
        return hashlib.sha256(self.config.read_bytes()).hexdigest()

    def add(self, lab: dict, answer: str, tier: str | None = None, ttft: float = 500.0, image: bool = True):
        if image:
            Image.new("RGB", (64, 40), (255, 255, 255)).save(self.golden / f"{lab['id']}.png")
        with (self.golden / "labels.jsonl").open("a") as fh:
            fh.write(json.dumps(lab) + "\n")
        self.answers[lab["id"]] = answer
        self.ttft[lab["id"]] = ttft
        tiers = json.loads(self.tiers_file.read_text())
        tiers[lab["id"]] = tier or lab["expected_tier"]
        self.tiers_file.write_text(json.dumps(tiers))

    def api(self, body: dict) -> dict:
        id_ = body["messages"][0]["content"]
        base = variants.base_id(id_)
        return {"text": self.answers[base], "ttft_ms": self.ttft[base], "total_ms": self.ttft[base] * 2,
                "usage": {"input_tokens": 10, "output_tokens": 5}, "stop_reason": "end_turn"}

    def judge(self, lab: dict, answer: str) -> dict:
        self.judge_calls.append(lab["id"])
        return {"verdict": "correct" if lab["expected"].lower() in answer.lower() else "wrong", "reason": "mock"}

    def run(self, *args: str) -> int:
        argv = ["--golden", str(self.golden), "--config", str(self.config), "--baseline", str(self.baseline),
                "--out", str(self.out), *args]
        return run.main(argv, api_fn=self.api, judge_fn=self.judge)

    def write_baseline(self, **over):
        b = {"accuracy": 1.0, "p95_ttft_ms": 500.0, "p50_ttft_ms": 500.0, "tier_accuracy": 1.0, "n": 4,
             "variants": False, "config_sha": self.sha, "models": {}, "date": "x"}
        b.update(over)
        self.baseline.write_text(json.dumps(b))


@pytest.fixture
def env(tmp_path, monkeypatch):
    return Env(tmp_path, monkeypatch)


def populate(env: Env, n: int = 4):
    for i in range(n):
        env.add(label(f"item{i}", expected=str(40 + i)), answer=f"The answer is {40 + i}.")


# ---------------------------------------------------------------- gate failures


def test_empty_labels_fails_gate(env, capsys):
    Image.new("RGB", (8, 8)).save(env.golden / "x.png")
    (env.golden / "labels.jsonl").write_text("")
    env.write_baseline()
    assert env.run("--gate") == 1
    assert "labels.jsonl is empty" in capsys.readouterr().err


def test_no_images_fails_gate(env, capsys):
    env.add(label("a"), "42", image=False)
    env.write_baseline()
    assert env.run("--gate") == 1
    assert "no golden" in capsys.readouterr().err


def test_placeholder_baseline_fails_gate(env, capsys):
    populate(env)
    env.baseline.write_text(json.dumps({"note": "No baseline yet"}))
    assert env.run("--gate") == 1
    assert "no real numbers" in capsys.readouterr().err


def test_missing_baseline_fails_gate(env, capsys):
    populate(env)
    assert env.run("--gate") == 1
    assert "baseline.json missing" in capsys.readouterr().err


def test_config_sha_mismatch_fails_gate(env, capsys):
    populate(env)
    env.write_baseline(config_sha="0" * 64)
    assert env.run("--gate") == 1
    assert "pipeline.toml changed — re-run with --update-baseline after reviewing results" in capsys.readouterr().err


def test_config_edit_invalidates_baseline(env, capsys):
    populate(env)
    assert env.run("--update-baseline") == 0
    env.config.write_text(CONFIG + "\n# tweak\n")
    assert env.run("--gate") == 1
    assert "pipeline.toml changed" in capsys.readouterr().err


def test_accuracy_drop_fails_gate(env, capsys):
    populate(env)
    env.answers["item0"] = "no idea"  # 3/4 correct → 0.75
    env.write_baseline(accuracy=0.80)
    assert env.run("--gate") == 1
    assert "accuracy dropped" in capsys.readouterr().err


def test_small_accuracy_drop_within_tolerance_passes(env):
    populate(env)
    env.write_baseline(accuracy=1.0 + 0.01)
    assert env.run("--gate") == 0


def test_p95_ttft_regression_fails_gate(env, capsys):
    populate(env)
    env.ttft["item3"] = 900.0
    env.write_baseline(p95_ttft_ms=700.0)  # 900 > 700 * 1.15
    assert env.run("--gate") == 1
    assert "p95 TTFT regressed" in capsys.readouterr().err


def test_update_baseline_then_gate_passes(env):
    populate(env)
    assert env.run("--update-baseline") == 0
    b = json.loads(env.baseline.read_text())
    assert b["accuracy"] == 1.0 and b["tier_accuracy"] == 1.0 and b["n"] == 4
    assert b["config_sha"] == env.sha and b["p95_ttft_ms"] == 500.0 and b["p50_ttft_ms"] == 500.0
    assert set(b) >= {"accuracy", "p95_ttft_ms", "p50_ttft_ms", "tier_accuracy", "n", "config_sha", "models", "date"}
    assert b["models"]["balanced"] == "model-balanced"
    assert env.run("--gate") == 0
    out_files = list(env.out.glob("*.jsonl"))
    assert out_files and "summary" in out_files[0].read_text().splitlines()[-1]


def test_limit_does_not_pass_full_baseline(env, capsys):
    populate(env)
    env.write_baseline()
    assert env.run("--gate", "--limit", "2") == 1
    assert "sample differs" in capsys.readouterr().err


# ---------------------------------------------------------------- tier accuracy


def test_tier_accuracy_computed_from_sa_eval_tiers(env, capsys):
    env.add(label("a", tier="Fast"), "42")
    env.add(label("b", tier="Balanced"), "42")
    env.add(label("c", tier="Balanced"), "42", tier="Fast")  # misrouted
    env.add(label("d", tier="Fast"), "42")
    env.write_baseline(tier_accuracy=1.0)
    assert env.run("--gate") == 1
    err = capsys.readouterr().err
    assert "tier routing accuracy 0.750 < 0.9" in err
    summary = json.loads(next(env.out.glob("*.jsonl")).read_text().splitlines()[-1])["summary"]
    assert summary["tier_accuracy"] == 0.75
    assert summary["tiers"] == {"Fast": 3, "Balanced": 1, "Deep": 0}


def test_tier_accuracy_ignores_variants_and_variants_reuse_labels(env):
    env.add(label("a", tier="Fast"), "42")
    env.add(label("b", tier="Balanced"), "42")
    assert env.run("--update-baseline", "--variants") == 0
    b = json.loads(env.baseline.read_text())
    assert b["n"] == 2 * (1 + len(variants.VARIANTS)) and b["variants"] is True
    # fake sa-eval routes variants Fast (unknown ids) → b's variants are "wrong" but base tier accuracy stays 1.0
    assert b["tier_accuracy"] == 1.0
    assert b["accuracy"] == 1.0
    assert env.run("--gate", "--variants") == 0


def test_summarize_and_percentile():
    assert run.percentile([], 95) is None
    assert run.percentile([float(i) for i in range(1, 21)], 95) == 19.0
    assert run.percentile([float(i) for i in range(1, 21)], 50) == 10.0
    rows = [{"variant": False, "tier": "Fast", "expected_tier": "Fast", "score": 1.0, "ttft_ms": 100.0, "total_ms": 1.0},
            {"variant": False, "tier": "Fast", "expected_tier": "Balanced", "score": 0.5, "ttft_ms": 200.0, "total_ms": 1.0},
            {"variant": True, "tier": "Deep", "expected_tier": "Fast", "score": 0.0, "ttft_ms": None, "error": "x"}]
    s = run.summarize(rows, with_variants=True)
    assert s["tier_accuracy"] == 0.5 and s["tier_accuracy_variants"] == 0.0
    assert s["accuracy"] == pytest.approx(0.5) and s["errors"] == 1 and s["p95_ttft_ms"] == 200.0


# ---------------------------------------------------------------- judge


def test_deterministic_check_overrides_judge(env):
    lab = label("x", expected="888", must_contain=["888"], must_not_contain=["889"])
    correct = lambda _l, _a: {"verdict": "correct", "reason": "judge says fine"}  # noqa: E731
    r = score_item("The result is 880.", lab, correct)
    assert r["score"] == 0.0 and not r["deterministic_ok"] and r["verdict"] is None
    r = score_item("888, not 889", lab, correct)
    assert r["score"] == 0.0 and "forbidden '889'" in r["deterministic_problems"]
    r = score_item("It is 888.", lab, correct)
    assert r["score"] == 1.0 and r["verdict"] == "correct"
    assert score_item("It is 888.", lab, lambda _l, _a: {"verdict": "partial"})["score"] == 0.5
    assert score_item("It is 888.", lab, lambda _l, _a: {"verdict": "bogus"})["score"] == 0.0


def test_deterministic_check_case_insensitive_and_any():
    lab = {"must_contain": ["Canberra"], "must_contain_any": ["cut off", "truncat"], "must_not_contain": []}
    assert deterministic_check("CANBERRA — text is Truncated", lab)[0]
    assert not deterministic_check("canberra", lab)[0]


def test_judge_not_called_when_deterministic_fails(env):
    env.add(label("a", expected="42"), "it is 41")
    env.add(label("b", expected="42"), "it is 42")
    assert env.run() == 0
    assert env.judge_calls == ["b"]


def test_parse_verdict():
    assert parse_verdict('{"verdict": "partial", "reason": "r"}') == {"verdict": "partial", "reason": "r"}
    assert parse_verdict('```json\n{"verdict": "correct", "reason": "ok"}\n```')["verdict"] == "correct"
    assert parse_verdict("garbage")["verdict"] == "wrong"


# ---------------------------------------------------------------- plumbing


def test_missing_api_key_exits_2(env, monkeypatch, capsys):
    populate(env)
    monkeypatch.delenv("ANTHROPIC_API_KEY", raising=False)
    assert run.main(["--gate", "--golden", str(env.golden), "--config", str(env.config), "--baseline", str(env.baseline)]) == 2
    assert "ANTHROPIC_API_KEY" in capsys.readouterr().err


def test_sa_eval_failure_is_an_error(env, monkeypatch, capsys):
    populate(env)
    monkeypatch.setenv("FAKE_SA_EXIT", "3")
    assert env.run() == 1
    assert "sa-eval exited 3" in capsys.readouterr().err


def test_api_error_scores_zero_and_fails_gate(env, capsys):
    populate(env)
    env.write_baseline()
    ok_api = env.api
    env.api = lambda body: {"error": "OverloadedError: 529"} if body["messages"][0]["content"] == "item0" else ok_api(body)
    assert env.run("--gate") == 1
    assert "API request(s) failed" in capsys.readouterr().err


def test_body_to_kwargs_strips_stream_and_routes_unknown_keys():
    kw = run.body_to_kwargs({"model": "m", "max_tokens": 5, "stream": True, "messages": [], "output_config": {"effort": "low"}})
    assert "stream" not in kw and kw["extra_body"] == {"output_config": {"effort": "low"}} and kw["model"] == "m"


def test_variants_generate(tmp_path):
    src = tmp_path / "img.png"
    Image.new("RGB", (1000, 500), (10, 20, 30)).save(src)
    out = variants.generate([src], tmp_path / "v")
    sizes = {p.stem: Image.open(p).size for p in out}
    assert sizes == {"img__scale_0_9": (900, 450), "img__scale_1_1": (1100, 550),
                     "img__crop_inset_4": (920, 460), "img__dark_invert": (1000, 500)}
    assert Image.open(tmp_path / "v" / "img__dark_invert.png").getpixel((0, 0)) == (245, 235, 225)
    assert variants.base_id("img__scale_0_9") == "img" and variants.is_variant("img__x") and not variants.is_variant("img")


def test_real_golden_set_is_consistent():
    labels = run.load_labels(run.DEFAULT_GOLDEN / "labels.jsonl")
    images = sorted(run.DEFAULT_GOLDEN.glob("*.png"))
    if not images:
        pytest.skip("run make_golden.py first")
    assert len(labels) >= 20
    assert run.precheck(labels, images, None, "", gate=False) == []
    assert sum(p.stat().st_size for p in images) < 3_000_000
    for img in images:
        w, h = Image.open(img).size
        if labels[img.stem]["expected_tier"] == "Fast":
            assert w * h < 1_500_000, img.name

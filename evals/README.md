# screen-assistant evals

Golden-set eval + regression gate. Routing, OCR, encoding and the Messages API request body all
come from the app itself via the Rust `sa-eval` binary — Python never reimplements them. This
directory only sends those bodies to the API, scores answers and compares against a baseline.

## Setup

```sh
cd evals
uv sync                       # anthropic, pillow (+ pytest in the dev group)
export ANTHROPIC_API_KEY=...  # required for run/gate/update-baseline (exit 2 without it)
```

## Golden set

```sh
uv run python make_golden.py  # regenerates golden/*.png + golden/labels.jsonl deterministically
```

25 synthetic 1280x800 screenshots (code bugs, arithmetic/word problems, multiple-choice quizzes,
macOS dialogs, terminal errors, a ~500-word article, a cut-off phone number, charts, translation),
plus two 1920x1080 "dense" charts. Each image shows its question on screen, because `sa-eval`
uses the app's default question. `labels.jsonl` rows:

| field | meaning |
|---|---|
| `id` | PNG stem |
| `question_hint` | short summary of the on-screen question (given to the judge) |
| `expected` | short canonical answer (given to the judge) |
| `must_contain` | case-insensitive substrings that must all appear |
| `must_contain_any` | optional: at least one must appear (e.g. "cut off" / "truncated") |
| `must_not_contain` | substrings that must not appear |
| `expected_tier` | what the app's router *should* pick from OCR text: `Balanced` for code (≥2 braces + keyword), ≥400 words, or <30 words on ≥1.5 MP; else `Fast` |

Edit the generator, not the PNGs. Keep non-code images free of `{`/`}`.

## Run

```sh
uv run python run.py                    # full golden set, concurrency 4
uv run python run.py --limit 5          # quick smoke run (cannot be gated against a full baseline)
uv run python run.py --variants         # + scale 0.9 / 1.1, 4% crop inset, dark invert (reuse base labels)
```

Steps: hash `../config/pipeline.toml` → run `sa-eval` over the (staged) images → stream each body
to the API (TTFT = first text delta; total ms; usage) → score → write `out/<timestamp>.jsonl`
(gitignored) → print a per-item table and summary (accuracy, tier accuracy, p50/p95 TTFT, token totals).

Scoring per item: 0 if the deterministic checks fail, otherwise the LLM judge
(balanced-tier model from `pipeline.toml`): correct = 1, partial = 0.5, wrong = 0.
Failed API requests score 0 and are reported.

`sa-eval` is invoked as
`cargo run --quiet --manifest-path ../src-tauri/Cargo.toml --bin sa-eval -- --golden <abs dir> --config <abs pipeline.toml>`.
Override the command prefix with `SA_EVAL_CMD` (shell-split; `--golden/--config` are appended),
e.g. `SA_EVAL_CMD="../src-tauri/target/release/sa-eval"`.

## Gate

```sh
uv run python run.py --gate             # exit 0 pass, 1 fail, 2 no API key
```

Fails when any of these is true:

- labels empty, no images, or label/image ids don't match
- `baseline.json` has no real numbers
- `baseline.config_sha` ≠ sha256 of `pipeline.toml` → *"pipeline.toml changed — re-run with --update-baseline after reviewing results"*
- accuracy dropped > 0.02 vs baseline
- p95 TTFT > baseline × 1.15
- tier routing accuracy (`sa-eval` tier vs `expected_tier`, base images only) < 0.90
- any API request failed, or the sample differs from the baseline's (`n`, `--variants`)

Static checks run before any API call, so a stale baseline fails fast.

## Update the baseline

After reviewing a run's results (especially after editing `pipeline.toml`):

```sh
uv run python run.py --update-baseline  # add --variants if the gate will use --variants
```

Writes `baseline.json`: `accuracy, p95_ttft_ms, p50_ttft_ms, tier_accuracy, n, variants, config_sha, models, date`.
It refuses to write if any request failed. Commit `baseline.json` together with the config change.

## Tests

```sh
uv run pytest -q   # no network: sa-eval mocked via SA_EVAL_CMD (tests/fake_sa_eval.py), API + judge injected
```

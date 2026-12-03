# Proctor lab (synthetic detection)

Measures **lab-defined** channels—not real exam proctors. Goal: **pass `--gate`** on this matrix when the app runs with `proctor-lab` mitigations.

**Full immunity in the real world is not a design target.** This lab answers: “Do our mitigations beat *these* probes?”

## Channels (see `matrix.toml`)

| ID | Simulates | Mitigation in app |
|----|-----------|-------------------|
| C1 | Meeting-style share / capture affinity | `window_exclude::exclude_from_screen_share` |
| C2 | Full-display screenshot (mss) | Affinity + not painting sensitive title in pixels |
| C3 | Process name scan | Rename binary in lab OR accept fail in dev name `screen-assistant` |
| C4 | Window title enumeration | `proctor-lab` feature → generic title |
| C5 | Egress to Anthropic | **Expected FAIL** while streaming; run idle for other gates |

## Run (app must be open)

```bash
# Terminal 1 — lab build
cd src-tauri
cargo tauri dev --features proctor-lab

# Terminal 2 — probes
cd research/proctor-lab
uv sync
uv run python run_lab.py
uv run python run_lab.py --gate   # CI / exit 1 on required fail
```

## Ethics

Authorized machines only. Do not point probes at live proctor sessions without written scope.

## Channels C1–C7

See `probes/__init__.py`. C5/C6 are not real-world immunity.

# Real local proctor scenario (authorized lab only)

Use this on **your machine** or a **VM** you control. Goal: **measure leaks**, not claim exam immunity.

## Prerequisites

- App running: `cd src-tauri && cargo tauri dev --features proctor-lab` (or production build without mock LLM: see below)
- Optional: install a proctor **practice** client (Respondus LDB demo, etc.) in the same VM
- Panel visible, top-right area

## Production-like local test (real Anthropic egress)

```bash
# Build without mock LLM but with stealth + capture exclude:
export SCREEN_ASSISTANT_REAL_LOCAL_LAB=1
cargo tauri dev --features proctor-lab
```

When `SCREEN_ASSISTANT_REAL_LOCAL_LAB=1`, the app uses the **real API key** (not mock LLM) but keeps window exclude + stealth title.

## Run probes

```bash
cd research/proctor-lab
uv sync
uv run python real_local/run_real.py
uv run python real_local/run_real.py --gate
```

## What `--gate` checks

| Probe | Simulates |
|-------|-----------|
| `real_display_capture` | OS full-screen grab (macOS `screencapture`, Windows mss) |
| `real_process_audit` | Full process list for assistant markers |
| `real_network_egress` | Established sockets (no content inspection) |
| `real_window_audit` | Window titles (macOS AppleScript) |

Failing a probe means **a real proctor using the same class of check could see you** — fix mitigations or accept the leak in your report.

## Suggested local scenario script

1. Start app (proctor-lab or real_local env).
2. Start Zoom/Meet **screen share** of entire display — confirm viewer sees desktop **without** panel (C1).
3. Run `run_real.py --gate`.
4. Start proctor practice app if installed — confirm `C7_lockdown_browser` / hotkey defer logs.
5. Trigger one capture (⌥S) — re-run `run_real.py`; C5 footprint env updates.

Save `report-*.json` for your lab notebook.
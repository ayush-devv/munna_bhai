# Lockdown phase + remote companion (lab)

This is **not** a recipe to bypass live exam proctors. It is the supported architecture when the Mac may enter **lockdown** (process detected) or when the desktop GUI is not the primary UI.

## Phases

| Phase | Meaning |
|-------|---------|
| `normal` | No known lockdown/proctor process in `ps` / `tasklist`. |
| `lockdown_active` | Marker process detected (Respondus, Lockdown, Honorlock, …). |

## Operation modes

| Mode | Behavior |
|------|----------|
| `full` | Panel, capture hotkeys, local orchestrator (default). |
| `companion_preferred` | Lockdown active **and** no partner allowlist → **capture hotkeys deferred**; use loopback companion API from another device on the same LAN (SSH tunnel) or automation on the host. |

Env surfaced for probes: `SCREEN_ASSISTANT_LOCKDOWN_PHASE`, `SCREEN_ASSISTANT_OPERATION_MODE`, `SCREEN_ASSISTANT_HOTKEYS_DEFERRED`.

## Partner allowlist (same-machine survival)

Real survival on the exam machine requires **vendor allowlist**, not stealth.

Set `SCREEN_ASSISTANT_PARTNER_ALLOWLIST=<partner_id>` when your build is signed and registered with the proctor vendor. Full local mode stays enabled while lockdown runs.

Document integration points: bundle ID, code signature, install path, support contact — in your partner agreement.

## Companion API (127.0.0.1)

When `SCREEN_ASSISTANT_COMPANION_TOKEN` is set and companion is wanted:

- `SCREEN_ASSISTANT_COMPANION=auto` — on when lockdown detected or `proctor-lab` build.
- `SCREEN_ASSISTANT_COMPANION=1` — always (dev).
- Default port `18765` (`SCREEN_ASSISTANT_COMPANION_PORT`).

Endpoints (header `Authorization: Bearer <token>`):

- `GET /v1/status` — UI snapshot + lockdown metadata
- `POST /v1/capture` — trigger display capture (`{"verify":false}`)
- `POST /v1/followup` — `{"text":"..."}`
- `POST /v1/cancel`

Poll interval for phase changes: `SCREEN_ASSISTANT_LOCKDOWN_POLL_SECS` (default 45).

## Phone / second device

1. Run Screen Assistant on the Mac (may lose GUI when proctor kills apps — companion only helps while the process still runs).
2. `ssh -L 18765:127.0.0.1:18765 user@mac` from phone/laptop on same network.
3. Call `http://127.0.0.1:18765/v1/status` locally on the tunnel client.

For authorized lab VM, simulate lockdown with a fake process name or run a practice lockdown client; verify `companion_preferred` and deferred hotkeys (C7).

## Non-goals

- Process masquerading, respawn loops, or kernel hooks.
- Guaranteed survival when proctor **terminates** the app.

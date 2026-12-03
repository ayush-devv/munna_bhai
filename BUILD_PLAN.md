# Screen Assistant — build plan

Executable sequence from empty repo to signed builds. One **phase gate** per section — do not start the next phase until **Done when** passes.

**Stack:** Tauri 2 · Rust (tokio) · React + TS + Vite · Python + uv (evals)  
**Config single source of truth:** `config/pipeline.toml` (prompt, models, router thresholds, timeouts)

---

## Prerequisites (once)

| Tool | Version | Verify |
|------|---------|--------|
| Rust | stable + `rustup target` for OS | `rustc --version` |
| Node | 20+ | `node --version` |
| Tauri CLI | 2.x | `cargo tauri --version` |
| uv | latest | `uv --version` |
| macOS: Xcode CLT | — | Screen Recording entitlement path known |
| Windows: VS Build Tools | — | WGC SDK available |

```bash
# From repo root (after phase 0 scaffolds package names)
cd screen-assistant
cargo tauri init   # only if not created by phase 0 script
```

---

## Repo layout (created in phase 0)

```
screen-assistant/
├── BUILD_PLAN.md                 # this file
├── config/
│   └── pipeline.toml             # shared app + evals
├── src-tauri/
│   ├── src/                      # per architecture module tree
│   ├── capabilities/             # Tauri 2 allowlist
│   └── tauri.conf.json
├── ui/
│   ├── panel/                    # Answer app entry
│   └── selector/                 # Region overlay entry
└── evals/
    ├── golden/
    ├── baseline.json
    ├── run.py
    ├── judge.py
    └── variants.py
```

---

## Phase 0 — Scaffold & config (day 1)

**Goal:** Compiling Tauri shell, empty orchestrator, frozen `pipeline.toml`.

| # | Task | Files |
|---|------|--------|
| 0.1 | Create Tauri 2 app `screen-assistant` with two frontend binaries (panel, selector) | `src-tauri/`, `ui/panel/`, `ui/selector/`, `tauri.conf.json` |
| 0.2 | Wire workspace deps: tokio, tokio-util, reqwest (rustls), serde, uuid, tracing, moka, rusqlite, keyring, image, async-trait | `src-tauri/Cargo.toml` |
| 0.3 | Stub modules: `orchestrator/`, `trigger/`, `capture/`, `preprocess/`, `llm/`, `store/`, `config.rs`, `ipc.rs` | `src-tauri/src/**` |
| 0.4 | Add `config/pipeline.toml` (models, prompts, router, `preprocess_ocr_timeout_ms`, `request_timeout_ms`) | `config/pipeline.toml` |
| 0.5 | Load TOML at startup; fail fast on missing Anthropic config in dev | `src-tauri/src/config.rs` |

**`config/pipeline.toml` (minimal v1 skeleton):**

```toml
[anthropic]
base_url = "https://api.anthropic.com"
# models keyed by tier — change here only
[tier.fast]
model = "claude-haiku-4-5"
[tier.balanced]
model = "claude-sonnet-4-5"
[tier.deep]
model = "claude-opus-4-5"

[preprocess]
max_edge_px = 1568
webp_quality = 85
ocr_timeout_ms = 80

[router]
ocr_code_min_braces = 1
word_count_balanced = 400
escalate_phrases = ["cut off", "unclear"]

[timeouts]
request_total_ms = 20000
llm_retry_max = 3
```

**Done when**

- [ ] `cargo tauri dev` shows empty panel window + tray icon
- [ ] `pipeline.toml` parsed in logs at startup (no secrets logged)

---

## Phase 1 — Orchestrator actor & IPC (days 2–3)

**Goal:** Message-driven FSM skeleton; UI hears status events.

| # | Task | Files |
|---|------|--------|
| 1.1 | `mpsc` orchestrator loop; states: `Idle \| Capturing \| Preprocessing \| CacheServe \| Requesting \| Streaming` | `orchestrator/mod.rs`, `state.rs` |
| 1.2 | `CancellationToken` per request; **Any state + hotkey** → cancel → `Capturing` | `orchestrator/mod.rs` |
| 1.3 | Tauri commands + events per IPC table (`ask_followup`, `feedback`, `region_selected`, `answer:*`, `status`) | `ipc.rs` |
| 1.4 | React panel: subscribe `status`, `answer:start/delta/done/error`; **ignore deltas when `req_id` ≠ active** | `ui/panel/*` |
| 1.5 | Emit `status: Idle` on boot | `main.rs` |

**FSM additions (required):**

```
Idle --ask_followup(text)--> Requesting   # no Capturing; reuse session last image context
Requesting --> Streaming --> Idle
```

**Done when**

- [ ] Integration test or manual: emit fake `TokenEvent` from orchestrator → panel renders stream
- [ ] Cancel mid-stream: new `req_id` clears panel; old deltas ignored

---

## Phase 2 — Capture (days 4–6)

**Goal:** `Capturer` trait; platform impl; permission UX.

| # | Task | Files |
|---|------|--------|
| 2.1 | `CaptureTarget`, `RawFrame`, `Capturer` trait | `capture/mod.rs` |
| 2.2 | macOS: ScreenCaptureKit | `capture/macos.rs` |
| 2.3 | Windows: `Windows.Graphics.Capture` | `capture/windows.rs` |
| 2.4 | **Capture before** showing/focusing panel; exclude own app windows from ActiveWindow | `trigger/hotkeys.rs`, `capture/*` |
| 2.5 | Permission check → setup view with deep link | `main.rs`, `ui/panel/Setup.tsx` |
| 2.6 | Fallback: capture fail → full display + status note | `orchestrator/mod.rs` |

**Done when**

- [ ] **A** / **S** produce `RawFrame` in orchestrator logs (dimensions + timestamp)
- [ ] Missing permission blocks capture and shows setup UI

---

## Phase 3 — Preprocess & cache-fast path (days 7–9)

**Goal:** `Prepared`; hash-first cache hit; parallel slow path on miss.

| # | Task | Files |
|---|------|--------|
| 3.1 | Crop/resize/webp, dHash | `preprocess/image.rs`, `hash.rs` |
| 3.2 | OCR trait + macOS/Windows; **timeout** → `ocr: None` | `preprocess/ocr/*` |
| 3.3 | Pipeline: crop → **hash** → `cache.get` → on hit `CacheServe`; on miss `join!(encode, ocr_with_timeout, hash_verify)` | `orchestrator/mod.rs` |
| 3.4 | moka cache `hash → answer`, TTL 30 min | `store/cache.rs` |
| 3.5 | Metric spans: `capture`, `cache_lookup`, `encode`, `ocr`, `hash` | `telemetry.rs`, `store/db.rs` |

**Done when**

- [ ] Golden PNG in dev: miss path produces `Prepared` with webp + hash
- [ ] Second identical frame: `status: CacheHit` without LLM call
- [ ] OCR hung simulation: completes within `ocr_timeout_ms`, request continues

---

## Phase 4 — LLM client & streaming (days 10–12)

**Goal:** End-to-end hotkey → streamed answer (single tier first).

| # | Task | Files |
|---|------|--------|
| 4.1 | `reqwest` HTTP/2 client; host allowlist | `llm/client.rs` |
| 4.2 | System prompt + `cache_control` ephemeral; user message builder (image + OCR + note) | `llm/prompt.rs` |
| 4.3 | SSE → `TokenEvent` | `llm/stream.rs` |
| 4.4 | Keychain: first-run `.env` → keyring → build client | `config.rs` |
| 4.5 | Wire orchestrator: `Requesting` → spawn LLM task with cancel | `orchestrator/mod.rs` |

**Done when**

- [ ] **S** on desktop → live tokens in panel (Haiku only, router pinned Fast in TOML for this phase)
- [ ] `cargo test` on `prompt.rs` snapshot (no API key in tests — use fixture JSON)

---

## Phase 5 — Router & escalation (days 13–14)

**Goal:** Tier selection + one-step auto-escalate.

| # | Task | Files |
|---|------|--------|
| 5.1 | `route(prepared, verify_flag)` from TOML rules | `router.rs` |
| 5.2 | **V** hotkey sets `verify_flag` → Deep | `trigger/hotkeys.rs` |
| 5.3 | On 👎 or escalate phrase in answer: **at most one** retry same turn, next tier | `orchestrator/mod.rs`, `ipc.rs` |
| 5.4 | 429/5xx: backoff 0.5/1/2 s jitter; optional tier drop + panel message | `llm/client.rs` |

**Done when**

- [ ] Unit tests in `router.rs` for code-like OCR, word count, verify
- [ ] Manual: **V** uses Deep model string from TOML

---

## Phase 6 — Hotkeys & region selector (days 15–17)

**Goal:** A/S/V global shortcuts; multi-monitor region.

| # | Task | Files |
|---|------|--------|
| 6.1 | Register A/S/V; **300 ms debounce** | `trigger/hotkeys.rs` |
| 6.2 | Full-screen selector WebView **per display** (or documented single-canvas transform) | `ui/selector/`, `trigger/region.rs` |
| 6.3 | Selector window: **non-shared** where API exists (macOS sharingType) | `tauri.conf.json`, platform window code |
| 6.4 | `region_selected { display, rect }` → `CaptureTarget::Region` | `ipc.rs`, orchestrator |
| 6.5 | 20 s watchdog → cancel + `answer:error` retryable | `orchestrator/mod.rs` |

**Done when**

- [ ] Region drag on secondary monitor → correct crop in `Prepared.dims`
- [ ] Answer panel remains visible in screen share (manual checklist)

---

## Phase 7 — Session, history, feedback (days 18–19)

**Goal:** Multi-turn without resending old images.

| # | Task | Files |
|---|------|--------|
| 7.1 | Session ring buffer: last 3 turns; replace old images with READ + OCR text | `store/session.rs` |
| 7.2 | SQLite `turns`, `metrics`; purge >7 days | `store/db.rs` |
| 7.3 | `feedback` command; async metrics writer task | `orchestrator`, `store/db.rs` |
| 7.4 | Panel history UI + thumbs | `ui/panel/History.tsx` |

**Done when**

- [ ] Follow-up question without hotkey uses prior READ/OCR + new note
- [ ] DB rows exist after requests; no image blobs on disk

---

## Phase 8 — Capabilities & hardening (days 20–21)

**Goal:** Tauri 2 security defaults; offline fail-fast.

| # | Task | Files |
|---|------|--------|
| 8.1 | Capability allowlist: only IPC commands in architecture §10 | `src-tauri/capabilities/*.json` |
| 8.2 | No FS/shell from UI | capabilities + audit |
| 8.3 | Tracing: stage spans only; never log frame/OCR/key | `telemetry.rs` |
| 8.4 | Network down → immediate offline error (no queue) | `llm/client.rs` |
| 8.5 | Panel crash recovery: recreate window on next hotkey | `main.rs` |

**Done when**

- [ ] `tauri inspect` / manual review: UI cannot read arbitrary paths
- [ ] Airplane mode → `answer:error` offline, non-retryable or retryable per spec

---

## Phase 9 — Eval harness (days 22–25)

**Goal:** Same prompt/router as prod; CI gate.

| # | Task | Files |
|---|------|--------|
| 9.1 | `golden/` 200 imgs + `labels.jsonl` (start with 20, expand) | `evals/golden/` |
| 9.2 | `variants.py` ×5 | `evals/variants.py` |
| 9.3 | `run.py` loads `config/pipeline.toml`; calls API; records ttft/total/$ | `evals/run.py` |
| 9.4 | `judge.py` rubric | `evals/judge.py` |
| 9.5 | `baseline.json`; `--gate` enforces Δ accuracy / p95 ttft | `evals/run.py` |
| 9.6 | Cancel/regression test: double hotkey mid-stream | `evals/tests/` or scripted mock |

**Done when**

- [ ] `uv run python evals/run.py --gate` exits 0 on baseline machine
- [ ] Changing router threshold without re-eval fails gate (intentional)

---

## Phase 10 — Performance pass (days 26–27)

**Goal:** Meet budget table or document gaps in solution doc.

| # | Task | Files |
|---|------|--------|
| 10.1 | Export p50/p95 from SQLite metrics | small script or SQL |
| 10.2 | Optimize: keep-alive, webp threads, OCR pool size | `preprocess/`, `llm/client.rs` |
| 10.3 | Tag metrics by `CaptureTarget` | `store/db.rs` |

**Targets (architecture §13):**

| Stage | p50 | p95 |
|-------|-----|-----|
| capture | 40 ms | 80 ms |
| preprocess (miss) | 90 ms | 150 ms |
| cache hit | <20 ms | <40 ms |
| hotkey → first token (Fast) | 700 ms | 1400 ms |

**Done when**

- [ ] Metrics report attached to `docs/solutions/SCREEN-ASSISTANT.md` verification
- [ ] Cache-hit path visibly faster in UI (`CacheHit` status)

---

## Phase 11 — Packaging (days 28–30)

| # | Task | Files |
|---|------|--------|
| 11.1 | macOS: signing, notarization, Screen Recording usage string | `Info.plist`, CI |
| 11.2 | Windows: `.msi` via WiX | `tauri.conf.json` |
| 11.3 | Optional: `tauri-plugin-updater` stub (disabled default) | feature flag |

**Done when**

- [ ] Clean machine install from `.dmg` / `.msi` completes onboarding + one successful capture

---

## Phase 12 — Ship checklist

- [ ] All AC in `docs/solutions/SCREEN-ASSISTANT.md` checked
- [ ] `python3 scripts/agent_eval_check.py development docs/solutions/SCREEN-ASSISTANT.md`
- [ ] README: hotkeys, permissions, privacy one-pager
- [ ] Interview crib: Tauri vs Electron, orchestrator, cache-fast, tiered routing (from architecture §15)

---

## Dependency graph (critical path)

```mermaid
flowchart LR
  P0[Phase 0 Scaffold] --> P1[Phase 1 Orchestrator]
  P1 --> P2[Phase 2 Capture]
  P2 --> P3[Phase 3 Preprocess]
  P3 --> P4[Phase 4 LLM]
  P4 --> P5[Phase 5 Router]
  P5 --> P6[Phase 6 Hotkeys Region]
  P4 --> P7[Phase 7 Session]
  P6 --> P8[Phase 8 Hardening]
  P7 --> P8
  P5 --> P9[Phase 9 Evals]
  P8 --> P10[Phase 10 Perf]
  P9 --> P10
  P10 --> P11[Phase 11 Package]
```

**Parallelizable:** Phase 2 (Windows) while macOS in dev; Phase 7 after Phase 4 (does not block Phase 5–6); eval golden curation alongside Phase 4–5.

---

## Test matrix (minimum)

| Layer | What |
|-------|------|
| Rust unit | `router.rs`, `hash.rs`, `prompt.rs` message shape |
| Rust integration | orchestrator FSM transitions with mock capturer + mock LLM |
| UI | panel `req_id` discard; status bar states |
| Manual | permissions, multi-monitor, screen share visibility |
| Eval | golden + gate; cache collision sample in `judge` report |

---

## Commands cheat sheet

```bash
# Dev
cd screen-assistant && cargo tauri dev

# Rust checks
cargo fmt --check && cargo clippy -- -D warnings && cargo test

# UI
cd ui/panel && npm run build && npm run lint

# Evals
cd evals && uv sync && uv run python run.py --gate

# Harness
python3 scripts/agent_eval_check.py development docs/solutions/SCREEN-ASSISTANT.md
```

---

## Risk register (build-time)

| Risk | Mitigation in plan |
|------|-------------------|
| OCR blows preprocess budget | Timeout + optional; cache-fast path |
| ActiveWindow grabs self | Capture before focus; exclude own windows |
| Anthropic model rename | Models only in `pipeline.toml` |
| dHash false cache hit | Eval collision sample; 👎 triggers miss path on escalate |
| WGC/SCK blank frame | Hash unchanged + stale timestamp → retry capture once |

---

*Start at Phase 0. Update `docs/solutions/SCREEN-ASSISTANT.md` verification after Phases 4, 9, and 10.*
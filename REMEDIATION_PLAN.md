# Screen Assistant — remediation plan

Fixes the gaps found in the 2026-12-04 architecture review. It sits on top of [`BUILD_PLAN.md`](BUILD_PLAN.md): the module layout and `config/pipeline.toml` stay; behaviour changes.
Each phase has a **Done when** gate. Don't start the next phase until the gate passes, except where the graph at the end marks phases as parallel.

**Ground rule:** a checkbox in `docs/solutions/SCREEN-ASSISTANT.md` is only ticked once a test or a recorded manual run proves it.

---

## R0 — Toolchain and compile (half a day)

**Goal:** `cargo check`, `cargo clippy -D warnings` and `cargo test` all pass on a dev machine.

| # | Task | Files |
|---|------|-------|
| 0.1 | Fix the toolchain. Prefer `rustup` (`curl https://sh.rustup.rs`), then drop Homebrew `rust` from `PATH`. Fallback: `brew reinstall z3 llvm rust`. Add `rust-toolchain.toml` (pinned stable) | repo root |
| 0.2 | `stream_messages`: make it a plain `fn` that spawns its task and returns `Receiver` (no `async`) | `llm/stream.rs` |
| 0.3 | Remove the `crate::llm::Tier` import and the `type Tier` alias; use `router::Tier` directly | `llm/client.rs` |
| 0.4 | `prepare_miss_path`: `tokio::join!(image::encode_webp(&frame, &cfg.preprocess), ocr_with_timeout(&frame))`. Read `dims` before any move. Return `Result<Prepared, PrepError>`, no `expect` | `preprocess/mod.rs` |
| 0.5 | Delete the manual `impl Default for Usage` (it already derives `Default`) | `orchestrator/mod.rs` |
| 0.6 | Replace `chrono_like_now_secs` → `now_secs` | `store/db.rs` |
| 0.7 | Windows capture: read `width`/`height` before `into_raw()` | `capture/windows.rs` |
| 0.8 | Spawn the top-level actor with `tauri::async_runtime::spawn` in `setup` (there's no tokio reactor on that thread). Inside the orchestrator and stream code, keep plain `tokio::spawn`, so tasks inherit the caller's runtime and `#[tokio::test]` + paused clock work | `lib.rs`, `orchestrator/mod.rs` |
| 0.9 | *(needs `git init` + a remote first; the project isn't a repo yet)* Add CI: `fmt --check`, `clippy -D warnings`, `test` on macOS + Windows runners | `.github/workflows/ci.yml` |

The borrow error in the feedback arm goes away in R1 (that code is rewritten), so don't patch it here; a `todo!()` stub for that arm is fine.

**Done when**
- [ ] `cargo clippy --all-targets -- -D warnings && cargo test` is green locally and in CI on both OSes
- [ ] `cargo tauri dev` starts, shows the panel and tray, and logs `pipeline config loaded`

---

## R1 — Make the orchestrator a real actor (2–3 days) · fixes AC2, AC7, AC8

**Goal:** the actor loop never awaits slow work. Every stage runs as a spawned task tagged with `req_id` and reports back through the channel. Stale results are dropped.

### Design

```text
           ┌──────────── OrchMsg channel (unbounded) ─────────────┐
 hotkeys ─▶│ Trigger / FollowUp / RegionReady / Feedback / Tick     │
 tasks   ─▶│ CaptureDone{req_id,res} PrepDone{req_id,res}           │
           │ Stream{req_id, TokenEvent}                              │
           └──────────────┬─────────────────────────────────────────┘
                          ▼
            actor loop: match msg → mutate Runtime → maybe spawn task
                          │   (never awaits capture/encode/http)
            spawn(capture) ─┬─ spawn(preprocess) ─┬─ spawn(stream)
                            └── each select!{ cancel.cancelled(), work } ──▶ send back with req_id
```

| # | Task | Files |
|---|------|-------|
| 1.1 | New messages: `CaptureDone { req_id, Result<RawFrame,CaptureError> }`, `PrepDone { req_id, Result<Prepared,PrepError> }`, `Stream { req_id, TokenEvent }`. Remove `FrameReady`/`PreparedReady`/`Token`/`TickWatchdog` | `orchestrator/messages.rs` |
| 1.2 | `ActiveRequest` is created at **Trigger** time (not at LLM time), so a `req_id` covers capture → stream. Fields: `req_id, cancel, started, stage, tier, prepared, answer_buf, escalated, target, ttft` | `orchestrator/mod.rs` |
| 1.3 | Actor loop rule: the first line of every `*Done`/`Stream` arm is `if rt.active_id() != Some(req_id) { return; }` | `orchestrator/mod.rs` |
| 1.4 | Each spawned stage runs `tokio::select! { _ = cancel.cancelled() => {}, r = work => tx.send(..) }`. Capture uses `spawn_blocking` inside that | `orchestrator/tasks.rs` (new) |
| 1.5 | LLM events forwarded as `Stream { req_id, ev }`. Remove the `while token_rx.recv()` loop from `begin_llm` | `orchestrator/mod.rs`, `llm/client.rs` |
| 1.6 | Watchdog: the existing `interval` arm now actually ticks. Timeout → cancel, `answer:error{timeout, retryable}` | `orchestrator/mod.rs` |
| 1.7 | Keep `last_completed: Option<CompletedRequest { req_id, cache_key, tier, prepared, escalated }>` after `Done`. 👎 escalation checks **`last_completed`**, not `active`; at most one escalation per original request. On escalation, **evict `cache_key`**, and store the escalated answer under it when it completes | `orchestrator/mod.rs`, `store/cache.rs` |
| 1.8 | Auto-escalate: on `Done`, if `!escalated && should_escalate(buf)`, start one retry at `tier.escalate()` (skip if already Deep) and emit `status: Escalating`; same cache eviction as 1.7. Drop `"cut off"` from `escalate_phrases`: the prompt asks the model to report cut-off text, and a bigger model can't recover missing pixels | `orchestrator/mod.rs`, `router.rs`, `state.rs`, `pipeline.toml` |
| 1.9 | Test seams: a `UiSink` trait (`emit_status`, `emit_answer_*`) with a Tauri impl and a recording mock, and an `LlmBackend` trait (`spawn_stream`) with the real client and a scripted mock | `ipc.rs`, `llm/mod.rs` |
| 1.10 | `orchestrator::spawn` takes `Arc<dyn UiSink>`, `Arc<dyn LlmBackend>` and `Arc<dyn Capturer>`, so it runs in `#[tokio::test]` without Tauri | `orchestrator/mod.rs` |
| 1.11 | New event `request:start { req_id }`, emitted at Trigger / FollowUp / escalation (before capture). It is the panel's **only** adoption point, so errors raised before streaming (permission, capture, no prior capture, early timeout) carry an id the panel already knows. `answer:*` for any other id is dropped (remove the `if (!current)` adoption) | `ipc.rs`, `ui/panel/src/App.tsx` |

**Done when** (all `#[tokio::test]` with the mock capturer, mock LLM and recording sink)
- [ ] `trigger_cancels_inflight`: Trigger, then Trigger 50 ms into the stream → the first `req_id` emits no more deltas; only the second gets `answer:done`
- [ ] `stale_error_ignored`: the cancelled stream's `Cancelled` event doesn't touch the new active request
- [ ] `watchdog_fires`: mock LLM never ends → `answer:error{kind:"timeout"}` within `request_total_ms` + 1 s (paused tokio clock)
- [ ] `thumbs_down_escalates_once`: Done → Feedback(-1) → a new request at the next tier; a second Feedback(-1) is a no-op
- [ ] `phrase_escalates`: answer contains "unclear" → exactly one retry at the next tier
- [ ] `followup_without_capture`: FollowUp after Done → no capture call, history included
- [ ] `permission_error_adopted`: Trigger with permission denied → the sink shows `request:start{id}` then `answer:error{permission, id}` with the same id
- [ ] `escalation_evicts_cache`: 👎 → the original key is gone; after the escalated Done, the key holds the escalated answer

---

## R2 — Cache correctness and the fast path (1 day)

**Goal:** a cache hit is never a different screen, and a hit stays under 20 ms.

| # | Task | Files |
|---|------|-------|
| 2.1 | Key = `CacheKey { frame: u64, tier: Tier }`. `frame` = `xxh3_64` over the **full-resolution** RGBA buffer (add `xxhash-rust`, feature `xxh3`, roughly 5 ms for a 4K frame). Thumbnails are rejected: a 256-px sample skips about 10 of every 11 pixels, so a one-character edit can collide | `Cargo.toml`, `preprocess/hash.rs`, `store/cache.rs` |
| 2.2 | Look up the cache **before** WebP encoding. On a hit, encode nothing; on a miss, run the R0.4 path once (no double encode). Delete `prepare_fast_hash` | `preprocess/mod.rs`, `orchestrator/mod.rs` |
| 2.3 | Verify (Alt+V) bypasses the cache lookup and writes back under `tier: Deep` | `orchestrator/mod.rs` |
| 2.4 | Follow-up and escalated answers are **not** cached | `orchestrator/mod.rs` |
| 2.5 | A cache hit also sets `session.last_prepared`, so a follow-up refers to the screen just shown. Store the thumbnail key there and encode WebP lazily on the follow-up | `store/session.rs` |
| 2.6 | Keep dHash only as a metric (`near_dup` distance), not as a key | `preprocess/hash.rs` |

Full-display hits will be rare (the menu-bar clock changes the pixels every minute); the real win is the region and active-window paths. Don't add fuzzy matching: a false hit is worse than a miss.

**Done when**
- [ ] Unit: two fixtures that differ by **one character** → different keys (both PNGs in `src-tauri/tests/fixtures/`)
- [ ] Unit: the same frame with verify vs without → no shared hit
- [ ] A bench (`cargo bench` or a timed test) of a 2880×1800 hit path from frame to `answer:done` stays under 20 ms on the dev machine

---

## R3 — Router honesty (half a day)

| # | Task | Files |
|---|------|-------|
| 3.1 | `is_dense_image` only applies when `ocr.is_some()`; with no OCR, route Fast unless verify | `router.rs` |
| 3.2 | Code rule: require `ocr_code_min_braces ≥ 2` **and** one keyword, to cut false positives from plain prose with `{}` | `router.rs`, `pipeline.toml` |
| 3.3 | Log the routing reason as a metric (`route_reason`: verify / code / words / dense / default) | `router.rs`, `store/db.rs` |

**Done when**
- [ ] Unit tests: no OCR on a 4K frame → Fast; 450 words → Balanced; prose with a single `{` → Fast; verify → Deep

---

## R4 — LLM client hardening (1–2 days)

| # | Task | Files |
|---|------|-------|
| 4.1 | Host lock: after `Url::parse`, require `scheme == "https" && host == "api.anthropic.com"`, otherwise `ClientBuildError::HostNotAllowed`. Also set `reqwest` `redirect(Policy::none())` | `config.rs`, `llm/client.rs` |
| 4.2 | Timeouts: `connect_timeout(3s)`, plus a per-read idle timeout of 10 s (a timer reset on each chunk, inside `select!`) | `llm/client.rs`, `llm/stream.rs` |
| 4.3 | Retries: only **before the first byte** of the response, for 429/5xx/connect errors. Up to `llm_retry_max` attempts with 0.5/1/2 s backoff ± 20 % jitter; honour `retry-after`. Never retry after streaming starts | `llm/client.rs` |
| 4.4 | Cancellation: `select! { _ = cancel.cancelled() => return, chunk = stream.next() => .. }` so a stalled socket notices cancel immediately | `llm/stream.rs` |
| 4.5 | *(verify event names against the API docs)* SSE: keep the buffer as bytes (no `from_utf8_lossy` per chunk, which corrupts multibyte characters split across chunks). Parse `message_start.usage.input_tokens` and `message_delta.usage.output_tokens`, and finish on `message_stop` | `llm/stream.rs` |
| 4.6 | Measure TTFT (request sent → first `text_delta`) and total time in the stream task, and put them in `Done { usage, ttft_ms, total_ms }` | `llm/mod.rs`, `llm/stream.rs` |
| 4.7 | History as proper turns: `user` (READ + OCR summary) → `assistant` (answer) pairs, then the current `user` turn with the image. Put the follow-up note in the **current** user turn only | `llm/prompt.rs` |
| 4.8 | *(verify: below the model's minimum cacheable prompt length, `cache_control` is a silent no-op. The current system prompt is around 100 tokens, so check with `usage.cache_read_input_tokens` and drop the marker if it never hits)* Put `cache_control` on the last history turn too, so multi-turn follow-ups reuse the prompt cache | `llm/prompt.rs` |
| 4.9 | *(verify IDs and pricing for the `$` metric against the API docs)* Update tiers to current models (`claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5`), then re-baseline the evals (R8) | `config/pipeline.toml` |
| 4.10 | *(verify codes against the API docs)* Map 400 (`invalid_request_error`) and 529 (`overloaded`) explicitly; 529 is retryable | `llm/stream.rs` |

**Done when**
- [ ] Unit (wiremock or a local `hyper` server fixture): 429 twice, then 200 → success with 3 attempts; a 500 mid-stream → error with no retry
- [ ] Unit: a multibyte character split across two chunks decodes correctly
- [ ] Unit: `base_url = "https://evil.example"` → build fails
- [ ] Prompt snapshot test (`insta`) covering 2 history turns + a follow-up note

---

## R5 — Storage and metrics (1 day)

| # | Task | Files |
|---|------|-------|
| 5.1 | One DB actor thread owns the only `Connection` and receives `DbMsg::{Metric, Turn, Feedback, Purge}`. Remove every `db::open()` from the orchestrator. Run the schema once, with `PRAGMA journal_mode=WAL` | `store/db.rs` |
| 5.2 | `MetricRow.ts = now_secs()`, using the real `req_id` for every stage (capture, cache_lookup, encode, ocr, route, ttft, total) | `orchestrator/mod.rs` |
| 5.3 | Purge **both** `turns` and `metrics` older than `purge_days`, at startup and every 24 h | `store/db.rs` |
| 5.4 | Privacy: new `[db] store_ocr = false` by default; when false, store `read_line` + answer only | `config.rs`, `pipeline.toml`, `store/db.rs` |
| 5.5 | Panel history: `get_history(limit)` command → the last 20 turns (text only) for `History.tsx` | `ipc.rs`, `ui/panel/src/History.tsx`, capabilities |
| 5.6 | `scripts/metrics_report.sql`: p50/p95 per stage per `capture_target` | `scripts/` |

**Done when**
- [ ] Unit (in-memory SQLite): insert → purge with an injected clock removes the old rows from both tables
- [ ] After 5 real requests, `metrics_report.sql` prints non-zero p50/p95 for capture / encode / ttft / total

---

## R6 — Capture, region and hotkeys (2–3 days)

| # | Task | Files |
|---|------|-------|
| 6.1 | Upgrade `xcap` to its latest version. Active window = the top-most non-minimized window on the cursor's monitor whose PID ≠ our PID; fall back to that monitor's display with a `status` note | `capture/macos.rs`, `capture/windows.rs` |
| 6.2 | Move `crop_frame` into `capture/mod.rs` (it's duplicated); clamp with checked math and return an error on an empty rect | `capture/mod.rs` |
| 6.3 | One selector window per monitor (`selector-{i}`), positioned at that monitor's origin, with `?display={i}` in the URL. Esc closes all of them | `trigger/region.rs`, `ui/selector/src/*` |
| 6.4 | The selector sends the rect in **CSS px** plus `devicePixelRatio`; Rust converts to physical px with the monitor's `scale_factor` (trust Rust's value, log a mismatch) | `RegionCanvas.tsx`, `ipc.rs`, `capture/mod.rs` |
| 6.5 | Alt+R goes through the orchestrator (`OrchMsg::OpenRegion`) so it cancels in-flight work. Delete `RegionController.open` | `trigger/*`, `lib.rs` |
| 6.6 | Debounce per hotkey: a `HashMap<HotkeyAction, Instant>` instead of one global | `trigger/hotkeys.rs` |
| 6.7 | macOS: set the selector windows to `NSWindowSharingNone` (via `objc2` on the `ns_window()` handle) so they don't appear in shares or captures. The panel stays visible, as the spec requires | `trigger/region.rs` |
| 6.8 | Hide the selector windows **before** capturing the region (await the hide, then wait one frame of ~16 ms) | `orchestrator/mod.rs` |

**Done when**
- [ ] Unit: a CSS rect at 2× DPR → the physical crop has the expected dims
- [ ] Manual checklist (recorded in the solution doc): region on a secondary Retina monitor gets the correct crop; Alt+A captures the front app, not the panel; Alt+A then Alt+S within 300 ms both fire

---

## R7 — Packaging and security (1 day)

| # | Task | Files |
|---|------|-------|
| 7.1 | Bundle `config/pipeline.toml` as a Tauri resource. Resolve the path in this order: `SCREEN_ASSISTANT_CONFIG` env → `app_config_dir()/pipeline.toml` (user override) → `resource_dir()/pipeline.toml`. Drop `CARGO_MANIFEST_DIR` from release builds | `config.rs`, `tauri.conf.json` |
| 7.2 | Startup with a bad or missing config → a setup error shown in the panel, not a panic | `lib.rs`, `ui/panel/src/Setup.tsx` |
| 7.3 | Single frontend dist: Vite builds to `ui/dist/panel` and `ui/dist/selector`, with `frontendDist: "../ui/dist"`, the panel window at `panel/index.html` and the selector at `selector/index.html` | `ui/*/vite.config.ts`, `tauri.conf.json` |
| 7.4 | Split capabilities and drop `core:default` (it already bundles window/webview/app permissions, so removing `core:window:default` alone changes nothing). `panel.json` = `core:event:default` (needed by `listen()`) + `ask_followup`, `feedback`, `get_history`, `open_permission_settings`. `selector.json` = `region_selected`, `cancel_region` only. Drop `global-shortcut:default`; hotkeys are registered from Rust. Check the exact permission IDs with `tauri permission ls` | `capabilities/*` |
| 7.5 | `dev_trigger` compiled only with `cfg(debug_assertions)`; hide the dev button in production | `ipc.rs`, `lib.rs`, `App.tsx` |
| 7.6 | CSP: `default-src 'self'; style-src 'self' 'unsafe-inline'; connect-src ipc: http://ipc.localhost`. Answers render as text only; if markdown is added later, sanitize it | `tauri.conf.json` |
| 7.7 | Windows: open Settings with `cmd /c start ms-settings:privacy-graphicscapture` (or `ShellExecuteW`) | `ipc.rs` |
| 7.8 | Keychain: if the env key differs from the keychain key, log a warning and prefer the env key for the session; never silently overwrite | `secrets.rs` |

**Done when**
- [ ] `cargo tauri build` → the `.app` launches from `/Applications` on a clean user account, and both windows load
- [ ] `tauri inspect` / manual check: the selector webview can't call `ask_followup`, and the panel can't call `region_selected`

---

## R8 — A real eval gate (2–3 days)

**Goal:** the gate exercises the same preprocessing, router and prompt as the app, and can actually fail.

| # | Task | Files |
|---|------|-------|
| 8.1 | New Rust binary `sa-eval`: for each golden PNG → preprocess → route → `build_messages_body` → JSONL of `{id, tier, body}`. This keeps a single implementation, so Python never re-implements routing | `src-tauri/src/bin/sa_eval.rs` |
| 8.2 | `run.py`: run `sa-eval`, send each body to the API (streaming, to record TTFT), and record ttft/total/tokens/$ | `evals/run.py` |
| 8.3 | Golden set: 20 PNGs to start (code, prose, dialog, math, dense UI, cut-off text), each label `{id, expected, must_contain[], must_not_contain[], expected_tier}` | `evals/golden/` |
| 8.4 | `judge.py`: an LLM judge (Sonnet tier) with a rubric (correct / partial / wrong, plus "admits cut-off"), at temperature 0, with the rubric in the prompt; plus the deterministic `must_contain` checks | `evals/judge.py` |
| 8.5 | `variants.py`: actually generate the variants (scale, crop inset, dark invert) with Pillow into a temp dir | `evals/variants.py` |
| 8.6 | Gate: fail if accuracy drops by more than 2 pts, p95 TTFT regresses by more than 15 %, tier-routing accuracy is below 90 %, **or `sha256(pipeline.toml)` ≠ `baseline.json.config_sha`** (a changed config forces a re-baseline) | `evals/run.py`, `evals/baseline.json` |
| 8.7 | An empty golden set **fails** the gate (no default of 1.0) | `evals/run.py` |
| 8.8 | *(needs git + a remote)* Make the gate runnable in CI with an API-key secret, on PRs that touch `config/`, `llm/`, `router.rs` or `preprocess/` | `.github/workflows/evals.yml` |

**Done when**
- [ ] Deleting `labels.jsonl` → the gate exits 1
- [ ] Editing `word_count_balanced` without re-baselining → the gate exits 1
- [ ] A baseline run is committed to `baseline.json` with real numbers

---

## R9 — Optional: real OCR (2–3 days)

The router's code and word-count rules are inert without OCR. It can be done after R3 because R3 makes routing safe without it.

| # | Task | Files |
|---|------|-------|
| 9.1 | macOS: `VNRecognizeTextRequest` (fast level) via `objc2-vision`, run on a blocking thread | `preprocess/ocr/macos.rs` |
| 9.2 | Windows: `Windows.Media.Ocr` via the `windows` crate | `preprocess/ocr/windows.rs` |
| 9.3 | Tune `ocr_timeout_ms` from metrics; 80 ms is likely too low for a full display at Vision's accurate level | `pipeline.toml` |

**Done when**
- [ ] OCR returns text on ≥ 90 % of the golden set within the timeout (p95 recorded)
- [ ] Router tier accuracy in R8 improves or holds

---

## R10 — Docs and truth-up (half a day)

| # | Task | Files |
|---|------|-------|
| 10.1 | Uncheck AC2/4/7/8 now. Re-tick each only with a link to the test or manual record that proves it | `docs/solutions/SCREEN-ASSISTANT.md` |
| 10.2 | AC9: reword to "host locked to api.anthropic.com (test: …)". AC10: reword to "real gate (R8)" | same |
| 10.3 | README: privacy section reflects `store_ocr`, the purge covers metrics, and the release config location | `README.md` |
| 10.4 | Add a sequence diagram of the new actor flow (from R1) | `BUILD_PLAN.md` or `docs/` |

---

## Order and parallelism

```mermaid
flowchart LR
  R0[R0 Compile] --> R1[R1 Actor]
  R0 --> R3[R3 Router]
  R0 --> R4[R4 LLM client]
  R0 --> R7[R7 Packaging]
  R1 --> R2[R2 Cache]
  R1 --> R5[R5 Storage]
  R1 --> R6[R6 Capture/Region]
  R3 --> R8[R8 Evals]
  R4 --> R8
  R3 --> R9[R9 OCR]
  R2 --> R10[R10 Docs]
  R5 --> R10
  R6 --> R10
  R7 --> R10
  R8 --> R10
```

- **Critical path:** R0 → R1 → R2/R6 → R10 (about 6–8 days with parallel workers).
- **Solo developer:** about 14–17 days for R0–R8 + R10, plus 2–3 for R9.
- **In parallel with R1:** R3, R4 and R7 touch separate files.
- **R4 and R1 must agree on** `TokenEvent` carrying timing (4.6) and on the `LlmBackend` trait (1.9). Land the trait first, inside R1.

## Risk notes

| Risk | Mitigation |
|------|------------|
| Rewriting the orchestrator causes regressions | R1's test suite with mocks lands *before* the rewrite is wired to Tauri |
| `xcap` doesn't expose the focused window reliably | Fall back to "top-most window on the cursor's monitor"; document it as a deviation |
| Full-display cache hit rate is close to 0 | Expected; measure it in R5 and keep the cache for region and window captures |
| LLM-judge noise lets the gate flap | Temperature 0, deterministic `must_contain` checks, a 2-pt tolerance, re-run on failure once |
| Changing models (4.9) shifts accuracy | Re-baseline in the same PR; the gate enforces it via `config_sha` |

# Screen Assistant

A small always-on-top answer panel (Tauri 2, macOS 13+ / Windows 10 2004+). Press a hotkey and the app captures
the screen (front window, display, or a region you drag), sends the image to Claude and streams the answer
into the panel. You can ask follow-up questions about the same screen without capturing again.

The panel and region selector are excluded from most screen shares and meeting captures
(macOS `NSWindowSharingType::None`, Windows `WDA_EXCLUDEFROMCAPTURE`). You still see the windows
locally; viewers in Zoom/Meet/Teams generally do not.

**Lab (synthetic proctor probes):** see [`research/proctor-lab/README.md`](research/proctor-lab/README.md). Run `cargo tauri dev --features proctor-lab` then `uv run python research/proctor-lab/run_lab.py --gate`.

## Hotkeys

| Hotkey | Action |
|--------|--------|
| **⌥A** (Alt+A) | Capture the front window (falls back to the display under the cursor) |
| **⌥B** (Alt+B) | Capture the whole display under the cursor |
| **⌥V** (Alt+V) | Verify: capture again and answer with the deep model, skipping the cache |
| **⌥R** (Alt+R) | Region: drag a rectangle on any monitor; Esc cancels |
| **⌥P** (Alt+P) | **Lock panel** to the main screen (toggle); stays on top and re-snaps if moved; press again to unlock |
| **⌥M** (Alt+M) | **MCQ**: capture display under cursor — answer is only the correct choice (panel hidden until the answer) |
| **⌥H** (Alt+H) | **HLD**: high-level layered component diagram (panel hidden until the answer) |
| **⌥L** (Alt+L) | **LLD**: modules, APIs, data model (panel hidden until the answer) |
| **⌥D** (Alt+D) | **DSA**: capture display — C++ solution + time/space complexity (panel hidden until the answer) |

The panel is pinned to the main monitor when shown; use **⌥P** to **lock** it there across displays and Spaces until you toggle off. Normally it also stays (top-right, always on top), even when you work on other displays. Each mode uses its own system prompt in `config/pipeline.toml` under `[modes.*]`.


A new hotkey press cancels whatever request is in flight. 👍 / 👎 in the panel records feedback; 👎 retries
the last answer once on a stronger model.

## First run

1. **Backend: Claude Code or API key.** With no API key set, the app answers through your locally installed
   Claude Code CLI (`claude -p`), using its own login and your plan's usage limits. Install `claude` and run
   `/login` once. Claude Code handles its token itself; the app never reads it. Expect about 1–3 s more latency
   per answer than the API. Choose explicitly with `[backend] kind = "auto" | "api" | "claude_code"` in
   `config/pipeline.toml`.

   **API key (optional, faster).** Enter your Anthropic API key in the panel; it is stored in the OS keychain (macOS Keychain /
   Windows Credential Manager). Alternatively, set `ANTHROPIC_API_KEY` in the environment before the first launch
   and it is saved to the keychain. If the env key and the keychain key differ, the env key is used for that
   session and a warning is logged; the keychain is never silently overwritten.
2. **macOS Screen Recording permission.** The first capture triggers the system prompt. If it was denied, the
   panel shows a setup screen with a button that opens *System Settings → Privacy & Security → Screen Recording*.
   Restart the app after granting it.

## Development

Prerequisites: Rust stable (via `rustup`), Node 20, and the Tauri CLI.

```bash
cargo install tauri-cli --version "^2" --locked
npm install --prefix ui            # one Vite multi-page app: ui/panel + ui/selector

# First start (once): full Rust compile — often 10–30 min on a cold machine.
cd src-tauri && CARGO_TARGET_DIR="$PWD/target" cargo tauri dev

# Day-to-day (few seconds after the first build):
npm run dev              # or ./scripts/dev-fast.sh
npm run dev:stop         # quit the Rust app (keeps Vite on :5173)
npm run dev:restart      # stop app + start again (fast incremental build)
npm run dev:full         # `cargo tauri dev --watch` when editing Rust often
```

**Cursor/sandbox `libsqlite3-sys` / `bindgen.rs` missing:** Cursor may set `CARGO_TARGET_DIR` to a
temp cache. Use `npm run dev` (not raw `npx tauri dev`), or run `./scripts/repair-cargo-target.sh` once.
Open the repo with `munna_bhai` as the workspace folder so `.vscode/settings.json` pins the local target.

`src-tauri/.cargo/config.toml` pins `target-dir` so every toolchain/engine shares the same
`src-tauri/target/` cache. `dev-fast.sh` reuses Vite on :5173 when it is already listening.

Optional faster linker (one-time): `brew install mold` and add to `~/.cargo/config.toml`:

```toml
[target.aarch64-apple-darwin]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=/opt/homebrew/bin/mold"]
```

Checks (the same ones CI runs on macOS and Windows):

```bash
npm run build --prefix ui
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Release build: `cd src-tauri && cargo tauri build` (the UI is built to `ui/dist/` first).

## Configuration

All tunables (models per tier, preprocessing, router thresholds, timeouts, cache TTL, DB retention) live in
[`config/pipeline.toml`](config/pipeline.toml), which the evals read too. The file is bundled with the app as a
resource. At startup the first file found wins:

1. `SCREEN_ASSISTANT_CONFIG` environment variable (absolute path)
2. `pipeline.toml` in the app config dir (user override), e.g. macOS
   `~/Library/Application Support/com.screenassistant.app/pipeline.toml`
3. The bundled resource (`config/pipeline.toml` inside the app bundle)
4. Debug builds only: the repo's `config/pipeline.toml`

A missing or invalid config shows a setup error in the panel instead of crashing.

## Privacy

- Screenshots are kept **in memory only** for the current request (and the follow-up after it). They are never
  written to disk.
- Images are sent **only to `api.anthropic.com`**. The host is locked in code (HTTPS, that host, no redirects);
  the webviews make no network requests at all (CSP `connect-src` allows only Tauri IPC).
- The local SQLite DB stores question and answer text (plus a one-line description of the screen) and latency
  metrics. OCR text is stored only if `db.store_ocr = true` (default `false`).
- Turns **and** metrics older than `db.purge_days` (default 7) are deleted at startup and every 24 h.
- DB location: the app data dir, e.g. macOS
  `~/Library/Application Support/com.screenassistant.app/screen-assistant.sqlite`, Windows
  `%APPDATA%\com.screenassistant.app\screen-assistant.sqlite`.

## Metrics

p50 / p95 per stage (capture, encode, ocr, ttft, total, …) per capture target over the last 7 days:

```bash
sqlite3 -header -column \
  "$HOME/Library/Application Support/com.screenassistant.app/screen-assistant.sqlite" \
  < scripts/metrics_report.sql
```

## Evals

A golden set of screenshots run through the app's own preprocessing, router and prompt, scored by deterministic
checks and an LLM judge. The gate fails on an accuracy drop, a TTFT regression, poor tier routing, or a changed
`pipeline.toml` without a re-baseline. See [`evals/README.md`](evals/README.md).

```bash
cd evals && uv sync && uv run python run.py --gate
```

CI runs the gate on PRs that touch `config/`, the LLM client, the router, preprocessing or `evals/`
(`.github/workflows/evals.yml`; skipped with a notice when the `ANTHROPIC_API_KEY` secret is absent).

## Architecture

```text
hotkeys (Rust) ──┐
panel IPC ───────┼─▶ orchestrator actor (one channel, never awaits slow work)
selector IPC ────┘        │  every request gets a req_id at trigger time
                          ▼
     spawn(capture) ─▶ spawn(preprocess: hash → cache? → WebP ‖ OCR) ─▶ route tier ─▶ spawn(LLM stream)
                          │ each stage reports back tagged with req_id; results for a stale req_id are dropped
                          ▼
     panel ◀── request:start{req_id} / status / answer:delta / answer:done / answer:error (emit_to "panel")
```

- **Actor + `req_id`.** A new trigger cancels the in-flight request (cancellation token) and starts a new id. The
  panel adopts an id only from `request:start` and ignores events for any other id.
- **Cache.** Keyed by an `xxh3` hash of the exact full-resolution pixels plus the tier, so a hit is always the same
  screen. Hits skip encoding and the LLM. Verify (⌥V) bypasses the cache; follow-ups and escalated answers are not
  cached.
- **Tier routing.** Fast / balanced / deep models chosen from OCR signals (code, word count, dense image); verify
  forces deep. Without OCR text the router picks fast.
- **Escalation.** 👎, or an answer containing an uncertainty phrase (`router.escalate_phrases`), retries once at the
  next tier and replaces the cached answer.
- **Hardening.** Retries only before the first response byte (429/5xx/connect), idle and total timeouts, per-window
  IPC capabilities (the selector can only report or cancel a region), strict CSP.

## Known limitations

- Windows OCR is not implemented (stub returns no text), so on Windows the router always picks fast unless you
  press ⌥V.
- The Windows build is checked in CI but not verified by hand on a real machine.
- Mixed-DPI multi-monitor setups: the region is mapped to a monitor by looking up the monitor that contains the
  selection's centre; a selection spanning two monitors is cropped to that one.
- Full-display cache hits are rare (the menu-bar clock changes the pixels); the cache mainly helps region and
  window captures.

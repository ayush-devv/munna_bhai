# Screen Assistant

Visible answer panel (Tauri 2) for hotkey screen capture → Claude streaming.

## Prerequisites

- Rust stable, Node 20+, `npm install` in `ui/`
- macOS 13+ or Windows 10 2004+
- `ANTHROPIC_API_KEY` in env on first run (stored in OS keychain)

## Dev

```bash
cd ui && npm install && npm install --prefix panel && npm install --prefix selector
export ANTHROPIC_API_KEY=sk-...
cd src-tauri && cargo tauri dev   # requires cargo-tauri CLI
```

Hotkeys: **Alt+A** active display, **Alt+S** display, **Alt+V** verify (deep tier), **Alt+R** region selector.

## Config

Single source: [`config/pipeline.toml`](config/pipeline.toml) (shared with `evals/run.py`).

## Evals

```bash
cd evals && uv run python run.py --gate
```

## Privacy

Frames stay in memory for one request; SQLite stores text-only turns. API host locked to `api.anthropic.com`.
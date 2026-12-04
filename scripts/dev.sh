#!/usr/bin/env bash
# One-command dev launcher: starts the Vite UI and the Tauri app; Ctrl+C stops both.
#   ./scripts/dev.sh            (uses Claude Code login when no API key is set)
#   ./scripts/dev.sh --release  (optimized build)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RUST_BIN="$HOME/.local/share/rust-1.96.1/bin"
[ -d "$RUST_BIN" ] && export PATH="$RUST_BIN:$PATH"

# Stop leftovers from an earlier run.
pkill -f "target/(debug|release)/screen-assistant" 2>/dev/null || true
pkill -f "vite --port 5173" 2>/dev/null || true

# Use the Claude Code login rather than an API key from this shell.
unset ANTHROPIC_API_KEY

cd "$ROOT/ui"
[ -d node_modules ] || npm install
npm run dev >/tmp/screen-assistant-vite.log 2>&1 &
VITE_PID=$!
trap 'kill $VITE_PID 2>/dev/null || true' EXIT INT TERM

printf 'Starting UI'
for _ in $(seq 1 60); do
  if curl -s -o /dev/null http://localhost:5173/; then echo " ready"; break; fi
  if ! kill -0 $VITE_PID 2>/dev/null; then
    echo; echo "Vite failed to start:"; cat /tmp/screen-assistant-vite.log; exit 1
  fi
  printf '.'; sleep 0.5
done

cd "$ROOT/src-tauri"
cargo run --bin screen-assistant "$@"

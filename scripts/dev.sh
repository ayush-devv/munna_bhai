#!/usr/bin/env bash
# One-command dev launcher: starts the Vite UI and the Tauri app; Ctrl+C stops both.
#   ./scripts/dev.sh            (uses Claude Code login when no API key is set)
#   ./scripts/dev.sh --release  (optimized build)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=ensure-cargo-target.sh
source "$ROOT/scripts/ensure-cargo-target.sh"

UI_PORT="${SCREEN_ASSISTANT_UI_PORT:-5173}"
export SCREEN_ASSISTANT_UI_PORT="$UI_PORT"
VITE_LOG="${SCREEN_ASSISTANT_VITE_LOG:-/tmp/screen-assistant-vite.log}"

RUST_BIN="$HOME/.local/share/rust-1.96.1/bin"
[ -d "$RUST_BIN" ] && export PATH="$RUST_BIN:$PATH"

pkill -f "target/(debug|release)/screen-assistant" 2>/dev/null || true
pkill -f "vite --port ${UI_PORT}" 2>/dev/null || true

unset ANTHROPIC_API_KEY

cd "$ROOT/ui"
[ -d node_modules ] || npm install
npm run dev >"$VITE_LOG" 2>&1 &
VITE_PID=$!
trap 'kill $VITE_PID 2>/dev/null || true' EXIT INT TERM

# Vite MPA has no site root — do not use curl -f on /. Port listen is enough.
vite_listening() {
  lsof -iTCP:"$UI_PORT" -sTCP:LISTEN >/dev/null 2>&1
}

printf 'Starting UI'
for _ in $(seq 1 60); do
  if vite_listening; then
    echo " ready (localhost:${UI_PORT})"
    break
  fi
  if ! kill -0 "$VITE_PID" 2>/dev/null; then
    echo
    echo "Vite failed to start (log: $VITE_LOG):"
    cat "$VITE_LOG"
    exit 1
  fi
  printf '.'
  sleep 0.5
done
if ! vite_listening; then
  echo
  echo "Vite not listening on :$UI_PORT (log: $VITE_LOG)"
  tail -20 "$VITE_LOG" || true
  exit 1
fi

cd "$ROOT/src-tauri"
echo "CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
if [[ "${1:-}" == "--release" ]]; then
  shift
  exec cargo run --release --bin screen-assistant "$@"
fi
exec cargo run --bin screen-assistant "$@"
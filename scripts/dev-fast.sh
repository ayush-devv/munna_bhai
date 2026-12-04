#!/usr/bin/env bash
# Fast dev: reuse Vite, incremental `cargo build`, run the debug binary directly.
# Use `./scripts/dev-fast.sh --watch` (or `npm run dev:full`) for `cargo tauri dev` hot-reload.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=ensure-cargo-target.sh
source "$ROOT/scripts/ensure-cargo-target.sh"

UI_PORT="${SCREEN_ASSISTANT_UI_PORT:-5173}"
BIN="$CARGO_TARGET_DIR/debug/screen-assistant"
TAURI_SKIP='{"build":{"beforeDevCommand":"","beforeBuildCommand":""}}'

WATCH=false
EXTRA=()
for arg in "$@"; do
  if [[ "$arg" == "--watch" ]]; then
    WATCH=true
  else
    EXTRA+=("$arg")
  fi
done

vite_listening() {
  lsof -iTCP:"$UI_PORT" -sTCP:LISTEN >/dev/null 2>&1
}

start_vite() {
  echo "starting vite on :$UI_PORT ..."
  npm run dev --prefix "$ROOT/ui" &
  local i
  for i in $(seq 1 60); do
    vite_listening && return 0
    sleep 0.25
  done
  echo "error: vite did not bind to :$UI_PORT" >&2
  exit 1
}

if ! vite_listening; then
  start_vite
else
  echo "reusing vite on :$UI_PORT"
fi

cd "$ROOT/src-tauri"

if $WATCH; then
  export TAURI_CLI_NO_DEV_SERVER_WAIT=1
  if cargo tauri --version >/dev/null 2>&1; then
    exec cargo tauri dev --no-dev-server-wait -c "$TAURI_SKIP" "${EXTRA[@]}"
  fi
  exec npx --yes @tauri-apps/cli@2 dev --no-dev-server-wait -c "$TAURI_SKIP" "${EXTRA[@]}"
fi

if [[ ! -x "$BIN" ]]; then
  echo "first run: building screen-assistant (can take many minutes) ..."
fi
echo "CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
cargo build --bin screen-assistant

echo "launching $BIN"
exec "$BIN" "${EXTRA[@]}"
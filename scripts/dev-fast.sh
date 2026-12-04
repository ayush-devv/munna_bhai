#!/usr/bin/env bash
# Fast dev: reuse Vite, incremental `cargo build`, run the debug binary directly.
# Use `./scripts/dev-fast.sh --watch` (or `npm run dev:full`) for `cargo tauri dev` hot-reload.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=ensure-cargo-target.sh
source "$ROOT/scripts/ensure-cargo-target.sh"

UI_PORT="${SCREEN_ASSISTANT_UI_PORT:-5173}"
export SCREEN_ASSISTANT_UI_PORT="$UI_PORT"
BIN="$CARGO_TARGET_DIR/debug/screen-assistant"
TAURI_SKIP='{"build":{"beforeDevCommand":"","beforeBuildCommand":""}}'
PANEL_URL="http://127.0.0.1:${UI_PORT}/panel/index.html"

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

vite_ready() {
  local code
  code=$(curl -s -o /dev/null -w "%{http_code}" "$PANEL_URL" 2>/dev/null || echo "000")
  [[ "$code" == "200" ]]
}

start_vite() {
  echo "starting vite on :$UI_PORT ..."
  npm run dev --prefix "$ROOT/ui" &
  local i
  for i in $(seq 1 80); do
    if vite_ready; then
      echo "vite ready at $PANEL_URL"
      return 0
    fi
    sleep 0.25
  done
  echo "error: vite did not serve $PANEL_URL" >&2
  exit 1
}

if vite_ready; then
  echo "reusing vite at $PANEL_URL"
elif vite_listening; then
  echo "waiting for vite to serve panel ..."
  for _ in $(seq 1 40); do vite_ready && break; sleep 0.25; done
  vite_ready || { echo "error: vite up but $PANEL_URL not ready" >&2; exit 1; }
else
  start_vite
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
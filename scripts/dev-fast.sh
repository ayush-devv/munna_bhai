#!/usr/bin/env bash
# Fast dev start after the first full `cargo tauri dev` / `cargo build`.
# - Pins CARGO_TARGET_DIR so Cursor/sandbox does not force a cold rebuild.
# - Reuses Vite on :5173; skips Tauri's beforeDevCommand when it is already up.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/src-tauri/target}"
UI_PORT="${SCREEN_ASSISTANT_UI_PORT:-5173}"
TAURI_CONFIG='{"build":{"beforeDevCommand":"","beforeBuildCommand":""}}'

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

export TAURI_CLI_NO_DEV_SERVER_WAIT=1
cd "$ROOT/src-tauri"

if command -v cargo >/dev/null 2>&1 && cargo tauri --version >/dev/null 2>&1; then
  exec cargo tauri dev --no-dev-server-wait -c "$TAURI_CONFIG" "$@"
fi

exec npx --yes @tauri-apps/cli@2 dev --no-dev-server-wait -c "$TAURI_CONFIG" "$@"
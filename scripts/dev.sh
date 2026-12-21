#!/usr/bin/env bash
# One-command dev launcher: starts the Vite UI and the Tauri app; Ctrl+C stops both.
#
#   ./scripts/dev.sh              proctor-lab stealth + mock LLM (no Anthropic egress)
#   ./scripts/dev.sh --real-llm   same stealth, real Claude Code / API backend
#   ./scripts/dev.sh --release  optimized build (still uses proctor-lab feature)
set -euo pipefail

export SCREEN_ASSISTANT_FORCE_HOTKEYS=1
# Optional loopback companion (see research/proctor-lab/COMPANION_AND_LOCKDOWN.md):
# export SCREEN_ASSISTANT_COMPANION=auto
# export SCREEN_ASSISTANT_COMPANION_TOKEN="$(openssl rand -hex 16)"

export PATH="$HOME/.local/bin:$PATH"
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

# Optional: long-lived Claude Code token (`claude setup-token`). Screen Assistant runs
# `claude -p`; child processes inherit CLAUDE_CODE_OAUTH_TOKEN when set here or in the shell.
for _oauth_env in \
  "$HOME/.screen-assistant/claude_oauth.env" \
  "$HOME/.config/screen-assistant/claude_oauth.env"; do
  if [[ -f "$_oauth_env" ]]; then
    set -a
    # shellcheck source=/dev/null
    source "$_oauth_env"
    set +a
    echo "LLM auth: Claude Code OAuth token from $_oauth_env"
    break
  fi
done

RELEASE=false
CARGO_EXTRA=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --release)
      RELEASE=true
      shift
      ;;
    --real-llm)
      export SCREEN_ASSISTANT_REAL_LOCAL_LAB=1
      shift
      ;;
    *)
      CARGO_EXTRA+=("$1")
      shift
      ;;
  esac
done

cd "$ROOT/ui"
[ -d node_modules ] || npm install
npm run dev >"$VITE_LOG" 2>&1 &
VITE_PID=$!
trap 'kill $VITE_PID 2>/dev/null || true' EXIT INT TERM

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
cd "$ROOT/src-tauri"
echo "CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
echo "proctor-lab: blank title, skip taskbar, share exclude, ldb hotkey defer"
echo "Launch: cargo tauri dev (Screen Assistant.app — needed for macOS Screen Recording)"
if [[ "${SCREEN_ASSISTANT_REAL_LOCAL_LAB:-}" == "1" ]]; then
  echo "LLM: real (Claude Code / API per pipeline.toml)"
else
  echo "LLM: mock (no Anthropic egress); use --real-llm for real answers"
fi

TAURI_SKIP='{"build":{"beforeDevCommand":"","beforeBuildCommand":""}}'
export TAURI_CLI_NO_DEV_SERVER_WAIT=1
TAURI_CMD=(tauri dev --features proctor-lab --no-dev-server-wait -c "$TAURI_SKIP")
if $RELEASE; then
  TAURI_CMD+=(--release)
fi
if cargo tauri --version >/dev/null 2>&1; then
  if ((${#CARGO_EXTRA[@]} > 0)); then
    exec cargo "${TAURI_CMD[@]}" "${CARGO_EXTRA[@]}"
  else
    exec cargo "${TAURI_CMD[@]}"
  fi
fi
if ((${#CARGO_EXTRA[@]} > 0)); then
  exec npx --yes @tauri-apps/cli@2 "${TAURI_CMD[@]}" "${CARGO_EXTRA[@]}"
else
  exec npx --yes @tauri-apps/cli@2 "${TAURI_CMD[@]}"
fi

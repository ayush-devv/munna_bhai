#!/usr/bin/env bash
# Stop Screen Assistant dev processes (Rust app; optionally Vite).
set -euo pipefail

UI_PORT="${SCREEN_ASSISTANT_UI_PORT:-5173}"

if pgrep -x screen-assistant >/dev/null 2>&1; then
  echo "stopping screen-assistant ..."
  pkill -x screen-assistant || true
  sleep 0.3
fi

if [[ "${1:-}" == "--all" ]] || [[ "${1:-}" == "--ui" ]]; then
  if lsof -iTCP:"$UI_PORT" -sTCP:LISTEN >/dev/null 2>&1; then
    echo "stopping vite on :$UI_PORT ..."
    lsof -tiTCP:"$UI_PORT" -sTCP:LISTEN | xargs kill 2>/dev/null || true
  fi
fi

echo "dev stopped"
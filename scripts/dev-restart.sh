#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
"$ROOT/scripts/dev-stop.sh"
exec "$ROOT/scripts/dev-fast.sh" "$@"
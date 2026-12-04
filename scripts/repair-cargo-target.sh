#!/usr/bin/env bash
# Fix libsqlite3-sys / bindgen.rs errors from a broken sandbox CARGO_TARGET_DIR.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=ensure-cargo-target.sh
source "$ROOT/scripts/ensure-cargo-target.sh"
cd "$ROOT/src-tauri"
echo "cleaning $CARGO_TARGET_DIR"
cargo clean
echo "rebuilding (debug) ..."
cargo build --bin screen-assistant
echo "done. use: npm run dev"
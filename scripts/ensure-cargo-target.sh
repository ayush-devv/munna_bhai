#!/usr/bin/env bash
# Cursor/sandbox sets CARGO_TARGET_DIR to a temp cache; that cache often breaks
# build-script OUT_DIR (e.g. libsqlite3-sys bindgen.rs). Always use repo target/.
if [[ -z "${ROOT:-}" ]]; then
  ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fi
LOCAL_TARGET="$ROOT/src-tauri/target"
if [[ "${CARGO_TARGET_DIR:-}" == *cursor-sandbox-cache* ]] || [[ "${CARGO_TARGET_DIR:-}" == *cursor*"/cargo-target"* ]]; then
  unset CARGO_TARGET_DIR
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$LOCAL_TARGET}"
export CARGO_BUILD_TARGET_DIR="$CARGO_TARGET_DIR"
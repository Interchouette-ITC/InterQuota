#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN_NAME="interquota-mcp${EXE_SUFFIX:-}"

if [[ -x "${CARGO_HOME:-$HOME/.cargo}/bin/${BIN_NAME}" ]]; then
  exec "${CARGO_HOME:-$HOME/.cargo}/bin/${BIN_NAME}" --transport stdio "$@"
fi

if command -v "${BIN_NAME}" >/dev/null 2>&1; then
  exec "${BIN_NAME}" --transport stdio "$@"
fi

cd "${ROOT}"
exec cargo run --quiet --locked -p interquota-mcp -- --transport stdio "$@"

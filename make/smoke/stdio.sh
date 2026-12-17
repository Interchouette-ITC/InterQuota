#!/usr/bin/env bash
# JSON-RPC stdio smoke: initialize + tools/list
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="${ROOT}/target/debug/interquota-mcp"
HOME_DIR="$(mktemp -d)"
OUT="$(mktemp)"
trap 'rm -rf "${HOME_DIR}" "${OUT}"' EXIT

export INTERQUOTA_HOME="${HOME_DIR}"

{
  printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"interquota-smoke","version":"0.0.0"}}}'
  printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/initialized"}'
  printf '%s\n' '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}'
} | "${BIN}" --transport stdio >"${OUT}" 2>/tmp/interquota-mcp-smoke.err || true

if ! grep -q '"tools"' "${OUT}"; then
  echo "stdio smoke: tools/list failed" >&2
  cat /tmp/interquota-mcp-smoke.err >&2 || true
  cat "${OUT}" >&2 || true
  exit 1
fi

for tool in list_providers list_accounts get_usage get_resets get_history usage_status; do
  if ! grep -q "\"name\":\"${tool}\"" "${OUT}"; then
    echo "stdio smoke: missing tool ${tool}" >&2
    exit 1
  fi
done

echo "stdio smoke ok"

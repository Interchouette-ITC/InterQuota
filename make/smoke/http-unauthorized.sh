#!/usr/bin/env bash
# HTTP smoke: unauthorized request is rejected
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="${ROOT}/target/debug/interquota-mcp"
TOKEN="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"
PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"

export INTERQUOTA_MCP_TOKEN="${TOKEN}"
export INTERQUOTA_MCP_BIND="127.0.0.1:${PORT}"

"${BIN}" --transport http >/tmp/interquota-mcp-http.log 2>&1 &
PID=$!
trap 'kill "${PID}" 2>/dev/null || true' EXIT

for _ in $(seq 1 50); do
  if curl -s -o /dev/null -w '%{http_code}' \
    -H "Host: 127.0.0.1:${PORT}" \
    "http://127.0.0.1:${PORT}/mcp" | grep -qE '401|405|400'; then
    break
  fi
  sleep 0.1
done

CODE="$(curl -s -o /dev/null -w '%{http_code}' \
  -H "Host: 127.0.0.1:${PORT}" \
  -H "Authorization: Bearer wrong-token" \
  -H "Content-Type: application/json" \
  -X POST "http://127.0.0.1:${PORT}/mcp" \
  -d '{}')"

if [[ "${CODE}" != "401" ]]; then
  echo "expected HTTP 401 for bad bearer, got ${CODE}" >&2
  cat /tmp/interquota-mcp-http.log >&2 || true
  exit 1
fi

echo "http unauthorized smoke ok"

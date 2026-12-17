#!/usr/bin/env bash
# Cheap regression: portable packaging must look for the shipped binary names.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
script="${root}/make/release/package.py"

python3 - "$script" <<'PY'
import ast
import sys
from pathlib import Path

source = Path(sys.argv[1]).read_text(encoding="utf-8")
tree = ast.parse(source)
names: set[str] | None = None
for node in tree.body:
    if isinstance(node, ast.Assign):
        for target in node.targets:
            if isinstance(target, ast.Name) and target.id == "BINARY_NAMES":
                value = ast.literal_eval(node.value)
                names = set(value)
expected = {"interquota", "interquota-mcp", "interquota-ui"}
if names != expected:
    raise SystemExit(f"BINARY_NAMES={names!r}, expected {expected!r}")
if "interquota-cli" in source:
    raise SystemExit("package.py still references interquota-cli")
print("package binary names ok")
PY

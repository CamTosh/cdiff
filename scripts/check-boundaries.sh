#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

fail=0

assert_not_dep() {
  local package="$1"
  local forbidden="$2"
  if cargo tree -p "$package" --depth 1 --prefix none 2>/dev/null \
    | awk '{print $1}' \
    | grep -qx "$forbidden"; then
    echo "boundary violation: $package must not depend on $forbidden" >&2
    fail=1
  fi
}

# Frontends must stay transport-only.
for frontend in sd-cli sd-http sd-mcp; do
  assert_not_dep "$frontend" sd-git
  assert_not_dep "$frontend" sd-lang
done

# The orchestrator must not know about transports or renderers.
for forbidden in sd-cli sd-http sd-mcp sd-format; do
  assert_not_dep sd-engine "$forbidden"
done

# The semantic core must stay independent from parsers, git and transports.
for forbidden in sd-lang sd-git sd-engine sd-format sd-cli sd-http sd-mcp; do
  assert_not_dep sd-core "$forbidden"
done

if [[ "$fail" -ne 0 ]]; then
  exit 1
fi

echo "dependency boundaries OK"

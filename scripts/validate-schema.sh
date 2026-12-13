#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# Keep npx out of a possibly root-owned ~/.npm cache in sandboxed environments.
export npm_config_cache="${TMPDIR:-/tmp}/cdiff-npm-cache"

npx --yes ajv-cli@5 validate --spec=draft2020 \
  -s docs/schema/request-v1.schema.json \
  -d examples/request-inline.json \
  -d examples/request-git.json

npx --yes ajv-cli@5 validate --spec=draft2020 \
  -s docs/schema/response-v1.schema.json \
  -d examples/response.json

npx --yes ajv-cli@5 validate --spec=draft2020 \
  -s docs/schema/refs-v1.schema.json \
  -d examples/refs.json

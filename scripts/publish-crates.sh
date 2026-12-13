#!/usr/bin/env bash
set -euo pipefail

# Publish in dependency order. crates.io needs a moment to expose each new
# version to the index before dependents can be verified.
CRATES=(
  sd-core
  sd-lang
  sd-git
  sd-engine
  sd-format
  cdiff
  cdiff-api
  cdiff-mcp
)

version="$(cargo metadata --no-deps --format-version 1 \
  | python3 -c 'import json,sys; print(json.load(sys.stdin)["packages"][0]["version"])')"

for crate in "${CRATES[@]}"; do
  status="$(curl -s -o /dev/null -w '%{http_code}' \
    -A 'cdiff-release/0.1' \
    "https://crates.io/api/v1/crates/${crate}/${version}")"
  if [[ "$status" == "200" ]]; then
    echo "skip ${crate} ${version}: already published"
    continue
  fi
  echo "publishing ${crate} ${version}"
  cargo publish -p "$crate" --locked
  sleep 20
done

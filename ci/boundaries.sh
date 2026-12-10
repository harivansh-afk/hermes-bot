#!/usr/bin/env bash
set -euo pipefail

# === 1. Compare each crate's dependencies with ci/boundaries.json ===
actual=$(cargo metadata --format-version 1 --no-deps --offline | jq -S '
  [.packages[] | {key: .name, value: ([.dependencies[] | select(.kind == null) | .name] | sort)}] | from_entries')
allowed=$(jq -S 'map_values(.deps | sort)' "$1")

if [[ "$actual" != "$allowed" ]]; then
  diff <(echo "$allowed") <(echo "$actual") || true
  echo "crate dependencies differ from ci/boundaries.json (left: allowed, right: actual)" >&2
  exit 1
fi

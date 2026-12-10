#!/usr/bin/env bash
set -euo pipefail

# === 1. Budgets ===
readonly RUNS=20
readonly MAX_MEDIAN_MS=200
readonly MAX_RSS_MIB=120
readonly MAX_BINARY_MIB=40

binary=$1
report=$(mktemp)
trap 'rm -f "$report"' EXIT

# === 2. Launch until the first frame, RUNS times ===
HERMES_BOT_EXIT_AFTER_FIRST_FRAME=1 hyperfine -N --runs "$RUNS" --export-json "$report" "$binary" >/dev/null

# === 3. Compare with the budgets ===
jq --argjson max_ms "$MAX_MEDIAN_MS" --argjson max_rss "$MAX_RSS_MIB" --argjson max_bin "$MAX_BINARY_MIB" \
  --argjson binary_bytes "$(wc -c <"$binary")" '
  .results[0].measurements as $m
  | {
      median_ms: ([$m[].time_wall_clock.value] | sort | .[length / 2 | floor] * 1000 | round),
      first_ms: ($m[0].time_wall_clock.value * 1000 | round),
      rss_mib: ([$m[].memory_peak_resident.value] | max / 1048576 | round),
      binary_mib: ($binary_bytes / 1048576 | round)
    }
  | ., (if .median_ms > $max_ms or .rss_mib > $max_rss or .binary_mib > $max_bin
        then error("over budget") else empty end)' "$report"

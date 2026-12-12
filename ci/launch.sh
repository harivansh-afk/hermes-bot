#!/usr/bin/env bash
set -euo pipefail

# === 1. Budgets ===
readonly RUNS=20
readonly MAX_MEDIAN_MS=200
readonly MAX_RSS_MIB=120
readonly MAX_BINARY_MIB=40

readonly CACHED_BOTS=50
readonly CACHED_ROWS=200

binary=$1
report=$(mktemp)
home=$(mktemp -d)
trap 'rm -rf "$report" "$home"' EXIT

# === 2. Seed a signed-in home with a cache of CACHED_BOTS bots and CACHED_ROWS rows each ===
support="$home/Library/Application Support/hermes-bot"
cache="$home/Library/Caches/hermes-bot"
mkdir -p "$support" "$cache/bots"
printf 'http://127.0.0.1:9' >"$support/server"
printf 2 >"$cache/schema_version"
jq -n --argjson bots "$CACHED_BOTS" '
  {selected: "bot-0", bots: [range($bots) | {profile: "bot-\(.)", name: "Bot \(.)",
    preview: "Cached preview \(.)", last_active_unix: 1796930000, stored_session: null, unread: false}]}' \
  >"$cache/roster.json"
for bot in $(seq 0 $((CACHED_BOTS - 1))); do
  jq -n --argjson rows "$CACHED_ROWS" '
    [range($rows) | {id: (. + 1), body: (if . % 2 == 0
      then {User: {submission_id: "s\(.)", text: "Cached question \(.) with a few more words in it."}}
      else {Assistant: {turn_id: "", segment: 0, streaming: false,
        text: "Cached answer \(.) with **markdown**, `code` and a second sentence to wrap."}} end)}]' \
    >"$cache/bots/$(printf '%s' "bot-$bot" | od -An -tx1 | tr -d ' \n').json"
done

# === 3. Sample steady state ===
if [[ ${2:-} == --idle ]]; then
  HOME="$home" "$binary" &
  pid=$!
  trap 'kill "$pid"; rm -rf "$report" "$home"' EXIT
  top -pid "$pid" -l 22 -s 1 -stats pid,cpu,mem,time >"$report" &
  sampler=$!
  metal_time() {
    ioreg -a -r -c AGXDeviceUserClient -d 1 | plutil -convert json -o - - |
      jq -er --arg owner "pid $pid," '[.[] | select(.IOUserClientCreator | startswith($owner)) | .AppUsage[] | select(.API == "Metal") | .accumulatedGPUTime] | add'
  }
  sleep 2
  start=$(metal_time)
  sleep 18
  end=$(metal_time)
  echo "metal_gpu_time_delta" "$((end - start))"
  wait "$sampler"
  awk -v pid="$pid" '$1 == pid && ++n > 2 {cpu += $2; mem=$3} END {if (n != 22) exit 1; print "idle_cpu_percent", cpu/(n-2), "memory", mem}' "$report"
  exit 0
fi

# === 4. Launch until the first frame, RUNS times ===
HOME="$home" HERMES_BOT_EXIT_AFTER_FIRST_FRAME=1 hyperfine -N --runs "$RUNS" --export-json "$report" "$binary" >/dev/null

# === 5. Fail when the app discarded the seeded cache ===
test -s "$cache/roster.json"

# === 6. Compare with the budgets ===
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

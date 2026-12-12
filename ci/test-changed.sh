#!/usr/bin/env bash
set -euo pipefail

if [[ ${1:-} == --plan && $# -gt 1 ]]; then
  exec python3 ci/plan.py "$@"
fi

base=$(git merge-base "${BASE_SHA:-origin/main}" HEAD)
changed=$({
  git diff --no-renames --name-only "$base"
  git ls-files --others --exclude-standard
} | sort -u)

render_hunks=
if [[ $changed == crates/hermes-ui/tests/render.rs ]]; then
  render_hunks=$(git diff -U0 "$base" -- "$changed" | sed -n '/^@@ /p')
fi

if [[ ${1:-} != --ci ]]; then
  export changed render_hunks
  exec python3 ci/plan.py "$@"
fi

tests=false
release=false
while IFS= read -r file; do
  case "$file" in
    docs/* | AGENTS.md | README.md | '') continue ;;
    crates/*/tests/* | fixtures/*) tests=true ;;
    crates/*/src/* | crates/*/assets/*)
      tests=true
      release=true
      ;;
    *) exec bash ci/check.sh ;;
  esac
done <<<"$changed"

if ! $tests; then
  echo "No code changes"
  exit 0
fi
nix build -L --no-link -f ci/pr.nix --argstr changed "$changed" --argstr render_hunks "$render_hunks" --arg release "$release"

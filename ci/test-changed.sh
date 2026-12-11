#!/usr/bin/env bash
set -euo pipefail

# === 1. Files changed against origin/main ===
base=$(git merge-base origin/main HEAD)
changed=$({
  git diff --name-only "$base"
  git ls-files --others --exclude-standard
} | sort -u)
if [[ -z "$changed" ]]; then
  echo "nothing changed against origin/main"
  exit 0
fi
echo "changed against origin/main:"
echo "  ${changed//$'\n'/$'\n'  }"

# === 2. Shared inputs run everything ===
shared=()
while read -r file; do
  if [[ $file =~ ^(fixtures/|nix/|Cargo\.toml$|Cargo\.lock$|flake\.nix$|flake\.lock$) ]]; then
    shared+=("$file")
  fi
done <<<"$changed"
if ((${#shared[@]})); then
  echo "running every test, because shared inputs changed: ${shared[*]}"
  echo "+ cargo test --workspace"
  exec cargo test --workspace
fi

# === 3. Crates that changed, or whose workspace dependencies did ===
plan=$(cargo metadata --format-version 1 --no-deps --offline | jq -r --arg changed "$changed" '
  .workspace_root as $root
  | ($changed | split("\n")) as $files
  | [.packages[] | {
      name,
      dir: (.manifest_path | ltrimstr($root + "/") | rtrimstr("Cargo.toml")),
      deps: [.dependencies[] | select(.path) | .name]
    }] as $pkgs
  | [$pkgs[] | select(.dir as $dir | any($files[]; startswith($dir))) | .name] as $seed
  | ([$seed | recurse(. as $s | [$s[], ($pkgs[] | select(any(.deps[]; IN($s[]))) | .name)] | unique | select(. != $s))] | last) as $affected
  | $pkgs[] | select(.name | IN($affected[]))
  | [.name, .dir, ([.deps[] | select(IN($affected[]))] | unique | join(" "))] | @tsv')
if [[ -z "$plan" ]]; then
  echo "no crate changed, so no tests run"
  exit 0
fi

# === 4. Decide and run ===
crates=()
ui_files=()
ui=false
while IFS=$'\t' read -r name dir deps; do
  own=$(grep -c "^$dir" <<<"$changed" || [[ $? == 1 ]])
  echo "$name: $own of its files changed${deps:+, and it depends on $deps}"
  if [[ $name != hermes-ui ]]; then
    crates+=(-p "$name")
    continue
  fi
  ui=true
  if [[ -z $deps ]]; then
    mapfile -t ui_files < <(grep "^$dir" <<<"$changed")
  fi
done <<<"$plan"

if ((${#crates[@]})); then
  echo "+ cargo test ${crates[*]}"
fi
if $ui; then
  echo "+ cargo test -p hermes-ui --lib"
  echo "+ cargo test -p hermes-ui --test render -- ${ui_files[*]:-(every section)}"
fi
if ((${#crates[@]})); then
  cargo test "${crates[@]}"
fi
if $ui; then
  cargo test -p hermes-ui --lib
  cargo test -p hermes-ui --test render -- "${ui_files[@]}"
fi

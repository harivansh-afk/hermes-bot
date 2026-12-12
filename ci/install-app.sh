#!/usr/bin/env bash
set -euo pipefail

app=/Applications/Hermes.app

validate() {
  local id
  id=$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist")
  if [[ -L $1 || $id != sh.harivan.hermes-bot || ! -x $1/Contents/MacOS/hermes-bot ]]; then
    echo "Refusing unexpected bundle: $1" >&2
    exit 1
  fi
}

cleanup() {
  if [[ -d $stage/previous && ! -e $app ]]; then
    mv "$stage/previous" "$app" || return 1
  fi
  rm -rf "$stage"
}

out=$(nix build .#hermes-bot --no-link --print-out-paths)
stage=$(mktemp -d /Applications/.hermes-bot.XXXXXXXX)
trap cleanup EXIT
ditto "$out/Applications/Hermes.app" "$stage/Hermes.app"
chmod -R u+w "$stage/Hermes.app"
validate "$stage/Hermes.app"
codesign --force --sign - "$stage/Hermes.app"
codesign --verify --strict "$stage/Hermes.app"
if [[ -e $app || -L $app ]]; then
  validate "$app"
  mv "$app" "$stage/previous"
fi
mv "$stage/Hermes.app" "$app"

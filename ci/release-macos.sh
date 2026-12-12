#!/usr/bin/env bash
set -euo pipefail

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
out=$(nix build .#hermes-bot --no-link --print-out-paths)
app="$stage/Hermes.app"
binary="$app/Contents/MacOS/hermes-bot"
image="$stage/Hermes.dmg"
ditto "$out/Applications/Hermes.app" "$app"
chmod -R u+w "$app"
iconv=$(otool -L "$binary" | awk '/^[[:space:]]+\/nix\/store\/.*\/libiconv\.2\.dylib / {print $1}')
if [[ -n $iconv ]]; then
  install_name_tool -change "$iconv" /usr/lib/libiconv.2.dylib "$binary"
fi
otool -L "$binary" | awk 'NR > 1 && $1 !~ /^\/(System\/Library|usr\/lib)\// {print "Unexpected dependency:", $1; exit 1}'
identity="Developer ID Application:"
codesign --force --options runtime --timestamp --sign "$identity" "$app"
codesign --verify --strict "$app"

xcrun swift ci/background.swift "$stage"
uvx dmgbuild==2.0.0 -s ci/dmg.py -D "stage=$stage" Hermes "$image"
hdiutil verify "$image"
mount="$stage/mounted"
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$image"
trap 'hdiutil detach "$mount"; rm -rf "$stage"' EXIT
codesign --verify --strict "$mount/Hermes.app"
[[ $(readlink "$mount/Applications") == /Applications ]]
hdiutil detach "$mount"
trap 'rm -rf "$stage"' EXIT
codesign --timestamp --sign "$identity" "$image"
xcrun notarytool submit "$image" --keychain-profile hermes --wait
xcrun stapler staple "$image"
xcrun stapler validate "$image"
spctl --assess --type open --context context:primary-signature "$image"
mv "$image" Hermes.dmg

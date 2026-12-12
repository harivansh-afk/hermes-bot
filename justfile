lock := if os() == "linux" { "flock /tmp/hb-cargo.lock " } else { "" }

[private]
default:
    @just --list

check:
    nix flake check -L

build:
    nix build .#hermes-bot

render *args:
    {{lock}}nix develop -c bash -c 'eval "$preCheck" && cargo test -p hermes-ui --test render -- {{args}}'

test-changed:
    {{lock}}nix develop -c bash -c 'eval "$preCheck" && ci/test-changed.sh'

app:
    #!/usr/bin/env bash
    set -euo pipefail
    out=$(nix build .#hermes-bot --no-link --print-out-paths)
    rm -rf /Applications/Hermes.app
    cp -R "$out/Applications/Hermes.app" /Applications/
    chmod -R u+w /Applications/Hermes.app

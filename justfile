[private]
default:
    @just --list

check:
    nix flake check -L

build:
    nix build .#hermes-bot

render *args:
    nix develop -c bash -c 'eval "$preCheck" && cargo test -p hermes-ui --test render -- {{args}}'

test-changed:
    nix develop -c bash -c 'eval "$preCheck" && ci/test-changed.sh'

set positional-arguments

lock := if os() == "linux" { "flock /tmp/hb-cargo.lock " } else { "" }

[private]
default:
    @just --list

check:
    nix flake check -L

build:
    nix build .#hermes-bot

render *args:
    {{lock}}nix develop -c bash -c 'eval "$preCheck" && cargo test -p hermes-ui --test render -- "$@"' _ "$@"

test-changed *args:
    {{lock}}nix develop -c bash -c 'eval "$preCheck" && python3 ci/plan.py "$@"' _ "$@"

[macos]
dev:
    nix develop .#hermes-bot -c cargo run --locked --bin hermes-bot

[macos]
app:
    bash ci/install-app.sh

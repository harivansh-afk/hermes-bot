[private]
default:
    @just --list

check:
    nix flake check -L

build:
    nix build .#hermes-bot

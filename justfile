[private]
default:
    @just --list

build:
    nix build .#hermes-bot

check:
    nix flake check -L

[private]
default:
    @just --list

check:
    nix flake check -L

#!/usr/bin/env bash
set -euo pipefail

nix flake check -L
nix flake check -L --system aarch64-darwin
nix shell nixpkgs#cargo nixpkgs#rustc nixpkgs#cargo-deny -c cargo deny check advisories

{ self, pkgs }:
let
  packages = self.packages.${pkgs.stdenv.hostPlatform.system};
in
{
  inherit (packages) hermes-bot;

  clippy = packages.hermes-bot.overrideAttrs (old: {
    pname = "hermes-bot-clippy";
    buildPhase = ''
      cargo fmt --all --check
      cargo clippy --workspace --all-targets --offline -- -D warnings
    '';
    doCheck = false;
    installPhase = ''
      touch "$out"
    '';
  });

  boundaries = packages.hermes-bot.overrideAttrs (old: {
    pname = "hermes-bot-boundaries";
    nativeBuildInputs = old.nativeBuildInputs ++ [
      pkgs.cargo-deny
      pkgs.jq
    ];
    buildPhase = ''
      bash ${./boundaries.sh} ${./boundaries.json}
      cargo deny --offline check licenses bans sources
    '';
    doCheck = false;
    installPhase = ''
      touch "$out"
    '';
  });
}

{
  self,
  pkgs,
  hermes-agent,
}:
let
  inherit (pkgs) lib;
  packages = self.packages.${pkgs.stdenv.hostPlatform.system};
  hermes = hermes-agent.packages.${pkgs.stdenv.hostPlatform.system}.minimal;
  check =
    name: files: tools: attrs:
    packages.hermes-bot.overrideAttrs (
      old:
      {
        pname = "hermes-bot-${name}";
        src = lib.fileset.toSource {
          root = ../.;
          fileset = lib.fileset.unions (
            [
              ../Cargo.toml
              ../Cargo.lock
            ]
            ++ files
          );
        };
        nativeBuildInputs = old.nativeBuildInputs ++ tools;
        postPatch = "";
        postInstall = "";
        installPhase = ''touch "$out"'';
      }
      // attrs
    );
in
{
  inherit (packages) hermes-bot;

  tests = check "tests" [ ../crates ../fixtures ] [ pkgs.python3 ] {
    dontBuild = true;
    doCheck = true;
    cargoTestFlags = [
      "--workspace"
      "--"
      "--nocapture"
    ];
    preCheck = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
      export LP_NUM_THREADS=1
      export RUST_TEST_THREADS=$NIX_BUILD_CORES
      export LD_LIBRARY_PATH=${lib.makeLibraryPath [ pkgs.vulkan-loader ]}
      export FONTCONFIG_FILE=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}
      export VK_DRIVER_FILES=${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json
      export HERMES_BIN=${hermes}/bin/hermes
      export HERMES_PYTHON=${hermes.hermesVenv}/bin/python3
      export HERMES_SRC=${hermes-agent}
      export SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt
      test -x "$HERMES_BIN" && test -x "$HERMES_PYTHON" && test -d "$HERMES_SRC" || exit 1
    '';
  };

  clippy = check "clippy" [ ../crates ../fixtures ../rustfmt.toml ../clippy.toml ] [ ] {
    buildPhase = ''
      cargo fmt --all --check
      cargo clippy --workspace --all-targets --offline -- -D warnings
    '';
  };

  boundaries =
    check "boundaries"
      [
        ../deny.toml
        (lib.fileset.fileFilter (
          file:
          builtins.elem file.name [
            "Cargo.toml"
            "lib.rs"
            "main.rs"
          ]
        ) ../crates)
      ]
      [
        pkgs.cargo-deny
        pkgs.jq
      ]
      {
        inherit (packages.hermes-bot) postPatch;
        buildPhase = ''
          bash ${./boundaries.sh} ${./boundaries.json}
          cargo deny --offline check licenses bans sources
        '';
      };
}

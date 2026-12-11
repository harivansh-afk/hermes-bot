{ hermes-agent, pkgs }:
let
  inherit (pkgs) lib;
  inherit (lib.importTOML ../Cargo.toml) workspace;
  toolchain = pkgs.rust-bin.stable."1.100.1".default;
  rustPlatform = pkgs.makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };
  hermes = hermes-agent.packages.${pkgs.stdenv.hostPlatform.system}.minimal;
in
{
  hermes-bot = rustPlatform.buildRustPackage {
    pname = "hermes-bot";
    inherit (workspace.package) version;
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [
        ../Cargo.toml
        ../Cargo.lock
        ../rustfmt.toml
        ../clippy.toml
        ../deny.toml
        ../crates
        ../fixtures
      ];
    };
    cargoLock.lockFile = ../Cargo.lock;
    nativeBuildInputs = [ pkgs.pkg-config ];
    buildInputs =
      lib.optionals pkgs.stdenv.hostPlatform.isLinux [
        pkgs.fontconfig
        pkgs.libxcb
        pkgs.libxkbcommon
        pkgs.vulkan-loader
        pkgs.wayland
      ]
      ++ lib.optionals pkgs.stdenv.hostPlatform.isDarwin [ pkgs.apple-sdk_26 ];
    cargoTestFlags = [
      "--"
      "--nocapture"
    ];
    preCheck = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
      export LD_LIBRARY_PATH=${lib.makeLibraryPath [ pkgs.vulkan-loader ]}
      export FONTCONFIG_FILE=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}
      export VK_DRIVER_FILES=${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json
      export HERMES_BIN=${hermes}/bin/hermes
      export HERMES_PYTHON=${hermes.hermesVenv}/bin/python3
      export HERMES_SRC=${hermes-agent}
      export SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt
    '';
    meta.mainProgram = "hermes-bot";
  };
}

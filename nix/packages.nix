{ pkgs }:
let
  inherit (pkgs) lib;
  inherit (lib.importTOML ../Cargo.toml) workspace;
  toolchain = pkgs.rust-bin.stable."1.100.1".default;
  rustPlatform = pkgs.makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };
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
    preCheck = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
      export LD_LIBRARY_PATH=${lib.makeLibraryPath [ pkgs.vulkan-loader ]}
      export FONTCONFIG_FILE=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}
      export VK_DRIVER_FILES=${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json
    '';
    meta.mainProgram = "hermes-bot";
  };
}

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
  icon =
    pkgs.runCommand "hermes-bot.icns"
      {
        nativeBuildInputs = [
          toolchain
          pkgs.librsvg
          pkgs.libicns
        ];
      }
      ''
        avatar=${../crates/hermes-avatar}
        rustc --edition 2024 -O --crate-type rlib --crate-name hermes_avatar "$avatar/src/lib.rs" --out-dir .
        rustc --edition 2024 -O --extern hermes_avatar=libhermes_avatar.rlib "$avatar/examples/dock_icon.rs" -o dock_icon
        for size in 16 32 48 128 256 512 1024; do
          ./dock_icon "$size" > "icon_$size.svg"
          rsvg-convert -w "$size" -h "$size" "icon_$size.svg" -o "icon_$size.png"
        done
        png2icns "$out" icon_*.png
      '';
  infoPlist = pkgs.writeText "Info.plist" (
    lib.generators.toPlist { escape = true; } {
      CFBundleName = "Hermes Bot";
      CFBundleDisplayName = "Hermes Bot";
      CFBundleIdentifier = "sh.harivan.hermes-bot";
      CFBundleExecutable = "hermes-bot";
      CFBundleIconFile = "hermes-bot";
      CFBundlePackageType = "APPL";
      CFBundleShortVersionString = workspace.package.version;
      CFBundleVersion = workspace.package.version;
      NSHighResolutionCapable = true;
    }
  );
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
    postInstall = lib.optionalString pkgs.stdenv.hostPlatform.isDarwin ''
      app="$out/Applications/Hermes Bot.app/Contents"
      mkdir -p "$app/MacOS" "$app/Resources"
      mv "$out/bin/hermes-bot" "$app/MacOS/hermes-bot"
      ln -s "$app/MacOS/hermes-bot" "$out/bin/hermes-bot"
      cp ${infoPlist} "$app/Info.plist"
      cp ${icon} "$app/Resources/hermes-bot.icns"
    '';
    meta.mainProgram = "hermes-bot";
  };
}

{ pkgs }:
let
  inherit (pkgs) lib;
  inherit (lib.importTOML ../Cargo.toml) workspace;
  crates = builtins.attrNames (builtins.readDir ../crates);
  testPaths = lib.concatMap (
    name:
    let
      manifest = lib.importTOML ../crates/${name}/Cargo.toml;
    in
    map (test: "crates/${name}/${test.path or "tests/${test.name}.rs"}") (manifest.test or [ ])
  ) crates;
  toolchain = pkgs.rust-bin.stable."1.100.1".default;
  rustPlatform = pkgs.makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };
  avatar = lib.fileset.toSource {
    root = ../crates/hermes-avatar;
    fileset = lib.fileset.unions [
      ../crates/hermes-avatar/src
      ../crates/hermes-avatar/examples/dock_icon.rs
    ];
  };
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
        avatar=${avatar}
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
      CFBundleName = "Hermes";
      CFBundleDisplayName = "Hermes";
      LSMinimumSystemVersion = "14.0";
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
        (lib.fileset.fileFilter (file: file.name == "Cargo.toml") ../crates)
        (lib.fileset.unions (map (name: ../crates/${name}/src) crates))
        ../crates/hermes-ui/assets
      ];
    };
    cargoLock.lockFile = ../Cargo.lock;
    buildType = "app";
    checkType = "release";
    postPatch = lib.concatMapStrings (path: ''
      mkdir -p ${lib.escapeShellArg (dirOf path)}
      touch ${lib.escapeShellArg path}
    '') testPaths;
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
    doCheck = false;
    postInstall = lib.optionalString pkgs.stdenv.hostPlatform.isDarwin ''
      app="$out/Applications/Hermes.app/Contents"
      mkdir -p "$app/MacOS" "$app/Resources"
      mv "$out/bin/hermes-bot" "$app/MacOS/hermes-bot"
      ln -s "$app/MacOS/hermes-bot" "$out/bin/hermes-bot"
      cp ${infoPlist} "$app/Info.plist"
      cp ${icon} "$app/Resources/hermes-bot.icns"
    '';
    meta.mainProgram = "hermes-bot";
  };
}

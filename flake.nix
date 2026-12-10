{
  description = "hermes-bot: native macOS client for Hermes Agent bots";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  inputs.rust-overlay.url = "github:oxalica/rust-overlay";
  inputs.rust-overlay.inputs.nixpkgs.follows = "nixpkgs";

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      ...
    }:
    let
      systems = [
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );
    in
    {
      packages = forAllSystems (
        pkgs:
        let
          packages = import ./nix/packages.nix { inherit pkgs; };
        in
        packages // { default = packages.hermes-bot; }
      );

      checks = forAllSystems (pkgs: import ./ci { inherit self pkgs; });

      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);
    };
}

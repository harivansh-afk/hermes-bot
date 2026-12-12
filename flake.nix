{
  description = "hermes-bot: native macOS client for Hermes Agent bots";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    hermes-agent.url = "github:NousResearch/hermes-agent/v1.0.0";
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      hermes-agent,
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

      checks = forAllSystems (pkgs: import ./ci { inherit self pkgs hermes-agent; });

      devShells = forAllSystems (pkgs: {
        default = self.checks.${pkgs.stdenv.hostPlatform.system}.tests;
      });

      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);
    };
}

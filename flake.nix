{
  description = "hermes-bot: native macOS client for Hermes Agent bots";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  inputs.rust-overlay.url = "github:oxalica/rust-overlay";
  inputs.rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
  inputs.hermes-agent.url = "github:NousResearch/hermes-agent/v1.0.0";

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
          packages = import ./nix/packages.nix { inherit hermes-agent pkgs; };
        in
        packages // { default = packages.hermes-bot; }
      );

      checks = forAllSystems (pkgs: import ./ci { inherit self pkgs; });

      formatter = forAllSystems (pkgs: pkgs.nixfmt-tree);
    };
}

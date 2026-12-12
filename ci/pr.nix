{
  changed,
  release,
  render_hunks ? "",
}:
let
  flake = builtins.getFlake "git+file://${toString ../.}";
  checks =
    system:
    [
      system.boundaries
      (system.tests.overrideAttrs {
        inherit changed render_hunks;
        inherit (system.clippy) src;
        checkPhase = ''
          runHook preCheck
          export RUST_TEST_THREADS=$NIX_BUILD_CORES
          cargo fmt --all --check
          python3 ${./plan.py} --ci
        '';
      })
    ]
    ++ (if release then [ system.hermes-bot ] else [ ]);
in
builtins.concatMap checks (builtins.attrValues flake.checks)

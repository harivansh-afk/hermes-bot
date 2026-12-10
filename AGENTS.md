# hermes-bot

`hermes-bot` is a native macOS client for the bots of a self-hosted Hermes Agent, written in Rust on GPUI. `docs/design.md` documents the architecture and every boundary.

## Layout

- `crates/` is a Cargo workspace.
  - `hermes-proto`: wire types and the connection state machine. No I/O.
  - `hermes-core`: the pure reducer and the presentation rules.
  - `hermes-avatar`: shape outlines, colours and `pose(state, seed, t)`. No drawing.
  - `hermes-net`: the WebSocket and REST client. The only crate that talks to Hermes.
  - `hermes-cache`: the cache directory.
  - `hermes-ui`: GPUI views, `tokens.rs` and the avatar painter.
  - `hermes-bot`: the `.app` binary.
  - `xtask`: contract check and fixture recording.
- `fixtures/` holds event traces recorded from a real Hermes and their golden rows.
- `reference/` holds measurements taken from the Grok Bot app and xAI's design post.
- `hermes.lock` pins the Hermes release the client targets.
- `ci/` holds the `nix flake check` checks. `nix/packages.nix` builds the app.

## Rules

- Zero comments in `.rs`, `.nix`, `.yml` and `.json` files. Shell scripts may keep shebangs and `# ===` numbered section headers.
- `hermes-ui` depends on `hermes-core`, `hermes-avatar` and `gpui-kit` only. It never names a JSON-RPC method, a socket or a file path.
- `hermes-core` never reads a clock, a socket or a file. Time and data arrive as `CoreInput`.
- A crate depends only on the crates `ci/boundaries.json` lists for it. To add a dependency, edit that file in the same PR.
- `hermes-proto`, `hermes-core` and `hermes-avatar` perform no I/O. Their `clippy.toml` files disallow the APIs.
- Take GPUI only through the `gpui-kit` re-export.
- No `tokio`, no SQLite, no agent logic, and no change to Hermes.
- Ship no xAI image, outline or code. Files under `reference/` are measurements and are not compiled into the app.
- The session token lives in the Keychain. It never enters a log, an error string, a fixture or the cache.
- A new wire type needs a recorded frame in `fixtures/` that decodes into it.
- Run `just check` (`nix flake check -L`) before pushing or opening a PR.

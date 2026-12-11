# Architecture

`docs/design.md` explains the design. This file says where things live.

- Wire types, handshake, heartbeat, replay and backoff: `crates/hermes-proto`.
- The reducer, transcript rows, prompt queue, outbox and presentation rules: `crates/hermes-core`.
- Avatar outlines, colours and `pose(state, seed, t)`: `crates/hermes-avatar`.
- The WebSocket pump: `crates/hermes-net`.
- The cache directory: `crates/hermes-cache`.
- Views, `tokens.rs` and the avatar painter: `crates/hermes-ui`.
- The `.app`, Keychain and wiring: `crates/hermes-bot`. The wiring is `src/app.rs`, the menu bar is `src/menu.rs`, the Dock tile is `src/dock.rs`, and the Keychain calls are in `src/main.rs`.
- The isolated Hermes launcher and the shared test harness: `fixtures/record.py` and `fixtures/harness.rs`.
- What each crate may depend on: `ci/boundaries.json`.

## Invariants

- `hermes-proto`, `hermes-core` and `hermes-avatar` perform no I/O and read no clock.
- `hermes-ui` reaches Hermes only through `hermes-core`.
- `Session` is keyed by session, so a bot can hold more than one chat. `Client` holds one chat per bot today.
- A view never makes a protocol decision. It reports an intent through a callback, and `Client` decides.
- Hermes owns all durable state. Deleting the cache loses nothing.

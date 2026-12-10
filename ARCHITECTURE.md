# Architecture

`docs/design.md` explains the design. This file says where things live.

- Wire types, handshake, heartbeat, replay and backoff: `crates/hermes-proto`.
- The reducer, transcript rows, prompt queue, outbox and presentation rules: `crates/hermes-core`.
- Avatar outlines, colours and `pose(state, seed, t)`: `crates/hermes-avatar`.
- The WebSocket and REST client: `crates/hermes-net`.
- The cache directory: `crates/hermes-cache`.
- Views, `tokens.rs` and the avatar painter: `crates/hermes-ui`.
- The `.app`, Keychain and wiring: `crates/hermes-bot`.
- What each crate may depend on: `ci/boundaries.json`.

## Invariants

- `hermes-proto`, `hermes-core` and `hermes-avatar` perform no I/O and read no clock.
- `hermes-ui` reaches Hermes only through `hermes-core`.
- `hermes-core` keys its state by session, so a bot can hold more than one chat.
- Hermes owns all durable state. Deleting the cache loses nothing.

# Design

`hermes-bot` is a native macOS client for the bots of one self-hosted Hermes Agent. It is written in Rust on GPUI. It copies the interaction design of xAI's Grok Bot desktop app and draws every asset itself.

## What Hermes owns

Hermes owns every piece of durable state: profiles, sessions, transcripts, memory, tools, routines and queued prompts. A turn keeps running on the server when no client is connected. The client holds a cache that can be deleted at any time and rebuilt from Hermes.

The client contains no agent logic. It does not patch or fork Hermes. It targets the Hermes release pinned in `hermes.lock`.

A bot is a Hermes profile. Its chat is the profile's session titled `Bot Chat`, which `session.create` with `title: "Bot Chat"` resolves or creates. Hermes Desktop uses the same session, so both apps show the same history.

## The problem

The gateway sends an ordered event stream per session. The app must turn that stream into a view that paints at 120 Hz, and it must keep order and row identity across disconnects.

One pure reducer sits between the wire and GPUI. Decoded frames, reconnect snapshots and user intents go in. Rows ready to paint and effects to run come out. Every other crate exists to feed the reducer or to act on its output.

## Crates

- `hermes-proto` holds the wire types for the calls and events the app uses, and the connection state machine: handshake, heartbeat, replay watermarks and backoff. It performs no I/O. It depends on `serde`, `serde_json` and `thiserror`.
- `hermes-core` holds the reducer. It owns the roster, transcript rows, prompt queue, outbox, attention state, and the presentation rules. It depends on `hermes-proto`. It never reads a clock, a socket or a file. Time arrives as an input.
- `hermes-avatar` holds the avatar engine: shape outlines, colours, and `pose(state, seed, t)`. It depends on nothing of ours and performs no drawing.
- `hermes-net` is the only crate that talks to Hermes. It runs one WebSocket and a REST client on the GPUI executor through `smol`. It depends on `hermes-proto`.
- `hermes-cache` reads and writes the cache directory. It depends on `hermes-core`.
- `hermes-ui` holds the GPUI views, the theme in `tokens.rs`, and the avatar painter. It depends on `hermes-core`, `hermes-avatar` and `gpui-kit`. It takes GPUI only through the `gpui-kit` re-export.
- `hermes-bot` is the `.app`. It reads the token from the Keychain, wires the crates together, and owns menus.
- `xtask` checks the hand-written wire types against the pinned contract and records fixtures.

Two checks enforce these boundaries.

- `ci/boundaries.json` lists what each crate owns and the exact set of crates it may depend on. `ci/boundaries.sh` compares that list with `cargo metadata` and fails on any difference, so adding a dependency is a visible edit to that file.
- `hermes-proto`, `hermes-core` and `hermes-avatar` each carry a `clippy.toml` that disallows the clock, the filesystem, sockets, processes, threads and the environment.

## The reducer interface

`hermes-core` exposes one function, `step(&mut Core, CoreInput) -> Vec<CoreEffect>`, and a read model.

- `CoreInput` carries connection state changes, `gateway.ready`, RPC replies, gateway events with their `(replay_epoch, seq)`, server requests, fetched media, a `UserIntent`, and a clock tick.
- `UserIntent` is the complete set of things the UI can ask for, such as `SelectBot`, `SendPrompt`, `InterruptTurn`, `AnswerApproval` and `UpdateBotMeta`.
- `CoreEffect` is the complete set of things the core can ask for: a WebSocket call, a reply to a server request, a REST call, a media fetch, a cache write, a stream delta for one row, a toast, and opening a URL.

The read model gives the UI a connection banner, the roster as `BotSummary` values, and for the active bot a flat list of `TranscriptRow` values with stable `RowId`s. Each bot carries a revision counter, so a view repaints only when its bot changed.

Streaming text does not pass through the row list. The core emits `StreamDelta { profile, row_id, text }` and the UI appends it to that row's `TextViewState`, which reparses only the last markdown block.

## Connection

The app opens one socket to `/api/ws` and authenticates with `?token=<session token>` and no subprotocol. This is how Hermes Desktop connects in session-token mode. The socket is host-scoped, so every call names its bot in the `profile` parameter.

After `gateway.ready` the app sends `client.hello` with `server_requests: true` and its per-session watermarks. It pings every 15 s and treats 45 s of silence as a dead socket. It reconnects with full-jitter backoff from 300 ms to 15 s.

After a reconnect the core calls `session.events.since` for each attached session. When the gateway answers `snapshot_required`, the core calls `session.resume` and rebuilds the rows from the snapshot. The core holds every submit, steer, interrupt and answer for a session until that session's resume has completed, because the gateway refuses them before it.

A prompt carries a client-made `submission_id`. Prompts typed while offline wait in the outbox and are submitted after resume. The gateway deduplicates by `submission_id`, so a retry cannot send a prompt twice. A turn has ended only when `session.info` reports `running: false`.

The wire types are written by hand for about 20 calls and 25 events. The published OpenRPC file omits six events that the gateway sends, including `approval.request` and `clarify.request`, so the types are checked against recorded frames as well as the contract.

## Presentation rules

Hermes sends raw events. The rules that turn them into rows live in `hermes-core` and are ported from Hermes Desktop's MIT-licensed TypeScript, with its test cases as fixtures.

- Tool events fold into one row per run, titled by the last action, and collapse to a summary such as `Worked for 1m 3s` when the run ends.
- Reasoning is one collapsible row. Reasoning tags inside message text are stripped.
- `MEDIA:` lines become image and file rows.
- A directive `::name{key="value"}` becomes a card when the name is registered. An unknown name stays as text.
- `approval.request`, `clarify.request`, and the `secret` and `sudo` server requests become inline cards. A server request the app does not implement is answered with `-32601`.

## Interface

The layout follows the Grok Bot desktop app and xAI's design post at `https://grok.com/news/designing-grok-bot`.

- The sidebar is the bot roster. A row shows the avatar, name, time and one line of preview. Pinned bots and named sections come from the profile's `ui_meta`.
- The avatar carries status. There is no spinner and no three-dot indicator. Hovering a row shows the bot's current action.
- An unread mark sits at the right of a row. Unread and needs-attention are computed by the core and stored in the cache, because Hermes has no field for them.
- The chat shows no model picker, token count or session metadata.
- Routines appear in a panel beside the chat, and a routine run or a created routine appears as a row in the transcript.
- The window opens from the cache before the socket connects. While offline it shows a banner, saved messages, and outbox prompts labelled as sent while offline.

Measured values live in `reference/` and are taken from the live HTML demos in the design post and from captures of the Grok Bot app. `tokens.rs` is written from them. No xAI image, outline or code ships in the app.

## Avatars

An avatar is a flat single-colour shape with two cut-out eyes. There are 25 shapes and 11 colours. The outlines are authored in this repo.

`hermes-avatar` computes a pose from `(state, seed, t)`. The seed is a hash of the profile name, so two bots never move in step. `hermes-ui` paints the pose as GPUI paths on one shared clock: 60 fps for the chat header, at most 30 fps for sidebar rows, and no ticks for hidden rows or an unfocused window. Reduced motion draws one still pose.

The core maps Hermes signals to six states.

- Idle: no turn is running.
- Thinking: a turn is running and the last event was reasoning or the turn start.
- Working: a tool is running or text is streaming.
- Waiting: a prompt is queued behind the running turn.
- Blocked: an approval, question or secret request is pending.
- Done: the turn ended. The avatar settles and returns to idle.

The app stores its shape and colour under its own `ui_meta` key and never writes the `hermes-bots` key that Hermes Desktop reads. A bot with no stored value gets a shape and colour derived from the hash of its name.

## Cards in v1

Cards backed by events Hermes already sends: approval, question, secret prompt, plan checklist from `todo.updated`, subagent chip from `::task`, image, file, page preview from `::preview`, and `plugin.card` with its text as fallback.

Cards that a skill teaches the bots to emit as directives: link, product with a carousel, and choice. The skill lives in `harivansh-afk/nix` under `dots/skills`.

## Cache

The cache directory holds `schema_version`, `roster.json`, `bots/<profile>.json`, `outbox.json` and `blobs/<sha256>`. Every write goes to a temporary file and is renamed into place. A `schema_version` mismatch deletes the directory.

## Out of scope for v1

- The bot's computer: screen preview, takeover and wallpapers. Hermes has no per-bot computer.
- Group chats, threads and bot-to-bot message chips.
- The draft email card, which needs a send-mail tool.
- An embedded web view. Pages open in the browser.
- Voice, dictation, push notifications, a menu-bar item and a global hotkey.
- iOS. `hermes-proto`, `hermes-core` and `hermes-avatar` contain no GPUI so that an iOS client can reuse them or test against the same fixtures.

## Verification

- `fixtures/` holds event traces recorded from a real Hermes. Each trace replays through the reducer and must produce its golden row list. Each trace also replays with a disconnect injected before every frame and must converge on the same rows.
- CI starts a hermetic Hermes at the pinned release with a fake provider and runs the network crate against it.
- Views are rendered headlessly and compared with golden images.
- `ci/launch.sh <binary>` launches the app 20 times on `mac-server` with `HERMES_BOT_EXIT_AFTER_FIRST_FRAME` set, which makes the app quit when its second frame starts. It fails when the median wall time exceeds 200 ms, peak RSS exceeds 120 MiB, or the binary exceeds 40 MiB. The empty shell measures 125 ms, 59 MiB and 11 MiB.
- Budgets, measured on `mac-server`: cold start at most 200 ms, idle RSS at most 120 MB, binary at most 40 MB, p99 frame time at most 8.3 ms while streaming, and no CPU use when idle and unfocused.

## Dependencies

`gpui-kit` is pinned to `=0.13.0` with default features off and only `gpui-pre` on. That selects its unstyled base layer, `gpui-base`, which provides the IME text input, `TextViewState` for streaming markdown, and the virtual list. The styled `gpui-component` layer is left out, because the app draws its own controls. Leaving it out cut the stripped macOS hello-world binary from 22 MB to 12 MB and the macOS dependency graph from 514 crates to 436.

That release builds on Longbridge's `gpui-pre` snapshot. The app moves to the official `gpui` crate when `gpui-kit` releases on it.

Async work runs on GPUI's executors: the foreground executor on the main thread and a background thread pool. Network I/O uses `smol`, which GPUI already depends on. There is no `tokio` runtime and no SQLite.

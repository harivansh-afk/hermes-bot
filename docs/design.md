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

- `hermes-proto` holds the wire types and the connection state machine: handshake, heartbeat, replay watermarks and backoff. It decodes JSON and Base64 without performing I/O.
- `hermes-core` holds the reducer. It owns the roster, transcript rows, prompt queue, outbox, attention state, and the presentation rules. It depends on `hermes-proto`, on `serde` so that rows can be saved, and on `markdown` so that a preview can be reduced to plain text. It never reads a clock, a socket or a file. Time arrives as an input.
- `hermes-avatar` holds the avatar engine: shape outlines, colours, and `pose(state, seed, t)`. It depends on nothing of ours and performs no drawing.
- `hermes-net` is the only crate that talks to Hermes. It runs the WebSocket pump and authenticated HTTP requests. It uses `async-net` for TCP, `rustls` with the platform verifier for TLS, `async-tungstenite` for WebSocket frames and `httparse` for HTTP headers.
- `hermes-cache` reads and writes the cache directory. It depends on `hermes-core`, `hermes-avatar`, `serde_json` and `thiserror`.
- `hermes-blocks` splits messages into blocks, classifies links and generated files, groups bubbles and formats timestamps in the supplied time zone.
- `hermes-ui` holds the GPUI views, the theme in `tokens.rs`, the icons in `assets/icons`, the Mermaid renderer and the avatar painter. It takes GPUI only through the `gpui-kit` re-export.
- `hermes-bot` is the `.app`. On macOS the package builds `Hermes.app` with bundle id `sh.harivan.hermes-bot`, the workspace version and an icon that `hermes_avatar::DockIcon` draws black, halftone and plain at each of the seven sizes, so the smaller sizes get fewer dots, and links `bin/hermes-bot` to the bundle's executable so `nix run` still works. While the app runs, `src/dock.rs` replaces that icon with the one picked in Settings: it renders the `DockIcon` SVG at 512 px with `resvg` and sets the image as the Dock tile's content view, once when a window opens and again whenever the pick changes. When the app quits, the Dock shows the bundle icon again. It reads the server address from `~/Library/Application Support/hermes-bot/server` and the session token from the Keychain item whose service is `hermes-bot` and whose account is that address. The address file is read on the main thread at launch and decides which window opens. The Keychain is read on a background thread after the window is open. It wires the crates together in `app.rs` and declares the menu bar in `menu.rs`. It reads the local UTC offset through `jiff`, which `gpui-kit` already links.
- `fixtures/record.py` starts an isolated Hermes with a scripted provider. It records the fixtures and serves the live tests.

Two checks enforce these boundaries.

- `ci/boundaries.json` lists what each crate owns and the exact set of crates it may depend on. `ci/boundaries.sh` compares that list with `cargo metadata` and fails on any difference, so adding a dependency is a visible edit to that file.
- `hermes-proto`, `hermes-core` and `hermes-avatar` each carry a `clippy.toml` that disallows the clock, the filesystem, sockets, processes, threads and the environment.

## The reducer interface

`hermes-core` exposes one state machine, `Client`, with one entry point: `Client::step(Input, now_unix) -> Vec<Effect>`.

- `Input` carries connection changes, gateway events, replies and user actions. Actions that can outlive a selection carry the originating profile and, where applicable, the session ID.
- `Effect` is a call to make, with a `Tag` the client chose. The reply comes back as `Input::Reply` with the same tag. The wiring maps tags to wire call ids, so the core never sees one.
- The read model is `link()`, `bots()` as `BotSummary` values, `selected()`, `rows()` and `routines()` for the selected bot, `plugins()`, and `creation()` for a bot that is being created.

The client attaches every bot that has a chat as soon as the profile list arrives. Hermes sends a session's events only to a socket that has resumed it, so a bot that is not attached cannot show that it is working. A bot without a chat gets one when its first prompt is sent.

`Create` calls `profiles.create` with the default profile as `clone_from`, which is the call Hermes Desktop makes. The client then lists the profiles again and selects the new bot once that list contains it. A refusal becomes `Creation::Failed` with the message Hermes sent, cut before its first CLI hint. `Inspect` calls `cron.manage` with `action: "list"` for the selected bot, and `Plugins` calls `plugins.list`.

A bot's model is its Hermes profile default. `profiles.list` can return an empty model for a newly created bot even after Hermes saves a default. Opening Details reads `profiles.describe` for that bot. An empty roster entry cannot erase the result.

`PickModel` sends `profiles.configure` with `model` and `provider`. When Hermes returns `confirm_required`, it has written nothing. Only Accept resends the request with `confirm_expensive_model`. Once Hermes confirms the write, the client updates `BotSummary::model` and reads the profile again. Chats without a `/model` pin adopt the default at the start of the next turn (`_sync_agent_model_with_config` in `tui_gateway/model_switch.py`).

`slash.exec` runs in the originating chat. The client shows command output there and keeps the draft on refusal. If Hermes expands a command into a prompt, the client checks that the draft still matches and sends the expansion through the same outbox as typed text. Interrupt mode can stop only the turn that was running when the user submitted the command.

On reconnect the client resumes each chat. When the snapshot carries the same replay epoch, it keeps its rows and asks for the events after its last sequence number. When the epoch changed, or the server says a snapshot is required, it rebuilds the chat from the snapshot. An event that arrives out of order triggers the same catch-up.

`client/queue.rs` reconciles the outbox with Hermes by submission ID. The client checks `prompt.receipt` after a lost reply. If delivery remains uncertain, the user can retry explicitly. Editing a queued prompt moves it to the back of the server queue.

`Session` is the per-chat reducer under the client. It turns gateway events into rows and reports duplicates, gaps and epoch changes. `Session::from_snapshot` builds the same rows from a `session.resume` reply.

## Connection

The app opens one socket to `/api/ws` and authenticates with `?token=<session token>` and no subprotocol. This is how Hermes Desktop connects in session-token mode. The socket is host-scoped, so every call names its bot in the `profile` parameter.

After `gateway.ready` the app sends `client.hello` with `server_requests: true` and its per-session watermarks. It pings every 15 s and treats 45 s of silence as a dead socket. It reconnects with full-jitter backoff from 300 ms to 15 s.

Hermes answers the WebSocket handshake with HTTP 403 when the token is wrong. The pump reports that as `ConnState::Refused` and keeps retrying on the same backoff. The core holds `Link::Refused` until a connection reaches `Ready`, and the window's banner tells the user to sign out in Settings and sign in again.

The app reports the same `ConnState::Refused` when the Keychain returns no token for the saved address. That happens when the item is missing and when the user denies the access prompt. macOS shows that prompt when a build other than the one that stored the item reads it, and every unsigned build counts as another one.

After a reconnect the core calls `session.events.since` for each attached session. When the gateway answers `snapshot_required`, the core calls `session.resume` and rebuilds the rows from the snapshot. The core holds every submit, steer, interrupt and answer for a session until that session's resume has completed, because the gateway refuses them before it.

A prompt carries a client-made `submission_id`. Prompts typed while offline wait in the outbox and are submitted after resume. The gateway deduplicates by `submission_id`, so a retry cannot send a prompt twice. A turn has ended only when `session.info` reports `running: false`.

The connection waits for a successful handshake before reporting `Ready`. Each connection negotiates batch clarification support independently. A reconnect clears the previous connection's capabilities.

The published OpenRPC contract omits events the gateway sends. `ci/compatibility.py` compares the contracts consumed by the app at the pinned release and upstream main. Tests decode recorded frames from `fixtures/` and run against an isolated gateway.

## Presentation rules

Hermes sends raw events. The rules that turn them into rows live in `hermes-core` and are ported from Hermes Desktop's MIT-licensed TypeScript, with its test cases as fixtures.

- Tool events fold into one row per run, titled by the last action, and collapse to a summary such as `Worked for 1m 3s` when the run ends.
- Reasoning is one collapsible row. Reasoning tags inside message text are stripped.
- `MEDIA:` lines become image and file rows.
- A directive `::name{key="value"}` becomes a card when the name is registered. An unknown name stays as text.
- `approval.request`, `clarify.request`, and the `secret` and `sudo` server requests become inline cards. A server request the app does not implement is answered with `-32601`.
- Hermes stores cron reports, messages from other bots and its own bookkeeping as user-role rows. A cron report becomes a `Routine` row and a bot's message becomes a `Relay` row. Each is drawn as a bot bubble under a caption that names the sender. Bookkeeping rows are dropped.
- A row that is still streaming has its open code fence, inline code span or bold marker closed before it is parsed, so half a marker never shows as literal text.
- A sidebar preview is the first block of the bot's latest message as plain text.
- A routine's schedule is shown in words, such as `Every day at 9:00 AM`, with the phrases Hermes Desktop uses. A schedule without a reading is shown as Hermes wrote it.

## Interface

The sidebar shows activity across a bot's chats. The header, transcript and composer follow the selected chat. A notification opens the chat that produced it. Selecting another chat while a create request is pending keeps the new chat in the list without moving focus.

An empty composer shows Stop during a turn. Typing or attaching a file replaces Stop with Send. Send waits for uploads to finish and uses the queue or interrupts the turn according to Settings. If the connection drops before Hermes confirms delivery, the client checks the receipt before offering a retry.

Before the first image upload on each connection, the client waits for `runtime.describe` to succeed. This tells Hermes to use only the images listed in `prompt.submit`. Otherwise Hermes can attach a deleted paste to the next text-only message.

Cmd-F highlights occurrences in the current chat. The client requests older transcript pages when it cannot find a match. Search older extends the results when the current page already has matches. Escape returns to the previous scroll position. Cmd-K searches server history by profile. Hermes returns snippets, so two identical passages can lead to the same match.

The sidebar omits empty, untitled chats without deleting their server sessions. A draft, pin, unread marker or active turn keeps a chat visible. Ctrl-[ and Ctrl-] follow the history of visited chats.

Details shows the profile default and the session's effective model separately. The client requests context usage, statistics and child transcripts on demand. Library opens generated files through `/api/fs/download` with the originating profile and session. Save As writes the original bytes even when the preview shows only a thumbnail or a text excerpt.

The routine editor reads the current job before updating it. If Hermes returns a different version, the client keeps the local fields and reports the conflict. Hermes owns scheduling, execution and cancellation. The dialog refreshes recent runs after execution ends. The inbox links results to their chats.

The layout follows the Grok Bot desktop app and xAI's design post at `https://grok.com/news/designing-grok-bot`.

- The sidebar is the bot roster. A row shows the avatar, name, local time and one line of preview. Pinned bots and named sections come from the profile's `ui_meta`.
- The search field filters the roster by name and preview. The `+` button opens the Create New Bot dialog, a 440 px dialog with a 112 px preview, one name field, 13 shapes and 12 colours. It has no description field, so a new bot is created with an empty description.
- The sidebar footer holds two rows. Plugins lists what `plugins.list` returns. The account row shows the server host and opens Settings, which shows the connection status and Sign out.
- Sign out deletes the Keychain item, the saved server address and the cache, and returns to the connect window.
- The chat header is a 40 px pill centred in the chat pane minus a 4 px right gutter, which matches the transcript's scrollbar gutter, with the bot's avatar and name. It sits above the transcript, not over it, so messages scroll under a plain edge with no fade. Hovering it shows a chevron, and clicking it opens the details panel. The right side of the header is empty.
- The details panel is a 320 px pane at the right with a 6 px splitter and a 1 px divider in the tertiary border colour. The splitter draws nothing else. The transcript's scrollbar thumb beside it is gpui-base's default, shown for 2 s of wall-clock time after a scroll. The gear opens the bot's menu, the avatar opens the avatar editor, and the name renames the bot. The Bot card shows Default model even when the profile has no default. The menu groups models by provider and scrolls within the space above or below the button. Activity lists routines, skills, tools and steps. Library lists the images and files from the chat.
- The dark palette uses `#0E0E0E` for the sidebar, `#121212` for the chat pane, details panel and Settings, and `#1F1F1F` for raised surfaces: the header pill, composer, assistant bubble, menus, cards and the command palette.
- Context menus open with their outer edge 1 px right of and 6 px above the pointer, so the first item sits 1 px under it. The box has a 1 px border, 6 px padding and radius 16. Items are 32 tall at a 34 px pitch with radius 10, the icon 12 px and the label 32 px inside the item, and a separator is an 11 px block with a centred line. Dropdowns, the gear menu and the server menu use the same box 4 px from their button. A menu near the window edge shifts to stay 8 px inside it.
- Radii are named in `tokens.rs`: the Settings dialog and its section cards 24, nav rows and dropdown buttons 8, key caps 4, switches and text buttons full pills, the palette card 24 and its selected row 14, details cards 12, menus 16 with 10 px items.
- Icon boxes are fitted so the Lucide ink matches the reference at 1x: the details gear 17, the details close 20, details row icons 17, Settings nav icons 17.5 with the plug at 16, and the Settings close 20.
- Settings rows use a dropdown button for a choice and a switch for on or off. Theme, Accent and "When the bot is working" open a menu below the button, right-aligned to it, with a check on the current choice. "Send message with" is a switch, and the keys it toggles to are drawn as key caps after the label. Escape closes an open menu before it closes Settings.
- The menu bar has the Hermes Bot, File, Edit, View, Bot, Window and Help menus. The key bindings, the menu shortcuts and the `cmd-/` sheet all come from the table in `shortcuts.rs`: `cmd-k` command palette, `cmd-shift-f` search bots (the palette), `cmd-i` focus the chat box, `cmd-shift-i` details, `cmd-n` new bot, `cmd-t` new chat, `cmd-,` Settings, `cmd-1` to `cmd-9`, `cmd-[` and `cmd-]` to switch bots, and `cmd-b` for the sidebar.
- The command palette is a 560 px card 60 px from the top and bottom of the window. The search field is 15 px text after a 22.5 px magnifier drawn with a 2 px stroke and centred at x 268 in a 1040 px window. Groups have a 28 px label and 48 px rows at a 50 px pitch, 8 px inside the card, with a 32 px avatar or a 20.5 px icon, no circle behind icons, and 15 px names. Two-line rows put a 13 px subtitle under the title. The first nine rows, in display order with bots in sidebar order, end in a ⌘ and digit key cap pair, and `cmd-1` to `cmd-9` choose that row while the palette is open. The scrim over the window leaves 35% of its brightness in the dark theme, as it does behind Settings and dialogs.
- `cmd-=` or `cmd-+` zooms in by 10 %, `cmd--` zooms out and `cmd-0` resets, between 50 % and 200 %. GPUI has no window scale, so `hermes-ui` shadows `px` with a version that multiplies by the zoom and sets the rem size to match. The zoom is saved with the other preferences.
- The window draws its own title bar. The app owns the 52 px band at the top: a press and drag on empty space moves the window, a double click zooms it, and a button in the band calls `prevent_default` so it acts on the first click, even when the window was inactive. A button also drops its pressed look when the mouse moves with no button held, which happens when the mouse goes up outside the window.
- The avatar carries status. There is no spinner and no three-dot indicator. Hovering a row shows the bot's current action.
- An unread mark sits at the right of a row. Unread and needs-attention are computed by the core and stored in the cache, because Hermes has no field for them.
- The chat shows no model picker, token count or session metadata.
- A routine run appears as a row in the transcript.
- A bubble is at most 78% of the chat pane's inner width and at most 680 px wide, so it measures 300 px in the 424 px pane of the reference layout. Its text wraps to that width. A table that cannot fit scrolls sideways inside its bubble.
- The window is 1024 by 768 px at first launch and cannot be made smaller than 704 by 480 px.
- The transcript is a virtual list. It lays out the rows near the viewport, and only those rows hold parsed markdown. Selecting another bot shows that chat from its newest row with every tool and reasoning row folded.
- A launch with no saved server address opens the connect window. Any other launch opens the main window from the cache before the Keychain is read and before the socket connects. While offline it shows a banner, saved messages, and outbox prompts labelled as sent while offline.

Measured values live in `reference/` and are taken from the live HTML demos in the design post and from captures of the Grok Bot app. `tokens.rs` is written from them. No xAI image, outline or code ships in the app.

## Avatars

An avatar is a flat single-colour shape with two cut-out eyes. There are 25 shapes and 11 colours. The outlines are authored in this repo.

A bot can add four extras to that look, in any mix. Shades replace the two eye holes with one hole in the outline of a pair of sunglasses, and the lenses close when the eyes would. Wings are three feathers on each side of the body. Horns are two short horns on top of it. A texture inks the lower right of the body in a darker shade of its colour, as halftone dots that grow toward the corner. Wings scale the body to 82% and horns to 88%, so the avatar stays in its box.

The eyes sit on a ball. Each `Eye` carries a `Ball` centred on the body with the radius of a circle of the same area. The pose places the eye's centre as before, and `Eye::at` lays the eye's outline on the ball at that point. An eye near the edge therefore narrows and bends, and the part that would pass the edge stops at it. The shades are laid on the same ball.

`hermes-avatar` returns wings and horns as extra outlines in the pose and the shades as a hole that it shrinks until it fits inside the body. `hermes-ui` fills them in the same path as the body. Wings stay 70% level while the body rolls and droop while it rises. `hermes_avatar::marks` returns the texture as rectangles on a grid of 26 cells across the box. `hermes-ui` snaps the grid to device pixels and paints one round quad per rectangle.

`hermes-avatar` computes a pose from `(state, seed, t)`. The seed is a hash of the profile name, so two bots never move in step. `hermes-ui` paints the pose as GPUI paths on one shared clock: 60 fps for the chat header, at most 30 fps for sidebar rows, and no ticks for hidden rows or an unfocused window. Reduced motion draws one still pose.

The core maps Hermes signals to six states.

- Idle: no turn is running.
- Thinking: a turn is running and the last event was reasoning or the turn start.
- Working: a tool is running or text is streaming.
- Waiting: a prompt is queued behind the running turn.
- Blocked: an approval, question or secret request is pending.
- Done: the turn ended. The avatar settles and returns to idle.

The app stores the look under its own `ui_meta` key, `hermes-bot`, as `shape`, `color` and `extras`. `extras` is a list of names such as `["shades", "wings", "halftone"]`, and a name the app does not know is skipped. The app also writes `shape` and `color` to the `hermes-bots` key that Hermes Desktop reads, with the shape mapped to the nearest one Desktop draws. Desktop has no extras, so it draws the plain shape. A bot with no stored value gets a shape and colour derived from the hash of its name.

## Cards in v1

In a stepped clarification, Skip and Escape clear the current answer and advance one question. Back lets the user revise an earlier answer. Skipping the last question submits the answers with `null` for skipped questions. Only Skip all cancels the batch.

Cards backed by events Hermes already sends: approval, question, secret prompt, plan checklist from `todo.updated`, subagent chip from `::task`, image, file, page preview from `::preview`, and `plugin.card` with its text as fallback.

Cards that a skill teaches the bots to emit as directives: link, product with a carousel, and choice. The skill lives in `harivansh-afk/nix` under `dots/skills`.

## Cache

Preferences and drafts share `~/Library/Application Support/hermes-bot/prefs.json`. The app moves this file out of the cache before checking the schema. Sign out removes it.

The cache directory is `~/Library/Caches/hermes-bot`. It holds `schema_version`, `roster.json` and one `bots/<hex of the profile name>.json` per bot. The file name is hex because the profile name comes from the server. Each bot file holds the last 200 settled rows of its chat. Older history comes from Hermes.

The app writes each JSON file to a temporary file and renames it into place. A `schema_version` mismatch clears `roster.json` and `bots/`. A file that does not parse reads as absent.

The app writes the cache when the roster changes and when the last running turn ends. One background task performs every write in order. Sign out waits for that task and then deletes the directory. At launch it reads the roster and the selected bot's rows, which is all the first frame needs. It reads another bot's rows when that bot is selected before its chat is attached.

The outbox and media blobs are not cached yet. A prompt typed while offline is lost if the app quits before it reconnects.

## Out of scope for v1

- The bot's computer: screen preview, takeover and wallpapers. Hermes has no per-bot computer.
- Group chats and threads.
- Turning a plugin on or off.
- The draft email card, which needs a send-mail tool.
- An embedded web view. Pages open in the browser.
- Voice, dictation, push notifications, a menu-bar item and a global hotkey.
- iOS. `hermes-proto`, `hermes-core` and `hermes-avatar` contain no GPUI so that an iOS client can reuse them or test against the same fixtures.

## Verification

- `fixtures/` holds event traces recorded from a real Hermes. Each trace replays through the reducer and must match the transcript the server returned at the end of the recording. Each trace also replays with a disconnect before every frame and every replay overlap, and must end in the same rows.
- `crates/hermes-core/tests/client.rs` drives `Client` with the recorded replies and events. It checks that a prompt is visible exactly once from typing to the finished turn, that a drop before any frame ends in the same rows, that prompts typed offline go out once and in order, and that answers go out as the recorded calls.
- `crates/hermes-net/tests/live.rs` runs the socket pump against an isolated Hermes at the pinned release, cuts the socket mid-stream and checks that it reconnects.
- `crates/hermes-bot/tests/e2e.rs` opens the whole app headlessly against that isolated Hermes and works it by element id. It signs in through the connect window with a wrong token, signs out, and signs in again with a bad address and then the right one. It types five prompts, answers an approval by clicking it, cuts the socket mid-stream and stops a turn. It creates a bot, talks to it, and is refused the same name a second time. It filters the roster, opens the routines panel and the plugin list, and reopens the window offline from the cache. It reopens once more with no token, checks that the call that opens the window returns without asking for the token and that the window then shows the sign-in banner, and signs out. It fails if the app is ever left without a window. Both live tests run inside the Linux `nix flake check` sandbox. They skip on macOS, where the pinned Hermes is not built.
- `crates/hermes-bot/tests/hosted.rs` runs the same app against a real server when `HERMES_BOT_HOSTED_URL`, `HERMES_BOT_HOSTED_TOKEN_FILE` and `HERMES_BOT_HOSTED_BOTS` are set. It sends one real prompt, so it never runs in CI.
- `crates/hermes-ui/tests/render.rs` renders each view headlessly, asserts sizes and state by element id, and writes a light and a dark PNG of each view under `target/tmp`. It fails when the dark markdown sample paints a light block, which happens when a markdown element falls back to the light defaults of `gpui-base` instead of the app palette. It also fails when a chat opened after scrolling up in another chat does not show its newest row inside the pane, and when a bubble or a connection banner does not fit the 424 px pane of the reference layout, where a bubble is at most 300 px wide.
- `just render` runs the sections in `render.rs` in separate processes, at most four at a time. `just render sidebar` runs one area, `just render composer` runs the composer sections and `just render <function>` runs one section.
- `just test-changed --plan` prints the Cargo commands for the branch diff. A change inside one registered render section selects that section. A shared render helper runs the whole render suite. A recording selects the targets that include it. Unknown inputs select the workspace.
- `ci/launch.sh <binary>` takes `result/bin/hermes-bot`, the link into the bundle. It seeds a saved server address and a cache of 50 bots with 200 rows each in a scratch home, then launches the app 20 times on `mac-server` with `HERMES_BOT_EXIT_AFTER_FIRST_FRAME` set, which makes the app quit when its second frame starts. It fails when the median wall time exceeds 200 ms, peak RSS exceeds 120 MiB, or the binary exceeds 40 MiB. It also fails when the app discarded the seeded cache, which happens when the script and `hermes-cache` disagree on the schema version.

## Dependencies

`gpui-kit` is pinned to `=0.13.0` with default features off and only `gpui-pre` on. That selects its unstyled base layer, `gpui-base`, which provides the IME text input, the `TextView` element for streaming markdown, and the virtual list. The styled `gpui-component` layer is left out, because the app draws its own controls. Leaving it out cut the stripped macOS hello-world binary from 22 MB to 12 MB and the macOS dependency graph from 514 crates to 436.

That release builds on Longbridge's `gpui-pre` snapshot. The app moves to the official `gpui` crate when `gpui-kit` releases on it.

Async work runs on GPUI's executors: the foreground executor on the main thread and a background thread pool. Network I/O uses `smol`, which GPUI already depends on. There is no `tokio` runtime and no SQLite.

The icons in `crates/hermes-ui/assets/icons` are unedited copies of Lucide 1.90.0 (`lucide-static`, ISC, with the Feather-derived icons under MIT), with its `LICENSE` beside them. Only `star.svg` differs: it is filled and unstroked so it works as a badge. `icon()` draws each one with a 1.25 px stroke at any size.

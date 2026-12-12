use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::future::Future as _;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use hermes_avatar::{
    Color, DockBody, DockColor, DockEdge, DockIcon, Extras, Identity, Look, Shape, State, pose,
    still,
};
use hermes_core::{
    Activity, ActivityLine, Attachment, Attention, BotSummary, ChatSummary, Creation, Link,
    McpServer, McpStatus, ModelCatalog, ModelChoice, ModelConfirm, ReactionTarget, Routine,
    RoutineState, Row, Session, SlashCommand, Step, ToolCall, ToolOutcome,
};
use hermes_proto::{Envelope, Event, Inbound, Json, MessageComplete, MessageDelta, decode};
use hermes_ui::{
    AccentMode, Appearance, Avatar, BotLook, BotWindow, BusySend, ConnectView, PaletteAction,
    RoutineRunItem, SendKey, Shell, SidebarActions, SkillItem, SkillSource, ThemeMode, UserPrefs,
    WindowPrefs, WindowState, shortcuts::SHORTCUTS, steps, tokens,
};

#[path = "render/runner.rs"]
mod runner;

const BG_HEX: u32 = 0xf9f8f7;
const BG_RGBA: [u8; 4] = [0xf9, 0xf8, 0xf7, 0xff];
const PAD: f32 = 16.0;
const SMALL_SIZE: f32 = 36.0;
const SMALL_GAP: f32 = 8.0;
const SECTION_GAP: f32 = 20.0;
const LARGE_SIZE: f32 = 128.0;
const LARGE_GAP: f32 = 12.0;
const SAMPLE_T: f32 = 0.35;
const SCALE_2X: f32 = 2.0;
const NOW_UNIX: i64 = 1_796_930_000;
const LIGHT_CHANNEL: u8 = 0xe0;
const LIGHT_BLOCK_PX: usize = 10;
const FILL_INSET: f32 = 8.0;
const PRIMARY_CONTRAST: u8 = 0x60;
const NEWEST_REPLY: &str =
    "Reply 17: each queue is bounded and applies pressure upstream before memory grows.";

const TOOL_RECORDING: &str = include_str!("../../../fixtures/tool.jsonl");
const APPROVAL_RECORDING: &str = include_str!("../../../fixtures/approval.jsonl");
const MARKDOWN_SAMPLE: &str = include_str!("markdown.md");

struct AvatarSheet;

impl Render for AvatarSheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let state_rows = State::ALL.iter().map(|&state| {
            let cells = Shape::ALL.iter().enumerate().map(|(col, &shape)| {
                let id = Identity {
                    extras: Extras::default(),
                    shape,
                    color: Color::ALL[col % Color::ALL.len()],
                    seed: (col as u64).wrapping_mul(131) ^ 0x517c_c1b7_2722_0a95,
                };
                Avatar::new(pose(id, state, SAMPLE_T), px(SMALL_SIZE))
            });
            div().flex().flex_row().gap(px(SMALL_GAP)).children(cells)
        });

        let hero_cells = Shape::DEFAULT_POOL.iter().enumerate().map(|(i, &shape)| {
            let id = Identity {
                extras: Extras::default(),
                shape,
                color: Color::DEFAULT_POOL[i % Color::DEFAULT_POOL.len()],
                seed: i as u64,
            };
            Avatar::new(still(id), px(LARGE_SIZE))
        });

        div()
            .flex()
            .flex_col()
            .size_full()
            .p(px(PAD))
            .gap(px(SECTION_GAP))
            .bg(rgb(BG_HEX))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(SMALL_GAP))
                    .children(state_rows),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(LARGE_GAP))
                    .children(hero_cells),
            )
    }
}

fn open_window_sync<V: Render + 'static>(
    cx: &mut HeadlessAppContext,
    w: f32,
    h: f32,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> (AnyWindowHandle, Entity<V>) {
    let opening = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(w), px(h)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            build,
        )
    });
    cx.run_until_parked();
    let mut opening = std::pin::pin!(opening);
    let std::task::Poll::Ready(opened) = opening
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    else {
        panic!("window did not open");
    };
    opened.unwrap()
}

fn advance(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, ms: u64) {
    cx.advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn resize_window(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, w: f32, h: f32) {
    cx.update_window(handle, |_, window, cx| {
        window.resize(size(px(w), px(h)));
        window.bounds_changed(cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn drive(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    act: impl FnOnce(&mut Window, &mut App),
) {
    cx.update_window(handle, |_, window, cx| act(window, cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn sample_pixel(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    pt: Point<Pixels>,
) -> [u8; 4] {
    let shot = cx.capture_screenshot(handle).unwrap();
    let x = (f32::from(pt.x) * SCALE_2X).round() as u32;
    let y = (f32::from(pt.y) * SCALE_2X).round() as u32;
    shot.get_pixel(x, y).0
}

fn hex_rgb(hex: u32) -> [u8; 3] {
    [
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    ]
}

fn hex_rgba_rgb(hex: u32) -> [u8; 3] {
    [
        ((hex >> 24) & 0xff) as u8,
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
    ]
}

fn assert_rgb_close(actual: [u8; 4], expected: [u8; 3], label: &str) {
    for channel in 0..3 {
        assert!(
            actual[channel].abs_diff(expected[channel]) <= 3,
            "{label}: expected {expected:?}, got {:?}",
            &actual[..3]
        );
    }
}

fn assert_icon_centred(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    id: impl Into<ElementId>,
) {
    let id = id.into();
    let bounds = cx
        .update_window(handle, |_, window, _| window.find(id.clone()).bounds())
        .unwrap();
    let side = bounds.size.width.min(bounds.size.height) * 0.6;
    let region = Bounds::centered_at(bounds.center(), size(side, side));
    assert_ink_centred(cx, handle, &format!("{id:?}"), region);
}

fn assert_ink_centred(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    label: &str,
    region: Bounds<Pixels>,
) {
    let shot = cx.capture_screenshot(handle).unwrap();
    let cx_phys = f32::from(region.center().x) * SCALE_2X;
    let cy_phys = f32::from(region.center().y) * SCALE_2X;
    let x0 = (f32::from(region.left()) * SCALE_2X).round() as u32;
    let y0 = (f32::from(region.top()) * SCALE_2X).round() as u32;
    let w = (f32::from(region.size.width) * SCALE_2X).round() as u32;
    let h = (f32::from(region.size.height) * SCALE_2X).round() as u32;
    let bg = shot.get_pixel(x0, y0).0;
    let ink = |x: u32, y: u32| {
        let p = shot.get_pixel(x, y).0;
        (0..3).any(|c| p[c].abs_diff(bg[c]) > 48)
    };
    let (mut left, mut right, mut top, mut bottom) = (u32::MAX, 0, u32::MAX, 0);
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            if ink(x, y) {
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    assert!(left <= right, "no icon ink for {label} inside {region:?}");
    let ink_cx = (left + right + 1) as f32 / 2.0;
    let ink_cy = (top + bottom + 1) as f32 / 2.0;
    let dx = (ink_cx - cx_phys) / SCALE_2X;
    let dy = (ink_cy - cy_phys) / SCALE_2X;
    println!("icon {label} ink offset dx {dx:.2} dy {dy:.2}");
    assert!(
        dx.abs() <= 0.5 && dy.abs() <= 0.5,
        "icon {label} ink is off centre by ({dx}, {dy})"
    );
}

fn replay(recording: &str, stop_after: Option<&str>) -> Session {
    let mut session = Session::default();
    for line in recording.lines() {
        let value: Json = serde_json::from_str(line).expect("recording line is JSON");
        let frame = &value["frame"];
        if value["dir"] == "out" {
            continue;
        }
        if let Inbound::Event(envelope) = decode(&frame.to_string()).expect("frame decodes")
            && envelope.seq.is_some()
        {
            session.apply(&envelope);
        }
        if stop_after.is_some() && frame["params"]["type"].as_str() == stop_after {
            break;
        }
    }
    session
}

fn make_bot(
    profile: &str,
    name: &str,
    preview: &str,
    pinned: bool,
    is_default: bool,
) -> BotSummary {
    BotSummary {
        profile: profile.to_owned(),
        name: name.to_owned(),
        preview: preview.to_owned(),
        last_active_unix: Some(NOW_UNIX - 120),
        activity: Activity::Idle,
        attention: Attention::None,
        pinned,
        pin_order: None,
        section: None,
        description: String::new(),
        model: String::new(),
        provider: String::new(),
        is_default,
        look_shape: String::new(),
        look_color: String::new(),
        look_extras: Vec::new(),
        hidden: false,
        bot_chat_id: Some(format!("sid-{profile}")),
    }
}

fn five_bots() -> Vec<BotSummary> {
    let mut bots = vec![
        make_bot("kenny", "Kenny", "The command printed fixture.", true, true),
        make_bot(
            "ada",
            "Ada",
            "Drafted the release checklist for Friday",
            false,
            false,
        ),
        make_bot(
            "tyler",
            "Tyler",
            "Waiting on your approval to deploy",
            false,
            false,
        ),
        make_bot(
            "jenny",
            "Jenny",
            "Morning briefing is scheduled for 8 AM",
            false,
            false,
        ),
        make_bot(
            "milo",
            "Milo",
            "Cleaned up the staging bucket",
            false,
            false,
        ),
    ];
    bots[0].model = "anthropic/claude-sonnet-4".to_owned();
    bots[0].provider = "anthropic".into();
    bots[1].last_active_unix = Some(NOW_UNIX - 600);
    bots[1].activity = Activity::Working {
        tool: "terminal".to_owned(),
    };
    bots[1].attention = Attention::Unread;
    bots[2].last_active_unix = Some(NOW_UNIX - 3_600);
    bots[2].activity = Activity::Thinking {
        status: "analyzing".to_owned(),
    };
    bots[2].attention = Attention::NeedsAnswer;
    bots[3].last_active_unix = Some(NOW_UNIX - 86_400);
    bots[3].activity = Activity::Streaming;
    bots[4].last_active_unix = Some(NOW_UNIX - 259_200);
    bots
}

fn streaming_overflow_session() -> Session {
    let mut session = Session::default();
    let mut seq = 0u64;
    for turn in 0..18 {
        seq += 1;
        session.apply(&Envelope {
            replay_epoch: Some("epoch-1".to_owned()),
            seq: Some(seq),
            session_id: Some("s1".to_owned()),
            execution_generation: Some(1),
            admission_id: None,
            event: Event::MessageDelta(MessageDelta {
                turn_id: format!("t-{turn}"),
                segment: 0,
                offset: 0,
                text: format!(
                    "Reply {turn}: each queue is bounded and applies pressure upstream before memory grows."
                ),
            }),
        });
        if turn < 17 {
            seq += 1;
            session.apply(&Envelope {
                replay_epoch: Some("epoch-1".to_owned()),
                seq: Some(seq),
                session_id: Some("s1".to_owned()),
                execution_generation: Some(1),
                admission_id: None,
                event: Event::MessageComplete(MessageComplete {
                    text: format!(
                        "Reply {turn}: each queue is bounded and applies pressure upstream before memory grows."
                    ),
                    reasoning: None,
                    status: "complete".to_owned(),
                    outcome: "completed".to_owned(),
                    persisted_turn: None,
                }),
            });
        }
    }
    session
}

fn render_shell(cx: &mut HeadlessAppContext) {
    let (handle, _) = open_window_sync(cx, 320.0, 200.0, |_, cx| cx.new(|_| Shell));
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let shot = cx.capture_screenshot(handle).unwrap();
    let colors: HashSet<[u8; 4]> = shot.pixels().map(|pixel| pixel.0).collect();
    assert!(colors.len() > 2, "the label must paint glyph pixels");
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shell.png");
    shot.save(&path).unwrap();
    println!("{}", path.display());
}

fn render_avatars(cx: &mut HeadlessAppContext) {
    let grid_w =
        (Shape::ALL.len() as f32) * SMALL_SIZE + ((Shape::ALL.len() - 1) as f32) * SMALL_GAP;
    let grid_h =
        (State::ALL.len() as f32) * SMALL_SIZE + ((State::ALL.len() - 1) as f32) * SMALL_GAP;
    let w = PAD * 2.0 + grid_w;
    let h = PAD * 2.0 + grid_h + SECTION_GAP + LARGE_SIZE;

    let (handle, _) = open_window_sync(cx, w, h, |_, cx| cx.new(|_| AvatarSheet));
    cx.simulate_window_scale_factor_change(handle, SCALE_2X);
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();

    let shot = cx.capture_screenshot(handle).unwrap();
    assert_eq!(shot.width(), (w * SCALE_2X).round() as u32);
    assert_eq!(shot.height(), (h * SCALE_2X).round() as u32);

    let hero_y = PAD + grid_h + SECTION_GAP;
    let hero_id = Identity {
        extras: Extras::default(),
        shape: Shape::DEFAULT_POOL[0],
        color: Color::DEFAULT_POOL[0],
        seed: 0,
    };
    let hero_pose = still(hero_id);
    for eye in hero_pose.eyes {
        let painted = |v: f32| (0.5 + (v - 0.5) * Avatar::BLEED) * LARGE_SIZE;
        let px_x = ((PAD + painted(eye.center.x)) * SCALE_2X).round() as u32;
        let px_y = ((hero_y + painted(eye.center.y)) * SCALE_2X).round() as u32;
        let sampled = shot.get_pixel(px_x, px_y).0;
        assert_eq!(
            sampled, BG_RGBA,
            "eye centre at ({px_x}, {px_y}) must show background {BG_RGBA:?}, got {sampled:?}"
        );
    }

    let body_x = ((PAD + 0.5 * LARGE_SIZE) * SCALE_2X).round() as u32;
    let body_y = ((hero_y + 0.72 * LARGE_SIZE) * SCALE_2X).round() as u32;
    let [r, g, b] = hero_id.color.rgb();
    let expected_body = [r, g, b, 0xff];
    assert_eq!(
        shot.get_pixel(body_x, body_y).0,
        expected_body,
        "body pixel must match avatar fill color"
    );

    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("avatars.png");
    shot.save(&path).unwrap();
    println!("{}", path.display());
}

fn assert_window_constants() {
    assert_eq!(tokens::WINDOW_WIDTH, 1040.0);
    assert_eq!(tokens::WINDOW_HEIGHT, 760.0);
    assert_eq!(tokens::WINDOW_MIN_WIDTH, 512.0);
    assert_eq!(tokens::WINDOW_MIN_HEIGHT, 520.0);
    assert_eq!(tokens::TRAFFIC_LIGHT_X, 16.0);
    assert_eq!(tokens::TRAFFIC_LIGHT_Y, 15.0);
}

fn assert_near(actual: Pixels, expected: f32, label: &str) {
    let actual: f32 = actual.into();
    assert!(
        (actual - expected).abs() <= 0.5,
        "{label}: expected {expected}, got {actual}"
    );
}

fn assert_box(window: &Window, id: &str, at: (f32, f32), wh: (f32, f32)) {
    let bounds = window.find(SharedString::from(id.to_owned())).bounds();
    assert_near(bounds.origin.x, at.0, &format!("{id} x"));
    assert_near(bounds.origin.y, at.1, &format!("{id} y"));
    assert_near(bounds.size.width, wh.0, &format!("{id} width"));
    assert_near(bounds.size.height, wh.1, &format!("{id} height"));
}

fn assert_sidebar_header(window: &Window) {
    assert!(window.try_find("sidebar-toggle").is_none());
    assert_box(window, "sidebar-search", (141.0, 12.0), (36.0, 36.0));
    assert_box(window, "sidebar-new-bot", (187.0, 12.0), (36.0, 36.0));
    assert!(window.try_find("sidebar-search-input").is_none());
}

fn assert_layout_and_roster(window: &mut Window, bots: &[BotSummary], selected: &str) {
    assert_window_constants();
    assert_eq!(window.find("sidebar").bounds().size.width, px(240.0));
    assert_sidebar_header(window);
    assert_box(window, "roster-row-kenny", (72.0, 70.0), (95.0, 92.0));

    let mut fills = Vec::new();
    for bot in bots {
        let row_id = format!("roster-row-{}", bot.profile);
        let row = window.find(row_id.clone());
        assert_eq!(row.selected(), Some(bot.profile == selected));
        let avatar = window.within(row_id.clone()).find("roster-avatar").bounds();
        let expected_av = if bot.pinned { 56.0 } else { 40.0 };
        assert_eq!(avatar.size, size(px(expected_av), px(expected_av)));
        if !bot.pinned {
            let fill = window
                .within(row_id.clone())
                .find("roster-row-fill")
                .bounds();
            assert_near(fill.origin.x, 12.0, "row x");
            assert_near(fill.size.width, 215.0, "row width");
            assert_near(fill.size.height, 54.0, "row height");
            assert_near(avatar.origin.x, 18.0, "row avatar x");
            assert_near(
                avatar.center().y - fill.center().y,
                0.0,
                "row avatar centred",
            );
            assert_eq!(row.bounds().size.height, px(58.0));
            fills.push(fill);
        }
        let has_unread = window.within(row_id).try_find("roster-unread").is_some();
        assert_eq!(has_unread, !bot.pinned && bot.attention != Attention::None);
    }

    for pair in fills.windows(2) {
        assert_near(pair[1].origin.y - pair[0].origin.y, 58.0, "row pitch");
    }
    assert_eq!(
        window.find("roster-row-tyler").label(),
        Some("Tyler, Working")
    );
    assert_eq!(window.find("roster-row-milo").label(), Some("Milo"));
}

fn assert_transcript_tools_and_banner(window: &mut Window, view: &Entity<BotWindow>, cx: &mut App) {
    assert_eq!(window.find_all("transcript-user").len(), 1);
    assert!(window.find_all("transcript-tools").is_empty());
    assert!(window.find_all("transcript-reasoning").is_empty());
    assert_eq!(window.find_all("transcript-assistant").len(), 1);

    assert!(window.try_find("link-banner").is_none());
    view.update(cx, |this, cx| this.set_link(Link::Connecting, window, cx));
    window.render_frame(cx);
    assert!(window.try_find("link-banner").is_some());

    view.update(cx, |this, cx| this.set_link(Link::Offline, window, cx));
    window.render_frame(cx);
    assert!(window.try_find("link-banner").is_some());

    view.update(cx, |this, cx| this.set_link(Link::Online, window, cx));
    window.render_frame(cx);
    assert!(window.try_find("link-banner").is_none());
}

fn assert_composer_submit(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    sent: &Rc<RefCell<Vec<String>>>,
) {
    cx.update_window(handle, |_, window, cx| {
        window.click("composer-input", cx);
        assert_eq!(window.find("composer-input").focused(), Some(true));
        window.input("Ship the release", cx);
        assert_eq!(
            window.find("composer-input").value(),
            Some("Ship the release")
        );
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(sent.borrow().as_slice(), ["Ship the release"]);
}

fn render_window_and_assert(cx: &mut HeadlessAppContext) {
    let session = replay(TOOL_RECORDING, None);
    let bots = five_bots();
    let sent: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let sent_capture = sent.clone();
    let initial_bots = bots.clone();
    let initial_rows = session.rows().to_vec();

    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: initial_bots,
                        selected: Some("kenny".to_owned()),
                        rows: initial_rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    move |draft, _, _| {
                        sent_capture.borrow_mut().push(draft.text);
                        true
                    },
                    window,
                    cx,
                )
            })
        },
    );

    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let light_shot = cx.capture_screenshot(handle).unwrap();
    let light_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("window.png");
    light_shot.save(&light_path).unwrap();
    println!("{}", light_path.display());

    let sidebar_px = sample_pixel(cx, handle, point(px(10.0), px(10.0)));
    let pane_px = sample_pixel(cx, handle, point(px(300.0), px(10.0)));
    assert_rgb_close(sidebar_px, hex_rgb(0xf5f5f5), "light sidebar");
    assert_rgb_close(pane_px, hex_rgb(0xffffff), "light pane");

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
        window.render_frame(cx);
    })
    .unwrap();
    let dark_shot = cx.capture_screenshot(handle).unwrap();
    let dark_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("window-dark.png");
    dark_shot.save(&dark_path).unwrap();
    println!("{}", dark_path.display());

    let dark_sidebar_px = sample_pixel(cx, handle, point(px(10.0), px(10.0)));
    let dark_pane_px = sample_pixel(cx, handle, point(px(300.0), px(10.0)));
    assert_rgb_close(dark_sidebar_px, hex_rgb(0x0e0e0e), "dark sidebar");
    assert_rgb_close(dark_pane_px, hex_rgb(0x121212), "dark pane");
    let pill = cx
        .update_window(handle, |_, window, _| {
            window.find("chat-header-identity").bounds()
        })
        .unwrap();
    let pill_px = sample_pixel(cx, handle, point(pill.left() + px(4.0), pill.center().y));
    assert_rgb_close(pill_px, hex_rgb(0x1f1f1f), "dark header pill");

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Light, cx));
        window.render_frame(cx);
        assert_layout_and_roster(window, &bots, "kenny");
        assert_transcript_tools_and_banner(window, &view, cx);
    })
    .unwrap();

    assert_composer_submit(cx, handle, &sent);
}

fn assert_sidebar_resize_rail_and_persistence(cx: &mut HeadlessAppContext) {
    let saved_prefs: Rc<RefCell<Vec<WindowPrefs>>> = Rc::new(RefCell::new(Vec::new()));
    let capture = saved_prefs.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: replay(TOOL_RECORDING, None).rows().to_vec(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_on_prefs_change(Rc::new(move |prefs, _, _| {
                    capture.borrow_mut().push(prefs);
                }));
                view
            })
        },
    );

    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(240.0));
        assert_sidebar_header(window);
        let resizer = window.find("sidebar-resizer").bounds();
        assert_box(window, "sidebar-resizer", (233.0, 0.0), (12.0, 760.0));
        assert_near(resizer.center().x, 239.0, "splitter centre");
        let server = window.find("sidebar-server").bounds();
        assert_eq!(server.origin, point(px(20.0), px(708.0)));
        assert_eq!(server.size.height, px(36.0));
        assert_box(window, "sidebar-server-avatar", (20.0, 708.0), (36.0, 36.0));
        let name = window.find("sidebar-server-name").bounds();
        assert_eq!(name.origin.x, px(64.0));
        assert_eq!(name.center().y, server.center().y);
        assert!(window.try_find("sidebar-shortcuts").is_none());
        assert!(window.try_find("sidebar-settings").is_none());
        assert!(server.right() <= px(228.0), "{server:?}");
        assert_eq!(
            window.find("sidebar-server").label(),
            Some("hermes.example.com")
        );
    });

    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(340.0), resizer.y), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(340.0));
    });
    assert_eq!(saved_prefs.borrow().last().unwrap().sidebar_width, 340.0);
    assert!(!saved_prefs.borrow().last().unwrap().sidebar_compact);

    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(460.0), resizer.y), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(400.0));
    });

    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(225.0), resizer.y), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(240.0));
    });

    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(195.0), resizer.y), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(88.0));
        assert_rail_layout(window);
    });
    assert!(saved_prefs.borrow().last().unwrap().sidebar_compact);

    save(cx, handle, &view, BotWindow::set_appearance, "rail");

    drive(cx, handle, |window, cx| {
        window.hover("roster-row-kenny", cx);
    });
    advance(cx, handle, 150);
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("rail-chats-popover").label(),
            Some("Kenny chats")
        );
    });
    drive(cx, handle, |window, cx| {
        window.right_click("roster-row-ada", cx)
    });
    advance(cx, handle, 150);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("context-menu").is_some());
        assert!(window.try_find("rail-chats-popover").is_none());
        window.press("escape", cx);
    });

    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(215.0), resizer.y), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(88.0));
    });

    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(280.0), resizer.y), cx);
    });
    drive(cx, handle, |window, _| {
        let sidebar = window.find("sidebar").bounds();
        assert_eq!(sidebar.size.width, px(280.0));
        let new_bot = window.find("sidebar-new-bot").bounds();
        assert_near(
            sidebar.right() - new_bot.right(),
            17.0,
            "new bot right inset",
        );
    });

    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(120.0), resizer.y), cx);
    });
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(88.0));
        let resizer = window.find("sidebar-resizer").bounds();
        assert_eq!(resizer.size.width, px(12.0));
        assert_near(resizer.center().x, 87.0, "rail splitter centre");
        window.drag(resizer.center(), point(px(230.0), resizer.center().y), cx);
    });
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(240.0));
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(280.0), resizer.y), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(280.0));
    });

    drive(cx, handle, |window, cx| {
        window.press("cmd-b", cx);
    });
    advance(cx, handle, 80);
    let mid_w: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("sidebar").bounds().size.width.into()
        })
        .unwrap();
    assert!(
        mid_w > 88.0 && mid_w < 280.0,
        "sidebar collapse should animate over 200ms, got {mid_w}"
    );
    advance(cx, handle, 150);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(88.0));
    });

    drive(cx, handle, |window, cx| {
        window.press("cmd-b", cx);
    });
    advance(cx, handle, 220);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(280.0));
    });

    resize_window(cx, handle, 760.0, 760.0);
    advance(cx, handle, 220);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(280.0));
    });
    save(cx, handle, &view, BotWindow::set_appearance, "width-760");

    resize_window(cx, handle, 512.0, 760.0);
    advance(cx, handle, 220);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(88.0));
        assert_box(window, "sidebar-server", (16.0, 698.0), (55.0, 54.0));
    });
    save(cx, handle, &view, BotWindow::set_appearance, "width-512");

    let (reopened, _) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs {
                            sidebar_width: 340.0,
                            sidebar_compact: true,
                            details_width: 360.0,
                        },
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );
    drive(cx, reopened, |window, cx| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(88.0));
        window.press("cmd-b", cx);
    });
    advance(cx, reopened, 220);
    drive(cx, reopened, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(340.0));
    });
}

fn assert_rail_layout(window: &mut Window) {
    assert_box(window, "roster-row-kenny", (16.0, 48.0), (55.0, 54.0));
    assert_box(window, "sidebar-rail-divider", (16.0, 112.0), (55.0, 1.0));
    for (index, profile) in ["ada", "tyler", "jenny", "milo"].into_iter().enumerate() {
        let id = format!("roster-row-{profile}");
        let fill = window.within(id).find("roster-row-fill").bounds();
        assert_near(fill.origin.x, 16.0, "rail row x");
        assert_near(fill.origin.y, 128.0 + 58.0 * index as f32, "rail row y");
        assert_eq!(fill.size, size(px(55.0), px(55.0)));
    }
    for (index, id) in ["sidebar-search", "sidebar-new-bot"]
        .into_iter()
        .enumerate()
    {
        let button = window.find(id).bounds();
        assert_eq!(
            button,
            Bounds::new(
                point(px(29.5), px(630.0 + 34.0 * index as f32)),
                size(px(28.0), px(28.0))
            ),
            "{id} sits on the rail centre line 43.5, so its frame rounds out to 29x28 at x=29"
        );
    }
    assert_box(window, "sidebar-server", (16.0, 698.0), (55.0, 54.0));
}

fn assert_pinned_tiles_and_star_badge(cx: &mut HeadlessAppContext) {
    let bots = vec![
        make_bot("p0", "Main", "Hello", true, true),
        make_bot("p1", "Two", "Second", true, false),
        make_bot("p2", "Three", "Third", true, false),
        make_bot("p3", "Four", "", true, false),
        make_bot("u0", "Regular", "Plain row", false, false),
    ];
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some("u0".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );
    cx.simulate_window_scale_factor_change(handle, SCALE_2X);

    drive(cx, handle, |window, _| {
        let pinned = window.find("sidebar-pinned").bounds();
        let regular = window
            .within("roster-row-u0")
            .find("roster-row-fill")
            .bounds();
        assert_near(
            regular.origin.y - pinned.bottom(),
            18.0,
            "pinned to rows gap",
        );

        let tiles = ["p0", "p1", "p2", "p3"]
            .map(|profile| window.find(format!("roster-row-{profile}")).bounds());
        for tile in tiles {
            assert_eq!(tile.size, size(px(95.0), px(92.0)));
        }
        assert_eq!(tiles[0].origin.y, tiles[1].origin.y);
        assert_near(tiles[1].origin.x - tiles[0].right(), 4.0, "tile gap");
        assert_near(tiles[2].origin.y - tiles[0].bottom(), 4.0, "tile row gap");
        assert_near(
            (tiles[0].origin.x - px(12.0)) - (px(227.0) - tiles[1].right()),
            0.0,
            "tiles centred",
        );

        for profile in ["p0", "p1", "p2", "p3"] {
            let id = format!("roster-row-{profile}");
            let tile = window.find(id.clone()).bounds();
            let av = window.within(id).find("roster-avatar").bounds();
            assert_eq!(av.size, size(px(56.0), px(56.0)));
            assert_near(av.origin.y - tile.origin.y, 8.0, "tile avatar top");
            assert_near(av.center().x - tile.center().x, 0.0, "tile avatar centred");
        }
        let avatar = window
            .within("roster-row-p0")
            .find("roster-avatar")
            .bounds();
        let badge = window
            .within("roster-row-p0")
            .find("roster-star-badge")
            .bounds();
        assert_eq!(badge.size, size(px(16.0), px(16.0)));
        assert_eq!(badge.right(), avatar.right());
        assert_eq!(badge.bottom(), avatar.bottom());
        assert!(
            window
                .within("roster-row-p1")
                .try_find("roster-star-badge")
                .is_none()
        );
        assert!(window.try_find("pinned-preview").is_none());
    });
    save(cx, handle, &view, BotWindow::set_appearance, "pinned");

    drive(cx, handle, |window, cx| window.hover("roster-row-p1", cx));
    let tile = cx
        .update_window(handle, |_, window, _| {
            let tile = window.find("roster-row-p1").bounds();
            let card = window.find("pinned-preview").bounds();
            assert_near(card.origin.x - tile.right(), 8.0, "preview card gap");
            assert_near(card.origin.y - tile.origin.y, 6.0, "preview card offset");
            assert_eq!(card.size.width, px(240.0));
            assert_eq!(window.find("pinned-preview").label(), Some("Two"));
            assert!(window.try_find("pinned-preview-text").is_some());
            tile
        })
        .unwrap();
    assert_ne!(
        &sample_pixel(cx, handle, point(tile.left() + px(4.0), tile.center().y))[..3],
        &hex_rgb(tokens::palette(Appearance::Light).bg_sidebar),
        "pinned tile hover fill"
    );
    save(cx, handle, &view, BotWindow::set_appearance, "pinned-hover");

    drive(cx, handle, |window, cx| window.hover("roster-row-p3", cx));
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("pinned-preview").label(), Some("Four"));
        assert!(window.try_find("pinned-preview-text").is_none());
    });
}

fn assert_header_and_details_responsive(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: replay(TOOL_RECORDING, None).rows().to_vec(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );

    drive(cx, handle, |window, _| {
        let pill = window.find("chat-header-identity").bounds();
        let col = window.find("chat-column").bounds();
        assert_eq!(pill.size.height, px(40.0));
        assert_eq!(pill.top(), px(10.0));
        assert_eq!(pill.center().x, col.center().x - px(2.0));
        assert_eq!(
            window.find("chat-header-avatar").bounds().size,
            size(px(24.0), px(24.0))
        );
        assert!(window.try_find("chat-header-chevron").is_none());
        assert!(window.try_find("chat-header-inspector").is_none());
    });

    let rest_width = cx
        .update_window(handle, |_, window, _| {
            window.find("chat-header-identity").bounds().size.width
        })
        .unwrap();
    drive(cx, handle, |window, cx| {
        window.hover("chat-header-identity", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("chat-header-chevron").is_some());
        let hovered = window.find("chat-header-identity").bounds();
        assert!(hovered.size.width > rest_width);
        window.click("chat-header-identity", cx);
    });
    advance(cx, handle, 100);
    let mid_details: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("inspector").bounds().size.width.into()
        })
        .unwrap();
    assert!(
        mid_details > 0.0 && mid_details < 320.0,
        "details panel must slide over 300ms, got {mid_details}"
    );
    advance(cx, handle, 250);
    drive(cx, handle, |window, _| {
        let insp = window.find("inspector").bounds();
        let col = window.find("chat-column").bounds();
        assert_eq!(insp.size.width, px(320.0));
        assert!(window.try_find("inspector-overlay").is_none());
        assert!(col.right() <= insp.left() + px(0.5));
        assert_eq!(
            window.find("inspector-resizer").bounds().size.width,
            px(6.0)
        );
    });
    drive(cx, handle, |window, _| {
        let insp = window.find("inspector").bounds();
        let gear = window.find("inspector-manage").bounds();
        assert_eq!(gear.size, size(px(36.0), px(36.0)));
        assert_eq!(gear.left() - insp.left(), px(12.0));
        assert_eq!(gear.top() - insp.top(), px(12.0));
        let close = window.find("inspector-close").bounds();
        assert_eq!(close.size, size(px(36.0), px(36.0)));
        assert_eq!(insp.right() - close.right(), px(12.0));
        assert_eq!(close.top() - insp.top(), px(12.0));
        let avatar = window.find("inspector-avatar").bounds();
        assert_eq!(avatar.size, size(px(64.0), px(64.0)));
        assert_eq!(avatar.top() - insp.top(), px(68.0));
        assert!((avatar.center().x - insp.center().x).abs() <= px(0.5));
        let tabs = window.find("inspector-tabs").bounds();
        assert_eq!(tabs.top() - insp.top(), px(194.0));
        assert_eq!(tabs.size.height, px(26.0));
        assert!((tabs.center().x - insp.center().x).abs() <= px(0.5));
        let bot_card = window.find("inspector-bot").bounds();
        assert_eq!(bot_card.left() - insp.left(), px(16.0));
        assert_eq!(bot_card.size.width, px(288.0));
    });
    assert_icon_centred(cx, handle, "inspector-manage");
    assert_icon_centred(cx, handle, "inspector-close");
    drive(cx, handle, |window, cx| {
        let handle_pt = window.find("inspector-resizer").bounds().center();
        window.drag(handle_pt, point(handle_pt.x - px(16.0), handle_pt.y), cx);
    });
    drive(cx, handle, |window, cx| {
        let width: f32 = window.find("inspector").bounds().size.width.into();
        assert!(width > 320.0 && width <= 336.5, "got {width}");
        let handle_pt = window.find("inspector-resizer").bounds().center();
        window.drag(handle_pt, point(handle_pt.x + px(40.0), handle_pt.y), cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("inspector").bounds().size.width, px(300.0));
        window.double_click("inspector-resizer", cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("inspector").bounds().size.width, px(320.0));
    });

    resize_window(cx, handle, 760.0, 760.0);
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("inspector-overlay").is_some());
        let insp = window.find("inspector").bounds();
        let pane = window.find("chat-pane").bounds();
        let col = window.find("chat-column").bounds();
        assert_eq!(insp.size.width, px(320.0));
        assert_eq!(pane.right() - insp.right(), px(16.0));
        assert_eq!(col.size.width, pane.size.width);
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "details-overlay-760",
    );

    resize_window(cx, handle, 512.0, 760.0);
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("inspector-overlay").is_some());
        let insp = window.find("inspector").bounds();
        let pane = window.find("chat-pane").bounds();
        assert_eq!(insp.size.width, px(320.0));
        assert_eq!(pane.right() - insp.right(), px(16.0));
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "details-overlay-512",
    );
    resize_window(cx, handle, 620.0, 560.0);
    set_zoom(cx, handle, &view, 2.0);
    drive(cx, handle, |window, _| {
        let panel = window.find("inspector").bounds();
        assert_eq!(panel.left(), px(32.0));
        assert_eq!(panel.right(), px(588.0));
    });
    set_zoom(cx, handle, &view, 1.0);
}

fn open_plain_bot_window(cx: &mut HeadlessAppContext) -> AnyWindowHandle {
    open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    )
    .0
}

fn press_and_drag(window: &mut Window, from: Point<Pixels>, to: Point<Pixels>, cx: &mut App) {
    window.dispatch_event(
        MouseDownEvent {
            position: from,
            button: MouseButton::Left,
            click_count: 1,
            modifiers: Modifiers::none(),
            first_mouse: true,
        }
        .to_platform_input(),
        cx,
    );
    window.dispatch_event(
        MouseMoveEvent {
            position: to,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::none(),
        }
        .to_platform_input(),
        cx,
    );
}

fn assert_header_and_menu_centring(cx: &mut HeadlessAppContext) {
    let handle = open_plain_bot_window(cx);
    drive(cx, handle, |window, cx| {
        let pill = window.find("chat-header-identity").bounds().center().y;
        assert_eq!(
            window.find("chat-header-identity").bounds().center().x,
            px(638.0)
        );
        for id in ["chat-header-avatar", "chat-header-name"] {
            assert_eq!(window.find(id).bounds().center().y, pill, "{id}");
        }
        window.hover("chat-header-identity", cx);
    });
    drive(cx, handle, |window, _| {
        let pill = window.find("chat-header-identity").bounds().center().y;
        assert_eq!(window.find("chat-header-chevron").bounds().center().y, pill);
    });
    let chevron = cx
        .update_window(handle, |_, window, _| {
            window.find("chat-header-chevron").bounds()
        })
        .unwrap();
    assert_ink_centred(cx, handle, "chat-header-chevron", chevron);

    drive(cx, handle, |window, cx| {
        window.click("chat-header-identity", cx)
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, cx| {
        window.click("inspector-manage", cx)
    });
    drive(cx, handle, |window, _| {
        let first = window.find("ctx-bot-unread").bounds();
        assert_eq!(first.size.height, px(32.0));
        let gear = window.find("inspector-manage").bounds();
        let menu = window.find("context-menu").bounds();
        assert_near(menu.left() - gear.left(), 0.0, "manage menu left");
        assert_near(menu.top() - gear.bottom(), 4.0, "manage menu gap");
    });
    let row = cx
        .update_window(handle, |_, window, _| {
            window.find("ctx-bot-unread").bounds()
        })
        .unwrap();
    let slot = Bounds::centered_at(
        point(
            row.left() + px(tokens::MENU_ROW_PAD_X + tokens::MENU_ICON_SIZE / 2.0),
            row.center().y,
        ),
        size(px(tokens::MENU_ICON_SIZE + 6.0), row.size.height - px(6.0)),
    );
    advance(cx, handle, 160);
    assert_ink_centred(cx, handle, "ctx-bot-unread icon", slot);
}

fn assert_titlebar_buttons_and_pressed_state(cx: &mut HeadlessAppContext) {
    let handle = open_plain_bot_window(cx);
    drive(cx, handle, |window, cx| {
        window.click("chat-header-identity", cx);
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, cx| {
        let pill = window.find("chat-header-identity").bounds().center();
        press_and_drag(window, pill, point(pill.x, pill.y + px(40.0)), cx);
        window.dispatch_event(
            MouseUpEvent {
                position: point(pill.x, pill.y + px(40.0)),
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::none(),
            }
            .to_platform_input(),
            cx,
        );
        let gear = window.find("inspector-manage").bounds().center();
        press_and_drag(window, gear, point(gear.x + px(1.0), gear.y), cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.find("inspector-manage-surface").bounds().size.width < px(36.0));
        let gear = window.find("inspector-manage").bounds().center();
        window.dispatch_event(
            MouseMoveEvent {
                position: gear,
                pressed_button: None,
                modifiers: Modifiers::none(),
            }
            .to_platform_input(),
            cx,
        );
    });
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("inspector-manage-surface").bounds().size,
            size(px(36.0), px(36.0))
        );
    });

    let mut own = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(hermes_ui::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    own.update(gpui_kit::init);
    let handle = open_plain_bot_window(&mut own);
    let band = own
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let pill = window.find("chat-header-identity").bounds();
            point(pill.right() + px(60.0), pill.center().y)
        })
        .unwrap();
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let moved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        own.update_window(handle, |_, window, cx| {
            press_and_drag(window, band, point(band.x + px(40.0), band.y), cx);
        })
    }));
    std::panic::set_hook(quiet);
    assert!(
        moved.is_err(),
        "a press and drag on empty titlebar space must start a window move"
    );
}

fn assert_bubbles_tint_emoji_and_grouping(cx: &mut HeadlessAppContext) {
    let rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {"id": 1, "body": {"User": {"submission_id": "u1", "text": "First user line"}}},
        {"id": 2, "body": {"User": {"submission_id": "u2", "text": "Second user line"}}},
        {"id": 3, "body": {"Assistant": {"turn_id": "a1", "segment": 0, "text": "First bot reply with [a link](https://example.com)", "streaming": false}}},
        {"id": 4, "body": {"Assistant": {"turn_id": "a1", "segment": 1, "text": "Second bot reply", "streaming": false}}},
        {"id": 5, "body": {"User": {"submission_id": "u3", "text": "🎉"}}},
        {"id": 6, "body": {"Assistant": {"turn_id": "a2", "segment": 0, "text": "👍🏽", "streaming": false}}},
    ]))
    .unwrap();
    let bots = five_bots();
    let bot_color = Look::from_id("kenny").color;
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );

    drive(cx, handle, |window, _| {
        let pane = window.find("transcript").bounds();
        let users = window.find_all("transcript-user");
        let bots_rows = window.find_all("transcript-assistant");
        assert_eq!(users.len(), 3);
        assert_eq!(bots_rows.len(), 3);

        let u0 = users[0].bounds();
        let u1 = users[1].bounds();
        let b0 = bots_rows[0].bounds();
        let b1 = bots_rows[1].bounds();
        let emoji_u = users[2].bounds();
        let emoji_b = bots_rows[2].bounds();

        assert_eq!(u0.size.height, px(36.0));
        assert_eq!(u1.size.height, px(36.0));
        assert_eq!(b1.size.height, px(36.0));

        assert_eq!(u1.top() - u0.bottom(), px(4.0));
        assert_eq!(b0.top() - u1.bottom(), px(16.0));
        assert_eq!(b1.top() - b0.bottom(), px(4.0));

        let composer = window.find("composer").bounds();
        assert_eq!(
            u0.right(),
            composer.right(),
            "user bubbles end at the column edge"
        );
        assert_eq!(
            b0.left(),
            composer.left(),
            "bot bubbles start at the column edge"
        );
        assert!(
            pane.bottom() > composer.bottom(),
            "the transcript runs behind the composer: {pane:?} {composer:?}"
        );

        assert_eq!(emoji_u.size.height, px(38.0));
        assert_eq!(emoji_b.size.height, px(38.0));
    });

    for appearance in [Appearance::Light, Appearance::Dark] {
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| this.set_appearance(appearance, cx));
        });
        let (u0, b0, emoji_u) = cx
            .update_window(handle, |_, window, _| {
                let users = window.find_all("transcript-user");
                let bots_rows = window.find_all("transcript-assistant");
                (users[0].bounds(), bots_rows[0].bounds(), users[2].bounds())
            })
            .unwrap();
        if appearance == Appearance::Dark {
            let agent_px = sample_pixel(cx, handle, point(b0.origin.x + px(4.0), b0.center().y));
            assert_rgb_close(agent_px, [0x1f, 0x1f, 0x1f], "dark bot bubble is #1F1F1F");
        }
        let bubble_px = sample_pixel(cx, handle, point(u0.origin.x + px(4.0), u0.center().y));
        let accent = tokens::bot_accent(bot_color, appearance);
        assert_rgb_close(
            bubble_px,
            hex_rgba_rgb(accent.bubble_user),
            &format!("{appearance:?} user bubble tint"),
        );

        let emoji_bg = sample_pixel(
            cx,
            handle,
            point(emoji_u.origin.x + px(1.0), emoji_u.origin.y + px(1.0)),
        );
        let palette = tokens::palette(appearance);
        assert_rgb_close(
            emoji_bg,
            hex_rgb(palette.bg_pane),
            &format!("{appearance:?} standalone emoji has no bubble"),
        );
    }
    save(cx, handle, &view, BotWindow::set_appearance, "bubbles");
}

fn assert_composer_shape_model_and_keys(cx: &mut HeadlessAppContext) {
    let sent: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let sent_capture = sent.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    move |draft, _, _| {
                        sent_capture.borrow_mut().push(draft.text);
                        true
                    },
                    window,
                    cx,
                )
            })
        },
    );

    let column = |pane: f32| (pane - 32.0).min(768.0);
    drive(cx, handle, |window, _| {
        let comp = window.find("composer").bounds();
        let pane = window.find("chat-column").bounds();
        assert_eq!(comp.size.width, px(column(f32::from(pane.size.width))));
        assert_eq!(comp.size.height, px(44.0));
        assert_eq!(pane.bottom() - comp.bottom(), px(16.0));
        assert_eq!(comp.center().x, pane.center().x);
        assert!(window.try_find("composer-controls-row").is_none());
        let attach = window.find("composer-attach").bounds();
        assert_eq!(attach.size, size(px(28.0), px(28.0)));
        assert_eq!(attach.left() - comp.left(), px(8.0));
        assert_eq!(attach.center().y, comp.center().y);
        assert_eq!(
            window.find("composer-input").bounds().left() - comp.left(),
            px(44.0)
        );
        let send = window.find("composer-send").bounds();
        assert_eq!(send.size, size(px(28.0), px(28.0)));
        assert_eq!(comp.right() - send.right(), px(8.0));
        assert_eq!(send.center().y, comp.center().y);
    });

    let sidebar: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("chat-pane").bounds().left().into()
        })
        .unwrap();
    for pane_w in [500.0, 800.0, 1200.0, 1800.0] {
        resize_window(cx, handle, sidebar + pane_w, 760.0);
        advance(cx, handle, 250);
        drive(cx, handle, |window, _| {
            let pane = window.find("chat-pane").bounds();
            let comp = window.find("composer").bounds();
            assert_eq!(pane.size.width, px(pane_w), "pane width");
            assert_eq!(
                comp.size.width,
                px(column(pane_w)),
                "composer at pane {pane_w}"
            );
            assert_eq!(comp.size.height, px(44.0));
            assert_eq!(comp.center().x, pane.center().x);
            assert_eq!(pane.bottom() - comp.bottom(), px(16.0));
        });
    }
    resize_window(cx, handle, 1280.0, 760.0);
    advance(cx, handle, 250);
    drive(cx, handle, |window, _| {
        let comp = window.find("composer").bounds();
        assert_eq!(comp.size.width, px(768.0));
        assert_eq!(
            comp.center().x,
            window.find("chat-column").bounds().center().x
        );
    });

    resize_window(cx, handle, 760.0, 760.0);
    advance(cx, handle, 250);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.width, px(488.0));
    });

    resize_window(cx, handle, 512.0, 760.0);
    advance(cx, handle, 250);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.width, px(392.0));
    });

    resize_window(cx, handle, 1040.0, 760.0);
    advance(cx, handle, 250);

    let send = cx
        .update_window(handle, |_, window, _| window.find("composer-send").bounds())
        .unwrap();
    let fill_at = point(send.left() + px(5.0), send.center().y);
    let idle = sample_pixel(cx, handle, fill_at);
    assert_rgb_close(idle, [0xff, 0xff, 0xff], "an idle send button is white");
    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.input("h", cx);
    });
    advance(cx, handle, 50);
    let mid = sample_pixel(cx, handle, fill_at);
    let ready_fill =
        hex_rgb(tokens::bot_accent(Look::from_id("kenny").color, Appearance::Light).cta_bg);
    assert!(
        mid[..3] != idle[..3] && mid[..3] != ready_fill[..],
        "the send fill is mid transition at 50ms: {mid:?}"
    );
    advance(cx, handle, 300);
    assert_rgb_close(
        sample_pixel(cx, handle, fill_at),
        ready_fill,
        "send takes the bot colour",
    );
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer").bounds().size.height, px(44.0));
        assert!(window.try_find("composer-controls-row").is_none());
        window.input("i", cx);
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.height, px(44.0));
        assert!(window.try_find("composer-controls-row").is_none());
    });
    drive(cx, handle, |window, cx| {
        window.input(" there, short notes stay on the one row", cx);
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.height, px(44.0));
        assert_eq!(window.find("composer-input").bounds().size.height, px(20.0));
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "composer-short",
    );

    drive(cx, handle, |window, cx| {
        window.input(
            " until the line runs past the model name, then the text takes a row of its own",
            cx,
        );
    });
    advance(cx, handle, 80);
    let mid_h: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("composer").bounds().size.height.into()
        })
        .unwrap();
    assert!(
        mid_h > 44.0 && mid_h < 96.0,
        "composer should animate height over 300ms, got {mid_h}"
    );
    advance(cx, handle, 260);
    drive(cx, handle, |window, _| {
        let comp = window.find("composer").bounds();
        let input_row = window.find("composer-input-row").bounds();
        let controls_row = window.find("composer-controls-row").bounds();
        let input = window.find("composer-input").bounds();
        assert_eq!(comp.size.height, px(96.0));
        assert_eq!(
            window.find("chat-column").bounds().bottom() - comp.bottom(),
            px(16.0)
        );
        assert_eq!(input.left() - comp.left(), px(12.0));
        assert_eq!(comp.right() - input.right(), px(12.0));
        assert_eq!(input.top() - comp.top(), px(10.0));
        assert_eq!(input.size.height, px(40.0));
        assert!(input_row.bottom() <= controls_row.top() + px(0.5));
        let attach = window.find("composer-attach").bounds();
        assert_eq!(attach.left() - comp.left(), px(8.0));
        assert_eq!(comp.bottom() - attach.bottom(), px(8.0));
        let send = window.find("composer-send").bounds();
        assert_eq!(comp.right() - send.right(), px(8.0));
        assert_eq!(comp.bottom() - send.bottom(), px(8.0));
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "composer-wrap",
    );

    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| {
            this.composer().update(cx, |composer, cx| {
                composer.set_text("short again", window, cx)
            });
        });
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.height, px(44.0));
        assert!(window.try_find("composer-controls-row").is_none());
    });

    drive(cx, handle, |window, cx| {
        window.press("shift-enter", cx);
        window.input("line 2", cx);
    });
    assert!(sent.borrow().is_empty());
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.height, px(96.0));
    });

    for line in 3..=8 {
        drive(cx, handle, |window, cx| {
            window.press("shift-enter", cx);
            window.input(&format!("line {line}"), cx);
        });
    }
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("composer").bounds().size.height,
            px(10.0 + 6.0 * 20.0 + 2.0 + 44.0),
            "composer must cap at 6 rows then scroll"
        );
    });

    drive(cx, handle, |window, cx| {
        window.press("enter", cx);
    });
    assert_eq!(sent.borrow().len(), 1);
    assert!(sent.borrow()[0].contains('\n'));
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| this.finish_submission(true, window, cx));
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer").bounds().size.height, px(44.0));
        window.click("composer-attach", cx);
    });
    drive(cx, handle, |window, _| {
        let comp = window.find("composer").bounds();
        let menu = window.find("composer-attach-menu").bounds();
        assert_eq!(menu.size.width, px(202.0));
        assert_eq!(comp.left() - menu.left(), px(1.0));
        assert_eq!(comp.top() - menu.bottom(), px(3.0));
        let first = window.find("composer-attach-file").bounds();
        let second = window.find("composer-attach-image").bounds();
        assert_eq!(first.size, size(px(188.0), px(32.0)));
        assert_eq!(second.top() - first.top(), px(34.0));
        assert_eq!(first.left() - menu.left(), px(7.0));
    });
    advance(cx, handle, 160);
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "composer-plus-menu",
    );
    resize_window(
        cx,
        handle,
        tokens::WINDOW_MIN_WIDTH,
        tokens::WINDOW_MIN_HEIGHT,
    );
    set_zoom(cx, handle, &view, 2.0);
    drive(cx, handle, |window, _| {
        let composer = window.find("composer").bounds();
        let menu = window.find("composer-attach-menu").bounds();
        assert!(menu.right() <= composer.right());
        assert_eq!(composer.top() - menu.bottom(), px(6.0));
        assert!(menu.contains(&window.find("composer-attach-image").bounds().center()));
    });
    set_zoom(cx, handle, &view, 1.0);
}

fn assert_scroll_to_bottom_and_motion(cx: &mut HeadlessAppContext) {
    let streaming = streaming_overflow_session();
    let mut rows = streaming.rows().to_vec();
    let initial_rows = rows.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: initial_rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );

    drive(cx, handle, |window, cx| {
        window.render_frame(cx);
        assert!(newest_reply_is_in_view(window));
        assert!(window.try_find("scroll-to-bottom").is_none());
        let newest = window.find_by_label(NEWEST_REPLY).bounds();
        let composer = window.find("composer").bounds();
        assert_eq!(
            composer.top() - newest.bottom(),
            px(16.0),
            "the newest row ends 16 above the capsule"
        );
    });

    check_find_restores_tail(cx, handle);
    drive(cx, handle, |_, cx| {
        let transcript = view.read(cx).transcript().read(cx);
        transcript.list_state().scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.0),
        });
        view.update(cx, |_, cx| cx.notify());
    });
    advance(cx, handle, 40);
    let mid_y: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("scroll-to-bottom").bounds().origin.y.into()
        })
        .unwrap();
    advance(cx, handle, 150);
    drive(cx, handle, |window, _| {
        let btn = window.find("scroll-to-bottom").bounds();
        let pane = window.find("transcript").bounds();
        let composer = window.find("composer").bounds();
        assert_eq!(btn.size, size(px(32.0), px(32.0)));
        let btn_cx: f32 = btn.center().x.into();
        let pane_cx: f32 = pane.center().x.into();
        assert!((btn_cx - pane_cx).abs() <= 1.0);
        assert_eq!(btn.center().x, composer.center().x);
        assert_eq!(
            composer.top() - btn.bottom(),
            px(8.0),
            "8 above the capsule"
        );
        let settled_y: f32 = btn.origin.y.into();
        assert!(
            settled_y < mid_y,
            "scroll-to-bottom should rise 6px during fade: mid={mid_y}, settled={settled_y}"
        );
    });
    save(cx, handle, &view, BotWindow::set_appearance, "scroll-btn");

    drive(cx, handle, |window, cx| {
        window.click("scroll-to-bottom", cx);
    });
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(newest_reply_is_in_view(window));
        assert!(window.try_find("scroll-to-bottom").is_none());
    });

    let new_row: Row = serde_json::from_value(serde_json::json!({
        "id": 999,
        "body": {"User": {"submission_id": "anim-1", "text": "Fresh animated row"}}
    }))
    .unwrap();
    rows.push(new_row);
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&rows, cx));
    });
    let start_y: f32 = cx
        .update_window(handle, |_, window, _| {
            window
                .find_by_label("Fresh animated row")
                .bounds()
                .origin
                .y
                .into()
        })
        .unwrap();
    advance(cx, handle, 260);
    let end_y: f32 = cx
        .update_window(handle, |_, window, _| {
            window
                .find_by_label("Fresh animated row")
                .bounds()
                .origin
                .y
                .into()
        })
        .unwrap();
    let rise = start_y - end_y;
    assert!(
        (rise - 12.0).abs() <= 1.0,
        "new row should slide up 12px over 240ms, got delta {rise}"
    );

    let btn_center = cx
        .update_window(handle, |_, window, _| {
            assert_eq!(
                window.find("sidebar-new-bot-surface").bounds().size,
                size(px(36.0), px(36.0))
            );
            window.find("sidebar-new-bot").bounds().center()
        })
        .unwrap();
    drive(cx, handle, |window, cx| {
        window.dispatch_event(
            MouseDownEvent {
                position: btn_center,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::none(),
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
    });
    drive(cx, handle, |window, cx| {
        let pressed_w: f32 = window
            .find("sidebar-new-bot-surface")
            .bounds()
            .size
            .width
            .into();
        assert!(
            pressed_w < 36.0 && (pressed_w - 36.0 * 0.98).abs() <= 0.5,
            "pressed button should scale to 0.98, got {pressed_w}"
        );
        window.dispatch_event(
            MouseUpEvent {
                position: btn_center,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::none(),
            }
            .to_platform_input(),
            cx,
        );
    });
}

fn assert_find_occurrences(cx: &mut HeadlessAppContext) {
    const TEXT: &str = "İ — **CaFÉ** and then [café](https://example.org/café)";
    let (handle, _) = open_table_window(cx, TEXT, tokens::WINDOW_HEIGHT);
    cx.simulate_window_scale_factor_change(handle, 1.0);
    drive(cx, handle, |window, cx| window.press("cmd-f", cx));
    drive(cx, handle, |window, cx| window.input("cAfÉ", cx));
    let active_x = |cx: &mut HeadlessAppContext, status: &str| {
        let bubble = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                assert_eq!(window.find("find-status").label(), Some(status));
                window.find_by_label(TEXT).bounds()
            })
            .unwrap();
        let shot = Shot::take(cx, handle);
        let xs = f32::from(bubble.left()) as usize..f32::from(bubble.right()) as usize;
        let ys = f32::from(bubble.top()) as usize..f32::from(bubble.bottom()) as usize;
        let marked = xs
            .filter(|&x| {
                ys.clone().any(|y| {
                    let [red, green, blue] = shot.pixel(x, y);
                    red - green > 40 && green - blue > 60
                })
            })
            .collect::<Vec<_>>();
        assert!(marked.len() >= 12, "missing active highlight for {status}");
        marked[marked.len() / 2]
    };
    let first = active_x(cx, "1 of 2");
    drive(cx, handle, |window, cx| window.press("enter", cx));
    let second = active_x(cx, "2 of 2");
    assert!(second > first + 50);
    drive(cx, handle, |window, cx| window.click("find-previous", cx));
    assert_eq!(active_x(cx, "1 of 2"), first);
}

fn check_find_restores_tail(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    drive(cx, handle, |window, cx| window.press("cmd-f", cx));
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("find-bar").is_some());
        window.input("each queue", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("find-status").label(), Some("1 of 18"));
        window.click("find-previous", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("find-status").label(), Some("18 of 18"));
        window.press("enter", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("find-status").label(), Some("1 of 18"));
        window.press("escape", cx);
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("find-bar").is_none());
        assert!(newest_reply_is_in_view(window));
    });
}

fn assert_roster_ordering_and_streaming_tail(cx: &mut HeadlessAppContext) {
    let bots = vec![
        BotSummary {
            profile: "rest-bot".to_owned(),
            name: "Rest".to_owned(),
            preview: "Plain".to_owned(),
            last_active_unix: None,
            activity: Activity::Idle,
            attention: Attention::None,
            pinned: false,
            pin_order: None,
            section: None,
            description: String::new(),
            model: String::new(),
            provider: String::new(),
            is_default: false,
            look_shape: String::new(),
            look_color: String::new(),
            look_extras: Vec::new(),
            hidden: false,
            bot_chat_id: None,
        },
        BotSummary {
            profile: "sec-bot".to_owned(),
            name: "Section Bot".to_owned(),
            preview: "In section".to_owned(),
            last_active_unix: None,
            activity: Activity::Idle,
            attention: Attention::None,
            pinned: false,
            pin_order: None,
            section: Some("Work".to_owned()),
            description: String::new(),
            model: String::new(),
            provider: String::new(),
            is_default: false,
            look_shape: String::new(),
            look_color: String::new(),
            look_extras: Vec::new(),
            hidden: false,
            bot_chat_id: None,
        },
        BotSummary {
            profile: "pin-bot".to_owned(),
            name: "Pinned".to_owned(),
            preview: "Pinned".to_owned(),
            last_active_unix: None,
            activity: Activity::Idle,
            attention: Attention::None,
            pinned: true,
            pin_order: None,
            section: None,
            description: String::new(),
            model: String::new(),
            provider: String::new(),
            is_default: false,
            look_shape: String::new(),
            look_color: String::new(),
            look_extras: Vec::new(),
            hidden: false,
            bot_chat_id: None,
        },
    ];
    let streaming = streaming_overflow_session();
    let rows = streaming.rows().to_vec();

    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some("pin-bot".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);

        let pin_y = window.find("roster-row-pin-bot").bounds().origin.y;
        let sec_header_y = window.find("roster-section-Work").bounds().origin.y;
        let sec_y = window.find("roster-row-sec-bot").bounds().origin.y;
        let rest_y = window.find("roster-row-rest-bot").bounds().origin.y;
        assert!(pin_y < sec_header_y);
        assert!(sec_header_y < sec_y);
        assert!(sec_y < rest_y);

        assert!(newest_reply_is_in_view(window));
    })
    .unwrap();

    drive(cx, handle, |_, cx| {
        let transcript = view.read(cx).transcript().read(cx);
        transcript.list_state().scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.0),
        });
    });
    drive(cx, handle, |window, _| {
        assert!(!newest_reply_is_in_view(window));
    });
    let other_chat = streaming.rows().to_vec();
    drive(cx, handle, |window, cx| {
        view.update(cx, |view, cx| {
            view.set_selected(Some("sec-bot".to_owned()), window, cx);
            view.set_rows(&other_chat, cx);
        });
    });
    drive(cx, handle, |window, _| {
        assert!(newest_reply_is_in_view(window));
    });
    let shrunk = other_chat[..1].to_vec();
    drive(cx, handle, |_, cx| {
        view.update(cx, |view, cx| view.set_rows(&shrunk, cx));
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find_by_label(NEWEST_REPLY).is_none());
    });
}

fn newest_reply_is_in_view(window: &Window) -> bool {
    let pane = window.find("transcript").bounds();
    window.try_find_by_label(NEWEST_REPLY).is_some_and(|reply| {
        let reply = reply.bounds();
        reply.top() >= pane.top() && reply.bottom() <= pane.bottom()
    })
}

fn assert_approval_card_answers(cx: &mut HeadlessAppContext) {
    let pending = replay(APPROVAL_RECORDING, Some("approval.request"));
    let settled = replay(APPROVAL_RECORDING, None);
    let rows = pending.rows().to_vec();
    let answers: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let capture = answers.clone();

    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_on_answer(
                    Rc::new(move |prompt_id, choice, _, _| {
                        capture
                            .borrow_mut()
                            .push((prompt_id.to_owned(), choice.to_owned()));
                        true
                    }),
                    cx,
                );
                view
            })
        },
    );

    save(cx, handle, &view, BotWindow::set_appearance, "approval");

    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find_all("transcript-ask").len(), 1);
        let labels: Vec<_> = (0..4usize)
            .map(|index| {
                window
                    .find(("transcript-ask-choice", index))
                    .label()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(
            labels,
            ["Allow once", "Deny", "Allow this session", "Always allow"]
        );
        window.click(("transcript-ask-choice", 1usize), cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        answers.borrow().as_slice(),
        [(
            "8daeaca405524874beea7a3d1ca5dbb2".to_owned(),
            "deny".to_owned()
        )]
    );

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.set_rows(settled.rows(), cx));
        window.render_frame(cx);
        assert!(window.try_find(("transcript-ask-choice", 0usize)).is_none());
        assert!(window.try_find("transcript-ask-settled").is_some());
    })
    .unwrap();
}

fn assert_stop_button_and_working_indicator(cx: &mut HeadlessAppContext) {
    let mut bots = five_bots();
    bots[0].activity = Activity::Thinking {
        status: "Searching docs".to_owned(),
    };
    let mut session = replay(TOOL_RECORDING, Some("thinking.delta"));
    let rows = session.rows().to_vec();

    let sent = Rc::new(RefCell::new(Vec::new()));
    let sent_capture = sent.clone();
    let interrupts: Rc<RefCell<usize>> = Rc::new(RefCell::new(0));
    let interrupt_capture = interrupts.clone();
    let initial_bots = bots.clone();

    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: initial_bots,
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: 0.25,
                        prefs: WindowPrefs::default(),
                    },
                    move |draft, _, _| {
                        sent_capture
                            .borrow_mut()
                            .push((draft.text, draft.interrupt));
                        true
                    },
                    window,
                    cx,
                );
                view.set_on_interrupt(
                    Rc::new(move |_, _| *interrupt_capture.borrow_mut() += 1),
                    cx,
                );
                view
            })
        },
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let working = window.find("transcript-working");
        assert_eq!(working.label(), Some("Searching docs"));
        assert_eq!(working.bounds().size.height, px(36.0));
        let stop = window.find("composer-stop");
        assert_eq!(stop.role(), Some(Role::Button));
        assert_eq!(stop.label(), Some("Stop"));
        assert!(window.try_find("composer-send").is_none());
    })
    .unwrap();
    let stop_bounds = cx
        .update_window(handle, |_, window, _| window.find("composer-stop").bounds())
        .unwrap();
    let stop_px = sample_pixel(
        cx,
        handle,
        point(stop_bounds.origin.x + px(4.0), stop_bounds.center().y),
    );
    assert_rgb_close(
        stop_px,
        hex_rgb(tokens::LIGHT.danger_primary),
        "stop button is red",
    );

    let shot_a = cx.capture_screenshot(handle).unwrap();
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("working.png");
    shot_a.save(&path).unwrap();
    println!("{}", path.display());

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.set_clock(NOW_UNIX, 0, 0.60, cx));
        window.render_frame(cx);
    })
    .unwrap();
    let shot_b = cx.capture_screenshot(handle).unwrap();
    assert!(shot_a != shot_b, "working dots must animate with avatar_t");

    cx.update_window(handle, |_, window, cx| {
        window.click("composer-stop", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(*interrupts.borrow(), 1);

    cx.update_window(handle, |_, window, cx| {
        window.click("composer-input", cx);
        window.input("queued message", cx);
        assert!(window.try_find("composer-stop").is_none());
        assert!(window.try_find("composer-send").is_some());
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(sent.borrow().as_slice(), [("queued message".into(), true)]);
    assert_eq!(*interrupts.borrow(), 1, "the submission owns the interrupt");

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| {
            this.finish_submission(true, window, cx);
            let prefs = UserPrefs {
                busy_send: BusySend::Queue,
                ..this.user_prefs()
            };
            this.set_user_prefs(prefs, window, cx);
        });
        window.click("composer-input", cx);
        window.input("run after", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        sent.borrow().as_slice(),
        [("queued message".into(), true), ("run after".into(), false)]
    );
    assert_eq!(
        *interrupts.borrow(),
        1,
        "queue mode sends without interrupting"
    );
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| this.finish_submission(true, window, cx));
        window.click("composer-input", cx);
        window.input("send now", cx);
        window.press("secondary-enter", cx);
    });
    assert_eq!(sent.borrow().last(), Some(&("send now".to_owned(), true)));
    assert_eq!(*interrupts.borrow(), 1);

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.finish_submission(true, window, cx));
        window.render_frame(cx);
        assert!(window.try_find("composer-stop").is_some());

        bots[0].activity = Activity::Thinking {
            status: String::new(),
        };
        view.update(cx, |this, cx| this.set_bots(&bots, cx));
        window.render_frame(cx);
        assert_eq!(window.find("transcript-working").label(), Some("Thinking"));

        bots[0].activity = Activity::Working {
            tool: "terminal".to_owned(),
        };
        view.update(cx, |this, cx| this.set_bots(&bots, cx));
        window.render_frame(cx);
        assert_eq!(
            window.find("transcript-working").label(),
            Some("Running a command")
        );

        let next_seq = session.last_seq() + 1;
        let epoch = session.replay_epoch().map(str::to_owned);
        session.apply(&Envelope {
            replay_epoch: epoch,
            seq: Some(next_seq),
            session_id: Some("s1".to_owned()),
            execution_generation: Some(1),
            admission_id: None,
            event: Event::MessageDelta(MessageDelta {
                turn_id: "t-1".to_owned(),
                segment: 0,
                offset: 0,
                text: "Streaming now".to_owned(),
            }),
        });
        view.update(cx, |this, cx| this.set_rows(session.rows(), cx));
        window.render_frame(cx);
        assert!(window.try_find("transcript-working").is_none());

        bots[0].activity = Activity::Idle;
        view.update(cx, |this, cx| this.set_bots(&bots, cx));
        window.render_frame(cx);
        assert!(window.try_find("composer-stop").is_none());
        assert!(window.try_find("composer-send").is_some());
    })
    .unwrap();
}

fn assert_empty_chat(cx: &mut HeadlessAppContext) {
    let bots = five_bots();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let empty = window.find("chat-empty");
        assert_eq!(empty.label(), Some("Kenny"));
        let avatar = window.find("chat-empty-avatar").bounds();
        assert_eq!(avatar.size.width, px(64.0));
        assert_eq!(avatar.size.height, px(64.0));
        let empty_cx: f32 = empty.bounds().center().x.into();
        let avatar_cx: f32 = avatar.center().x.into();
        assert!((empty_cx - avatar_cx).abs() <= 1.0);
        assert!(window.try_find("chat-empty-name").is_some());
        assert!(window.try_find("chat-empty-subtitle").is_some());
    })
    .unwrap();

    let shot = cx.capture_screenshot(handle).unwrap();
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("empty.png");
    shot.save(&path).unwrap();
    println!("{}", path.display());

    let session = replay(TOOL_RECORDING, Some("thinking.delta"));
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.set_rows(session.rows(), cx));
        window.render_frame(cx);
        assert!(window.try_find("chat-empty").is_none());
        assert_eq!(window.find_all("transcript-user").len(), 1);
    })
    .unwrap();
}

fn open_markdown_window(
    cx: &mut HeadlessAppContext,
    width: f32,
    height: f32,
) -> (AnyWindowHandle, Entity<BotWindow>) {
    let rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {"id": 1, "body": {"User": {"submission_id": "s-1", "text": "Show me **everything**"}}},
        {"id": 2, "body": {"Routine": {
            "name": "Morning brief", "text": "**Today**\n- Standup at 10\n- Ship the release"
        }}},
        {"id": 3, "body": {"Relay": {"from": "Ada", "text": "Sync the **calendar** first."}}},
        {"id": 4, "body": {"Assistant": {
            "turn_id": "t-1", "segment": 0, "text": "Short first bubble.", "streaming": false
        }}},
        {"id": 5, "body": {"Assistant": {
            "turn_id": "t-1", "segment": 1, "text": MARKDOWN_SAMPLE, "streaming": false
        }}},
        {"id": 6, "body": {"Assistant": {
            "turn_id": "t-2", "segment": 0, "text": "Streaming an **unfinished bold", "streaming": true
        }}},
    ]))
    .unwrap();
    let bots = five_bots();
    open_window_sync(cx, width, height, move |window, cx| {
        cx.new(|cx| {
            BotWindow::new(
                WindowState {
                    bots,
                    selected: Some("kenny".to_owned()),
                    rows,
                    link: Link::Online,
                    server: "hermes.example.com".to_owned(),
                    now_unix: NOW_UNIX,
                    utc_offset: 0,
                    avatar_t: SAMPLE_T,
                    prefs: WindowPrefs::default(),
                },
                |_, _, _| false,
                window,
                cx,
            )
        })
    })
}

fn render_markdown(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_markdown_window(cx, tokens::WINDOW_WIDTH, 1700.0);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("transcript-routine").is_some());
        assert!(window.try_find("transcript-relay").is_some());
        let senders: Vec<String> = window
            .find_all("transcript-sender")
            .iter()
            .filter_map(|sender| sender.label().map(str::to_owned))
            .collect();
        assert_eq!(senders, ["Morning brief", "Ada"]);
    })
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    assert!(
        !light_block_above_composer(cx, handle),
        "dark markdown paints a light block"
    );
    save(cx, handle, &view, BotWindow::set_appearance, "markdown");
}

struct Shot {
    rgba: Vec<u8>,
    width: usize,
}

impl Shot {
    fn take(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> Self {
        let shot = cx.capture_screenshot(handle).unwrap();
        Self {
            width: shot.width() as usize,
            rgba: shot.into_raw(),
        }
    }

    fn pixel(&self, x: usize, y: usize) -> [i32; 3] {
        let at = (y * self.width + x) * 4;
        [0, 1, 2].map(|c| i32::from(self.rgba[at + c]))
    }

    fn ink(&self, area: Bounds<Pixels>, round: bool, bg_at: Point<Pixels>) -> [f32; 4] {
        let bg = self.pixel(f32::from(bg_at.x) as usize, f32::from(bg_at.y) as usize);
        let (left, top) = (f32::from(area.left()), f32::from(area.top()));
        let (right, bottom) = (f32::from(area.right()), f32::from(area.bottom()));
        let (cx, cy, r) = (
            (left + right) / 2.0,
            (top + bottom) / 2.0,
            (right - left) / 2.0,
        );
        let mut found = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for y in top.ceil() as usize..bottom.floor() as usize {
            for x in left.ceil() as usize..right.floor() as usize {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                if round && (fx - cx).hypot(fy - cy) > r {
                    continue;
                }
                let pixel = self.pixel(x, y);
                let diff: i32 = (0..3).map(|c| (pixel[c] - bg[c]).abs()).sum();
                if diff > 96 {
                    found = [
                        found[0].min(fx - 0.5),
                        found[1].min(fy - 0.5),
                        found[2].max(fx + 0.5),
                        found[3].max(fy + 0.5),
                    ];
                }
            }
        }
        assert!(found[0] < found[2], "no ink in {area:?}");
        found
    }
}

fn assert_shot_icon_centred(shot: &Shot, button: Bounds<Pixels>, inset: f32, name: &str) {
    let r = f32::from(button.size.width) / 2.0 - inset;
    let centre = button.center();
    let area = Bounds::centered_at(centre, size(px(2.0 * r), px(2.0 * r)));
    let ink = shot.ink(area, true, point(centre.x, centre.y - px(r - 0.5)));
    let dx = (ink[0] + ink[2]) / 2.0 - f32::from(centre.x);
    let dy = (ink[1] + ink[3]) / 2.0 - f32::from(centre.y);
    println!("centring {name}: ink {ink:?} dx {dx:+.2} dy {dy:+.2}");
    assert!(
        dx.abs() <= 0.5 && dy.abs() <= 0.5,
        "{name} icon off centre by {dx:+.2},{dy:+.2}"
    );
}

fn assert_cap_centred(shot: &Shot, glyph: Bounds<Pixels>, anchor_y: Pixels, name: &str) {
    let ink = shot.ink(glyph, false, glyph.origin);
    let dy = (ink[1] + ink[3]) / 2.0 - f32::from(anchor_y);
    println!("centring {name}: ink {ink:?} dy {dy:+.2}");
    assert!(dy.abs() <= 0.5, "{name} sits {dy:+.2} off the centre line");
}

const WIDE_TABLE: &str = "Here is the plan.\n\n| Task | Owner | Due | Status | Notes |\n| --- | --- | --- | --- | --- |\n| Review pull requests | Scout | Monday | In progress | Two are waiting on a second reviewer before they can merge |\n| Benchmark | Scout | Tuesday | Not started | Needs the new dataset to finish uploading first |\n\n```rust\nlet greeting = \"a code line long enough that it has to scroll sideways inside its own block to be read\";\n```\n\nTell me where to start.";

fn open_table_window(
    cx: &mut HeadlessAppContext,
    text: &'static str,
    height: f32,
) -> (AnyWindowHandle, Entity<BotWindow>) {
    let mut rows: Vec<serde_json::Value> = (0..8)
        .map(|i| {
            serde_json::json!({"id": i + 1, "body": {"Assistant": {
                "turn_id": format!("f-{i}"), "segment": 0,
                "text": "Filler reply that gives the transcript something to scroll.", "streaming": false
            }}})
        })
        .collect();
    rows.push(serde_json::json!({"id": 20, "body": {"User": {"submission_id": "s-t", "text": "Plan my day"}}}));
    rows.push(serde_json::json!({"id": 21, "body": {"Assistant": {
        "turn_id": "t-table", "segment": 0, "text": text, "streaming": false
    }}}));
    let rows: Vec<Row> = serde_json::from_value(serde_json::Value::Array(rows)).unwrap();
    open_window_sync(cx, 1180.0, height, move |window, cx| {
        cx.new(|cx| {
            BotWindow::new(
                WindowState {
                    bots: five_bots(),
                    selected: Some("kenny".to_owned()),
                    rows,
                    link: Link::Online,
                    server: "hermes.example.com".to_owned(),
                    now_unix: NOW_UNIX,
                    utc_offset: 0,
                    avatar_t: SAMPLE_T,
                    prefs: WindowPrefs::default(),
                },
                |_, _, _| false,
                window,
                cx,
            )
        })
    })
}

fn assert_cells_keep_their_ink(shot: &Shot, window: &mut Window) {
    let card = window.find("block-table").bounds();
    let mut rows = vec![
        window
            .within("block-table")
            .find("block-table-header")
            .bounds(),
    ];
    for row_ix in 0..2usize {
        rows.push(window.find(("block-table-row", row_ix)).bounds());
    }
    let cells: Vec<Bounds<Pixels>> = (0..5usize)
        .map(|col| {
            window
                .within("block-table-header")
                .find(("block-table-cell", col))
                .bounds()
        })
        .collect();
    for row in rows {
        for cell in &cells[..4] {
            let edge = cell.right();
            if edge + px(6.0) > card.right() {
                continue;
            }
            let strip = Bounds::from_corners(
                point(edge - px(6.0), row.top() + px(2.0)),
                point(edge + px(6.0), row.bottom() - px(2.0)),
            );
            let bg = shot.pixel(
                f32::from(cell.left() + px(3.0)) as usize,
                f32::from(row.top() + px(3.0)) as usize,
            );
            for y in f32::from(strip.top()) as usize..f32::from(strip.bottom()) as usize {
                for x in f32::from(strip.left()) as usize..f32::from(strip.right()) as usize {
                    let pixel = shot.pixel(x, y);
                    let diff: i32 = (0..3).map(|c| (pixel[c] - bg[c]).abs()).sum();
                    assert!(diff <= 24, "ink crosses the cell edge at x={x} y={y}");
                }
            }
        }
    }
}

fn assert_wide_table_card_and_scroll(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_table_window(cx, WIDE_TABLE, tokens::WINDOW_HEIGHT);
    cx.simulate_window_scale_factor_change(handle, 1.0);
    advance(cx, handle, 300);
    let shot = Shot::take(cx, handle);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let card = window.find("block-table").bounds();
        let inner = window.find(("block-table-inner", 1usize)).bounds();
        let column = window.find("composer").bounds();
        assert_eq!(
            card.size.width,
            px(686.0),
            "the table card is as wide as Grok's"
        );
        assert_eq!(
            card.left(),
            column.left(),
            "the card starts at the column edge"
        );
        assert_eq!(
            inner.size.width,
            card.size.width - px(2.0 * tokens::BORDER_HAIRLINE),
            "five columns fit the card"
        );
        for id in ["block-table-copy", "block-table-copy-tsv"] {
            let copy = window.find(id).bounds();
            assert!(copy.top() >= inner.bottom() && copy.bottom() <= card.bottom());
        }
        let parts = [0usize, 2].map(|i| window.find(("transcript-assistant-part", i)).bounds());
        assert_eq!(card.top() - parts[0].bottom(), px(12.0), "bubble to card");
        assert_eq!(parts[1].top() - card.bottom(), px(12.0), "card to bubble");
        window.simulate_mouse_move(card.center(), cx);
        window.render_frame(cx);
        let tray = window.find("tray-more").bounds();
        assert_eq!(
            tray.right(),
            column.right(),
            "the hover tray fits beside the card"
        );
        let header = window
            .within("block-table")
            .find("block-table-header")
            .bounds();
        let first = window.find(("block-table-row", 0usize)).bounds();
        assert_eq!(first.top(), header.bottom());
        let notes = window
            .within(("block-table-row", 0usize))
            .find(("block-table-cell", 4usize))
            .bounds();
        assert!(
            notes.size.height > px(20.0 + 24.0),
            "the long note wraps inside its cell"
        );
        assert_cells_keep_their_ink(&shot, window);

        window.scroll(
            ("block-table-scroll", 1usize),
            ScrollDelta::Pixels(point(px(-160.0), px(0.0))),
            cx,
        );
        let scrolled = window.find(("block-table-inner", 1usize)).bounds();
        assert_eq!(
            scrolled.left(),
            inner.left(),
            "a table that fits has no sideways scroll range"
        );

        let card_before = window.find("block-table").bounds();
        window.scroll(
            ("block-table-scroll", 1usize),
            ScrollDelta::Pixels(point(px(0.0), px(60.0))),
            cx,
        );
        let card_after = window.find("block-table").bounds();
        assert_eq!(
            card_after.top() - card_before.top(),
            px(60.0),
            "a vertical wheel over the table scrolls the transcript"
        );

        let code = window.find(("block-code-body", 2usize)).bounds();
        let code_text = window.find(("block-code-text", 2usize)).bounds();
        window.scroll(
            ("block-code-body", 2usize),
            ScrollDelta::Pixels(point(px(-120.0), px(0.0))),
            cx,
        );
        let code_scrolled = window.find(("block-code-text", 2usize)).bounds();
        assert!(
            code_text.size.width > code.size.width,
            "the long code line overflows its block"
        );
        assert_eq!(
            code_scrolled.left(),
            code_text.left() - px(120.0),
            "code scrolls sideways"
        );
    })
    .unwrap();
    save(cx, handle, &view, BotWindow::set_appearance, "table-card");
}

const CODE_REPLY: &str = "Here is a snippet.\n\n```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n\nThat prints a greeting.";

fn assert_code_block_card(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_table_window(cx, CODE_REPLY, tokens::WINDOW_HEIGHT);
    cx.simulate_window_scale_factor_change(handle, 1.0);
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    advance(cx, handle, 300);
    let (bubble, block, copy, text) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("block-code-header").is_none());
            assert_eq!(window.find("block-code").label(), Some("rust"));
            let bubble = window
                .find_all("transcript-assistant")
                .last()
                .unwrap()
                .bounds();
            let block = window.find("block-code").bounds();
            let copy = window.find("block-code-copy").bounds();
            let text = window.find(("block-code-text", 1usize)).bounds();
            (bubble, block, copy, text)
        })
        .unwrap();
    assert_eq!(bubble.size.width, px(tokens::BUBBLE_MAX_WIDTH));
    assert_eq!(block.left(), bubble.left() + px(tokens::BUBBLE_PAD_X));
    assert_eq!(block.right(), bubble.right() - px(tokens::BUBBLE_PAD_X));
    assert_eq!(copy.size, size(px(20.0), px(20.0)));
    assert_eq!(
        block.right() - copy.right(),
        px(tokens::CODE_COPY_INSET + 1.0)
    );
    assert_eq!(copy.top() - block.top(), px(tokens::CODE_COPY_INSET + 1.0));

    let palette = tokens::palette(Appearance::Dark);
    let code_rgb = [16, 8, 0].map(|shift| ((palette.bg_code >> shift) & 0xff) as i32);
    let shot = Shot::take(cx, handle);
    let at = |shot: &Shot, x: Pixels, y: Pixels| {
        shot.pixel(f32::from(x) as usize, f32::from(y) as usize)
    };
    assert_eq!(
        at(&shot, block.left() + px(4.0), block.center().y),
        code_rgb,
        "the code block has the darker inset fill"
    );
    assert_ne!(
        at(&shot, block.left() + px(1.0), block.top() + px(1.0)),
        code_rgb,
        "the code block corners are rounded"
    );
    let ink = |shot: &Shot| {
        (f32::from(copy.top()) as usize..f32::from(copy.bottom()) as usize).any(|y| {
            (f32::from(copy.left()) as usize..f32::from(copy.right()) as usize)
                .any(|x| shot.pixel(x, y) != code_rgb)
        })
    };
    assert!(
        !ink(&shot),
        "the copy button hides until the block is hovered"
    );
    assert_eq!(
        text.top() - block.top(),
        px(tokens::CODE_BLOCK_PAD_Y + 1.0),
        "code text starts 5 inside the block like the reference"
    );
    cx.update_window(handle, |_, window, cx| {
        window.simulate_mouse_move(block.center(), cx);
        window.render_frame(cx);
    })
    .unwrap();
    advance(cx, handle, 100);
    assert!(
        ink(&Shot::take(cx, handle)),
        "hovering the block shows copy"
    );
}

const CALLOUT_REPLY: &str =
    "Read this first.\n\n> [!TIP]\n> Press the shortcut twice.\n\nThen carry on.";

fn assert_callout_card(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_table_window(cx, CALLOUT_REPLY, tokens::WINDOW_HEIGHT);
    cx.simulate_window_scale_factor_change(handle, 1.0);
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    advance(cx, handle, 300);
    let (card, title, parts) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let card = window.find(("block-callout", 1usize));
            assert_eq!(card.label(), Some("Tip"));
            let title = window.find(("block-callout-title", 1usize)).bounds();
            let parts = [0usize, 2].map(|i| window.find(("transcript-assistant-part", i)).bounds());
            (card.bounds(), title, parts)
        })
        .unwrap();
    assert_eq!(card.size.width, px(tokens::TABLE_CARD_MAX_WIDTH));
    assert_eq!(
        card.top() - parts[0].bottom(),
        px(tokens::MESSAGE_SEGMENT_GAP)
    );
    assert_eq!(
        parts[1].top() - card.bottom(),
        px(tokens::MESSAGE_SEGMENT_GAP)
    );
    assert_eq!(
        title.left() - card.left(),
        px(tokens::TABLE_CELL_PAD_X + 1.0)
    );
    let palette = tokens::palette(Appearance::Dark);
    let fill = [16, 8, 0].map(|shift| ((palette.bg_elevated >> shift) & 0xff) as i32);
    let shot = Shot::take(cx, handle);
    let at = |x: Pixels, y: Pixels| shot.pixel(f32::from(x) as usize, f32::from(y) as usize);
    assert_eq!(
        at(card.right() - px(8.0), card.center().y),
        fill,
        "callout fill"
    );
    assert_ne!(
        at(card.left() + px(2.0), card.top() + px(2.0)),
        fill,
        "callout corners"
    );
}

const TWELVE_COLUMNS: &str = "Columns.\n\n| First col | Second col | Third col | Fourth col | Fifth col | Sixth col | Seventh col | Eighth col | Ninth col | Tenth col | Eleventh col | Twelfth col |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n| one value | two value | three value | four value | five value | six value | seven value | eight value | nine value | ten value | eleven value | twelve value |";

fn assert_many_columns_scroll(cx: &mut HeadlessAppContext) {
    let (handle, _view) = open_table_window(cx, TWELVE_COLUMNS, tokens::WINDOW_HEIGHT);
    cx.simulate_window_scale_factor_change(handle, 1.0);
    advance(cx, handle, 300);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let card = window.find("block-table").bounds();
        let inner = window.find(("block-table-inner", 1usize)).bounds();
        assert_eq!(card.size.width, px(686.0));
        assert_eq!(
            inner.size.width,
            px(12.0 * tokens::TABLE_COL_MIN_WIDTH),
            "every column shrinks to its minimum before the table scrolls"
        );
        window.scroll(
            ("block-table-scroll", 1usize),
            ScrollDelta::Pixels(point(px(-160.0), px(0.0))),
            cx,
        );
        let scrolled = window.find(("block-table-inner", 1usize)).bounds();
        assert_eq!(
            scrolled.left(),
            inner.left() - px(160.0),
            "twelve columns scroll sideways"
        );
        window.scroll(
            ("block-table-scroll", 1usize),
            ScrollDelta::Pixels(point(px(0.0), px(60.0))),
            cx,
        );
        let card_after = window.find("block-table").bounds();
        let after = window.find(("block-table-inner", 1usize)).bounds();
        assert_eq!(
            after.left() - card_after.left(),
            scrolled.left() - card.left(),
            "a vertical wheel leaves the table's sideways offset alone"
        );
    })
    .unwrap();
}

fn assert_top_fade_over_table(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_table_window(cx, WIDE_TABLE, 300.0);
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    advance(cx, handle, 300);
    let (pane, card, dividers) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let pane = window.find("chat-column").bounds();
            let card = window.find("block-table").bounds();
            window.scroll(
                "transcript",
                ScrollDelta::Pixels(point(px(0.0), pane.top() - px(10.0) - card.top())),
                cx,
            );
            window.render_frame(cx);
            let card = window.find("block-table").bounds();
            let dividers: Vec<f32> = (0..2usize)
                .map(|row| f32::from(window.find(("block-table-row", row)).bounds().top()))
                .collect();
            (pane, card, dividers)
        })
        .unwrap();
    assert_eq!(
        card.top(),
        pane.top() - px(10.0),
        "the card sits under the header"
    );
    let shot = Shot::take(cx, handle);
    let palette = tokens::palette(Appearance::Dark);
    let channel = |rgb: u32| ((rgb >> 16) & 0xff) as f32;
    let (base, fill) = (channel(palette.bg_pane), channel(palette.bg_elevated));
    let x = ((f32::from(card.left()) + 6.0) * SCALE_2X) as usize;
    for dy in (1..80).step_by(4) {
        let y = f32::from(pane.top()) + dy as f32;
        if dividers.iter().any(|top| (top - y).abs() < 2.0) {
            continue;
        }
        let alpha = (shot.pixel(x, (y * SCALE_2X) as usize)[0] as f32 - base) / (fill - base);
        let expected = (dy as f32 / tokens::TRANSCRIPT_TOP_FADE).min(1.0);
        assert!(
            (alpha - expected).abs() <= 0.12,
            "content alpha {alpha:.2} at y={dy}, expected {expected:.2}"
        );
    }
    let pane_rgb = [16, 8, 0].map(|shift| ((palette.bg_pane >> shift) & 0xff) as i32);
    let empty_x = f32::from(card.left()) - 24.0;
    let top = f32::from(pane.top());
    for scale in [SCALE_2X, 1.0] {
        cx.simulate_window_scale_factor_change(handle, scale);
        advance(cx, handle, 50);
        let shot = Shot::take(cx, handle);
        let x = (empty_x * scale) as usize;
        for y in (top * scale) as usize..((top + 80.0) * scale) as usize {
            assert_eq!(
                shot.pixel(x, y),
                pane_rgb,
                "the fade over empty pane at {scale}x, row {y}"
            );
        }
    }
}

fn assert_icons_centred(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_markdown_window(cx, tokens::WINDOW_WIDTH, tokens::WINDOW_HEIGHT);
    cx.simulate_window_scale_factor_change(handle, 1.0);
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    drive(cx, handle, |_, cx| {
        let transcript = view.read(cx).transcript().read(cx);
        transcript.list_state().scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.0),
        });
        view.update(cx, |_, cx| cx.notify());
    });
    advance(cx, handle, 300);
    let bounds = |cx: &mut HeadlessAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
        .unwrap()
    };
    let attach = bounds(cx, "composer-attach");
    let send = bounds(cx, "composer-send");
    let scroll = bounds(cx, "scroll-to-bottom");
    let input = bounds(cx, "composer-input");
    let pill = bounds(cx, "chat-header-identity");
    let name = bounds(cx, "chat-header-name");
    let shot = Shot::take(cx, handle);
    assert_shot_icon_centred(&shot, attach, 3.0, "plus");
    assert_shot_icon_centred(&shot, send, 3.0, "send idle");
    assert_shot_icon_centred(&shot, scroll, 3.0, "scroll to bottom");
    let glyph = |text: Bounds<Pixels>, top: Pixels, bottom: Pixels| {
        Bounds::from_corners(
            point(text.left(), top),
            point(text.left() + px(9.0), bottom),
        )
    };
    let capsule = bounds(cx, "composer");
    assert_cap_centred(
        &shot,
        glyph(input, capsule.top() + px(6.0), capsule.bottom() - px(6.0)),
        attach.center().y,
        "composer placeholder",
    );
    assert_cap_centred(
        &shot,
        glyph(name, pill.top() + px(4.0), pill.bottom() - px(4.0)),
        pill.center().y,
        "header name",
    );

    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.input("ready", cx);
    });
    advance(cx, handle, 300);
    let send = bounds(cx, "composer-send");
    let shot = Shot::take(cx, handle);
    assert_shot_icon_centred(&shot, send, 3.0, "send ready");

    let (handle, _) = open_markdown_window(cx, tokens::WINDOW_WIDTH, 1700.0);
    cx.simulate_window_scale_factor_change(handle, 1.0);
    advance(cx, handle, 300);
    let (react, reply, more, copy) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let bubble = window.find_all("transcript-assistant")[1].bounds();
            window.simulate_mouse_move(bubble.center(), cx);
            window.render_frame(cx);
            (
                window.find("tray-react").bounds(),
                window.find("tray-reply").bounds(),
                window.find("tray-more").bounds(),
                window.find("block-table-copy-icon").bounds(),
            )
        })
        .unwrap();
    let shot = Shot::take(cx, handle);
    assert_shot_icon_centred(&shot, react, 3.0, "tray reaction");
    assert_shot_icon_centred(&shot, reply, 3.0, "tray reply");
    assert_shot_icon_centred(&shot, more, 3.0, "tray more");
    assert_shot_icon_centred(&shot, copy, 3.0, "table copy");
}

fn assert_selection_spans_blocks(cx: &mut HeadlessAppContext) {
    let (handle, _view) = open_markdown_window(cx, tokens::WINDOW_WIDTH, 1700.0);
    let copied = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let bubble = window.find_all("transcript-assistant")[1].bounds();
            let inset = point(px(14.0), px(9.0));
            window.drag(bubble.origin + inset, bubble.bottom_right() - inset, cx);
            window.render_frame(cx);
            let selected = gpui_kit::base::TextSelection::selected_text(window, cx);
            window.press("secondary-c", cx);
            selected
        })
        .unwrap();
    for part in [
        "Heading one",
        "First bullet with bold lead: and text",
        "Nested bullet",
        "Open task",
        "A blockquote line",
        "println!(\"hello\");",
        "alpha",
        "Line two after a hard break.",
    ] {
        assert!(
            copied.contains(part),
            "selection misses {part:?}: {copied:?}"
        );
    }
    let clipboard = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(clipboard.as_deref(), Some(copied.trim()));
}

fn assert_bubbles_and_banners_fit_at_all_widths(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_markdown_window(cx, tokens::WINDOW_WIDTH, 2600.0);
    for (win_w, expected_max) in [(1040.0, 560.0), (760.0, 390.4), (512.0, 310.0)] {
        resize_window(cx, handle, win_w, 2600.0);
        advance(cx, handle, 250);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let pane = window.find("transcript").bounds();
            let bubbles = ["transcript-user", "transcript-assistant"]
                .into_iter()
                .flat_map(|id| window.find_all(id))
                .map(|bubble| bubble.bounds())
                .collect::<Vec<_>>();
            assert_eq!(bubbles.len(), 4);
            let tables: Vec<Bounds<Pixels>> = window
                .find_all("block-table")
                .iter()
                .map(|table| table.bounds())
                .collect();
            let parts = (0..3usize)
                .flat_map(|i| window.find_all(("transcript-assistant-part", i)))
                .map(|part| part.bounds());
            for bubble in bubbles.into_iter().chain(parts) {
                let hosts_table = tables.iter().any(|table| bubble.contains(&table.origin));
                assert!(
                    (hosts_table || bubble.size.width <= px(expected_max + 0.5))
                        && bubble.right() < pane.right(),
                    "at {win_w}px a bubble exceeded {expected_max}px: {bubble:?}"
                );
            }
        })
        .unwrap();
        for link in [Link::Connecting, Link::Offline, Link::Refused] {
            drive(cx, handle, |window, cx| {
                view.update(cx, |view, cx| view.set_link(link, window, cx));
            });
            cx.update_window(handle, |_, window, _| {
                let banner = window.find("link-banner").bounds();
                let label = window.find("link-banner-label").bounds();
                assert!(
                    label.right() < banner.right(),
                    "at {win_w}px the {link:?} banner does not fit"
                );
            })
            .unwrap();
        }
        drive(cx, handle, |window, cx| {
            view.update(cx, |view, cx| view.set_link(Link::Online, window, cx));
        });
    }

    resize_window(cx, handle, 1040.0, 2600.0);
    advance(cx, handle, 250);
    drive(cx, handle, |window, cx| {
        window.click("chat-header-identity", cx);
    });
    advance(cx, handle, 350);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let pane = window.find("transcript").bounds();
        assert_eq!(pane.size.width, px(480.0));
        let tables: Vec<Bounds<Pixels>> = window
            .find_all("block-table")
            .iter()
            .map(|table| table.bounds())
            .collect();
        let ids = ["transcript-user", "transcript-assistant"]
            .map(ElementId::from)
            .into_iter()
            .chain((0..3usize).map(|i| ElementId::from(("transcript-assistant-part", i))));
        for id in ids {
            for bubble in window.find_all(id) {
                let b = bubble.bounds();
                let hosts_table = tables.iter().any(|table| b.contains(&table.origin));
                assert!(
                    (hosts_table || b.size.width <= px(358.9)) && b.right() < pane.right(),
                    "docked 480px pane bubble exceeded 358.4px: {b:?}"
                );
            }
        }
        for table in &tables {
            assert!(table.right() < pane.right(), "docked table card {table:?}");
        }
    })
    .unwrap();
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "markdown-narrow",
    );
}

fn light_block_above_composer(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> bool {
    let composer_top: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("composer").bounds().top().into()
        })
        .unwrap();
    let shot = cx.capture_screenshot(handle).unwrap();
    let width = shot.width() as usize;
    let rows = (composer_top * SCALE_2X) as usize * 4 * width;
    let rgba = &shot.as_raw()[..rows];
    let mut heights = vec![0; width];
    rgba.chunks_exact(4 * width).any(|row| {
        let mut run = 0;
        row.as_chunks::<4>()
            .0
            .iter()
            .zip(&mut heights)
            .any(|(pixel, height)| {
                let light = pixel[..3].iter().all(|channel| *channel >= LIGHT_CHANNEL);
                *height = if light { *height + 1 } else { 0 };
                run = if *height >= LIGHT_BLOCK_PX {
                    run + 1
                } else {
                    0
                };
                run >= LIGHT_BLOCK_PX
            })
    })
}

fn assert_connect_view(cx: &mut HeadlessAppContext) {
    const REFUSAL: &str = "Could not connect to server";
    let submitted: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let capture = submitted.clone();

    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                ConnectView::new(
                    move |url, token, _, _| {
                        let mut seen = capture.borrow_mut();
                        seen.push((url.to_owned(), token.to_owned()));
                        if seen.len() == 1 {
                            return Err(REFUSAL.to_owned());
                        }
                        Ok(())
                    },
                    window,
                    cx,
                )
            })
        },
    );

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("connect-submit").label(), Some("Connect"));
        assert_eq!(window.find("connect-submit").role(), Some(Role::Button));
        assert_eq!(window.find("connect-url").focused(), Some(true));
        assert!(window.try_find("connect-error").is_none());
        window.click("connect-submit", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(submitted.borrow().is_empty());

    cx.update_window(handle, |_, window, cx| {
        window.input("ws://127.0.0.1:8642", cx);
        window.click("connect-submit", cx);
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(submitted.borrow().is_empty());

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("connect-token").focused(), Some(true));
        window.input("secret-token-42", cx);
        let token_snap = window.find("connect-token");
        assert_ne!(token_snap.value(), Some("secret-token-42"));
        assert_eq!(token_snap.value(), None);
        assert_eq!(token_snap.role(), Some(Role::PasswordInput));
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        submitted.borrow().as_slice(),
        [(
            "ws://127.0.0.1:8642".to_owned(),
            "secret-token-42".to_owned()
        )]
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("connect-error").label(), Some(REFUSAL));
    })
    .unwrap();

    save(cx, handle, &view, ConnectView::set_appearance, "connect");

    cx.update_window(handle, |_, window, cx| {
        window.click("connect-submit", cx);
        window.render_frame(cx);
        assert!(window.try_find("connect-error").is_none());
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(submitted.borrow().len(), 2);
}

fn save<V: 'static>(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<V>,
    set_appearance: fn(&mut V, Appearance, &mut Context<V>),
    name: &str,
) {
    for (appearance, suffix) in [(Appearance::Dark, "-dark"), (Appearance::Light, "")] {
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| set_appearance(this, appearance, cx));
        });
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}{suffix}.png"));
        cx.capture_screenshot(handle).unwrap().save(&path).unwrap();
        println!("{}", path.display());
    }
}

fn fill(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, id: &'static str) -> u8 {
    let bounds = cx
        .update_window(handle, |_, window, _| window.find(id).bounds())
        .unwrap();
    let x = (f32::from(bounds.origin.x) + FILL_INSET) * SCALE_2X;
    let y = f32::from(bounds.center().y) * SCALE_2X;
    let shot = cx.capture_screenshot(handle).unwrap();
    shot.get_pixel(x as u32, y as u32).0[0]
}

fn labels(window: &Window, id: &'static str) -> Vec<String> {
    (0..)
        .map_while(|index: usize| window.try_find((id, index)))
        .map(|row| row.label().unwrap_or_default().to_owned())
        .collect()
}

fn open_details_window(
    cx: &mut HeadlessAppContext,
    created: &Rc<RefCell<Vec<(String, BotLook)>>>,
    asked: &Rc<RefCell<Vec<String>>>,
) -> (AnyWindowHandle, Entity<BotWindow>) {
    let mut bots = five_bots();
    bots[0].description = "Keeps the release on track".to_owned();
    bots[0].model = "fake-model".to_owned();
    let created = created.clone();
    let asked = asked.clone();
    open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some("kenny".to_owned()),
                        rows: replay(TOOL_RECORDING, None).rows().to_vec(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_on_create(Rc::new(move |name, look, _, _| {
                    created.borrow_mut().push((name.to_owned(), look));
                }));
                let inspected = asked.clone();
                view.set_on_inspect(Rc::new(move |profile, _, _| {
                    inspected.borrow_mut().push(profile.to_owned());
                }));
                for (wire, name) in [
                    (
                        BotWindow::set_on_sign_out as fn(&mut BotWindow, _),
                        "sign out",
                    ),
                    (BotWindow::set_on_reconnect, "reconnect"),
                ] {
                    let asked = asked.clone();
                    wire(
                        &mut view,
                        Rc::new(move |_, _| asked.borrow_mut().push(name.into())),
                    );
                }
                view
            })
        },
    )
}

fn assert_chrome_and_search(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("composer-attach").bounds().size,
            size(px(28.0), px(28.0))
        );
        assert_eq!(
            window.find("chat-header-identity").bounds().size.height,
            px(40.0)
        );
        assert_sidebar_header(window);
        assert!(window.try_find("palette").is_none());
        window.click("sidebar-search", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("palette").is_some());
        window.press("escape", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("palette").is_none());
        window.hover("sidebar-new-bot", cx);
    });
    advance(cx, handle, 650);
    drive(cx, handle, |window, _| {
        let button = window.find("sidebar-new-bot").bounds();
        let tip = window.find("sidebar-new-bot-tooltip");
        assert_eq!(tip.label(), Some("New Bot"));
        let tip = tip.bounds();
        assert_near(tip.origin.y - button.bottom(), 7.0, "tooltip gap");
        assert_near(tip.center().x - button.center().x, 0.0, "tooltip centred");
        assert_eq!(tip.size.height, px(25.0));
        assert!(window.try_find("sidebar-search-tooltip").is_none());
    });
    let tip = cx
        .update_window(handle, |_, window, _| {
            window.find("sidebar-new-bot-tooltip").bounds()
        })
        .unwrap();
    let shot = Shot::take(cx, handle);
    let x = ((f32::from(tip.center().x) - 20.0) * SCALE_2X) as usize;
    let top = (f32::from(tip.top()) * SCALE_2X) as usize;
    let rows = [0, 1, 4].map(|dy| shot.pixel(x, top + dy));
    assert_ne!(rows[0], rows[2], "tooltip border row");
    assert_eq!(rows[1], rows[2], "tooltip border is one device pixel");
}

fn assert_offset(card: Bounds<Pixels>, window: &Window, id: &str, at: (f32, f32), wh: (f32, f32)) {
    let bounds = window.find(SharedString::from(id.to_owned())).bounds();
    for (actual, expected, what) in [
        (bounds.origin.x - card.origin.x, at.0, "x"),
        (bounds.origin.y - card.origin.y, at.1, "y"),
        (bounds.size.width, wh.0, "width"),
        (bounds.size.height, wh.1, "height"),
    ] {
        let actual: f32 = actual.into();
        assert!(
            (actual - expected).abs() <= 1.0,
            "{id} {what}: expected {expected}, got {actual}"
        );
    }
}

fn halo_to_shape_ratio(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    prefix: &str,
) -> (f32, f32, f32) {
    let (cell, scale) = cx
        .update_window(handle, |_, window, _| {
            let cell = Shape::PICKER
                .iter()
                .map(|shape| {
                    window.find(SharedString::from(format!(
                        "{prefix}-shape-{}",
                        shape.as_str()
                    )))
                })
                .find(|cell| cell.selected() == Some(true))
                .map(|cell| cell.bounds())
                .unwrap();
            (cell, window.scale_factor())
        })
        .unwrap();
    let shot = cx.capture_screenshot(handle).unwrap();
    let scaled = |v: Pixels| (f32::from(v) * scale).round() as u32;
    let (x0, y0, x1, y1) = (
        scaled(cell.left()),
        scaled(cell.top()),
        scaled(cell.right()),
        scaled(cell.bottom()),
    );
    let bg = shot.get_pixel(x0 + 1, y0 + 1).0;
    let mut fill = (u32::MAX, u32::MAX, 0, 0);
    let mut ring = (u32::MAX, u32::MAX, 0, 0);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = shot.get_pixel(x, y).0;
            let spread = p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap();
            let off_bg = (0..3).any(|c| p[c].abs_diff(bg[c]) > 12);
            let target = if spread > 60 {
                &mut fill
            } else if off_bg {
                &mut ring
            } else {
                continue;
            };
            *target = (
                target.0.min(x),
                target.1.min(y),
                target.2.max(x),
                target.3.max(y),
            );
        }
    }
    assert!(
        fill.0 <= fill.2 && ring.0 <= ring.2,
        "no {prefix} shape fill or halo found in the selected cell: fill {fill:?}, ring {ring:?}"
    );
    let span = |a: u32, b: u32| (b + 1).saturating_sub(a) as f32;
    let mid = |a: u32, b: u32| (a + b) as f32 / 2.0;
    let offset = (mid(ring.0, ring.2) - mid(fill.0, fill.2))
        .hypot(mid(ring.1, ring.3) - mid(fill.1, fill.3))
        / scale;
    (
        span(ring.0, ring.2) / span(fill.0, fill.2),
        span(ring.1, ring.3) / span(fill.1, fill.3),
        offset,
    )
}

fn assert_look_grids(window: &mut Window, prefix: &str) {
    let card = window
        .find(SharedString::from(format!("{prefix}-avatar-card")))
        .bounds();
    assert_eq!(card.size, size(px(408.0), px(186.0)), "avatar card");
    let shape_pitch = 48.0 + 20.0 / 3.0;
    let shapes = Shape::PICKER.map(|shape| format!("{prefix}-shape-{}", shape.as_str()));
    for (index, id) in shapes.iter().enumerate() {
        let (x, y) = if index < 7 {
            (16.0 + shape_pitch * index as f32, 12.0)
        } else {
            (
                16.0 + shape_pitch / 2.0 + shape_pitch * (index - 7) as f32,
                68.0,
            )
        };
        assert_offset(card, window, id, (x, y), (48.0, 48.0));
    }
    assert_offset(
        card,
        window,
        &format!("{prefix}-hairline"),
        (16.0, 131.0),
        (376.0, 1.0),
    );
    let color_pitch = 28.0 + 40.0 / 11.0;
    for (index, color) in Color::ALL.iter().enumerate() {
        let id = format!("{prefix}-color-{}", color.as_str());
        assert_offset(
            card,
            window,
            &id,
            (16.0 + color_pitch * index as f32, 145.0),
            (28.0, 28.0),
        );
        let swatch = window
            .within(SharedString::from(id.clone()))
            .find("swatch")
            .bounds();
        assert_eq!(swatch.size, size(px(22.0), px(22.0)));
    }
    let selected_shapes = shapes
        .iter()
        .filter(|id| window.find(SharedString::from((*id).clone())).selected() == Some(true))
        .count();
    assert_eq!(selected_shapes, 1);
}

fn picked_look(window: &Window) -> (String, String) {
    let shape = Shape::PICKER
        .iter()
        .find(|shape| {
            window
                .find(SharedString::from(format!(
                    "new-bot-shape-{}",
                    shape.as_str()
                )))
                .selected()
                == Some(true)
        })
        .map(|shape| shape.as_str().to_owned())
        .unwrap_or_default();
    let color = Color::ALL
        .iter()
        .find(|color| {
            window
                .find(SharedString::from(format!(
                    "new-bot-color-{}",
                    color.as_str()
                )))
                .selected()
                == Some(true)
        })
        .map(|color| color.as_str().to_owned())
        .unwrap_or_default();
    (shape, color)
}

fn assert_new_bot_geometry(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    drive(cx, handle, |window, _| {
        let card = window.find("new-bot-card").bounds();
        assert_eq!(card.origin.x, px(300.0), "card x");
        assert_eq!(card.size.width, px(440.0), "card width");
        let extras = tokens::DIALOG_EXTRAS_GAP + tokens::EXTRA_CHIP_HEIGHT;
        let height = 527.0 + extras;
        assert!(
            (f32::from(card.size.height) - height).abs() <= 1.0,
            "card height {card:?}"
        );
        assert_near(
            card.top(),
            (tokens::WINDOW_HEIGHT - height) / 2.0,
            "card centred in the window",
        );
        let title = window.find("new-bot-title").bounds();
        assert_near(title.center().x, 520.0, "title centred");
        assert_offset(card, window, "new-bot-close", (392.0, 16.0), (32.0, 32.0));
        assert_offset(
            card,
            window,
            "new-bot-preview",
            (164.0, 64.0),
            (112.0, 112.0),
        );
        assert_offset(card, window, "new-bot-name", (16.0, 199.0), (408.0, 36.0));
        assert_offset(
            card,
            window,
            "new-bot-avatar-card",
            (16.0, 272.0),
            (408.0, 186.0),
        );
        assert_offset(
            card,
            window,
            "new-bot-cancel",
            (16.0, 479.0 + extras),
            (200.0, 33.0),
        );
        assert_offset(
            card,
            window,
            "new-bot-create",
            (224.0, 479.0 + extras),
            (200.0, 33.0),
        );
        assert_near(title.top() - card.top(), 20.0, "title top");
        assert_near(title.size.height, 25.0, "title height");
        let create = window.find("new-bot-create").bounds();
        assert_near(
            card.bottom() - create.bottom(),
            15.0,
            "card bottom below the buttons",
        );
        assert!(window.try_find("new-bot-description").is_none());
    });
    let field = cx
        .update_window(handle, |_, window, _| window.find("new-bot-name").bounds())
        .unwrap();
    let inner = bounds(
        point(
            (field.left() + px(8.0)) * SCALE_2X,
            (field.center().y - px(8.0)) * SCALE_2X,
        ),
        size(
            (field.size.width - px(16.0)) * SCALE_2X,
            px(16.0) * SCALE_2X,
        ),
    );
    let ink = Shot::take(cx, handle).ink(inner, false, inner.origin);
    assert!(
        (332.0..=335.0).contains(&(ink[0] / SCALE_2X)),
        "the placeholder text box starts at x=332 (ink after the glyph bearing), got {}",
        ink[0] / SCALE_2X
    );
    assert_icon_centred(cx, handle, "new-bot-close");
}

fn assert_zoomed_bot_dialog(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
) {
    resize_window(cx, handle, 620.0, 560.0);
    for zoom in [1.5, 2.0] {
        set_zoom(cx, handle, view, zoom);
        drive(cx, handle, |window, _| {
            let card = window.find("new-bot-card").bounds();
            assert!(
                card.top() >= px(0.) && card.bottom() <= px(560.),
                "{card:?}"
            );
            assert!(
                card.left() >= px(0.) && card.right() <= px(620.),
                "{card:?}"
            );
            assert!(window.find("new-bot-create").bounds().bottom() < card.bottom());
            assert!(
                window.find("new-bot-name").bounds().bottom()
                    < window.find("new-bot-footer").bounds().top()
            );
        });
    }
    set_zoom(cx, handle, view, 1.0);
    resize_window(cx, handle, tokens::WINDOW_WIDTH, tokens::WINDOW_HEIGHT);
}

fn assert_new_bot_dialog(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    created: &Rc<RefCell<Vec<(String, BotLook)>>>,
) {
    const TAKEN: &str = "A profile named 'scout' already exists.";
    let settle = |cx: &mut HeadlessAppContext, creation: Creation| {
        drive(cx, handle, |window, cx| {
            view.update(cx, |this, cx| this.set_creation(&creation, window, cx));
        });
    };
    let pending = |name: &str| Creation::Pending {
        name: name.to_owned(),
    };
    let names = |created: &Rc<RefCell<Vec<(String, BotLook)>>>| -> Vec<String> {
        created
            .borrow()
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    };

    drive(cx, handle, |window, cx| {
        assert!(window.try_find("new-bot").is_none());
        window.click("sidebar-new-bot", cx);
    });
    let enter_start_w: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("new-bot-card").bounds().size.width.into()
        })
        .unwrap();
    assert!(
        (enter_start_w - 440.0 * 0.97).abs() <= 1.0,
        "dialog should start at scale 0.97, got width {enter_start_w}"
    );
    advance(cx, handle, 220);
    let mut looks = HashSet::new();
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("new-bot").role(), Some(Role::Dialog));
        assert_look_grids(window, "new-bot");
        looks.insert(picked_look(window));
    });
    assert_new_bot_geometry(cx, handle);
    assert_zoomed_bot_dialog(cx, handle, view);
    drive(cx, handle, |window, cx| {
        window.click("new-bot-color-violet", cx)
    });
    for (scale, zoom) in [(SCALE_2X, 1.0), (1.0, 1.0), (SCALE_2X, 1.2)] {
        cx.simulate_window_scale_factor_change(handle, scale);
        set_zoom(cx, handle, view, zoom);
        for shape in Shape::PICKER {
            let id = SharedString::from(format!("new-bot-shape-{}", shape.as_str()));
            drive(cx, handle, |window, cx| window.click(id.clone(), cx));
            advance(cx, handle, 200);
            let (ring_w, ring_h, offset) = halo_to_shape_ratio(cx, handle, "new-bot");
            assert!(
                (1.18..1.36).contains(&ring_w) && (1.18..1.36).contains(&ring_h) && offset <= 1.0,
                "the {} halo follows the outline 1.27x out at scale {scale} zoom {zoom}, got {ring_w}x{ring_h} off by {offset}",
                shape.as_str()
            );
        }
    }
    cx.simulate_window_scale_factor_change(handle, SCALE_2X);
    set_zoom(cx, handle, view, 1.0);
    assert_eq!(
        view.read_with(cx, |win, cx| win.dialog_preview_attending(cx)),
        Some(true),
        "the New Bot preview attends while the dialog is open"
    );
    drive(cx, handle, |window, cx| {
        window.click("new-bot-create", cx);
        window.input("scout", cx);
        window.press("enter", cx);
    });
    assert_eq!(names(created), ["scout"]);

    settle(cx, pending("scout"));
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("new-bot-create").label(), Some("Creating"));
        window.press("enter", cx);
    });
    assert_eq!(created.borrow().len(), 1);

    settle(
        cx,
        Creation::Failed {
            name: "scout".to_owned(),
            message: TAKEN.to_owned(),
        },
    );
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("new-bot-error").label(), Some(TAKEN));
        assert_eq!(window.find("new-bot-create").label(), Some("Create"));
    });
    for appearance in [Appearance::Dark, Appearance::Light] {
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| this.set_appearance(appearance, cx));
        });
        let [create, cancel] = ["new-bot-create", "new-bot-cancel"].map(|id| fill(cx, handle, id));
        assert!(
            create.abs_diff(cancel) >= PRIMARY_CONTRAST,
            "{appearance:?}: create {create:#x} reads like cancel {cancel:#x}"
        );
    }
    save(cx, handle, view, BotWindow::set_appearance, "dialog");
    settle(cx, pending("scout"));
    drive(cx, handle, |window, _| {
        assert!(window.try_find("new-bot-error").is_none());
    });
    settle(
        cx,
        Creation::Failed {
            name: "scout".into(),
            message: TAKEN.into(),
        },
    );

    drive(cx, handle, |window, cx| {
        window.click("new-bot-name", cx);
        window.press("end", cx);
        window.input("2", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("new-bot-error").is_none());
        window.press("enter", cx);
    });
    assert_eq!(names(created), ["scout", "scout2"]);
    settle(cx, pending("scout2"));
    settle(cx, Creation::Idle);
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("new-bot").is_none());
    });

    let dismissals: [fn(&mut Window, &mut App); 3] = [
        |window, cx| window.press("escape", cx),
        |window, cx| window.click_at("new-bot", point(px(5.0), px(5.0)), cx),
        |window, cx| window.click("new-bot-cancel", cx),
    ];
    for dismiss in dismissals {
        drive(cx, handle, |window, cx| window.click("sidebar-new-bot", cx));
        advance(cx, handle, 220);
        drive(cx, handle, |window, cx| {
            assert!(window.try_find("new-bot").is_some());
            looks.insert(picked_look(window));
            dismiss(window, cx);
        });
        advance(cx, handle, 80);
        let exiting_w: f32 = cx
            .update_window(handle, |_, window, _| {
                window.find("new-bot-card").bounds().size.width.into()
            })
            .unwrap();
        assert!(
            exiting_w < 440.0,
            "dialog should scale down during 160ms exit, got {exiting_w}"
        );
        advance(cx, handle, 120);
        drive(cx, handle, |window, _| {
            assert!(window.try_find("new-bot").is_none());
        });
    }
    assert_eq!(created.borrow().len(), 2);
    assert!(
        looks.len() > 1,
        "each open should preselect a random look, got {looks:?}"
    );
}

fn assert_result_navigation(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_details_window(cx, &Rc::default(), &Rc::default());
    let events = Rc::new(RefCell::new(Vec::new()));
    drive(cx, handle, |window, cx| {
        let read = events.clone();
        let open = events.clone();
        view.update(cx, |this, cx| {
            this.set_sidebar_actions(SidebarActions {
                on_mark_chat_unread: Some(Rc::new(move |profile, id, unread, _, _| {
                    read.borrow_mut().push(format!("{profile}:{id}:{unread}"));
                })),
                on_select_chat: Some(Rc::new(move |profile, id, _, _| {
                    open.borrow_mut().push(format!("{profile}:{id}:open"));
                })),
                ..SidebarActions::default()
            });
            let inbox = hermes_core::Inbox {
                items: vec![hermes_core::InboxItem {
                    session_id: "conversation".into(),
                    job_id: "routine".into(),
                    job_name: "Digest".into(),
                    delivered_at: NOW_UNIX as f64,
                    preview: "Ready".into(),
                    unread: true,
                    running: false,
                }],
                error: None,
            };
            this.set_inbox(Some(&inbox), cx);
        });
        window.click("chat-header-identity", cx);
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, cx| {
        window.click(("inbox-mark", 0usize), cx);
    });
    assert_eq!(events.borrow().as_slice(), ["kenny:conversation:false"]);
    drive(cx, handle, |window, cx| {
        window.click(("inbox-result", 0usize), cx);
    });
    assert_eq!(
        events.borrow().as_slice(),
        ["kenny:conversation:false", "kenny:conversation:open"]
    );
}

fn assert_details_panel(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    asked: &Rc<RefCell<Vec<String>>>,
) {
    let routines = [
        Routine {
            id: "a".to_owned(),
            name: "Morning brief".to_owned(),
            schedule: "Every day at 9:00 AM".to_owned(),
            enabled: true,
            next_run: None,
            state: RoutineState::Scheduled,
            last_run: None,
            last_status: None,
            prompt_preview: String::new(),
            execution: Default::default(),
            notice: None,
        },
        Routine {
            id: "b".to_owned(),
            name: "Weekly review".to_owned(),
            schedule: "Every Friday at 5:00 PM".to_owned(),
            enabled: false,
            next_run: None,
            state: RoutineState::Paused,
            last_run: None,
            last_status: None,
            prompt_preview: String::new(),
            execution: Default::default(),
            notice: None,
        },
    ];
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector").is_none());
        window.click("chat-header-identity", cx);
    });
    assert_eq!(asked.borrow().as_slice(), ["kenny"]);
    advance(cx, handle, 350);
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("inspector").bounds().size.width, px(320.0));
        assert_eq!(
            window.find("inspector-description").label(),
            Some("Keeps the release on track")
        );
        assert_eq!(window.find("inspector-model").label(), Some("fake-model"));
        assert!(window.try_find("inspector-routines").is_none());
        view.update(cx, |this, cx| this.set_routines(Some(&[]), cx));
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector-no-routines").is_some());
        view.update(cx, |this, cx| this.set_routines(Some(&routines), cx));
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("inspector-no-routines").is_none());
        assert_eq!(
            labels(window, "inspector-routine"),
            [
                "Morning brief, Every day at 9:00 AM",
                "Weekly review, Paused"
            ]
        );
        let row = window.find(("inspector-routine", 0usize)).bounds();
        assert_eq!(row.size.height, px(52.0));
    });
    save(cx, handle, view, BotWindow::set_appearance, "inspector");

    drive(cx, handle, |window, cx| window.click("roster-row-ada", cx));
    assert_eq!(asked.borrow().as_slice(), ["kenny", "ada"]);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector-routines").is_none());
        assert!(window.try_find("inspector-description").is_none());
        window.click("inspector-close", cx);
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("inspector").is_none());
        assert!(window.try_find("chat-header-identity").is_some());
    });
}

fn assert_server_menu(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    asked: &Rc<RefCell<Vec<String>>>,
) {
    asked.borrow_mut().clear();
    drive(cx, handle, |window, cx| window.click("sidebar-server", cx));
    drive(cx, handle, |window, _| {
        let pill = window.find("sidebar-server").bounds();
        let menu = window.find("context-menu").bounds();
        assert_eq!(menu.origin.x, pill.origin.x);
        assert_near(pill.origin.y - menu.bottom(), 4.0, "server menu gap");
        assert_eq!(menu.size.width, px(244.0));
        let settings = window.find("ctx-server-settings").bounds();
        let reconnect = window.find("ctx-server-reconnect").bounds();
        let sign_out = window.find("ctx-server-sign-out").bounds();
        assert_eq!(settings.size, size(px(230.0), px(32.0)));
        assert_near(settings.origin.x - menu.origin.x, 7.0, "menu item inset");
        assert_near(settings.origin.y - menu.origin.y, 7.0, "menu top pad");
        assert_near(reconnect.origin.y - settings.origin.y, 34.0, "menu pitch");
        assert_near(
            sign_out.origin.y - reconnect.bottom(),
            15.0,
            "separator block",
        );
        assert_near(menu.bottom() - sign_out.bottom(), 7.0, "menu bottom pad");
    });
    advance(cx, handle, 160);
    save(cx, handle, view, BotWindow::set_appearance, "server-menu");
    drive(cx, handle, |window, cx| {
        window.click("ctx-server-reconnect", cx)
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("context-menu").is_none());
        window.click("sidebar-server", cx);
    });
    drive(cx, handle, |window, cx| {
        window.click("ctx-server-sign-out", cx)
    });
    assert_eq!(asked.borrow().as_slice(), ["reconnect", "sign out"]);

    drive(cx, handle, |window, cx| window.press("cmd-,", cx));
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("settings-modal").is_some());
        window.press("escape", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("settings-modal").is_none());
        window.click("sidebar-server", cx);
    });
    drive(cx, handle, |window, cx| {
        window.click("ctx-server-settings", cx)
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("settings-modal").is_some());
    });
}

fn assert_dialog_details_and_pages(cx: &mut HeadlessAppContext) {
    let created = Rc::new(RefCell::new(Vec::new()));
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (handle, view) = open_details_window(cx, &created, &asked);
    drive(cx, handle, |_, _| {});
    assert_chrome_and_search(cx, handle);
    assert_new_bot_dialog(cx, handle, &view, &created);
    assert_details_panel(cx, handle, &view, &asked);
    assert_server_menu(cx, handle, &view, &asked);
}

fn assert_chrome_inline_and_code_bounds(window: &mut Window) {
    assert!(window.try_find("inline-github-chip").is_some());
    assert!(window.try_find("inline-citation-chip").is_some());
    assert!(window.try_find("inline-file-chip").is_some());

    let codes = window.find_all("block-code");
    assert_eq!(codes.len(), 2);
    assert_eq!(codes[0].label(), Some("rust"));
    assert_eq!(codes[1].label(), Some("mermaid"));

    assert!(window.try_find("block-table").is_some());
    assert!(window.try_find("block-table-header").is_some());
    assert!(window.try_find(("block-table-row", 0usize)).is_some());
    assert!(window.try_find(("block-table-row", 1usize)).is_some());
}

fn assert_chrome_media_and_task_bounds(window: &mut Window) {
    let mermaid = window.find("block-mermaid").bounds();
    assert!(mermaid.size.width > px(40.0));
    assert!(mermaid.size.height > px(20.0));
    assert!(mermaid.size.height <= px(tokens::MERMAID_MAX_HEIGHT + 24.0));
    let formula = window.find("block-math-formula").bounds();
    assert!(formula.size.height > px(32.0));
    assert_eq!(window.find("block-math-tex").label(), Some("\\unknown{x}"));

    let single_img = window.find("block-image").bounds();
    assert!(single_img.size.width <= px(tokens::IMAGE_MAX_WIDTH));
    assert_eq!(
        single_img.size.height,
        single_img.size.width / (16.0 / 10.0)
    );
    let failed = window.within("block-image").find("block-image-failed");
    assert_eq!(
        failed.bounds().size,
        single_img.size,
        "a broken image keeps the reserved box"
    );
    let img_row = window.find("block-image-row").bounds();
    assert_eq!(img_row.size.height, px(tokens::IMAGE_ROW_HEIGHT));
    assert!(window.try_find("block-image-overflow").is_some());

    let link_card = window.find("block-link-card").bounds();
    assert!(link_card.size.width <= px(tokens::LINK_CARD_MAX_WIDTH + 2.0));
    assert!(window.try_find("block-media").is_some());
    assert_eq!(window.find_all("block-task-item").len(), 2);
}

fn assert_chrome_block_bounds(window: &mut Window, cx: &mut App) {
    window.render_frame(cx);
    assert_chrome_inline_and_code_bounds(window);
    assert_chrome_media_and_task_bounds(window);
}

fn assert_chrome_blocks_both_themes(cx: &mut HeadlessAppContext) {
    let long_code: String = (1..=20)
        .map(|i| format!("let line_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n");
    let rich_text = format!(
        "See [PR](https://github.com/org/repo/pull/42) and [1](https://example.com/ref) in `/tmp/app.rs`.\n\n\
        ```rust\n{long_code}\n```\n\n\
        | Metric | Count | Status |\n\
        | :--- | ---: | :---: |\n\
        | Build | 12 | ok |\n\
        | Tests | 48 | pass |\n\n\
        ```mermaid\ngraph TD\n  A[Start] --> B{{Check}}\n  B -->|Yes| C[Done]\n```\n\n\
        ```mermaid\nnot valid mermaid syntax %%%%\n```\n\n\
        $$\n\\sum_{{i=1}}^n i = \\frac{{n(n+1)}}{{2}}\n$$\n\n\
        $$\\unknown{{x}}$$\n\n\
        ![Single diagram](/tmp/nonexistent-single.png)\n\n\
        ![One](/tmp/one.png) ![Two](/tmp/two.png) ![Three](/tmp/three.png) ![Four](/tmp/four.png)\n\n\
        https://docs.rs/gpui/latest\n\n\
        MEDIA:/tmp/report.pdf\n\n\
        - [ ] Ship release\n\
        - [x] Verify blocks"
    );

    let rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {"id": 10, "body": {"Assistant": {
            "turn_id": "t-blocks", "segment": 0, "text": rich_text, "streaming": false
        }}}
    ]))
    .unwrap();

    let opened_urls: Arc<std::sync::Mutex<Vec<String>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let opened_files: Arc<std::sync::Mutex<Vec<String>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let url_cap = opened_urls.clone();
    let file_cap = opened_files.clone();

    let (handle, view) = open_window_sync(cx, tokens::WINDOW_WIDTH, 2400.0, move |window, cx| {
        cx.new(|cx| {
            let mut view = BotWindow::new(
                WindowState {
                    bots: five_bots(),
                    selected: Some("kenny".to_owned()),
                    rows,
                    link: Link::Online,
                    server: "hermes.example.com".to_owned(),
                    now_unix: NOW_UNIX,
                    utc_offset: 0,
                    avatar_t: SAMPLE_T,
                    prefs: WindowPrefs::default(),
                },
                |_, _, _| false,
                window,
                cx,
            );
            view.set_on_open_url(
                Arc::new(move |url, _, _| url_cap.lock().unwrap().push(url.to_owned())),
                cx,
            );
            view.set_on_open_file(
                Arc::new(move |path, _, _| file_cap.lock().unwrap().push(path.to_owned())),
                cx,
            );
            view
        })
    });

    for appearance in [Appearance::Light, Appearance::Dark] {
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| this.set_appearance(appearance, cx));
        });
        for _ in 0..20 {
            cx.run_until_parked();
            let ready = cx
                .update_window(handle, |_, window, cx| {
                    window.render_frame(cx);
                    window.try_find("block-mermaid").is_some()
                })
                .unwrap();
            if ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        cx.update_window(handle, |_, window, cx| {
            assert_chrome_block_bounds(window, cx);
        })
        .unwrap();

        if appearance == Appearance::Dark {
            assert!(
                !light_block_above_composer(cx, handle),
                "dark chrome blocks painted a light block"
            );
        }
    }

    for (id, expected) in [
        (
            "block-table-copy",
            "| Metric | Count | Status |\n| :--- | ---: | :---: |\n| Build | 12 | ok |\n| Tests | 48 | pass |",
        ),
        (
            "block-table-copy-tsv",
            "Metric\tCount\tStatus\nBuild\t12\tok\nTests\t48\tpass",
        ),
    ] {
        drive(cx, handle, |window, cx| window.click(id, cx));
        let copied = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref().map(str::trim), Some(expected));
    }
    drive(cx, handle, |window, cx| {
        let collapsed_h = window
            .within(("block-slot", 1usize))
            .find("block-code")
            .bounds()
            .size
            .height;
        window
            .within(("block-slot", 1usize))
            .click("block-code-expand", cx);
        window.render_frame(cx);
        let expanded_h = window
            .within(("block-slot", 1usize))
            .find("block-code")
            .bounds()
            .size
            .height;
        assert!(
            expanded_h > collapsed_h,
            "code block expand should grow height: {collapsed_h:?} -> {expanded_h:?}"
        );

        window
            .within(("block-slot", 1usize))
            .click("block-code-copy", cx);
        window.render_frame(cx);
        assert_eq!(
            window
                .within(("block-slot", 1usize))
                .find("block-code-copy")
                .label(),
            Some("Copied")
        );

        window.click("block-mermaid", cx);
        window.render_frame(cx);
        assert!(window.try_find("mermaid-modal").is_some());
        window.click("mermaid-modal-close", cx);
        window.render_frame(cx);
        assert!(window.try_find("mermaid-modal").is_none());

        window.click("inline-github-chip", cx);
        window.click("inline-citation-chip", cx);
        window.click("block-link-card", cx);
        window.click("inline-file-chip", cx);
        window.click("block-media", cx);
    });
    assert_eq!(
        cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
            .as_deref(),
        Some(long_code.as_str())
    );
    assert_eq!(opened_urls.lock().unwrap().len(), 3);
    assert_eq!(opened_files.lock().unwrap().len(), 2);

    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "chrome-blocks",
    );
}

fn assert_working_band_sweeps(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
) {
    let brightest_column = |cx: &mut HeadlessAppContext, t: f32| {
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| this.set_clock(NOW_UNIX, 0, t, cx));
        });
        let (label, scale) = cx
            .update_window(handle, |_, window, _| {
                (
                    window.find("transcript-working-label").bounds(),
                    window.scale_factor(),
                )
            })
            .unwrap();
        let shot = Shot::take(cx, handle);
        let rows =
            (f32::from(label.top()) * scale) as usize..(f32::from(label.bottom()) * scale) as usize;
        let columns =
            (f32::from(label.left()) * scale) as usize..(f32::from(label.right()) * scale) as usize;
        let start = columns.start;
        let ground = shot.pixel(start, rows.start)[0];
        let peak = |x: usize| {
            rows.clone()
                .map(|y| (shot.pixel(x, y)[0] - ground).abs())
                .max()
                .unwrap_or(0)
        };
        let top = columns.clone().map(peak).max().unwrap_or(0);
        let at = columns.clone().find(|x| peak(*x) == top).unwrap_or(start);
        (top, (at - start) as f32 / columns.len() as f32)
    };
    let (resting, _) = brightest_column(cx, tokens::WORKING_BAND_PERIOD_S - 0.01);
    let (early, early_at) = brightest_column(cx, tokens::WORKING_BAND_TRAVEL_S * 0.35);
    let (late, late_at) = brightest_column(cx, tokens::WORKING_BAND_TRAVEL_S * 0.65);
    assert!(
        early > resting + 40 && late > resting + 40,
        "a bright band crosses the working label: resting {resting}, early {early}, late {late}"
    );
    assert!(
        early_at < late_at,
        "the band moves left to right: {early_at} then {late_at}"
    );
}

fn assert_working_row_geometry(window: &Window, row: Bounds<Pixels>) {
    let avatar = window.find("transcript-working-avatar").bounds();
    let label = window.find("transcript-working-label").bounds();
    let user = window.find("transcript-user").bounds();
    let composer = window.find("composer").bounds();
    assert_eq!(avatar.size, size(px(28.0), px(28.0)));
    assert_eq!(avatar.left() - composer.left(), px(6.0));
    assert_eq!(avatar.center().y, row.center().y);
    assert_eq!(label.left() - composer.left(), px(44.0));
    assert_eq!(
        row.top() - user.bottom(),
        px(16.0),
        "the working row sits where the reply will land"
    );
    assert!(window.try_find("transcript-working-elapsed").is_none());
}

fn assert_chrome_activity_and_step_list(cx: &mut HeadlessAppContext) {
    let steps_data = vec![
        Step::Reasoning {
            text: "Checking repository layout and build logs.".to_owned(),
        },
        Step::Tool(ToolCall {
            call_id: "c-1".to_owned(),
            name: "terminal".to_owned(),
            context: "cargo check --workspace".to_owned(),
            outcome: ToolOutcome::Succeeded { seconds: 1.4 },
        }),
        Step::Tool(ToolCall {
            call_id: "c-2".to_owned(),
            name: "search".to_owned(),
            context: "find step_list callers".to_owned(),
            outcome: ToolOutcome::Running,
        }),
    ];
    let _exported = steps::step_list(&steps_data, tokens::LIGHT);

    let rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {"id": 1, "at_unix": NOW_UNIX - 75, "body": {"User": {"submission_id": "s-1", "text": "Inspect the workspace"}}}
    ]))
    .unwrap();
    let mut bots = five_bots();
    bots[0].activity = Activity::Working {
        tool: "search".to_owned(),
    };
    let steps_init = steps_data.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: 0.25,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_activity_line(
                    Some(ActivityLine {
                        label: "search: find step_list callers".to_owned(),
                        since: 1000,
                    }),
                    cx,
                );
                view.set_steps(&steps_init, cx);
                view
            })
        },
    );

    assert_working_band_sweeps(cx, handle, &view);

    drive(cx, handle, |window, cx| {
        let activity = window.find("transcript-working");
        assert_eq!(
            activity.bounds().size.height,
            px(tokens::ACTIVITY_ROW_HEIGHT)
        );
        assert_eq!(activity.label(), Some("search: find step_list callers"));
        assert_eq!(activity.expanded(), Some(false));
        assert_working_row_geometry(window, activity.bounds());
        assert!(window.try_find("step-list").is_none());

        window.click("transcript-working", cx);
        window.render_frame(cx);
        assert_eq!(window.find("transcript-working").expanded(), Some(true));
        assert!(window.try_find("step-list").is_some());
        assert_eq!(window.find(("step-row", 0usize)).label(), Some("Thinking"));
        assert_eq!(window.find(("step-row", 1usize)).label(), Some("terminal"));
        assert_eq!(window.find(("step-row", 2usize)).label(), Some("search"));
        assert!(window.try_find(("step-detail", 1usize)).is_none());

        window.click(("step-row", 1usize), cx);
        window.render_frame(cx);
        assert!(window.try_find(("step-detail", 1usize)).is_some());
    });

    save(cx, handle, &view, BotWindow::set_appearance, "chrome-steps");

    drive(cx, handle, |window, cx| {
        window.click("transcript-working", cx);
        window.render_frame(cx);
        assert_eq!(window.find("transcript-working").expanded(), Some(false));
        assert!(window.try_find("step-list").is_none());
    });
}

fn assert_chrome_hover_tray_reactions_context_and_attachments(cx: &mut HeadlessAppContext) {
    let rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 1,
            "body": {
                "User": {
                    "submission_id": "s-1",
                    "text": "Check these files",
                    "attachments": [
                        {"name": "shot.png", "mime": "image/png", "path": "/tmp/nonexistent-shot.png"},
                        {"name": "notes.txt", "mime": "text/plain", "path": "/tmp/notes.txt"}
                    ]
                }
            }
        },
        {
            "id": 2,
            "reactions": [
                {"emoji": "👍", "author": "assistant"},
                {"emoji": "👍", "author": "user"}
            ],
            "body": {
                "Assistant": {
                    "turn_id": "t-1",
                    "segment": 0,
                    "text": "Looks **great** to me.",
                    "streaming": false
                }
            }
        }
    ]))
    .unwrap();

    let messages = rows.clone();
    type ReactionLog = Rc<RefCell<Vec<(ReactionTarget, Option<String>)>>>;
    let reacted: ReactionLog = Rc::new(RefCell::new(Vec::new()));
    let replied: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let react_cap = reacted.clone();
    let reply_cap = replied.clone();

    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_on_react(
                    Rc::new(move |target, emoji, _, _| {
                        react_cap.borrow_mut().push((target, emoji));
                    }),
                    cx,
                );
                view.set_on_reply(
                    Rc::new(move |_, quote, _, _| reply_cap.borrow_mut().push(quote)),
                    cx,
                );
                view
            })
        },
    );

    drive(cx, handle, |window, cx| {
        let att = window.find("user-attachments").bounds();
        let user = window.find("transcript-user").bounds();
        assert!(att.bottom() <= user.top());
        assert!(window.try_find(("user-attachment-image", 0usize)).is_some());
        assert!(window.try_find(("user-attachment-file", 1usize)).is_some());

        let assistant = window.find("transcript-assistant").bounds();
        let reactions = window.find("row-reactions").bounds();
        assert!(reactions.top() >= assistant.bottom());
        assert_eq!(window.find(("reaction-chip", 0usize)).label(), Some("👍 2"));

        assert!(window.try_find("message-hover-tray").is_none());
        window.hover("transcript-assistant", cx);
        window.render_frame(cx);
        let tray = window.find("message-hover-tray").bounds();
        assert_eq!(tray.size, size(px(76.0), px(24.0)));
        assert_eq!(tray.left() - assistant.right(), px(6.0));
        assert_eq!(tray.center().y, assistant.center().y);
        let react = window.find("tray-react").bounds();
        let reply = window.find("tray-reply").bounds();
        let more = window.find("tray-more").bounds();
        assert_eq!(react.size, size(px(24.0), px(24.0)));
        assert!(react.left() < reply.left() && reply.left() < more.left());
        assert_eq!(window.find("tray-react").label(), Some("Add reaction"));

        window.click("tray-reply", cx);
        window.render_frame(cx);
        assert!(window.try_find("composer-reply").is_some());
    });
    drive(cx, handle, |window, cx| {
        let assistant = window.find("transcript-assistant").bounds();
        window.click("tray-react", cx);
        window.render_frame(cx);
        let picker = window.find("react-picker").bounds();
        assert_eq!(window.find("transcript-assistant").bounds(), assistant);
        assert!(picker.top() >= window.find("transcript").bounds().top());
        assert!(picker.bottom() <= window.find("composer-reply").bounds().top());
        window.click(("react-emoji", 0usize), cx);
        window.render_frame(cx);
    });

    assert_eq!(replied.borrow().as_slice(), ["Looks great to me."]);
    assert_eq!(reacted.borrow().len(), 1);
    assert_eq!(reacted.borrow()[0].1.as_deref(), Some("👍"));

    drive(cx, handle, |window, cx| {
        window.hover("transcript-user", cx);
        window.render_frame(cx);
        let user = window.find("transcript-user").bounds();
        let tray = window.find("message-hover-tray").bounds();
        assert_eq!(user.left() - tray.right(), px(6.0));
        assert_eq!(tray.center().y, user.center().y);
        assert!(window.try_find("tray-react").is_none());
        assert!(
            window.find("tray-more").bounds().left() < window.find("tray-reply").bounds().left()
        );

        window.right_click("transcript-assistant", cx);
        window.render_frame(cx);
        let menu = window.find("message-context-menu").bounds();
        assert_eq!(menu.size.width, px(tokens::CTX_MENU_WIDTH));
        assert!(window.try_find("ctx-reply").is_some());
        assert!(window.try_find("ctx-copy").is_some());
        assert!(window.try_find("ctx-branch").is_none());
        assert!(window.try_find("ctx-copy-markdown").is_none());
    });
    save(cx, handle, &view, BotWindow::set_appearance, "chrome-tray");

    let completed =
        "Looks **great** to me.\n\nSecond sentence.\n\n- α\n- 🦀\n\n```rust\nlet n = 42;\n```";
    let mut updated = messages.clone();
    let hermes_core::RowBody::Assistant { text, .. } = &mut updated[1].body else {
        unreachable!()
    };
    *text = completed.into();
    drive(cx, handle, |_, cx| {
        view.update(cx, |view, cx| view.set_rows(&updated, cx));
    });
    drive(cx, handle, |window, cx| {
        window.click("ctx-copy", cx);
        window.render_frame(cx);
        assert!(window.try_find("message-context-menu").is_none());
        window.hover("transcript-assistant", cx);
        window.render_frame(cx);
        window.click("tray-more", cx);
        window.render_frame(cx);
        assert!(window.try_find("message-context-menu").is_some());
    });
    assert_eq!(
        cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()))
            .as_deref(),
        Some(completed)
    );

    let branch = Rc::new(RefCell::new(None));
    let captured = branch.clone();
    let row = messages[1].id;
    drive(cx, handle, |window, cx| {
        view.update(cx, |view, cx| {
            view.set_on_chat_copy(Rc::new(move |profile, session, action, _, _| {
                *captured.borrow_mut() = Some((profile.to_owned(), session.to_owned(), action));
            }));
            view.set_selected_chat(Some("original".into()), window, cx);
            view.set_rows(&messages, cx);
            view.set_branch_points(Some(&[(row, 73)].into()), cx);
        });
    });
    drive(cx, handle, |window, cx| {
        window.right_click("transcript-assistant", cx);
        window.render_frame(cx);
        window.click("ctx-branch", cx);
        window.render_frame(cx);
        assert!(window.try_find("message-context-menu").is_none());
    });
    assert_eq!(
        branch.take(),
        Some((
            "kenny".into(),
            "original".into(),
            hermes_core::ChatCopy::BranchAt { row, server_id: 73 }
        ))
    );
}

fn assert_chrome_dates_unread_system_and_grouped_corners(cx: &mut HeadlessAppContext) {
    let rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {"id": 1, "at_unix": NOW_UNIX - 86_400, "body": {"User": {"submission_id": "s-1", "text": "Yesterday message"}}},
        {"id": 2, "at_unix": NOW_UNIX - 1200, "body": {"User": {"submission_id": "s-2", "text": "Grouped user one"}}},
        {"id": 3, "at_unix": NOW_UNIX - 1100, "body": {"User": {"submission_id": "s-3", "text": "Grouped user two"}}},
        {"id": 4, "at_unix": NOW_UNIX - 60, "body": {"Relay": {"from": "Ada", "text": "First relay body."}}},
        {"id": 5, "at_unix": NOW_UNIX - 55, "body": {"Relay": {"from": "Tyler", "text": "Second relay body."}}},
        {"id": 6, "at_unix": NOW_UNIX - 30, "body": {"Routine": {"name": "Morning brief", "text": "Routine report."}}},
        {"id": 7, "at_unix": NOW_UNIX - 10, "body": {"Assistant": {"turn_id": "t-1", "segment": 0, "text": "Unread reply one", "streaming": false}}},
        {"id": 8, "at_unix": NOW_UNIX - 5, "body": {"Assistant": {"turn_id": "t-1", "segment": 1, "text": "Unread reply two", "streaming": false}}}
    ]))
    .unwrap();
    let unread_id = rows[6].id;

    let (handle, view) = open_window_sync(cx, tokens::WINDOW_WIDTH, 1100.0, move |window, cx| {
        cx.new(|cx| {
            let mut view = BotWindow::new(
                WindowState {
                    bots: five_bots(),
                    selected: Some("kenny".to_owned()),
                    rows,
                    link: Link::Online,
                    server: "hermes.example.com".to_owned(),
                    now_unix: NOW_UNIX,
                    utc_offset: 0,
                    avatar_t: SAMPLE_T,
                    prefs: WindowPrefs::default(),
                },
                |_, _, _| false,
                window,
                cx,
            );
            view.set_unread_first(Some(unread_id), cx);
            view
        })
    });

    drive(cx, handle, |window, cx| {
        let seps = window.find_all("transcript-date-separator");
        assert!(
            seps.len() >= 3,
            "expected >= 3 date separators, got {}",
            seps.len()
        );
        assert!(seps[0].label().is_some_and(|l| l.starts_with("Yesterday ")));

        let unread = window.find("transcript-unread-divider").bounds();
        assert_eq!(unread.size.height, px(46.0));
        let first_unread = window.find_all("transcript-assistant")[0].bounds();
        assert!(unread.bottom() <= first_unread.top());

        let users = window.find_all("transcript-user");
        assert_eq!(
            users[2].bounds().top() - users[1].bounds().bottom(),
            px(4.0)
        );
        let assistants = window.find_all("transcript-assistant");
        assert_eq!(
            assistants[1].bounds().top() - assistants[0].bounds().bottom(),
            px(4.0)
        );

        let relay_pill = window.find("transcript-relay");
        assert_eq!(
            relay_pill.bounds().size.height,
            px(tokens::SYSTEM_PILL_HEIGHT)
        );
        assert_eq!(relay_pill.expanded(), Some(false));
        assert!(window.try_find("transcript-relay-expanded").is_none());
        window.click("transcript-relay", cx);
        window.render_frame(cx);
        assert_eq!(window.find("transcript-relay").expanded(), Some(true));
        assert!(window.try_find("transcript-relay-expanded").is_some());
        let avatar_sizes: Vec<Size<Pixels>> = window
            .find_all("transcript-relay-avatar")
            .iter()
            .map(|avatar| avatar.bounds().size)
            .collect();
        assert_eq!(
            avatar_sizes,
            vec![size(px(24.0), px(24.0)); 2],
            "pill and message avatars"
        );

        let routine_pill = window.find("transcript-routine");
        assert_eq!(
            routine_pill.bounds().size.height,
            px(tokens::SYSTEM_PILL_HEIGHT)
        );
        window.click("transcript-routine", cx);
        window.render_frame(cx);
        assert!(window.try_find("transcript-routine-expanded").is_some());
    });

    let (u1, u2) = cx
        .update_window(handle, |_, window, _| {
            let users = window.find_all("transcript-user");
            (users[1].bounds(), users[2].bounds())
        })
        .unwrap();
    let bot_color = Look::from_id("kenny").color;
    let accent = tokens::bot_accent(bot_color, Appearance::Light);
    let tight_corner_px = sample_pixel(
        cx,
        handle,
        point(u1.right() - px(3.0), u1.bottom() - px(3.0)),
    );
    let round_corner_px = sample_pixel(
        cx,
        handle,
        point(u2.left() + px(3.0), u2.bottom() - px(3.0)),
    );
    assert_rgb_close(
        tight_corner_px,
        hex_rgba_rgb(accent.bubble_user),
        "grouped bottom-right 6px corner is filled",
    );
    assert_rgb_close(
        round_corner_px,
        hex_rgb(tokens::LIGHT.bg_pane),
        "outer bottom-left 18px corner stays pane background",
    );

    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "chrome-system",
    );
}

fn assert_chrome_streaming_stability(cx: &mut HeadlessAppContext) {
    let full = "Intro paragraph.\n\n```rust\nlet x = 1;\n```\n\n| A | B |\n| - | - |\n| 1 | 2 |\n";
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );

    let mut seen_code = false;
    let mut seen_table = false;
    let mut first_top: Option<Pixels> = None;

    for end in (4..=full.len()).step_by(4) {
        if !full.is_char_boundary(end) {
            continue;
        }
        let prefix = &full[..end];
        let streaming = end < full.len();
        let rows: Vec<Row> = serde_json::from_value(serde_json::json!([
            {"id": 1, "body": {"Assistant": {
                "turn_id": "t-stream", "segment": 0, "text": prefix, "streaming": streaming
            }}}
        ]))
        .unwrap();
        drive(cx, handle, |window, cx| {
            view.update(cx, |this, cx| this.set_rows(&rows, cx));
            window.render_frame(cx);
        });
        advance(cx, handle, 260);
        cx.update_window(handle, |_, window, _| {
            let bubble = window.find("transcript-assistant").bounds();
            if let Some(top) = first_top {
                assert!(
                    (f32::from(bubble.top()) - f32::from(top)).abs() <= 1.0,
                    "streaming bubble jumped vertically: {top:?} -> {:?}",
                    bubble.top()
                );
            } else {
                first_top = Some(bubble.top());
            }
            let has_code = window.try_find("block-code").is_some();
            let has_table = window.try_find("block-table").is_some();
            if seen_code {
                assert!(
                    has_code,
                    "code block flickered back after prefix {prefix:?}"
                );
            }
            if seen_table {
                assert!(
                    has_table,
                    "table block flickered back after prefix {prefix:?}"
                );
            }
            seen_code |= has_code;
            seen_table |= has_table;
        })
        .unwrap();
    }
    assert!(seen_code && seen_table);
}

fn assert_details_sections_and_routine_dialog(cx: &mut HeadlessAppContext) {
    let mut bots = five_bots();
    bots[0].model.clear();
    bots[0].description = "Watches deploys and prepares daily briefs.".to_owned();
    let rows = vec![
        serde_json::from_value::<Row>(serde_json::json!({
            "id": 1,
            "body": {
                "User": {
                    "submission_id": "lib-1",
                    "text": "Review these files",
                    "attachments": [
                        {"name": "screen.png", "mime": "image/png", "path": "/tmp/screen.png"},
                        {"name": "spec.pdf", "mime": "application/pdf", "path": "/tmp/spec.pdf"}
                    ]
                }
            }
        }))
        .unwrap(),
        serde_json::from_value::<Row>(serde_json::json!({
            "id": 2,
            "body": {
                "Assistant": {
                    "turn_id": "t-1",
                    "segment": 0,
                    "text": "Generated chart:\nMEDIA:/tmp/chart.png\nMEDIA:/tmp/summary.csv",
                    "streaming": false
                }
            }
        }))
        .unwrap(),
    ];

    let events: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let opened_files: Arc<std::sync::Mutex<Vec<String>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let (handle, view) = open_window_sync(cx, tokens::WINDOW_WIDTH, tokens::WINDOW_HEIGHT, {
        let events = events.clone();
        let opened_files = opened_files.clone();
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                let e = events.clone();
                view.set_sidebar_actions(SidebarActions {
                    on_rename_bot: Some(Rc::new(move |p, name, _, _| {
                        e.borrow_mut().push(format!("rename:{p}:{name}"));
                    })),
                    ..SidebarActions::default()
                });
                let e = events.clone();
                view.set_on_routine(Rc::new(move |profile, id, intent, _, _| {
                    e.borrow_mut().push(format!("{profile}:{intent:?}:{id}"));
                }));
                let e = events.clone();
                view.set_on_load_skill_content(Rc::new(move |profile, name, _, _| {
                    e.borrow_mut().push(format!("{profile}:skill:{name}"));
                }));
                let files = opened_files.clone();
                view.set_on_open_file(
                    Arc::new(move |path, _, _| {
                        files.lock().unwrap().push(path.to_owned());
                    }),
                    cx,
                );
                view
            })
        }
    });

    let routines = vec![
        Routine {
            id: "job-1".to_owned(),
            name: "Morning brief".to_owned(),
            schedule: "Every day at 9:00 AM".to_owned(),
            enabled: true,
            next_run: Some("Tomorrow 9:00 AM".to_owned()),
            state: RoutineState::Scheduled,
            last_run: Some("Today 9:00 AM".to_owned()),
            last_status: Some("ok".to_owned()),
            prompt_preview: "Summarize overnight deployments and priority alerts.".to_owned(),
            execution: Default::default(),
            notice: None,
        },
        Routine {
            id: "job-2".to_owned(),
            name: "Weekly review".to_owned(),
            schedule: "Every Friday at 5:00 PM".to_owned(),
            enabled: false,
            next_run: None,
            state: RoutineState::Paused,
            last_run: None,
            last_status: None,
            prompt_preview: "Compile weekly changelog.".to_owned(),
            execution: Default::default(),
            notice: None,
        },
    ];
    let skills = vec![
        SkillItem {
            name: "deploy-checklist".to_owned(),
            description: "Verifies rollout metrics before promotion.".to_owned(),
            provenance: SkillSource::Agent,
            enabled: true,
        },
        SkillItem {
            name: "github".to_owned(),
            description: "Bundled GitHub skill.".to_owned(),
            provenance: SkillSource::Bundled,
            enabled: true,
        },
        SkillItem {
            name: "team-notes".to_owned(),
            description: "External notes skill.".to_owned(),
            provenance: SkillSource::External,
            enabled: true,
        },
    ];
    let mcp = vec![
        McpServer {
            name: "docs".to_owned(),
            transport: "stdio".to_owned(),
            tools: 4,
            status: McpStatus::Connected,
            needs_auth: false,
        },
        McpServer {
            name: "pager".to_owned(),
            transport: "http".to_owned(),
            tools: 0,
            status: McpStatus::Failed,
            needs_auth: false,
        },
    ];
    let steps = vec![
        Step::Reasoning {
            text: "Checking the rollout dashboard first.".to_owned(),
        },
        Step::Tool(ToolCall {
            call_id: "c1".to_owned(),
            name: "terminal".to_owned(),
            context: "kubectl rollout status".to_owned(),
            outcome: ToolOutcome::Succeeded { seconds: 1.2 },
        }),
    ];

    drive(cx, handle, |window, cx| {
        window.click("chat-header-identity", cx);
        view.update(cx, |this, cx| {
            this.set_routines(Some(&routines), cx);
            this.set_skills(Some(&skills), cx);
            this.set_mcp_servers(Some(&mcp), cx);
            this.set_steps(&steps, cx);
        });
    });
    advance(cx, handle, 350);

    drive(cx, handle, |window, cx| {
        let selector = window.find("inspector-model-button");
        assert!(selector.visible());
        assert_eq!(selector.label(), Some("Choose model"));
        assert!(selector.bounds().bottom() <= window.find("inspector-routines").bounds().top());
        window.click("inspector-model-button", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("model-menu-empty").label(),
            Some("Loading models...")
        );
        view.update(cx, |this, cx| {
            this.set_models(&ModelCatalog::Ready(vec![]), cx)
        });
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("model-menu-empty").label(),
            Some("No models available")
        );
        view.update(cx, |this, cx| this.set_models(&ModelCatalog::Failed, cx));
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("model-menu-empty").label(),
            Some("Could not load models. Reopen to retry.")
        );
        window.press("escape", cx);
    });

    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("inspector").bounds().size.width, px(320.0));
        assert_eq!(
            window.find("inspector-avatar").bounds().size,
            size(px(64.0), px(64.0))
        );
        assert_eq!(
            window
                .find(("inspector-routine-switch", 0usize))
                .bounds()
                .size,
            size(px(32.0), px(18.0))
        );
        assert_eq!(
            window.find(("inspector-mcp-dot", 0usize)).bounds().size,
            size(px(6.0), px(6.0))
        );
        assert!(window.try_find("inspector-other-skills-list").is_none());
        assert!(window.try_find("inspector-steps").is_some());
        assert!(window.try_find("step-list").is_some());

        assert!(window.try_find("model-menu").is_none());
        window.click("inspector-avatar", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("avatar-editor").is_some());
        window.click("avatar-editor-cancel", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("avatar-editor").is_none());
        window.click(("inspector-routine-switch", 0usize), cx);
        window.click(("inspector-routine-switch", 1usize), cx);
        window.click(("inspector-agent-skill", 0usize), cx);
        window.click("inspector-other-skills-toggle", cx);
    });
    assert!(events.borrow().iter().any(|e| e == "kenny:Pause:job-1"));
    assert!(events.borrow().iter().any(|e| e == "kenny:Resume:job-2"));
    assert!(
        events
            .borrow()
            .iter()
            .any(|e| e == "kenny:skill:deploy-checklist")
    );

    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector-other-skills-list").is_some());
        view.update(cx, |this, cx| {
            this.set_skill_content(
                "deploy-checklist".to_owned(),
                "# Deploy Checklist\nCheck p99 latency.".to_owned(),
                cx,
            );
        });
    });
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("inspector-skill-content").label(),
            Some("# Deploy Checklist\nCheck p99 latency.")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "details-activity",
    );

    drive(cx, handle, |window, cx| {
        window.click("inspector-name", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector-name-input").is_some());
        window.click("inspector-name-input", cx);
        window.input(" II", cx);
        window.press("enter", cx);
    });
    assert!(events.borrow().iter().any(|e| e == "rename:kenny:Kenny II"));

    drive(cx, handle, |window, cx| {
        window.click("inspector-new-routine", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("routine-name").focused(), Some(true));
        window.click("routine-editor-save", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("routine-editor-error").is_some());
        window.click("routine-editor-cancel", cx);
    });

    drive(cx, handle, |window, cx| {
        window.click(("inspector-routine", 0usize), cx);
        view.update(cx, |this, cx| {
            this.set_routine_runs(
                "job-1".to_owned(),
                vec![RoutineRunItem {
                    id: "run-1".to_owned(),
                    title: "Morning brief run".to_owned(),
                    status: "cron_complete".to_owned(),
                    preview: "All systems green.".to_owned(),
                    started_at: Some(NOW_UNIX - 300),
                }],
                cx,
            );
        });
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("routine-dialog-card").bounds().size.width,
            px(420.0)
        );
        assert_eq!(
            window.find("routine-dialog-schedule").label(),
            Some("Every day at 9:00 AM")
        );
        assert!(window.try_find(("routine-run-row", 0usize)).is_some());
        window.click("routine-dialog-run", cx);
    });
    assert!(events.borrow().iter().any(|e| e == "kenny:History:job-1"));
    assert!(events.borrow().iter().any(|e| e == "kenny:Run:job-1"));
    let mut running = routines.clone();
    running[0].execution = hermes_core::RoutineExecution::Active {
        receipt: hermes_core::RoutineReceipt::Scheduler("run-1".into()),
        status: "Running".into(),
        stopping: false,
    };
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_routines(Some(&running), cx));
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("routine-dialog-result").label(),
            Some("Running")
        );
        window.click("routine-dialog-run", cx);
    });
    assert!(events.borrow().iter().any(|e| e == "kenny:Cancel:job-1"));
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| this.set_routines(Some(&routines), cx));
        window.click("routine-dialog-delete", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("routine-dialog-delete-confirm").is_some());
        window.click("routine-dialog-delete-cancel", cx);
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "details-routine-dialog",
    );
    drive(cx, handle, |window, cx| {
        window.click("routine-dialog-edit", cx);
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("routine-dialog").is_none());
        assert!(window.try_find("routine-editor-error").is_some());
        assert!(window.try_find("routine-editor-save").is_none());
        window.click("routine-editor-cancel", cx);
    });

    drive(cx, handle, |window, cx| {
        window.click("inspector-tab-library", cx);
    });
    drive(cx, handle, |window, cx| {
        let img0 = window.find(("inspector-library-image", 0usize)).bounds();
        let img1 = window.find(("inspector-library-image", 1usize)).bounds();
        assert_eq!(img0.size.height, px(36.0));
        assert_eq!(img1.top() - img0.top(), px(36.0));
        assert_eq!(img0.size.width, px(276.0));
        assert!(
            window
                .try_find(("inspector-library-file", 0usize))
                .is_some()
        );
        window.click(("inspector-library-image", 0usize), cx);
        window.click(("inspector-library-file", 0usize), cx);
        window.click(("inspector-library-file", 1usize), cx);
    });
    assert!(
        opened_files
            .lock()
            .unwrap()
            .iter()
            .any(|p| p == "/tmp/screen.png")
    );
    assert!(
        opened_files
            .lock()
            .unwrap()
            .iter()
            .any(|p| p == "/tmp/spec.pdf")
    );
    assert_eq!(
        opened_files.lock().unwrap().last().map(String::as_str),
        Some("/tmp/summary.csv")
    );
    let saved = Rc::new(Cell::new(false));
    drive(cx, handle, |_, cx| {
        let saved = saved.clone();
        view.update(cx, |view, cx| {
            view.preview_file(
                "summary.csv".into(),
                async move {
                    let save: hermes_ui::ClickHandler = Rc::new(move |_, _| saved.set(true));
                    Ok((hermes_ui::FilePreview::Text("name,total\n".into()), save))
                },
                cx,
            );
        });
    });
    drive(cx, handle, |window, cx| {
        window.click("file-preview-save", cx);
        window.click("file-preview-close", cx);
    });
    assert!(saved.get());
    drive(cx, handle, |window, _| {
        assert!(window.try_find("file-preview").is_none());
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "details-library",
    );
}

fn assert_composer_states_picker_attachments_reply_drafts_slash(cx: &mut HeadlessAppContext) {
    let sent: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let picked = Rc::new(RefCell::new(Vec::<(String, String, bool)>::new()));
    let dismissed = Rc::new(Cell::new(0usize));
    let detached: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let opened_models = Rc::new(Cell::new(0usize));

    let (handle, view) = open_window_sync(cx, tokens::WINDOW_WIDTH, tokens::WINDOW_HEIGHT, {
        let sent = sent.clone();
        let picked = picked.clone();
        let detached = detached.clone();
        let dismissed = dismissed.clone();
        let opened_models = opened_models.clone();
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    move |draft, _, _| {
                        assert_eq!(draft.profile, "kenny");
                        assert_eq!(draft.attachments.len(), 2);
                        sent.borrow_mut().push(draft.text);
                        true
                    },
                    window,
                    cx,
                );
                view.set_on_open_models(Rc::new(move |_, _| {
                    opened_models.set(opened_models.get() + 1)
                }));
                view.set_on_pick_model(Rc::new(move |profile, choice, confirmed, _, _| {
                    picked
                        .borrow_mut()
                        .push((profile.to_owned(), choice.model.clone(), confirmed));
                }));
                view.set_on_dismiss_model_confirm(Rc::new(move |_, _| {
                    dismissed.set(dismissed.get() + 1);
                }));
                view.set_on_detach(
                    Rc::new(move |path, _, _| detached.borrow_mut().push(path.to_owned())),
                    cx,
                );
                view
            })
        }
    });

    let mut models = vec![
        ModelChoice {
            model: "alpha-1".to_owned(),
            provider: "custom:agents-alpha".to_owned(),
        },
        ModelChoice {
            model: "alpha-2".to_owned(),
            provider: "custom:agents-alpha".to_owned(),
        },
        ModelChoice {
            model: "anthropic/claude-sonnet-4".to_owned(),
            provider: "anthropic".to_owned(),
        },
    ];
    models.swap(1, 2);
    models.push(ModelChoice {
        model: "anthropic/claude-sonnet-4".into(),
        provider: "other".into(),
    });
    models.extend((0..30).map(|i| ModelChoice {
        model: format!("extra-{i}"),
        provider: "other".into(),
    }));
    let commands = vec![
        SlashCommand {
            name: "/help".to_owned(),
            description: "Show available commands".to_owned(),
            category: "Info".to_owned(),
        },
        SlashCommand {
            name: "/history".to_owned(),
            description: "Show conversation history".to_owned(),
            category: "Session".to_owned(),
        },
    ];

    drive(cx, handle, |window, cx| {
        assert!(window.try_find("composer-state-send-disabled").is_some());
        assert!(window.try_find("composer-send").is_some());
        view.update(cx, |this, cx| {
            this.set_models(&ModelCatalog::Ready(models), cx);
            this.set_commands(&commands, cx);
        });
    });

    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.input("hi", cx);
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("composer-state-send-ready").is_some());
    });

    let mut running_bots = five_bots();
    running_bots[0].activity = Activity::Streaming;
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| this.set_bots(&running_bots, cx));
        window.render_frame(cx);
        assert!(window.try_find("composer-state-send-running").is_some());
        window.press("backspace", cx);
        window.press("backspace", cx);
    });
    advance(cx, handle, 170);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("composer-stop").is_some());
        assert!(window.try_find("composer-state-stop").is_some());
        assert_eq!(
            window.find("composer-stop").bounds().size,
            size(px(28.0), px(28.0))
        );
    });

    let idle_bots = five_bots();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_bots(&idle_bots, cx));
    });
    advance(cx, handle, 170);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("composer-state-send-disabled").is_some());
        assert!(window.try_find("composer-model").is_none());
        window.press("cmd-shift-i", cx);
    });
    advance(cx, handle, 400);
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("inspector-model-button").bounds().size.height,
            px(32.0)
        );
        window.click("inspector-model-button", cx);
    });
    assert_eq!(opened_models.get(), 1);
    drive(cx, handle, |window, _| {
        let menu = window.find("model-menu").bounds();
        let button = window.find("inspector-model-button").bounds();
        assert_eq!(menu.size.width, px(260.0));
        assert_eq!(menu.right(), button.right());
        assert!(
            menu.top() == button.bottom() + px(4.0) || menu.bottom() == button.top() - px(4.0),
            "model menu {menu:?} should sit 4 px from its button {button:?}"
        );
        assert_eq!(
            window.find(("model-menu-item", 1usize)).bounds().top()
                - window.find(("model-menu-item", 0usize)).bounds().top(),
            px(34.0)
        );
        assert_eq!(
            window.find(("model-menu-provider", 0usize)).label(),
            Some("agents-alpha")
        );
        assert_eq!(
            window
                .find(("model-menu-item", 0usize))
                .bounds()
                .size
                .height,
            px(32.0)
        );
        assert_eq!(window.find_all("model-menu-check").len(), 1);
        assert_eq!(
            window.find(("model-menu-item", 2usize)).label(),
            Some("anthropic/claude-sonnet-4")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "details-model-menu",
    );
    drive(cx, handle, |window, cx| {
        window.click("model-menu-filter", cx);
        window.input("a", cx);
        window.press("down", cx);
        assert_eq!(
            window.find(("model-menu-item", 1usize)).label(),
            Some("alpha-2")
        );
        window.press("enter", cx);
    });
    assert_eq!(
        picked.borrow().as_slice(),
        &[("kenny".to_owned(), "alpha-2".to_owned(), false)]
    );
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| {
            this.set_model_confirm(
                Some(ModelConfirm {
                    profile: "kenny".to_owned(),
                    model: "alpha-2".to_owned(),
                    provider: "custom:agents-alpha".to_owned(),
                    message: "alpha-2 costs more than the threshold.".to_owned(),
                }),
                cx,
            );
        });
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("model-menu").is_none());
        assert_eq!(window.find("confirm-dialog").label(), Some("Use alpha-2?"));
        window.click("confirm-accept", cx);
    });
    assert_eq!(dismissed.get(), 1);
    assert_eq!(
        picked.borrow().last(),
        Some(&("kenny".to_owned(), "alpha-2".to_owned(), true))
    );
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("confirm-dialog").is_none());
        window.press("cmd-shift-i", cx);
    });
    advance(cx, handle, 400);

    let attachments = vec![
        Attachment {
            name: "photo.png".to_owned(),
            mime: "image/png".to_owned(),
            path: "/tmp/photo.png".to_owned(),
        },
        Attachment {
            name: "notes.txt".to_owned(),
            mime: "text/plain".to_owned(),
            path: "/tmp/notes.txt".to_owned(),
        },
    ];
    drive(cx, handle, |window, cx| {
        window.click("composer-attach", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("composer-attach-menu").is_some());
        assert!(window.try_find("composer-attach-file").is_some());
        assert!(window.try_find("composer-attach-image").is_some());
        window.click("composer-attach", cx);
        view.update(cx, |this, cx| {
            this.set_attachments(&attachments, cx);
            this.set_reply(Some("Original bot line".to_owned()), cx);
        });
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer-reply").bounds().size.height, px(36.0));
        assert_eq!(window.find("composer").bounds().size.height, px(156.0));
        assert_eq!(
            window
                .find(("composer-attachment-thumb", 0usize))
                .bounds()
                .size,
            size(px(24.0), px(24.0))
        );
        window.click(("composer-attachment-remove", 1usize), cx);
    });
    assert_eq!(detached.borrow().as_slice(), &["/tmp/notes.txt"]);
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "composer-rich",
    );

    drive(cx, handle, |_, cx| {
        let mut long = attachments[1].clone();
        long.name = "very long attachment name that needs truncating.txt".into();
        let chips = vec![long; tokens::COMPOSER_MAX_ATTACHMENTS];
        view.update(cx, |this, cx| this.set_attachments(&chips, cx));
    });
    drive(cx, handle, |window, cx| {
        let strip = window.find("composer-attachments").bounds();
        assert_eq!(strip.size.height, px(44.0));
        assert!(strip.right() <= window.find("composer").bounds().right());
        assert!(strip.bottom() <= window.find("composer-input-row").bounds().top());
        view.update(cx, |this, cx| this.set_attachments(&attachments, cx));
    });
    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.input("follow up", cx);
        window.press("enter", cx);
    });
    assert_eq!(
        sent.borrow().as_slice(),
        &["> Original bot line\n\nfollow up"]
    );
    drive(cx, handle, |window, cx| {
        window.press("enter", cx);
    });
    assert_eq!(sent.borrow().len(), 1);
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| this.finish_submission(false, window, cx));
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer-input").value(), Some("follow up"));
        assert!(window.try_find("composer-reply").is_some());
        window.press("enter", cx);
    });
    assert_eq!(sent.borrow().len(), 2);
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| {
            this.set_selected_chat(Some("other".into()), window, cx);
            this.prefill_composer("new draft", window, cx);
            this.finish_submission(true, window, cx);
        });
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer-input").value(), Some("new draft"));
        assert!(window.try_find("composer-reply").is_none());
        view.update(cx, |this, cx| this.set_selected_chat(None, window, cx));
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer-input").value(), Some(""));
        assert!(window.try_find("composer-reply").is_none());
        view.update(cx, |this, cx| this.set_attachments(&[], cx));
        window.click("composer-input", cx);
        window.input("draft for kenny", cx);
    });
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| {
            this.set_reply(Some("Kenny quote".into()), cx)
        });
        window.click("roster-row-ada", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer-input").value(), Some(""));
        assert!(window.try_find("composer-reply").is_none());
        window.click("composer-input", cx);
        window.input("draft for ada", cx);
        window.click("roster-row-kenny", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("composer-input").value(),
            Some("draft for kenny")
        );
        assert!(window.try_find("composer-reply").is_some());
        view.update(cx, |this, cx| this.set_reply(None, cx));
        view.update(cx, |this, cx| this.prefill_composer("/he", window, cx));
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("composer-slash-menu").is_some());
        assert_eq!(
            window.find(("composer-slash-item", 0usize)).label(),
            Some("/help")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "composer-slash",
    );
    drive(cx, handle, |window, cx| {
        window.press("enter", cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer-input").value(), Some("/help "));
        assert!(window.try_find("composer-slash-menu").is_none());
    });
}

fn assert_composer_send_with_cmd_enter(cx: &mut HeadlessAppContext) {
    let sent: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let (handle, view) = open_window_sync(cx, tokens::WINDOW_WIDTH, tokens::WINDOW_HEIGHT, {
        let sent = sent.clone();
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    move |draft, _, _| {
                        sent.borrow_mut().push(draft.text);
                        true
                    },
                    window,
                    cx,
                );
                view.set_user_prefs(
                    UserPrefs {
                        send_key: SendKey::CmdEnter,
                        ..UserPrefs::default()
                    },
                    window,
                    cx,
                );
                view
            })
        }
    });

    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.input("line one", cx);
        window.press("enter", cx);
        window.input("line two", cx);
    });
    assert!(sent.borrow().is_empty());
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("composer-input").value(),
            Some("line one\nline two")
        );
        window.press("secondary-enter", cx);
    });
    assert_eq!(sent.borrow().as_slice(), &["line one\nline two"]);

    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| {
            this.finish_submission(true, window, cx);
            this.set_user_prefs(
                UserPrefs {
                    send_key: SendKey::Enter,
                    ..UserPrefs::default()
                },
                window,
                cx,
            );
        });
        window.click("composer-input", cx);
        window.input("instant", cx);
        window.press("enter", cx);
    });
    assert_eq!(sent.borrow().as_slice(), &["line one\nline two", "instant"]);
}

#[derive(Default)]
struct SidebarLog {
    previews: Vec<String>,
    selected_chats: Vec<(String, String)>,
    created_chats: Vec<String>,
    renamed_chats: Vec<(String, String, String)>,
    pinned_chats: Vec<(String, String, bool)>,
    unread_chats: Vec<(String, String, bool)>,
    deleted_chats: Vec<(String, String)>,
    pinned_bots: Vec<(String, Option<u64>)>,
    unpinned_bots: Vec<String>,
    moved_sections: Vec<(String, Option<String>, Option<String>)>,
    hidden_bots: Vec<String>,
    shown_bots: Vec<String>,
    renamed_bots: Vec<(String, String)>,
    unread_bots: Vec<(String, bool)>,
    deleted_bots: Vec<String>,
    saved_looks: Vec<(String, BotLook)>,
    created_with_look: Vec<(String, BotLook)>,
}

fn recording_sidebar_actions(log: &Rc<RefCell<SidebarLog>>) -> SidebarActions {
    SidebarActions {
        on_preview_chats: Some(Rc::new({
            let log = log.clone();
            move |profile| log.borrow_mut().previews.push(profile.to_owned())
        })),
        on_select_chat: Some(Rc::new({
            let log = log.clone();
            move |p, sid, _, _| {
                log.borrow_mut()
                    .selected_chats
                    .push((p.to_owned(), sid.to_owned()));
            }
        })),
        on_create_chat: Some(Rc::new({
            let log = log.clone();
            move |p, _, _| log.borrow_mut().created_chats.push(p.to_owned())
        })),
        on_rename_chat: Some(Rc::new({
            let log = log.clone();
            move |p, sid, t, _, _| {
                log.borrow_mut()
                    .renamed_chats
                    .push((p.to_owned(), sid.to_owned(), t.to_owned()));
            }
        })),
        on_pin_chat: Some(Rc::new({
            let log = log.clone();
            move |p, sid, pinned, _, _| {
                log.borrow_mut()
                    .pinned_chats
                    .push((p.to_owned(), sid.to_owned(), pinned));
            }
        })),
        on_mark_chat_unread: Some(Rc::new({
            let log = log.clone();
            move |p, sid, unread, _, _| {
                log.borrow_mut()
                    .unread_chats
                    .push((p.to_owned(), sid.to_owned(), unread));
            }
        })),
        on_delete_chat: Some(Rc::new({
            let log = log.clone();
            move |p, sid, _, _| {
                log.borrow_mut()
                    .deleted_chats
                    .push((p.to_owned(), sid.to_owned()));
            }
        })),
        on_pin_bot: Some(Rc::new({
            let log = log.clone();
            move |p, order, _, _| log.borrow_mut().pinned_bots.push((p.to_owned(), order))
        })),
        on_unpin_bot: Some(Rc::new({
            let log = log.clone();
            move |p, _, _| log.borrow_mut().unpinned_bots.push(p.to_owned())
        })),
        on_move_bot_section: Some(Rc::new({
            let log = log.clone();
            move |p, sid, sname, _, _| {
                log.borrow_mut().moved_sections.push((
                    p.to_owned(),
                    sid.map(str::to_owned),
                    sname.map(str::to_owned),
                ));
            }
        })),
        on_hide_bot: Some(Rc::new({
            let log = log.clone();
            move |p, _, _| log.borrow_mut().hidden_bots.push(p.to_owned())
        })),
        on_show_bot: Some(Rc::new({
            let log = log.clone();
            move |p, _, _| log.borrow_mut().shown_bots.push(p.to_owned())
        })),
        on_rename_bot: Some(Rc::new({
            let log = log.clone();
            move |p, name, _, _| {
                log.borrow_mut()
                    .renamed_bots
                    .push((p.to_owned(), name.to_owned()));
            }
        })),
        on_mark_bot_unread: Some(Rc::new({
            let log = log.clone();
            move |p, unread, _, _| log.borrow_mut().unread_bots.push((p.to_owned(), unread))
        })),
        on_delete_bot: Some(Rc::new({
            let log = log.clone();
            move |p, _, _| log.borrow_mut().deleted_bots.push(p.to_owned())
        })),
        on_save_look: Some(Rc::new({
            let log = log.clone();
            move |p, look, _, _| log.borrow_mut().saved_looks.push((p.to_owned(), look))
        })),
    }
}

fn sample_sidebar_v2_bots() -> Vec<BotSummary> {
    vec![
        BotSummary {
            profile: "main".to_owned(),
            name: "Main".to_owned(),
            preview: "Ready to help".to_owned(),
            last_active_unix: Some(NOW_UNIX - 30),
            activity: Activity::Idle,
            attention: Attention::None,
            pinned: false,
            pin_order: None,
            section: None,
            description: "Default assistant".to_owned(),
            model: "fake-model".to_owned(),
            provider: "custom".into(),
            is_default: true,
            look_shape: "heart".to_owned(),
            look_color: "cyan".to_owned(),
            look_extras: Vec::new(),
            hidden: false,
            bot_chat_id: None,
        },
        BotSummary {
            profile: "dev".to_owned(),
            name: "Dev".to_owned(),
            preview: "Shipped PR #12".to_owned(),
            last_active_unix: Some(NOW_UNIX - 120),
            activity: Activity::Idle,
            attention: Attention::Unread,
            pinned: false,
            pin_order: None,
            section: Some("Work".to_owned()),
            description: "Coding helper".to_owned(),
            model: "fake-model".to_owned(),
            provider: "custom".into(),
            is_default: false,
            look_shape: "star".to_owned(),
            look_color: "violet".to_owned(),
            look_extras: Vec::new(),
            hidden: false,
            bot_chat_id: None,
        },
        BotSummary {
            profile: "ghost".to_owned(),
            name: "Hidden Helper".to_owned(),
            preview: "Quiet".to_owned(),
            last_active_unix: Some(NOW_UNIX - 900),
            activity: Activity::Idle,
            attention: Attention::None,
            pinned: false,
            pin_order: None,
            section: None,
            description: String::new(),
            model: "fake-model".to_owned(),
            provider: "custom".into(),
            is_default: false,
            look_shape: "cloud".to_owned(),
            look_color: "blue".to_owned(),
            look_extras: Vec::new(),
            hidden: true,
            bot_chat_id: None,
        },
    ]
}

fn sample_sidebar_v2_chats() -> Vec<ChatSummary> {
    vec![
        ChatSummary {
            id: "sid-bot".to_owned(),
            title: "Bot Chat".to_owned(),
            preview: "Main thread".to_owned(),
            last_active_unix: Some(NOW_UNIX - 30),
            pinned: false,
            unread: false,
            activity: Activity::Idle,
            is_bot_chat: true,
            model: "fake-model".to_owned(),
            source: "cli".to_owned(),
        },
        ChatSummary {
            id: "sid-run".to_owned(),
            title: "Deploy check".to_owned(),
            preview: "Checking...".to_owned(),
            last_active_unix: Some(NOW_UNIX - 10),
            pinned: true,
            unread: true,
            activity: Activity::Streaming,
            is_bot_chat: false,
            model: "fake-model".to_owned(),
            source: "gui".to_owned(),
        },
        ChatSummary {
            id: "sid-unread".to_owned(),
            title: "Design review".to_owned(),
            preview: "Looks good".to_owned(),
            last_active_unix: Some(NOW_UNIX - 60),
            pinned: false,
            unread: true,
            activity: Activity::Idle,
            is_bot_chat: false,
            model: "fake-model".to_owned(),
            source: "local".to_owned(),
        },
        ChatSummary {
            id: "sid-cron".to_owned(),
            title: "nightly cron".to_owned(),
            preview: "Cron finished".to_owned(),
            last_active_unix: Some(NOW_UNIX - 5),
            pinned: false,
            unread: false,
            activity: Activity::Idle,
            is_bot_chat: false,
            model: "fake-model".to_owned(),
            source: "cron".to_owned(),
        },
    ]
}

fn open_sidebar_v2_window(
    cx: &mut HeadlessAppContext,
    bots: Vec<BotSummary>,
    selected: &str,
    chats: Vec<ChatSummary>,
    selected_chat: Option<&str>,
    log: &Rc<RefCell<SidebarLog>>,
) -> (AnyWindowHandle, Entity<BotWindow>) {
    let selected = selected.to_owned();
    let selected_chat = selected_chat.map(str::to_owned);
    let actions = recording_sidebar_actions(log);
    let log_create = log.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut win = BotWindow::new(
                    WindowState {
                        bots,
                        selected: Some(selected),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: 0.0,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                win.set_sidebar_actions(actions);
                win.set_on_create(Rc::new(move |name, look, _, _| {
                    log_create
                        .borrow_mut()
                        .created_with_look
                        .push((name.to_owned(), look));
                }));
                win.set_chats(&chats, cx);
                win.set_selected_chat(selected_chat, window, cx);
                win
            })
        },
    );
    cx.simulate_window_scale_factor_change(handle, SCALE_2X);
    drive(cx, handle, |_, _| {});
    advance(cx, handle, 200);
    (handle, view)
}

fn assert_busy_composer_and_queue(cx: &mut HeadlessAppContext) {
    use hermes_core::{QueueAction, QueueItem, QueueOp};
    let retried = Rc::new(RefCell::new(None));
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        sample_sidebar_v2_bots(),
        "main",
        sample_sidebar_v2_chats(),
        Some("sid-run"),
        &log,
    );
    let actions = Rc::new(RefCell::new(Vec::new()));
    let cancel = QueueAction {
        profile: "main".into(),
        session_id: "sid-run".into(),
        id: "second".into(),
        op: QueueOp::CancelEvenIfStarted,
    };
    let attachment = Attachment {
        name: "draft.txt".into(),
        mime: "text/plain".into(),
        path: "draft.txt".into(),
    };
    drive(cx, handle, |_, cx| {
        view.update(cx, |win, cx| {
            let actions = actions.clone();
            win.set_on_queue(Rc::new(move |action, _, _| {
                actions.borrow_mut().push(action)
            }));
            win.set_queue(
                vec![
                    QueueItem {
                        id: "first".into(),
                        status: "Queued".into(),
                        text: "One".into(),
                        actions: vec![],
                    },
                    QueueItem {
                        id: cancel.id.clone(),
                        status: "Queued".into(),
                        text: "Two".into(),
                        actions: vec![cancel.clone()],
                    },
                ],
                cx,
            );
            win.set_uploads(
                vec![hermes_core::UploadChip {
                    id: "upload:1".into(),
                    name: "Upload failed: draft.txt".into(),
                    retry: Some(2),
                }],
                cx,
            );
            let result = retried.clone();
            win.composer().update(cx, |composer, cx| {
                composer.set_on_retry_upload(move |id, attempt, _, _| {
                    result.replace(Some((id, attempt)));
                });
                composer.set_upload_previews(Vec::new(), Default::default(), true, cx);
            });
        });
    });
    advance(cx, handle, 200);
    drive(cx, handle, |window, cx| {
        window.click(("composer-attachment-retry", 0usize), cx);
    });
    assert_eq!(retried.take(), Some(("upload:1".to_owned(), 2)));
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("composer-send").is_some());
        assert!(window.try_find("composer-stop").is_none());
        window.click("queue-next", cx);
        view.update(cx, |win, cx| {
            win.set_uploads(Vec::new(), cx);
            win.set_attachments(&[attachment], cx);
        });
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("composer-send").is_some());
        assert!(window.try_find("composer-stop").is_none());
        let queue = window.find("prompt-queue").bounds();
        assert!(queue.size.width <= px(tokens::CHAT_COLUMN_MAX_WIDTH));
        assert!(window.find("queue-cancel").bounds().size.width < px(100.0));
        window.click("queue-cancel", cx);
    });
    drive(cx, handle, |window, cx| window.click("confirm-cancel", cx));
    assert!(actions.borrow().is_empty());
    drive(cx, handle, |window, cx| window.click("queue-cancel", cx));
    drive(cx, handle, |window, cx| window.click("confirm-accept", cx));
    assert_eq!(actions.borrow().as_slice(), [cancel]);
    drive(cx, handle, |window, cx| {
        view.update(cx, |win, cx| {
            win.set_attachments(&[], cx);
            win.prefill_composer("follow-up", window, cx);
        });
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("composer-send").is_some());
        assert!(window.try_find("composer-stop").is_none());
        view.update(cx, |win, cx| {
            win.set_selected_chat(Some("sid-bot".into()), window, cx)
        });
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("queue-next").is_none());
        assert!(window.try_find("composer-stop").is_none());
    });
}

fn assert_chat_activity_isolation(cx: &mut HeadlessAppContext) {
    let mut bots = sample_sidebar_v2_bots();
    let mut chats = sample_sidebar_v2_chats();
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        bots.clone(),
        "main",
        chats.clone(),
        Some("sid-run"),
        &log,
    );
    for id in ["sid-unread", "sid-bot"] {
        drive(cx, handle, |window, cx| {
            view.update(cx, |this, cx| {
                this.select_bot_and_chat("main", Some(id), window, cx)
            });
        });
    }
    for (key, expected) in [
        ("ctrl-[", "sid-unread"),
        ("ctrl-]", "sid-bot"),
        ("ctrl-[", "sid-unread"),
    ] {
        drive(cx, handle, |window, cx| window.press(key, cx));
        assert_eq!(log.borrow().selected_chats.last().unwrap().1, expected);
    }
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| {
            this.select_bot_and_chat("main", Some("sid-run"), window, cx)
        });
        window.press("ctrl-]", cx);
    });
    assert_eq!(log.borrow().selected_chats.last().unwrap().1, "sid-run");
    let mut seed = 0x5ece02bu64;
    let mut selected = 1;
    for step in 0..192 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let index = (seed >> 32) as usize % chats.len();
        match (seed >> 48) % 4 {
            0 => {
                chats[index].activity = Activity::Thinking {
                    status: "Checking".into(),
                }
            }
            1 => chats[index].activity = Activity::Idle,
            _ => selected = index,
        }
        bots[0].activity = if chats.iter().any(|chat| chat.activity != Activity::Idle) {
            Activity::Working {
                tool: "search".into(),
            }
        } else {
            Activity::Idle
        };
        let running = chats[selected].activity != Activity::Idle;
        drive(cx, handle, |window, cx| {
            view.update(cx, |view, cx| {
                view.set_bots(&bots, cx);
                view.set_chats(&chats, cx);
                view.set_selected_chat(Some(chats[selected].id.clone()), window, cx);
                view.set_rows(&[], cx);
            });
            window.render_frame(cx);
            assert_eq!(
                window.try_find("composer-stop").is_some(),
                running,
                "step {step}, seed {seed}"
            );
            assert_eq!(
                window.try_find("composer-send").is_some(),
                !running,
                "step {step}, seed {seed}"
            );
            if !running {
                assert!(
                    window.try_find("transcript-working").is_none(),
                    "step {step}, seed {seed}"
                );
            }
        });
    }
}

fn assert_sidebar_v2_chats_sections_and_hidden(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        sample_sidebar_v2_bots(),
        "main",
        sample_sidebar_v2_chats(),
        Some("sid-run"),
        &log,
    );

    drive(cx, handle, |window, _| {
        let bot_bounds = window.find("roster-row-main").bounds();
        assert!(window.try_find("chat-row-sid-bot").is_none());
        let run_chat = window.find("chat-row-sid-run").bounds();
        let unread_chat = window.find("chat-row-sid-unread").bounds();
        let new_chat = window.find("sidebar-new-chat").bounds();

        assert!(window.try_find("chat-row-sid-cron").is_none());
        assert!(window.try_find("chat-toggle-main").is_none());
        assert!(window.try_find("chat-running-sid-run").is_some());
        assert!(window.try_find("chat-pinned-sid-run").is_some());
        assert!(window.try_find("chat-unread-sid-unread").is_some());

        assert!(window.try_find("chat-unread-sid-run").is_none());
        assert!(run_chat.top() < unread_chat.top());
        assert!(unread_chat.top() < new_chat.top());
        assert_eq!(run_chat.size.height, px(tokens::CHAT_SUBROW_HEIGHT));
        assert_eq!(
            run_chat.left(),
            bot_bounds.left() + px(tokens::CHAT_SUBROW_INDENT)
        );
        assert_eq!(
            new_chat.left(),
            bot_bounds.left() + px(tokens::CHAT_SUBROW_INDENT)
        );
        assert!(window.try_find("roster-row-ghost").is_none());
        assert!(window.try_find("sidebar-hidden-toggle").is_some());
    });

    let visible_avatars = view.read_with(cx, |win, _| win.active_sidebar_avatar_count());
    assert_eq!(visible_avatars, 2);
    assert!(!view.read_with(cx, |win, _| win.any_idle_sidebar_avatar_animating()));

    for appearance in [Appearance::Light, Appearance::Dark] {
        drive(cx, handle, |_, cx| {
            view.update(cx, |win, cx| win.set_appearance(appearance, cx));
        });
        let (gutter_pt, fill_pt) = cx
            .update_window(handle, |_, window, _| {
                let bot_row = window.find("roster-row-main").bounds();
                let chat_row = window.find("chat-row-sid-run").bounds();
                (
                    point(bot_row.left() + px(8.0), chat_row.center().y),
                    point(chat_row.left() + px(8.0), chat_row.top() + px(4.0)),
                )
            })
            .unwrap();
        let sidebar_rgb = hex_rgb(tokens::palette(appearance).bg_sidebar);
        assert_rgb_close(
            sample_pixel(cx, handle, gutter_pt),
            sidebar_rgb,
            "indent gutter stays uncovered by selection fill",
        );
        assert_ne!(
            &sample_pixel(cx, handle, fill_pt)[..3],
            &sidebar_rgb,
            "selected chat sub-row must paint fill starting at indent"
        );
    }
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "sidebar-chats",
    );

    drive(cx, handle, |window, cx| {
        window.click("chat-row-sid-unread", cx);
        window.click("sidebar-new-chat", cx);
        window.press("cmd-t", cx);
    });
    assert_eq!(
        log.borrow().selected_chats.as_slice(),
        [("main".to_owned(), "sid-unread".to_owned())]
    );
    assert_eq!(
        log.borrow().created_chats.as_slice(),
        ["main".to_owned(), "main".to_owned()]
    );

    drive(cx, handle, |window, cx| {
        window.click("roster-section-Work", cx);
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("roster-row-dev").is_none());
    });
    assert_eq!(
        view.read_with(cx, |win, _| win.active_sidebar_avatar_count()),
        1
    );
    drive(cx, handle, |window, cx| {
        window.click("roster-section-Work", cx);
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("roster-row-dev").is_some());
    });

    drive(cx, handle, |window, cx| {
        window.right_click("roster-section-Work", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("ctx-section-rename").is_some());
        assert!(window.try_find("ctx-section-delete").is_some());
        window.click("ctx-section-delete", cx);
    });
    assert_eq!(
        log.borrow().moved_sections.as_slice(),
        [("dev".to_owned(), None, None)]
    );

    drive(cx, handle, |window, cx| {
        window.click("sidebar-hidden-toggle", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("sidebar-hidden-list").is_some());
        assert!(window.try_find("roster-row-ghost").is_some());
        window.click("roster-unhide-ghost", cx);
    });
    assert_eq!(log.borrow().shown_bots.as_slice(), ["ghost".to_owned()]);
}

fn raw_mouse(window: &mut Window, cx: &mut App, events: &[PlatformInput]) {
    for event in events {
        window.dispatch_event(event.clone(), cx);
    }
}

fn mouse_move(position: Point<Pixels>, pressed_button: Option<MouseButton>) -> PlatformInput {
    MouseMoveEvent {
        position,
        pressed_button,
        modifiers: Modifiers::default(),
    }
    .to_platform_input()
}

fn mouse_down(button: MouseButton, position: Point<Pixels>) -> PlatformInput {
    MouseDownEvent {
        button,
        position,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    }
    .to_platform_input()
}

fn mouse_up(button: MouseButton, position: Point<Pixels>) -> PlatformInput {
    MouseUpEvent {
        button,
        position,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .to_platform_input()
}

fn jitter_click(window: &mut Window, cx: &mut App, at: Point<Pixels>) {
    let released = point(at.x + px(3.0), at.y + px(1.0));
    raw_mouse(
        window,
        cx,
        &[
            mouse_move(at, None),
            mouse_down(MouseButton::Left, at),
            mouse_move(released, Some(MouseButton::Left)),
            mouse_up(MouseButton::Left, released),
        ],
    );
}

fn mac_right_click(window: &mut Window, cx: &mut App, at: Point<Pixels>) {
    let drift = point(at.x, at.y + px(1.0));
    raw_mouse(
        window,
        cx,
        &[
            mouse_move(at, None),
            mouse_down(MouseButton::Right, at),
            mouse_move(drift, Some(MouseButton::Right)),
            mouse_up(MouseButton::Right, drift),
        ],
    );
}

fn row_fill(window: &mut Window, profile: &str) -> Bounds<Pixels> {
    window
        .within(SharedString::from(format!("roster-row-{profile}")))
        .find("roster-row-fill")
        .bounds()
}

fn assert_menu_stack(window: &Window, menu: Bounds<Pixels>, sections: &[&[&'static str]]) {
    let mut expected_top = menu.origin.y + px(7.0);
    for (index, section) in sections.iter().enumerate() {
        if index > 0 {
            expected_top += px(13.0);
        }
        for id in *section {
            let item = window.find(*id).bounds();
            assert_near(item.origin.y - expected_top, 0.0, id);
            assert_near(item.origin.x - menu.origin.x, 7.0, id);
            assert_eq!(item.size.height, px(32.0), "{id}");
            assert_near(item.size.width, f32::from(menu.size.width) - 14.0, id);
            expected_top += px(34.0);
        }
    }
    assert_near(menu.bottom() - expected_top, 5.0, "menu bottom pad");
}

fn assert_row_hover_menus_and_jitter_clicks(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(cx, five_bots(), "kenny", Vec::new(), None, &log);
    let sidebar_rgb = hex_rgb(tokens::palette(Appearance::Light).bg_sidebar);
    let (ada, tyler) = cx
        .update_window(handle, |_, window, _| {
            (row_fill(window, "ada"), row_fill(window, "tyler"))
        })
        .unwrap();
    assert_near(tyler.origin.y - ada.bottom(), 4.0, "row gap");

    drive(cx, handle, |window, cx| {
        raw_mouse(
            window,
            cx,
            &[mouse_move(
                point(ada.left() + px(20.0), ada.bottom() + px(1.0)),
                None,
            )],
        );
    });
    let ada_left = point(ada.left() + px(4.0), ada.center().y);
    let tyler_left = point(tyler.left() + px(4.0), tyler.center().y);
    assert_ne!(
        &sample_pixel(cx, handle, ada_left)[..3],
        &sidebar_rgb,
        "the gap under a row keeps that row hovered"
    );
    assert_rgb_close(
        sample_pixel(cx, handle, tyler_left),
        sidebar_rgb,
        "next row idle",
    );
    drive(cx, handle, |window, cx| {
        raw_mouse(
            window,
            cx,
            &[mouse_move(
                point(tyler.left() + px(20.0), tyler.top() - px(1.0)),
                None,
            )],
        );
    });
    assert_ne!(
        &sample_pixel(cx, handle, tyler_left)[..3],
        &sidebar_rgb,
        "the gap above a row hovers that row"
    );
    assert_rgb_close(
        sample_pixel(cx, handle, ada_left),
        sidebar_rgb,
        "previous row idle",
    );
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "sidebar-hover",
    );

    let pointer = point(ada.left() + px(60.0), ada.center().y);
    drive(cx, handle, |window, cx| {
        mac_right_click(window, cx, pointer)
    });
    drive(cx, handle, |window, cx| {
        let menu = window.find("context-menu").bounds();
        assert_eq!(menu.origin, point(pointer.x + px(1.0), pointer.y - px(6.0)));
        assert_eq!(menu.size.width, px(202.0));
        assert_eq!(
            window.find("ctx-bot-new-chat").bounds().top(),
            pointer.y + px(1.0)
        );
        let pin = window.find("ctx-bot-pin").bounds();
        let move_to = window.find("ctx-bot-move-section").bounds();
        assert_eq!(pin.size, size(px(188.0), px(32.0)));
        assert_eq!(move_to.top() - pin.top(), px(34.0));
        assert_eq!(window.find("ctx-bot-rename").label(), Some("Rename Bot"));
        assert_eq!(
            window.find("ctx-bot-hide").label(),
            Some("Hide from sidebar")
        );
        assert_menu_stack(
            window,
            menu,
            &[
                &[
                    "ctx-bot-new-chat",
                    "ctx-bot-pin",
                    "ctx-bot-move-section",
                    "ctx-bot-unread",
                ],
                &["ctx-bot-rename"],
                &["ctx-bot-copy-id"],
                &["ctx-bot-hide", "ctx-bot-delete"],
            ],
        );
        assert_eq!(
            window.find("ctx-bot-copy-id").label(),
            Some("Copy conversation ID")
        );
        window.click("ctx-bot-copy-id", cx);
    });
    assert_eq!(
        cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text())),
        Some("sid-ada".to_owned()),
        "copy conversation id copies the bot chat session"
    );
    save(cx, handle, &view, BotWindow::set_appearance, "ctx-row");
    assert_menu_corner_and_second_pointer(cx, handle, &view, tyler);

    let tile = cx
        .update_window(handle, |_, window, _| {
            window.find("roster-row-kenny").bounds()
        })
        .unwrap();
    drive(cx, handle, |window, cx| {
        mac_right_click(window, cx, tile.center())
    });
    drive(cx, handle, |window, cx| {
        let menu = window.find("context-menu").bounds();
        assert_eq!(menu.size.width, px(212.0));
        assert_eq!(window.find("ctx-bot-pin").label(), Some("Unpin"));
        assert!(window.try_find("ctx-bot-rename").is_none());
        assert!(window.try_find("ctx-bot-delete").is_none());
        assert_menu_stack(
            window,
            menu,
            &[
                &["ctx-bot-new-chat", "ctx-bot-pin", "ctx-bot-unread"],
                &["ctx-bot-copy-id"],
                &["ctx-bot-hide"],
            ],
        );
        window.press("escape", cx);
    });

    drive(cx, handle, |window, cx| {
        jitter_click(window, cx, ada.center())
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("roster-row-ada").selected(), Some(true));
        jitter_click(window, cx, tile.center());
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("roster-row-kenny").selected(), Some(true));
    });
    let log = log.borrow();
    assert!(log.pinned_bots.is_empty(), "{:?}", log.pinned_bots);
    assert!(log.unpinned_bots.is_empty(), "{:?}", log.unpinned_bots);
    assert!(log.moved_sections.is_empty(), "{:?}", log.moved_sections);
}

fn hover_at(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    drive(cx, handle, |window, cx| {
        raw_mouse(window, cx, &[mouse_move(at, None)]);
    });
    advance(cx, handle, 200);
}

fn assert_avatar_boxes_and_fills(window: &mut Window) {
    for profile in ["ada", "tyler", "jenny", "milo"] {
        let row = SharedString::from(format!("roster-row-{profile}"));
        let fill = window.within(row.clone()).find("roster-row-fill").bounds();
        assert_eq!(fill.origin.x, px(12.0), "{profile} fill x");
        assert_eq!(fill.size, size(px(215.0), px(54.0)), "{profile} fill");
        let avatar = window.within(row.clone()).find("roster-avatar").bounds();
        assert_eq!(avatar.size, size(px(40.0), px(40.0)), "{profile} avatar");
        assert_eq!(avatar.center().x, px(38.0), "{profile} avatar centre x");
        assert_eq!(
            avatar.center().y,
            fill.center().y,
            "{profile} avatar centre y"
        );
        let name = window.within(row).find("roster-name").bounds();
        assert_eq!(name.origin.x, px(66.0), "{profile} name x");
    }
    let tile = window.find("roster-row-kenny").bounds();
    assert_eq!(tile.origin, point(px(72.0), px(70.0)));
    assert_eq!(tile.size, size(px(95.0), px(92.0)));
    let avatar = window
        .within("roster-row-kenny")
        .find("roster-avatar")
        .bounds();
    assert_eq!(avatar.size, size(px(56.0), px(56.0)));
    assert_eq!(avatar.center().x, tile.center().x);
    let badge = window.find("roster-star-badge").bounds();
    assert_eq!(badge.size, size(px(16.0), px(16.0)));
    assert_eq!(badge.origin, point(px(131.5), px(118.0)));
}

fn assert_attending(
    cx: &mut HeadlessAppContext,
    view: &Entity<BotWindow>,
    expected: &[&str],
    what: &str,
) {
    let attending = view.read_with(cx, |win, _| win.attending_sidebar_avatars());
    assert_eq!(attending, expected, "{what}");
}

fn assert_avatar_attend_and_fill_shape(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(cx, five_bots(), "kenny", Vec::new(), None, &log);
    let elevated = hex_rgb(tokens::palette(Appearance::Light).bg_elevated);
    let sidebar_rgb = hex_rgb(tokens::palette(Appearance::Light).bg_sidebar);
    let row_hover = hex_rgb(tokens::palette(Appearance::Light).bg_row_hover);
    let (ada, tyler) = cx
        .update_window(handle, |_, window, _| {
            assert_avatar_boxes_and_fills(window);
            (row_fill(window, "ada"), row_fill(window, "tyler"))
        })
        .unwrap();
    let away = point(px(700.0), px(400.0));
    hover_at(cx, handle, away);
    assert_attending(cx, &view, &[], "nothing attends at rest");

    for at in [
        point(ada.left() + px(20.0), ada.center().y),
        point(ada.left() + px(120.0), ada.top() + px(2.0)),
        point(ada.right() - px(4.0), ada.bottom() + px(1.0)),
    ] {
        hover_at(cx, handle, at);
        assert_attending(cx, &view, &["ada"], "only the hovered row attends");
    }
    let corner = point(ada.left() + px(1.0), ada.top() + px(1.0));
    assert_rgb_close(
        sample_pixel(cx, handle, corner),
        sidebar_rgb,
        "hover corner",
    );
    assert_rgb_close(
        sample_pixel(cx, handle, point(ada.left() + px(4.0), ada.center().y)),
        row_hover,
        "hover fill is dimmer than the selected fill",
    );
    drive(cx, handle, |window, _| {
        assert_eq!(row_fill(window, "ada"), ada, "hover keeps the fill shape");
    });

    hover_at(cx, handle, point(tyler.left() + px(20.0), tyler.center().y));
    assert_attending(cx, &view, &["tyler"], "moving rows moves the attention");
    hover_at(cx, handle, away);
    assert_attending(cx, &view, &[], "leaving returns to rest");

    let tile = cx
        .update_window(handle, |_, window, _| {
            window.find("roster-row-kenny").bounds()
        })
        .unwrap();
    hover_at(
        cx,
        handle,
        point(tile.left() + px(4.0), tile.bottom() - px(4.0)),
    );
    assert_attending(cx, &view, &["kenny"], "the hovered tile attends");
    hover_at(cx, handle, away);

    drive(cx, handle, |window, cx| window.click("roster-row-ada", cx));
    hover_at(cx, handle, away);
    assert_attending(cx, &view, &[], "the selected row stays at rest");
    let selected = cx
        .update_window(handle, |_, window, _| row_fill(window, "ada"))
        .unwrap();
    assert_eq!(selected.size, ada.size, "selection keeps the fill shape");
    assert_eq!(
        selected.origin.x, ada.origin.x,
        "selection keeps the fill inset"
    );
    assert_rgb_close(
        sample_pixel(
            cx,
            handle,
            point(selected.left() + px(4.0), selected.center().y),
        ),
        elevated,
        "selected fill",
    );
    assert_rgb_close(
        sample_pixel(
            cx,
            handle,
            point(selected.left() + px(1.0), selected.top() + px(1.0)),
        ),
        sidebar_rgb,
        "selected corner",
    );
    drive(cx, handle, |_, cx| {
        view.update(cx, |win, cx| win.set_appearance(Appearance::Dark, cx));
    });
    hover_at(cx, handle, point(tyler.left() + px(20.0), tyler.center().y));
    let dark =
        |cx: &mut HeadlessAppContext, at: Point<Pixels>| sample_pixel(cx, handle, at)[..3].to_vec();
    assert_eq!(
        dark(cx, point(tyler.left() + px(4.0), tyler.center().y)),
        hex_rgb(0x1b1b1b),
        "dark hover fill"
    );
    assert_eq!(
        dark(cx, point(selected.left() + px(4.0), selected.center().y)),
        hex_rgb(0x1f1f1f),
        "dark selected fill"
    );
    let badge = cx
        .update_window(handle, |_, window, _| {
            window.find("roster-star-badge").bounds()
        })
        .unwrap();
    let ring = point(badge.left() - px(1.0), badge.center().y);
    hover_at(cx, handle, away);
    assert_eq!(
        dark(cx, ring),
        hex_rgb(0x0e0e0e),
        "badge ring on the sidebar"
    );
    hover_at(
        cx,
        handle,
        point(tile.left() + px(4.0), tile.top() + px(4.0)),
    );
    assert_eq!(
        dark(cx, ring),
        hex_rgb(0x1b1b1b),
        "badge ring on the hover fill"
    );
    drive(cx, handle, |window, cx| {
        window.click("roster-row-kenny", cx)
    });
    hover_at(cx, handle, away);
    assert_eq!(
        dark(cx, ring),
        hex_rgb(0x1f1f1f),
        "badge ring on the selected fill"
    );
}

fn assert_chat_reveal_animates(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        five_bots(),
        "kenny",
        sample_sidebar_v2_chats(),
        None,
        &log,
    );
    advance(cx, handle, 300);
    let (full, ada_before) = cx
        .update_window(handle, |_, window, _| {
            (
                window.find("sidebar-chats-reveal-kenny").bounds(),
                row_fill(window, "ada"),
            )
        })
        .unwrap();
    drive(cx, handle, |window, cx| {
        window.click("roster-row-ada", cx);
        view.update(cx, |win, cx| win.set_chats(&sample_sidebar_v2_chats(), cx));
    });
    advance(cx, handle, 90);
    drive(cx, handle, |window, _| {
        let closing = window.find("sidebar-chats-reveal-kenny").bounds();
        assert!(
            closing.size.height > px(0.0) && closing.size.height < full.size.height,
            "the old list collapses over time, got {:?}",
            closing.size.height
        );
        let opening = window.find("sidebar-chats-reveal-ada").bounds();
        assert!(
            opening.size.height > px(0.0) && opening.size.height < full.size.height,
            "the new list grows over time, got {:?}",
            opening.size.height
        );
        let ada = row_fill(window, "ada");
        assert!(
            ada.origin.y < ada_before.origin.y
                && ada.origin.y > ada_before.origin.y - full.size.height,
            "rows below slide, got {:?}",
            ada.origin.y
        );
    });
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("sidebar-chats-reveal-kenny").is_none());
        let opened = window.find("sidebar-chats-reveal-ada").bounds();
        assert_eq!(opened.size.height, full.size.height);
        assert_eq!(
            row_fill(window, "ada").origin.y,
            ada_before.origin.y - full.size.height
        );
    });
}

fn assert_sidebar_v2_context_menus_and_dialogs(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        sample_sidebar_v2_bots(),
        "main",
        sample_sidebar_v2_chats(),
        Some("sid-bot"),
        &log,
    );

    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.right_click("chat-row-sid-unread", cx);
    });
    drive(cx, handle, |window, cx| {
        let menu = window.find("context-menu").bounds();
        assert_eq!(menu.size.width, px(202.0));
        assert_menu_stack(
            window,
            menu,
            &[
                &["ctx-chat-rename", "ctx-chat-pin", "ctx-chat-unread"],
                &["ctx-chat-delete"],
            ],
        );
        assert!(window.try_find("ctx-chat-pin").is_some());
        assert!(window.try_find("ctx-chat-unread").is_some());
        assert!(window.try_find("ctx-chat-delete").is_some());
        window.press("escape", cx);
    });
    drive(cx, handle, |window, cx| {
        window.input("still writing", cx);
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("composer-state-send-ready").is_some());
    });

    drive(cx, handle, |window, cx| {
        window.right_click("chat-row-sid-run", cx);
    });
    save(cx, handle, &view, BotWindow::set_appearance, "ctx-chat");
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("ctx-chat-delete").is_some());
        window.press("down", cx);
        window.press("enter", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("chat-rename-input").is_some());
        window.press("escape", cx);
    });
    assert!(log.borrow().renamed_chats.is_empty());

    drive(cx, handle, |window, cx| {
        window.right_click("chat-row-sid-run", cx);
    });
    drive(cx, handle, |window, cx| {
        window.click("ctx-chat-rename", cx);
    });
    drive(cx, handle, |window, cx| {
        window.input("Ops Notes", cx);
        window.press("enter", cx);
    });
    assert_eq!(
        log.borrow().renamed_chats.as_slice(),
        [(
            "main".to_owned(),
            "sid-run".to_owned(),
            "Ops Notes".to_owned()
        )]
    );

    drive(cx, handle, |window, cx| {
        window.right_click("chat-row-sid-run", cx);
    });
    drive(cx, handle, |window, cx| {
        window.click("ctx-chat-delete", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("confirm-dialog").role(), Some(Role::Dialog));
        window.click("confirm-accept", cx);
    });
    assert_eq!(
        log.borrow().deleted_chats.as_slice(),
        [("main".to_owned(), "sid-run".to_owned())]
    );

    drive(cx, handle, |window, cx| {
        window.right_click("roster-row-main", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("ctx-bot-delete").is_none());
        window.press("escape", cx);
    });

    drive(cx, handle, |window, cx| {
        window.right_click("roster-row-dev", cx);
    });
    drive(cx, handle, |window, cx| {
        let ids = [
            "ctx-bot-pin",
            "ctx-bot-move-section",
            "ctx-bot-unread",
            "ctx-bot-rename",
            "ctx-bot-hide",
            "ctx-bot-delete",
        ];
        let tops: Vec<Pixels> = ids
            .iter()
            .map(|id| window.find(*id).bounds().top())
            .collect();
        for pair in tops.windows(2) {
            assert!(
                pair[0] < pair[1],
                "bot context menu order violated: {tops:?}"
            );
        }
        window.click("ctx-bot-move-section", cx);
    });
    drive(cx, handle, |window, _| {
        let parent = window.find("context-menu").bounds();
        let submenu = window.find("context-submenu").bounds();
        let row = window.find("ctx-bot-move-section").bounds();
        assert_eq!(submenu.left(), parent.right());
        assert_eq!(submenu.top() + px(7.0), row.top());
        assert!(window.try_find("ctx-section-opt-Work").is_some());
        assert!(window.try_find("ctx-section-new").is_some());
        assert!(window.try_find("ctx-section-remove").is_some());
    });
    save(cx, handle, &view, BotWindow::set_appearance, "ctx-bot-menu");

    drive(cx, handle, |window, cx| {
        window.press("escape", cx);
        view.update(cx, |win, cx| win.open_avatar_editor("dev", window, cx));
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("avatar-editor").role(), Some(Role::Dialog));
        assert_eq!(
            window.find("avatar-editor-card").bounds().size.width,
            px(440.0)
        );
        assert!(window.try_find("avatar-editor-reset").is_some());
        assert_look_grids(window, "avatar-editor");
        window.click("avatar-editor-preview", cx);
        window.click("avatar-editor-shape-heart", cx);
        window.click("avatar-editor-color-violet", cx);
    });
    assert_eq!(
        view.read_with(cx, |win, cx| win.dialog_preview_attending(cx)),
        Some(true),
        "the avatar editor preview attends while the dialog is open"
    );
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "avatar-editor",
    );
    drive(cx, handle, |window, cx| {
        window.click("avatar-editor-cancel", cx);
    });
    assert!(log.borrow().saved_looks.is_empty());

    drive(cx, handle, |window, cx| {
        view.update(cx, |win, cx| win.open_avatar_editor("dev", window, cx));
    });
    drive(cx, handle, |window, cx| {
        window.click("avatar-editor-shape-heart", cx);
        window.click("avatar-editor-color-violet", cx);
        window.click("avatar-editor-extra-shades", cx);
        window.click("avatar-editor-extra-wings", cx);
        window.click("avatar-editor-extra-wings", cx);
        window.click("avatar-editor-extra-halftone", cx);
        window.click("avatar-editor-save", cx);
    });
    assert_eq!(
        log.borrow().saved_looks.as_slice(),
        [(
            "dev".to_owned(),
            BotLook {
                shape: "heart".to_owned(),
                desktop_shape: "drop".to_owned(),
                color: "violet".to_owned(),
                extras: vec!["shades".to_owned(), "halftone".to_owned()],
            }
        )]
    );

    drive(cx, handle, |window, cx| {
        window.click("sidebar-new-bot", cx);
    });
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("new-bot-preview").bounds().size,
            size(px(112.0), px(112.0))
        );
        for shape in Shape::PICKER {
            let id = SharedString::from(format!("new-bot-shape-{}", shape.as_str()));
            assert!(window.try_find(id).is_some());
        }
        for color in Color::ALL {
            let id = SharedString::from(format!("new-bot-color-{}", color.as_str()));
            assert!(window.try_find(id).is_some());
        }
        window.input("planner", cx);
        window.click("new-bot-shape-hex", cx);
        window.click("new-bot-color-green", cx);
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "new-bot-picker",
    );
    drive(cx, handle, |window, cx| {
        window.click("new-bot-create", cx);
    });
    assert_eq!(
        log.borrow().created_with_look.as_slice(),
        [(
            "planner".to_owned(),
            BotLook {
                shape: "hex".to_owned(),
                desktop_shape: "hexagon".to_owned(),
                color: "green".to_owned(),
                extras: Vec::new(),
            }
        )]
    );
}

fn assert_sidebar_v2_rail_popover_and_drag_indicator(cx: &mut HeadlessAppContext) {
    let mut bots = sample_sidebar_v2_bots();
    bots[0].pinned = true;
    bots[0].pin_order = Some(0);
    let mut p2 = bots[1].clone();
    p2.profile = "p2".to_owned();
    p2.name = "Second".to_owned();
    p2.pinned = true;
    p2.pin_order = Some(1);
    p2.section = None;
    bots.push(p2);

    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        bots,
        "main",
        sample_sidebar_v2_chats(),
        Some("sid-bot"),
        &log,
    );

    drive(cx, handle, |window, cx| {
        window.press("cmd-b", cx);
    });
    advance(cx, handle, 240);
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("sidebar").bounds().size.width,
            px(tokens::SIDEBAR_RAIL_WIDTH)
        );
        let row = window.find("roster-row-main").bounds();
        raw_mouse(
            window,
            cx,
            &[mouse_move(point(row.center().x, row.top() + px(2.0)), None)],
        );
    });
    advance(cx, handle, 150);
    drive(cx, handle, |window, cx| {
        window.hover("rail-chat-row-sid-run", cx)
    });
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        let pop = window.find("rail-chats-popover").bounds();
        assert_eq!(
            pop.left(),
            px(tokens::SIDEBAR_RAIL_WIDTH + tokens::RAIL_POPOVER_OFFSET_X)
        );
        assert_eq!(pop.size.width, px(tokens::RAIL_POPOVER_WIDTH));
        let row = window.find("roster-row-main").bounds();
        assert_near(
            pop.top() - row.center().y,
            -tokens::CHAT_SUBROW_HEIGHT,
            "rail preview follows the avatar",
        );
        assert!(window.try_find("rail-chat-row-sid-bot").is_none());
        assert!(window.try_find("rail-chat-unread-sid-run").is_none());
        assert!(window.try_find("rail-chat-row-sid-run").is_some());
        assert!(window.try_find("rail-new-chat").is_some());
    });
    save(cx, handle, &view, BotWindow::set_appearance, "rail-popover");

    hover_at(cx, handle, point(px(600.0), px(450.0)));
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("rail-chats-popover").is_none());
        window.hover("roster-row-dev", cx);
    });
    advance(cx, handle, 150);
    drive(cx, handle, |window, cx| {
        assert_eq!(log.borrow().previews, ["dev"]);
        assert_eq!(window.find("roster-row-main").selected(), Some(true));
        assert!(window.try_find("rail-chat-row-sid-run").is_none());
        window.click("roster-row-dev", cx);
    });
    advance(cx, handle, 200);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("rail-chats-popover").is_none());
        window.right_click("roster-row-dev", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("context-menu").is_some());
        window.press("escape", cx);
        window.press("cmd-b", cx);
    });
    advance(cx, handle, 240);

    advance(cx, handle, tokens::DURATION_DRAG_SLIDE.as_millis() as u64);
    let (from, to) = cx
        .update_window(handle, |_, window, _| {
            assert_eq!(window.find("roster-row-main").bounds().left(), px(22.5));
            (
                window.find("roster-row-p2").bounds().center(),
                window.find("roster-row-main").bounds().center(),
            )
        })
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: from,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseMoveEvent {
                position: point(from.x + px(4.0), from.y),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseMoveEvent {
                position: to,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    let main_x = |cx: &mut HeadlessAppContext| {
        cx.update_window(handle, |_, window, _| {
            window.find("roster-row-main").bounds().origin.x
        })
        .unwrap()
    };
    cx.update_window(handle, |_, window, _| {
        let gap = window.find("sidebar-pin-gap").bounds();
        assert_eq!(gap.size, size(px(95.0), px(92.0)), "the gap is a tile slot");
        assert_eq!(gap.origin.x, px(22.5), "the gap opens in the first slot");
    })
    .unwrap();
    assert_eq!(main_x(cx), px(22.5), "the tile starts from its old slot");
    advance(cx, handle, 100);
    let mid = main_x(cx);
    assert!(
        mid > px(30.0) && mid < px(115.0),
        "the tile slides apart, not jumps: {mid:?}"
    );
    advance(cx, handle, 200);
    assert_eq!(main_x(cx), px(121.5), "the tile settles in the second slot");
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "drag-indicator",
    );
    drive(cx, handle, |window, cx| {
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: to,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    });
    assert_eq!(
        log.borrow().pinned_bots.as_slice(),
        [("p2".to_owned(), Some(0)), ("main".to_owned(), Some(1))]
    );

    drive(cx, handle, |window, cx| {
        window.drag_to("roster-row-p2", "roster-section-group-Work", cx);
    });
    assert_eq!(log.borrow().unpinned_bots.as_slice(), ["p2".to_owned()]);
    assert_eq!(
        log.borrow().moved_sections.as_slice(),
        [(
            "p2".to_owned(),
            Some("work".to_owned()),
            Some("Work".to_owned())
        )]
    );
}

fn many_side_chats(n: usize) -> Vec<ChatSummary> {
    let mut chats = sample_sidebar_v2_chats()[..1].to_vec();
    for i in 0..n {
        let mut chat = sample_sidebar_v2_chats()[2].clone();
        chat.id = format!("sid-{i}");
        chat.title = format!("Side chat {i}");
        chat.unread = false;
        chats.push(chat);
    }
    chats
}

fn quiet_bots() -> Vec<BotSummary> {
    let mut bots = five_bots();
    for bot in &mut bots {
        bot.is_default = false;
        bot.activity = Activity::Idle;
        bot.attention = Attention::None;
    }
    bots
}

fn set_zoom(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    zoom: f32,
) {
    drive(cx, handle, |window, cx| {
        view.update(cx, |win, cx| {
            let prefs = UserPrefs {
                zoom,
                ..win.user_prefs()
            };
            win.set_user_prefs(prefs, window, cx);
        });
    });
    advance(cx, handle, 300);
}

fn slot_ink(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    profile: &str,
) -> (Bounds<Pixels>, [f32; 4]) {
    let (slot, scale) = cx
        .update_window(handle, |_, window, _| {
            let slot = window
                .within(SharedString::from(format!("roster-row-{profile}")))
                .find("roster-avatar")
                .bounds();
            (slot, window.scale_factor())
        })
        .unwrap();
    let device = bounds(
        point(slot.origin.x * scale, slot.origin.y * scale),
        size(slot.size.width * scale, slot.size.height * scale),
    );
    let ink = Shot::take(cx, handle).ink(device, false, device.origin + point(px(1.0), px(1.0)));
    (slot, ink.map(|v| v / scale))
}

type InkBase = Vec<((bool, &'static str), [f32; 3])>;

const ZOOM_PROFILES: [&str; 5] = ["kenny", "ada", "tyler", "jenny", "milo"];

fn toggle_rail(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, view: &Entity<BotWindow>) {
    drive(cx, handle, |window, cx| {
        view.update(cx, |win, cx| win.toggle_sidebar(window, cx));
    });
    advance(cx, handle, 400);
}

fn assert_ink_scales(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    (rail, zoom, scale): (bool, f32, f32),
    base: &mut InkBase,
) {
    for profile in ZOOM_PROFILES {
        let (slot, ink) = slot_ink(cx, handle, profile);
        let measured = [
            ink[2] - ink[0],
            (ink[0] + ink[2]) / 2.0 - f32::from(slot.center().x),
            (ink[1] + ink[3]) / 2.0 - f32::from(slot.center().y),
        ];
        let Some((_, at_one)) = base.iter().find(|(key, _)| *key == (rail, profile)) else {
            base.push(((rail, profile), measured));
            continue;
        };
        for (index, label) in ["ink width", "centre x", "centre y"].iter().enumerate() {
            assert!(
                (measured[index] - at_one[index] * zoom).abs() <= 1.5 / scale + 0.5,
                "{profile} at zoom {zoom}, scale {scale}, rail {rail}: {label} {} is not {zoom}x the 100% {}",
                measured[index],
                at_one[index]
            );
        }
    }
}

fn assert_rail_geometry(window: &mut Window, zoom: f32) {
    let viewport = window.find("sidebar-roster").bounds();
    assert!(
        viewport.top() >= px(38.0),
        "scrolling rail overlaps the Mac window controls: {viewport:?}"
    );
    for profile in ZOOM_PROFILES {
        let row = SharedString::from(format!("roster-row-{profile}"));
        let slot = window.within(row.clone()).find("roster-avatar").bounds();
        let fill = window.within(row).find("roster-row-fill").bounds();
        let height = if profile == "kenny" { 54.0 } else { 55.0 };
        assert_near(
            slot.center().x,
            43.5 * zoom,
            "rail avatars share a centre line",
        );
        assert_near(fill.size.width, 55.0 * zoom, "rail fill width");
        assert_near(fill.size.height, height * zoom, "rail fill height");
        assert_near(fill.origin.x, 16.0 * zoom, "rail fill x");
    }
}

fn assert_rows_clear_names(window: &mut Window, zoom: f32) {
    for profile in &ZOOM_PROFILES[1..] {
        let row = SharedString::from(format!("roster-row-{profile}"));
        let paint = window
            .within(row.clone())
            .find("roster-avatar-paint")
            .bounds();
        let slot = window.within(row.clone()).find("roster-avatar").bounds();
        let name = window.within(row).find("roster-name").bounds();
        assert_near(paint.size.width, 36.0 * zoom, "row avatar paint");
        assert_near(paint.center().x, slot.center().x.into(), "paint centred x");
        assert_near(paint.center().y, slot.center().y.into(), "paint centred y");
        assert!(
            paint.left() >= px(12.0 * zoom),
            "{profile} avatar inside the padding"
        );
        assert!(
            name.left() - paint.right() >= px(8.0 * zoom),
            "{profile} avatar clears the name at zoom {zoom}"
        );
    }
}

fn assert_avatars_scale_with_zoom(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        quiet_bots(),
        "ada",
        sample_sidebar_v2_chats(),
        Some("sid-bot"),
        &log,
    );
    resize_window(cx, handle, tokens::WINDOW_WIDTH, 1100.0);
    for scale in [SCALE_2X, 1.0] {
        cx.simulate_window_scale_factor_change(handle, scale);
        let mut base = InkBase::new();
        for zoom in [1.0, 1.5, 1.2, 1.0] {
            set_zoom(cx, handle, &view, zoom);
            assert_ink_scales(cx, handle, (false, zoom, scale), &mut base);
            drive(cx, handle, |window, _| {
                assert_rows_clear_names(window, zoom)
            });
            toggle_rail(cx, handle, &view);
            assert_ink_scales(cx, handle, (true, zoom, scale), &mut base);
            drive(cx, handle, |window, _| assert_rail_geometry(window, zoom));
            toggle_rail(cx, handle, &view);
        }
    }
    cx.simulate_window_scale_factor_change(handle, SCALE_2X);
}

fn assert_long_chat_list_scrolls_above_the_bottom_bar(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let mut chats = many_side_chats(30);
    chats[1].title = String::new();
    let mut blank = chats[1].clone();
    blank.id = "unused".into();
    blank.preview.clear();
    chats.push(blank);
    let (handle, view) =
        open_sidebar_v2_window(cx, five_bots(), "kenny", chats, Some("sid-15"), &log);
    set_zoom(cx, handle, &view, 1.0);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("chat-row-sid-bot").is_none());
        assert!(window.try_find("chat-row-sid-2").is_some());
        assert!(window.try_find("chat-row-sid-15").is_some());
        assert!(window.try_find("chat-row-sid-4").is_none());
        assert_eq!(window.find("chat-toggle-kenny").label(), Some("Show more"));
        window.click("chat-toggle-kenny", cx);
    });
    let sidebar_bg = hex_rgb(tokens::palette(Appearance::Light).bg_sidebar);
    let band_is_clear = |cx: &mut HeadlessAppContext| {
        let (footer, pill) = cx
            .update_window(handle, |_, window, _| {
                (
                    window.find("sidebar-footer").bounds(),
                    window.find("sidebar-server").bounds(),
                )
            })
            .unwrap();
        let shot = Shot::take(cx, handle);
        let mut x = pill.right() + px(2.0);
        while x < footer.right() - px(2.0) {
            let mut y = footer.top() + px(1.0);
            while y < footer.bottom() - px(1.0) {
                let p = shot.pixel(
                    (f32::from(x) * SCALE_2X) as usize,
                    (f32::from(y) * SCALE_2X) as usize,
                );
                assert_eq!(
                    p.map(|c| c as u8),
                    sidebar_bg,
                    "the bottom bar at ({x:?}, {y:?}) shows only the sidebar colour"
                );
                y += px(4.0);
            }
            x += px(4.0);
        }
    };
    drive(cx, handle, |window, _| {
        let footer = window.find("sidebar-footer").bounds();
        assert_eq!(
            footer,
            bounds(point(px(0.0), px(708.0)), size(px(239.0), px(52.0)))
        );
        assert_eq!(
            window.find("sidebar-server").bounds().origin,
            point(px(20.0), px(708.0))
        );
        assert!(window.find("sidebar-roster").bounds().bottom() <= footer.top());
        let selected = window.find("chat-row-sid-15").bounds();
        assert!(
            selected.top() < footer.bottom() && selected.bottom() > footer.top(),
            "the selected chat row sits behind the bottom bar before scrolling: {selected:?}"
        );
        assert_eq!(window.find("chat-row-sid-0").label(), Some("Looks good"));
        assert!(window.try_find("chat-row-unused").is_none());
    });
    band_is_clear(cx);
    drive(cx, handle, |window, cx| {
        window.scroll(
            "sidebar-roster",
            ScrollDelta::Pixels(point(px(0.0), px(-5000.0))),
            cx,
        );
    });
    advance(cx, handle, 100);
    drive(cx, handle, |window, _| {
        let footer = window.find("sidebar-footer").bounds();
        let last = row_fill(window, "milo");
        assert!(
            last.bottom() <= footer.top() - px(tokens::SIDEBAR_FOOTER_FADE),
            "the last row scrolls into view: {last:?}"
        );
        assert!(
            last.bottom() >= footer.top() - px(tokens::SIDEBAR_FOOTER_FADE + 12.0),
            "the list scrolled to its end: {last:?}"
        );
        let new_chat = window.find("sidebar-new-chat").bounds();
        assert!(new_chat.top() >= px(0.0) && new_chat.bottom() <= footer.top());
    });
    band_is_clear(cx);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("chat-row-sid-29").is_some());
        assert_eq!(window.find("chat-toggle-kenny").label(), Some("Show less"));
        window.click("chat-toggle-kenny", cx);
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("chat-row-sid-29").is_none());
        assert!(window.try_find("chat-row-sid-15").is_some());
    });
    let pill = cx
        .update_window(handle, |_, window, _| {
            window.find("sidebar-server").bounds()
        })
        .unwrap();
    hover_at(cx, handle, pill.center());
    advance(cx, handle, 200);
    assert_eq!(
        sample_pixel(cx, handle, point(pill.right() - px(4.0), pill.center().y))[..3],
        sidebar_bg,
        "the account pill does not highlight on hover"
    );
}

fn drag_over(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    drive(cx, handle, |window, cx| {
        press_and_drag(window, from, point(from.x + px(4.0), from.y), cx);
        raw_mouse(window, cx, &[mouse_move(to, Some(MouseButton::Left))]);
    });
}

fn release_at(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    drive(cx, handle, |window, cx| {
        raw_mouse(window, cx, &[mouse_up(MouseButton::Left, at)]);
    });
}

fn strongest_ink(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    slot: Bounds<Pixels>,
) -> (u32, u32) {
    let shot = cx.capture_screenshot(handle).unwrap();
    let bg = shot
        .get_pixel(
            (f32::from(slot.left()) * SCALE_2X) as u32 + 1,
            (f32::from(slot.top()) * SCALE_2X) as u32 + 1,
        )
        .0;
    let distance = |p: [u8; 4]| (0..3).map(|c| u32::from(p[c].abs_diff(bg[c]))).sum::<u32>();
    let mut best = (0, 0, 0);
    for y in (f32::from(slot.top()) * SCALE_2X) as u32..(f32::from(slot.bottom()) * SCALE_2X) as u32
    {
        for x in
            (f32::from(slot.left()) * SCALE_2X) as u32..(f32::from(slot.right()) * SCALE_2X) as u32
        {
            let d = distance(shot.get_pixel(x, y).0);
            if d > best.2 {
                best = (x, y, d);
            }
        }
    }
    (best.0, best.1)
}

fn ink_strength(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    slot: Bounds<Pixels>,
    at: (u32, u32),
) -> f32 {
    let shot = cx.capture_screenshot(handle).unwrap();
    let bg = shot
        .get_pixel(
            (f32::from(slot.left()) * SCALE_2X) as u32 + 1,
            (f32::from(slot.top()) * SCALE_2X) as u32 + 1,
        )
        .0;
    let p = shot.get_pixel(at.0, at.1).0;
    (0..3).map(|c| f32::from(p[c].abs_diff(bg[c]))).sum()
}

fn assert_drag_to_pin_ghost_and_drops(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(cx, quiet_bots(), "kenny", Vec::new(), None, &log);
    set_zoom(cx, handle, &view, 1.0);
    let (ada, ada_slot, tile, milo) = cx
        .update_window(handle, |_, window, _| {
            assert!(
                window.try_find("sidebar-hide-drop").is_none(),
                "no Hidden Bots row without a drag"
            );
            (
                row_fill(window, "ada").center(),
                window
                    .within("roster-row-ada")
                    .find("roster-avatar")
                    .bounds(),
                window.find("roster-row-kenny").bounds().center(),
                row_fill(window, "milo"),
            )
        })
        .unwrap();
    let ink_at = strongest_ink(cx, handle, ada_slot);
    let full = ink_strength(cx, handle, ada_slot, ink_at);
    let hover = point(px(120.0), px(560.0));
    drag_over(cx, handle, ada, hover);
    advance(cx, handle, 100);
    drive(cx, handle, |window, _| {
        let ghost = window.find("drag-ghost").bounds();
        assert_eq!(ghost.size, size(px(82.0), px(80.0)), "the ghost is a tile");
        assert_near(ghost.center().x, 120.0, "ghost centred on the pointer x");
        assert_near(ghost.center().y, 560.0, "ghost centred on the pointer y");
        let drop = window.find("sidebar-hide-drop").bounds();
        assert_eq!(drop.size, size(px(215.0), px(30.0)), "Hidden Bots drop row");
        assert_eq!(drop.origin.x, px(12.0));
        assert_near(
            drop.top() - milo.bottom(),
            10.0,
            "Hidden Bots sits 10 below the last row",
        );
        assert_eq!(
            row_fill(window, "ada").center(),
            ada,
            "the source row keeps its place"
        );
    });
    let dimmed = ink_strength(cx, handle, ada_slot, ink_at);
    assert!(
        (dimmed / full - tokens::DRAG_SOURCE_OPACITY).abs() < 0.08,
        "the source row is dimmed to {}: {dimmed} of {full}",
        tokens::DRAG_SOURCE_OPACITY
    );
    drive(cx, handle, |window, cx| window.press("escape", cx));
    drive(cx, handle, |window, _| {
        assert!(
            window.try_find("drag-ghost").is_none(),
            "escape cancels the drag"
        );
        assert!(window.try_find("sidebar-hide-drop").is_none());
    });
    release_at(cx, handle, hover);
    let restored = ink_strength(cx, handle, ada_slot, ink_at);
    assert!(
        (restored - full).abs() < 6.0,
        "full opacity after the drag: {restored} of {full}"
    );
    assert!(log.borrow().pinned_bots.is_empty() && log.borrow().hidden_bots.is_empty());

    drag_over(cx, handle, ada, tile);
    release_at(cx, handle, tile);
    assert_eq!(
        log.borrow().pinned_bots.as_slice(),
        [("ada".to_owned(), Some(0)), ("kenny".to_owned(), Some(1))],
        "dropping a row on the pinned tiles pins it"
    );

    drag_over(cx, handle, milo.center(), hover);
    let drop = cx
        .update_window(handle, |_, window, _| {
            window.find("sidebar-hide-drop").bounds().center()
        })
        .unwrap();
    drag_over(cx, handle, milo.center(), drop);
    release_at(cx, handle, drop);
    assert_eq!(
        log.borrow().hidden_bots.as_slice(),
        ["milo"],
        "dropping on Hidden Bots hides"
    );

    let mut bots = quiet_bots();
    bots[1].pinned = true;
    bots[1].pin_order = Some(1);
    bots[0].pin_order = Some(0);
    let reorder = Rc::new(RefCell::new(SidebarLog::default()));
    let (two, _) = open_sidebar_v2_window(cx, bots, "kenny", Vec::new(), None, &reorder);
    let (first, second) = cx
        .update_window(two, |_, window, _| {
            (
                window.find("roster-row-kenny").bounds().center(),
                window.find("roster-row-ada").bounds().center(),
            )
        })
        .unwrap();
    drag_over(cx, two, second, first);
    release_at(cx, two, first);
    assert_eq!(
        reorder.borrow().pinned_bots.as_slice(),
        [("ada".to_owned(), Some(0)), ("kenny".to_owned(), Some(1))],
        "dropping a tile on another reorders the tiles"
    );
}
fn assert_pin_drop_settles_and_rows_close(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(cx, quiet_bots(), "kenny", Vec::new(), None, &log);
    set_zoom(cx, handle, &view, 1.0);
    let (ada, tyler, kenny) = cx
        .update_window(handle, |_, window, _| {
            (
                row_fill(window, "ada"),
                row_fill(window, "tyler"),
                window.find("roster-row-kenny").bounds(),
            )
        })
        .unwrap();
    let drop = point(kenny.center().x - px(30.0), kenny.center().y + px(10.0));
    drag_over(cx, handle, ada.center(), drop);
    release_at(cx, handle, drop);
    assert_eq!(
        log.borrow().pinned_bots.as_slice(),
        [("ada".to_owned(), Some(0)), ("kenny".to_owned(), Some(1))]
    );
    let mut bots = quiet_bots();
    bots[1].pinned = true;
    bots[1].pin_order = Some(0);
    bots[0].pin_order = Some(1);
    drive(cx, handle, |_, cx| {
        view.update(cx, |win, cx| win.set_bots(&bots, cx));
    });
    let place = |cx: &mut HeadlessAppContext| {
        cx.update_window(handle, |_, window, _| {
            (
                window.find("roster-row-ada").bounds(),
                row_fill(window, "tyler").origin.y,
            )
        })
        .unwrap()
    };
    let (tile, tyler_y) = place(cx);
    assert_near(
        tile.center().x,
        f32::from(drop.x),
        "the new tile starts under the pointer x",
    );
    assert_near(
        tile.center().y,
        f32::from(drop.y),
        "the new tile starts under the pointer y",
    );
    assert_eq!(tyler_y, tyler.origin.y, "the next row starts where it was");
    advance(cx, handle, 100);
    let (tile, tyler_y) = place(cx);
    assert!(
        tile.origin.x < px(f32::from(drop.x) - 47.5) && tile.origin.x > px(22.5),
        "the tile glides to its slot: {tile:?}"
    );
    assert!(
        tyler_y < tyler.origin.y && tyler_y > ada.origin.y,
        "the rows close the gap with a slide: {tyler_y:?}"
    );
    advance(cx, handle, 200);
    let (tile, tyler_y) = place(cx);
    assert_eq!(
        tile.origin,
        point(px(22.5), kenny.origin.y),
        "the tile settles in its slot"
    );
    assert_eq!(
        tyler_y, ada.origin.y,
        "the next row takes the dropped row's place"
    );
    drive(cx, handle, |window, cx| {
        let resizer = window.find("sidebar-resizer").bounds().center();
        window.drag(resizer, point(px(280.0), resizer.y), cx);
    });
    let (tile, _) = place(cx);
    let width = cx
        .update_window(handle, |_, window, _| {
            window.find("sidebar").bounds().size.width
        })
        .unwrap();
    let inner = f32::from(width) - tokens::SIDEBAR_EDGE_WIDTH - 2.0 * tokens::ROSTER_PAD_X;
    let pair = 2.0 * tokens::PINNED_TILE_WIDTH + tokens::PINNED_GAP;
    assert_eq!(
        tile.origin.x,
        px(tokens::ROSTER_PAD_X + (inner - pair) / 2.0),
        "resizing the sidebar to {width:?} moves the tiles at once, without a slide; the 1 px sidebar edge leaves an odd roster width, so the pair centres on a half pixel as Grok's does"
    );
}

#[rustfmt::skip]
const SECTIONS: &[runner::Section] = &[
    ("render_shell", "chrome", render_shell),
    ("render_avatars", "avatar", render_avatars),
    ("render_window_and_assert", "chrome", render_window_and_assert),
    ("assert_sidebar_resize_rail_and_persistence", "sidebar", assert_sidebar_resize_rail_and_persistence),
    ("assert_pinned_tiles_and_star_badge", "sidebar", assert_pinned_tiles_and_star_badge),
    ("assert_header_and_details_responsive", "details", assert_header_and_details_responsive),
    ("assert_titlebar_buttons_and_pressed_state", "chrome", assert_titlebar_buttons_and_pressed_state),
    ("assert_header_and_menu_centring", "chrome", assert_header_and_menu_centring),
    ("assert_details_divider", "details", assert_details_divider),
    ("assert_result_navigation", "details", assert_result_navigation),
    ("assert_bubbles_tint_emoji_and_grouping", "chat", assert_bubbles_tint_emoji_and_grouping),
    ("assert_composer_shape_model_and_keys", "chat", assert_composer_shape_model_and_keys),
    ("assert_scroll_to_bottom_and_motion", "chat", assert_scroll_to_bottom_and_motion),
    ("assert_find_occurrences", "chat", assert_find_occurrences),
    ("assert_roster_ordering_and_streaming_tail", "sidebar", assert_roster_ordering_and_streaming_tail),
    ("assert_approval_card_answers", "cards", assert_approval_card_answers),
    ("assert_stop_button_and_working_indicator", "chat", assert_stop_button_and_working_indicator),
    ("assert_empty_chat", "chat", assert_empty_chat),
    ("render_markdown", "markdown", render_markdown),
    ("assert_selection_spans_blocks", "markdown", assert_selection_spans_blocks),
    ("assert_icons_centred", "chrome", assert_icons_centred),
    ("assert_chat_activity_isolation", "chat", assert_chat_activity_isolation),
    ("assert_busy_composer_and_queue", "chat", assert_busy_composer_and_queue),
    ("assert_wide_table_card_and_scroll", "markdown", assert_wide_table_card_and_scroll),
    ("assert_code_block_card", "markdown", assert_code_block_card),
    ("assert_callout_card", "markdown", assert_callout_card),
    ("assert_many_columns_scroll", "markdown", assert_many_columns_scroll),
    ("assert_top_fade_over_table", "markdown", assert_top_fade_over_table),
    ("assert_chat_pane_at_every_zoom_and_width", "chat", assert_chat_pane_at_every_zoom_and_width),
    ("assert_bubbles_and_banners_fit_at_all_widths", "chat", assert_bubbles_and_banners_fit_at_all_widths),
    ("assert_connect_view", "chrome", assert_connect_view),
    ("assert_dialog_details_and_pages", "chrome", assert_dialog_details_and_pages),
    ("assert_chrome_blocks_both_themes", "markdown", assert_chrome_blocks_both_themes),
    ("assert_chrome_activity_and_step_list", "chat", assert_chrome_activity_and_step_list),
    ("assert_chrome_hover_tray_reactions_context_and_attachments", "chat", assert_chrome_hover_tray_reactions_context_and_attachments),
    ("assert_chrome_dates_unread_system_and_grouped_corners", "chat", assert_chrome_dates_unread_system_and_grouped_corners),
    ("assert_chrome_streaming_stability", "chat", assert_chrome_streaming_stability),
    ("assert_details_sections_and_routine_dialog", "details", assert_details_sections_and_routine_dialog),
    ("assert_composer_states_picker_attachments_reply_drafts_slash", "chat", assert_composer_states_picker_attachments_reply_drafts_slash),
    ("assert_composer_send_with_cmd_enter", "chat", assert_composer_send_with_cmd_enter),
    ("assert_command_palette", "palette", assert_command_palette),
    ("assert_shortcuts_sheet_and_bindings", "chrome", assert_shortcuts_sheet_and_bindings),
    ("assert_settings_modal_tabs_and_theme", "settings", assert_settings_modal_tabs_and_theme),
    ("assert_settings_dock_icon", "settings", assert_settings_dock_icon),
    ("assert_banner_retry_and_edit_actions", "chat", assert_banner_retry_and_edit_actions),
    ("assert_cards_approval_and_clarify", "cards", assert_cards_approval_and_clarify),
    ("assert_cards_batch_and_form", "cards", assert_cards_batch_and_form),
    ("assert_cards_masked_secret_and_sudo", "cards", assert_cards_masked_secret_and_sudo),
    ("assert_cards_subagent_and_checklist", "cards", assert_cards_subagent_and_checklist),
    ("assert_sidebar_v2_chats_sections_and_hidden", "sidebar", assert_sidebar_v2_chats_sections_and_hidden),
    ("assert_row_hover_menus_and_jitter_clicks", "sidebar", assert_row_hover_menus_and_jitter_clicks),
    ("assert_avatar_attend_and_fill_shape", "avatar", assert_avatar_attend_and_fill_shape),
    ("assert_first_launch_rows_and_subrows", "sidebar", assert_first_launch_rows_and_subrows),
    ("assert_chat_reveal_animates", "sidebar", assert_chat_reveal_animates),
    ("assert_sidebar_v2_context_menus_and_dialogs", "sidebar", assert_sidebar_v2_context_menus_and_dialogs),
    ("assert_sidebar_v2_rail_popover_and_drag_indicator", "sidebar", assert_sidebar_v2_rail_popover_and_drag_indicator),
    ("assert_avatars_scale_with_zoom", "avatar", assert_avatars_scale_with_zoom),
    ("assert_long_chat_list_scrolls_above_the_bottom_bar", "sidebar", assert_long_chat_list_scrolls_above_the_bottom_bar),
    ("assert_drag_to_pin_ghost_and_drops", "sidebar", assert_drag_to_pin_ghost_and_drops),
    ("assert_pin_drop_settles_and_rows_close", "sidebar", assert_pin_drop_settles_and_rows_close),
];

#[rustfmt::skip]
const SOURCE_AREAS: &[(&str, &str)] = &[
    ("src/avatar.rs", "avatar"),
    ("src/avatar_editor.rs", "sidebar"),
    ("src/blocks.rs", "markdown"),
    ("src/blocks/", "markdown"),
    ("tests/markdown.md", "markdown"),
    ("src/cards.rs", "cards"),
    ("src/cards/", "cards"),
    ("src/composer.rs", "chat"),
    ("src/composer/", "chat"),
    ("src/window/routine_editor.rs", "details"),
    ("src/window/file_preview.rs", "details"),
    ("src/window/queue.rs", "chat"),
    ("src/model_menu.rs", "chat"),
    ("src/steps.rs", "chat"),
    ("src/transcript.rs", "chat"),
    ("src/connect.rs", "chrome"),
    ("src/header.rs", "chrome"),
    ("src/shortcuts.rs", "chrome"),
    ("src/context_menu.rs", "sidebar"),
    ("src/new_bot.rs", "sidebar"),
    ("src/sidebar.rs", "sidebar"),
    ("src/inspector.rs", "details"),
    ("src/inspector/", "details"),
    ("src/routine_dialog.rs", "details"),
    ("src/palette.rs", "palette"),
    ("src/settings.rs", "settings"),
];

fn main() {
    runner::run(SECTIONS, SOURCE_AREAS);
}

fn sample_chats() -> Vec<ChatSummary> {
    vec![
        ChatSummary {
            id: "chat-main".to_owned(),
            title: "Bot Chat".to_owned(),
            preview: "Main conversation".to_owned(),
            last_active_unix: Some(NOW_UNIX - 30),
            pinned: false,
            unread: false,
            activity: Activity::Idle,
            is_bot_chat: true,
            model: "fake-model".to_owned(),
            source: String::new(),
        },
        ChatSummary {
            id: "chat-release".to_owned(),
            title: "Release plan".to_owned(),
            preview: "Checklist ready".to_owned(),
            last_active_unix: Some(NOW_UNIX - 120),
            pinned: true,
            unread: false,
            activity: Activity::Idle,
            is_bot_chat: false,
            model: "fake-model".to_owned(),
            source: String::new(),
        },
    ]
}

fn assert_command_palette(cx: &mut HeadlessAppContext) {
    let selected = Rc::new(RefCell::new(Vec::<String>::new()));
    let selected_chat = Rc::new(RefCell::new(Vec::<String>::new()));
    let selected_ref = selected.clone();
    let chat_ref = selected_chat.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_chats(&sample_chats(), cx);
                view.set_selected_chat(Some("chat-main".to_owned()), window, cx);
                view.set_on_select(Rc::new(move |profile, _, _| {
                    selected_ref.borrow_mut().push(profile.to_owned());
                }));
                view.set_sidebar_actions(SidebarActions {
                    on_select_chat: Some(Rc::new(move |_, chat_id, _, _| {
                        chat_ref.borrow_mut().push(chat_id.to_owned());
                    })),
                    ..SidebarActions::default()
                });
                view
            })
        },
    );

    drive(cx, handle, |window, cx| window.press("cmd-k", cx));
    let start_w: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("palette-card").bounds().size.width.into()
        })
        .unwrap();
    assert!(
        (start_w - 560.0 * tokens::DIALOG_CLOSED_SCALE).abs() <= 1.0,
        "palette should start at 0.97 scale, got {start_w}"
    );
    advance(cx, handle, 220);
    drive(cx, handle, |window, _| {
        let card = window.find("palette-card").bounds();
        assert_eq!(card.origin, point(px(240.0), px(60.0)));
        assert_eq!(card.size, size(px(560.0), px(640.0)));
        let input = window.find("palette-input").bounds();
        assert_eq!(input.origin, point(px(290.0), px(76.0)));
        assert_eq!(input.size, size(px(500.0), px(20.0)));
        let list = window.find("palette-list").bounds();
        assert_eq!(list.origin, point(px(240.0), px(112.0)));
        assert_eq!(list.size.width, px(560.0));
        let label = window.find("palette-group-bots-label").bounds();
        assert_eq!(label.origin, point(px(248.0), px(112.0)));
        assert_eq!(label.size.height, px(28.0));
    });
    assert_ink_centred(
        cx,
        handle,
        "palette magnifier",
        Bounds::centered_at(point(px(268.0), px(86.0)), size(px(24.0), px(24.0))),
    );
    drive(cx, handle, |window, _| {
        assert!(window.try_find("palette-group-bots").is_some());
        assert!(window.try_find("palette-group-chats").is_some());
        assert!(window.try_find("palette-group-actions").is_some());
        let first_bot = window.find("palette-item-bot-kenny");
        let row = first_bot.bounds();
        assert_eq!(row.origin, point(px(248.0), px(142.0)));
        assert_eq!(row.size, size(px(544.0), px(48.0)));
        let next = window.find("palette-item-bot-ada").bounds();
        assert_eq!(next.top() - row.top(), px(50.0));
        let title = window.find("palette-item-bot-kenny-title").bounds();
        assert_eq!(title.left(), px(296.0));
        assert_eq!(title.center().y, row.center().y);
        assert_eq!(first_bot.selected(), Some(true));
        for action in PaletteAction::ALL {
            let id = format!("palette-item-action-{}", action.slug());
            assert!(
                window.try_find(SharedString::from(id.clone())).is_some(),
                "missing palette action {id}"
            );
        }
    });
    drive(cx, handle, |window, _| {
        for id in [
            "palette-item-bot-kenny-leading",
            "palette-item-action-new-bot-leading",
        ] {
            let leading = window.find(id).bounds();
            assert_eq!(leading.size, size(px(32.0), px(32.0)), "{id}");
            assert_eq!(leading.center().x, px(272.0), "{id}");
        }
        let bots = window.find("palette-group-bots").bounds();
        let chats_label = window.find("palette-group-chats-label").bounds();
        let chat = window.find("palette-item-chat-chat-main").bounds();
        assert_eq!(chat.top() - bots.bottom(), px(36.0));
        assert_eq!(chats_label.top() - bots.bottom(), px(6.0));
        let title = window.find("palette-item-chat-chat-main-title").bounds();
        let subtitle = window.find("palette-item-chat-chat-main-subtitle").bounds();
        assert_eq!(title.top() - chat.top(), px(7.0));
        assert_eq!(subtitle.top() - chat.top(), px(25.0));
    });
    assert_icon_centred(cx, handle, "palette-item-action-new-bot-leading");
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    for (id, radius) in [("palette-card", 24.0), ("palette-item-bot-kenny", 14.0)] {
        let bounds = cx
            .update_window(handle, |_, window, _| window.find(id).bounds())
            .unwrap();
        assert_corner_radius(cx, handle, bounds, radius, id);
    }
    drive(cx, handle, |window, _| {
        let row = window.find("palette-item-bot-kenny").bounds();
        let hint = window.find("palette-item-bot-kenny-hint").bounds();
        assert_eq!(hint.right(), px(784.0));
        assert_eq!(hint.size, size(px(44.0), px(20.0)));
        assert_eq!(hint.center().y, row.center().y);
        assert!(
            window
                .try_find("palette-item-action-new-chat-hint")
                .is_some()
        );
        assert!(
            window
                .try_find("palette-item-action-toggle-sidebar-hint")
                .is_none()
        );
    });
    let scrimmed = sample_pixel(cx, handle, point(px(1020.0), px(730.0)));
    save(cx, handle, &view, BotWindow::set_appearance, "palette");

    drive(cx, handle, |window, cx| window.input("rel", cx));
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("palette-item-chat-chat-release").selected(),
            Some(true)
        );
        window.press("enter", cx);
    });
    advance(cx, handle, 80);
    let mid_exit_w: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("palette-card").bounds().size.width.into()
        })
        .unwrap();
    assert!(
        mid_exit_w < 560.0,
        "palette should scale down during 160ms exit, got {mid_exit_w}"
    );
    advance(cx, handle, 120);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("palette").is_none());
    });
    assert_eq!(selected_chat.borrow().as_slice(), ["chat-release"]);

    drive(cx, handle, |window, cx| window.press("cmd-k", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        window.press("down", cx);
        window.press("down", cx);
        window.press("up", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("palette-item-bot-ada").selected(), Some(true));
        window.press("enter", cx);
    });
    advance(cx, handle, 200);
    assert_eq!(selected.borrow().as_slice(), ["ada"]);

    drive(cx, handle, |_, cx| {
        let mut chats = sample_chats();
        chats[1].id = "ada-release".into();
        view.update(cx, |win, cx| win.set_chats(&chats, cx));
    });
    drive(cx, handle, |window, cx| window.press("cmd-k", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| window.press("cmd-7", cx));
    advance(cx, handle, 200);
    assert_eq!(
        selected_chat.borrow().as_slice(),
        ["chat-release", "ada-release"]
    );
    assert_eq!(selected.borrow().as_slice(), ["ada"]);

    drive(cx, handle, |window, cx| window.press("cmd-k", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| window.press("escape", cx));
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("palette").is_none());
    });

    drive(cx, handle, |window, cx| window.press("cmd-k", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        window.dispatch_event(
            MouseDownEvent {
                position: point(px(12.0), px(12.0)),
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Modifiers::none(),
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
    });
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("palette").is_none());
    });
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    let base = sample_pixel(cx, handle, point(px(1020.0), px(730.0)));
    for c in 0..3 {
        let dimmed = f32::from(base[c]) * 0.35;
        assert!(
            (f32::from(scrimmed[c]) - dimmed).abs() <= 1.5,
            "palette scrim should leave 35% of {base:?}, got {scrimmed:?}"
        );
    }
}

fn assert_shortcuts_sheet_and_bindings(cx: &mut HeadlessAppContext) {
    let new_chat_hits = Rc::new(RefCell::new(0usize));
    let new_chat_ref = new_chat_hits.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_on_create(Rc::new(|_, _, _, _| {}));
                view.set_sidebar_actions(SidebarActions {
                    on_create_chat: Some(Rc::new(move |_, _, _| {
                        *new_chat_ref.borrow_mut() += 1;
                    })),
                    ..SidebarActions::default()
                });
                view
            })
        },
    );

    drive(cx, handle, |window, cx| window.press("cmd-/", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, _| {
        let card = window.find("shortcuts-card").bounds();
        assert_eq!(card.size.width, px(tokens::SHORTCUTS_WIDTH));
        let left = window.find("shortcuts-group-essentials").bounds();
        let right = window.find("shortcuts-group-navigation").bounds();
        assert!(right.left() > left.right());
        for row in SHORTCUTS {
            let id = format!("shortcuts-row-{}", row.id.slug());
            assert!(
                window.try_find(SharedString::from(id.clone())).is_some(),
                "missing shortcut sheet row {id}"
            );
        }
    });
    save(cx, handle, &view, BotWindow::set_appearance, "shortcuts");
    drive(cx, handle, |window, cx| window.press("escape", cx));
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("shortcuts-sheet").is_none());
    });

    drive(cx, handle, |window, cx| window.press("cmd-2", cx));
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("roster-row-ada").selected(), Some(true));
    });
    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.press("cmd-]", cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("roster-row-tyler").selected(), Some(true));
    });
    drive(cx, handle, |window, cx| window.press("cmd-[", cx));
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("roster-row-ada").selected(), Some(true));
    });

    drive(cx, handle, |window, cx| window.press("cmd-t", cx));
    assert_eq!(*new_chat_hits.borrow(), 1);

    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.press("cmd-shift-f", cx);
    });
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("palette-input").focused(), Some(true));
        window.press("escape", cx);
    });
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("palette").is_none());
    });

    drive(cx, handle, |window, cx| window.press("cmd-b", cx));
    advance(cx, handle, 240);
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("sidebar").bounds().size.width,
            px(tokens::SIDEBAR_RAIL_WIDTH)
        );
    });
    drive(cx, handle, |window, cx| window.press("cmd-b", cx));
    advance(cx, handle, 240);

    drive(cx, handle, |window, cx| window.press("cmd-shift-i", cx));
    advance(cx, handle, 320);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector").is_some());
        window.click("inspector-name", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("inspector-name-input").focused(), Some(true));
        window.press("cmd-i", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("composer-input").focused(), Some(true));
        assert!(window.try_find("inspector").is_some());
        window.press("cmd-shift-i", cx);
    });
    advance(cx, handle, 320);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("inspector").is_none());
    });

    let pill_height = |cx: &mut HeadlessAppContext| -> f32 {
        cx.update_window(handle, |_, window, _| {
            window
                .find("chat-header-identity")
                .bounds()
                .size
                .height
                .into()
        })
        .unwrap()
    };
    drive(cx, handle, |window, cx| window.press("cmd-=", cx));
    assert!((pill_height(cx) - 44.0).abs() < 0.5);
    drive(cx, handle, |window, cx| window.press("cmd-+", cx));
    assert!((pill_height(cx) - 48.0).abs() < 0.5);
    cx.update(|cx| assert!((view.read(cx).user_prefs().zoom - 1.2).abs() < 1e-4));
    drive(cx, handle, |window, cx| window.press("cmd-0", cx));
    assert!((pill_height(cx) - 40.0).abs() < 0.5);
    drive(cx, handle, |window, cx| window.press("cmd--", cx));
    assert!((pill_height(cx) - 36.0).abs() < 0.5);
    drive(cx, handle, |window, cx| window.press("cmd-0", cx));

    drive(cx, handle, |window, cx| window.press("cmd-n", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("new-bot").is_some());
    });
    drive(cx, handle, |window, cx| window.press("escape", cx));
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("new-bot").is_none());
    });

    cx.update_window(handle, |_, window, cx| window.press("cmd-w", cx))
        .unwrap();
    cx.run_until_parked();
    assert!(!cx.update(|cx| cx.windows().contains(&handle)));
}

fn assert_settings_modal_tabs_and_theme(cx: &mut HeadlessAppContext) {
    let reconnected = Rc::new(RefCell::new(0usize));
    let signed_out = Rc::new(RefCell::new(0usize));
    let recon_ref = reconnected.clone();
    let sign_ref = signed_out.clone();
    let rows = vec![
        serde_json::from_value::<Row>(serde_json::json!({
            "id": 1,
            "body": {"User": {"submission_id": "s1", "text": "Accent check"}}
        }))
        .unwrap(),
    ];
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_server_version(Some("1.0.0"), cx);
                view.set_on_reconnect(Rc::new(move |_, _| {
                    *recon_ref.borrow_mut() += 1;
                }));
                view.set_on_sign_out(Rc::new(move |_, _| {
                    *sign_ref.borrow_mut() += 1;
                }));
                view
            })
        },
    );

    drive(cx, handle, |window, cx| window.press("cmd-,", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, _| {
        let card = window.find("settings-card").bounds();
        assert_eq!(card.origin, point(px(70.0), px(46.0)));
        assert_eq!(card.size, size(px(900.0), px(668.0)));
        let general = window.find("settings-tab-general").bounds();
        assert_eq!(general.origin, point(px(82.0), px(60.0)));
        assert_eq!(general.size, size(px(192.0), px(36.0)));
        let next = window.find("settings-tab-notifications").bounds();
        assert_eq!(next.top() - general.top(), px(38.0));
        let close = window.find("settings-close").bounds();
        assert_eq!(close.origin, point(px(928.0), px(58.0)));
        assert_eq!(close.size, size(px(32.0), px(32.0)));
        let heading = window.find("settings-heading").bounds();
        assert_eq!(heading.origin, point(px(319.0), px(80.0)));
        assert_eq!(heading.size.height, px(26.0));
        let theme = window.find("settings-theme").bounds();
        let accent = window.find("settings-accent").bounds();
        assert_eq!(theme.size.height, px(32.0));
        assert_eq!(theme.right(), px(922.0));
        assert_eq!(accent.top() - theme.top(), px(60.0));
        assert!(window.try_find("settings-panel-general").is_some());
    });
    drive(cx, handle, |window, _| {
        let send = window.find("settings-send").bounds();
        assert_eq!(send.size, size(px(40.0), px(24.0)));
        assert_eq!(send.right(), px(922.0));
        let busy = window.find("settings-busy").bounds();
        assert_eq!(busy.size.height, px(32.0));
        assert_eq!(busy.right(), px(922.0));
        let cmd = window.find("settings-send-key-cmd").bounds();
        let enter = window.find("settings-send-key-enter").bounds();
        assert_eq!(cmd.size, size(px(20.0), px(20.0)));
        assert_eq!(enter.left() - cmd.right(), px(4.0));
        assert_eq!(cmd.center().y, send.center().y);
    });
    assert_icon_centred(cx, handle, "settings-close");
    assert_settings_radii(cx, handle, &view);
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "settings-general",
    );

    drive(cx, handle, |window, cx| window.click("settings-theme", cx));
    drive(cx, handle, |window, cx| {
        let theme = window.find("settings-theme").bounds();
        let first = window.find("settings-theme-system").bounds();
        let next = window.find("settings-theme-light").bounds();
        assert_eq!(first.size.height, px(32.0));
        assert_eq!(next.top() - first.top(), px(34.0));
        let menu = window.find("context-menu").bounds();
        assert_eq!(menu.right(), theme.right());
        assert_eq!(menu.top() - theme.bottom(), px(4.0));
        window.click("settings-theme-dark", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("context-menu").is_none());
        window.click("settings-accent", cx);
    });
    drive(cx, handle, |window, cx| {
        window.click("settings-accent-fixed", cx)
    });
    drive(cx, handle, |window, cx| window.click("settings-send", cx));
    cx.update(|cx| {
        let prefs = view.read(cx).user_prefs();
        assert_eq!(prefs.theme, ThemeMode::Dark);
        assert_eq!(prefs.accent, AccentMode::Fixed);
        assert_eq!(prefs.send_key, SendKey::CmdEnter);
    });
    let dark_sample = cx
        .update_window(handle, |_, window, _| {
            let content = window.find("settings-content").bounds();
            point(content.origin.x + px(8.0), content.bottom() - px(8.0))
        })
        .unwrap();
    assert_rgb_close(
        sample_pixel(cx, handle, dark_sample),
        hex_rgb(tokens::DARK.bg_pane),
        "settings dark surface",
    );
    drive(cx, handle, |window, cx| window.click("settings-theme", cx));
    drive(cx, handle, |window, cx| window.press("escape", cx));
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("context-menu").is_none());
        assert!(window.try_find("settings-card").is_some());
        window.click("settings-theme", cx);
    });
    drive(cx, handle, |window, cx| {
        window.click("settings-theme-light", cx)
    });
    assert_rgb_close(
        sample_pixel(cx, handle, dark_sample),
        hex_rgb(tokens::LIGHT.bg_pane),
        "settings light surface",
    );

    drive(cx, handle, |window, cx| {
        window.click("settings-tab-notifications", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("settings-panel-notifications").is_some());
        let toggle = window.find("settings-notif-toggle").bounds();
        assert_eq!(toggle.size, size(px(40.0), px(24.0)));
        assert_eq!(toggle.right(), px(922.0));
        assert!(!view.read(cx).user_prefs().notifications);
        window.click("settings-notif-toggle", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(view.read(cx).user_prefs().notifications);
        window.click("settings-notif-sound-toggle", cx);
    });
    cx.update(|cx| {
        assert!(!view.read(cx).user_prefs().notification_sound);
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "settings-notifications",
    );

    drive(cx, handle, |window, cx| {
        window.click("settings-tab-connection", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("settings-panel-connection").is_some());
        assert_eq!(
            window.find("settings-server").label(),
            Some("hermes.example.com")
        );
        assert_eq!(window.find("settings-status").label(), Some("Connected"));
        window.click("settings-reconnect", cx);
        window.click("settings-sign-out", cx);
    });
    assert_eq!(*reconnected.borrow(), 1);
    assert_eq!(*signed_out.borrow(), 1);
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "settings-connection",
    );

    drive(cx, handle, |window, cx| {
        window.click("settings-tab-about", cx);
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("settings-panel-about").is_some());
        assert_eq!(
            window.find("settings-app-version").label(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(
            window.find("settings-server-version").label(),
            Some("1.0.0")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "settings-about",
    );

    resize_window(cx, handle, 512.0, 520.0);
    drive(cx, handle, |window, _| {
        let nav = window.find("settings-nav").bounds();
        assert_eq!(nav.size.width, px(tokens::SETTINGS_NAV_COMPACT_WIDTH));
        let card = window.find("settings-card").bounds();
        assert!(card.right() <= px(512.0));
    });
}

fn assert_banner_retry_and_edit_actions(cx: &mut HeadlessAppContext) {
    let retries = Rc::new(RefCell::new(0usize));
    let retries_ref = retries.clone();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Offline,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_on_reconnect(Rc::new(move |_, _| {
                    *retries_ref.borrow_mut() += 1;
                }));
                view
            })
        },
    );

    for width in [1040.0, 760.0, 512.0] {
        resize_window(cx, handle, width, tokens::WINDOW_HEIGHT);
        advance(cx, handle, 240);
        for link in [Link::Connecting, Link::Offline] {
            drive(cx, handle, |window, cx| {
                view.update(cx, |this, cx| this.set_link(link, window, cx));
            });
            drive(cx, handle, |window, _| {
                let banner = window.find("link-banner").bounds();
                let label = window.find("link-banner-label").bounds();
                let retry = window.find("link-banner-retry").bounds();
                assert_eq!(banner.size.height, px(tokens::BANNER_HEIGHT));
                assert!(label.right() <= retry.left());
                assert!(retry.right() < banner.right());
            });
        }
        drive(cx, handle, |window, cx| {
            view.update(cx, |this, cx| this.set_link(Link::Refused, window, cx));
        });
        drive(cx, handle, |window, _| {
            assert!(window.try_find("link-banner-retry").is_none());
        });
    }

    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| this.set_link(Link::Offline, window, cx));
    });
    drive(cx, handle, |window, cx| {
        window.click("link-banner-retry", cx);
    });
    assert_eq!(*retries.borrow(), 1);

    drive(cx, handle, |window, cx| {
        use gpui_kit::base::input::{Copy, Paste, SelectAll};
        window.click("composer-input", cx);
        window.input("hello", cx);
        window.dispatch_action(Box::new(SelectAll), cx);
        window.dispatch_action(Box::new(Copy), cx);
        window.dispatch_action(Box::new(Paste), cx);
        window.dispatch_action(Box::new(Paste), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer-input").value(), Some("hellohello"));
    });
    drive(cx, handle, |window, cx| {
        window.press("cmd-k", cx);
    });
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        use gpui_kit::base::input::Paste;
        window.dispatch_action(Box::new(Paste), cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("palette-input").value(), Some("hello"));
    });
}

fn open_cards_window(
    cx: &mut HeadlessAppContext,
    rows: Vec<Row>,
    on_answer: hermes_ui::AnswerHandler,
    on_batch: hermes_ui::AnswerBatchHandler,
) -> (AnyWindowHandle, Entity<BotWindow>) {
    open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                );
                view.set_on_answer(on_answer, cx);
                view.set_on_answer_batch(on_batch, cx);
                view
            })
        },
    )
}

fn assert_cards_approval_and_clarify(cx: &mut HeadlessAppContext) {
    let answers: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let capture = answers.clone();
    let open_rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 10,
            "body": {
                "Ask": {
                    "prompt_id": "p-apr",
                    "generation": 1,
                    "question": {
                        "Approval": {
                            "command": "rm -rf /tmp/demo",
                            "description": "Remove temporary build folder",
                            "choices": ["once", "deny", "session", "always"]
                        }
                    },
                    "settled": false
                }
            }
        }
    ]))
    .unwrap();
    let (handle, view) = open_cards_window(
        cx,
        open_rows,
        Rc::new(move |id, choice, _, _| {
            capture
                .borrow_mut()
                .push((id.to_owned(), choice.to_owned()));
            true
        }),
        Rc::new(|_, _, _, _| true),
    );

    drive(cx, handle, |window, _| {
        let card = window.find("transcript-ask").bounds();
        assert_eq!(card.size.width, px(tokens::CARD_MAX_WIDTH));
        let b_once = window.find(("transcript-ask-choice", 0usize)).bounds();
        let b_deny = window.find(("transcript-ask-choice", 1usize)).bounds();
        let b_session = window.find(("transcript-ask-choice", 2usize)).bounds();
        let b_always = window.find(("transcript-ask-choice", 3usize)).bounds();
        for bounds in [b_once, b_session, b_always, b_deny] {
            assert_eq!(bounds.size.height, px(tokens::CARD_BUTTON_HEIGHT));
        }
        assert!(b_once.origin.x < b_session.origin.x);
        assert!(b_session.origin.x < b_always.origin.x);
        assert!(b_always.origin.x < b_deny.origin.x);
    });

    drive(cx, handle, |window, cx| {
        window.click(("transcript-ask-choice", 0usize), cx);
        window.press("tab", cx);
        window.press("enter", cx);
        window.press("escape", cx);
    });
    assert_eq!(
        answers.borrow().as_slice(),
        [("p-apr".to_owned(), "once".to_owned())]
    );

    let settled_rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 10,
            "body": {
                "Ask": {
                    "prompt_id": "p-apr",
                    "generation": 1,
                    "question": {
                        "Approval": {
                            "command": "rm -rf /tmp/demo",
                            "description": "Remove temporary build folder",
                            "choices": ["once", "deny", "session", "always"]
                        }
                    },
                    "settled": true,
                    "answer": "session"
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&settled_rows, cx));
    });
    drive(cx, handle, |window, _| {
        let settled = window.find("transcript-ask-settled");
        assert_eq!(settled.label(), Some("Allowed for this session"));
        assert!(window.find("transcript-ask").bounds().size.height <= px(40.0));
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-approval-settled",
    );

    answers.borrow_mut().clear();
    let clarify_rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 11,
            "body": {
                "Ask": {
                    "prompt_id": "p-clr",
                    "generation": 1,
                    "question": {
                        "Clarify": {
                            "question": "Which target should we build?",
                            "choices": ["macOS", "Linux"],
                            "multi_select": false
                        }
                    },
                    "settled": false
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&clarify_rows, cx));
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-clarify-open",
    );
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("card-clarify-input").bounds().size.height,
            px(tokens::CARD_INPUT_HEIGHT)
        );
        window.click("card-clarify-input", cx);
        window.input("FreeBSD", cx);
        window.press("enter", cx);
        window.press("enter", cx);
        window.press("escape", cx);
    });
    assert_eq!(
        answers.borrow().as_slice(),
        [("p-clr".to_owned(), "FreeBSD".to_owned())]
    );

    let clarify_settled: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 11,
            "body": {
                "Ask": {
                    "prompt_id": "p-clr",
                    "generation": 1,
                    "question": {
                        "Clarify": {
                            "question": "Which target should we build?",
                            "choices": ["macOS", "Linux"],
                            "multi_select": false
                        }
                    },
                    "settled": true,
                    "answer": "macOS"
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&clarify_settled, cx));
    });
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("transcript-ask-settled").label(),
            Some("Answered · macOS")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-clarify-settled",
    );
}

fn assert_cards_batch_and_form(cx: &mut HeadlessAppContext) {
    type BatchLog = Rc<RefCell<Vec<(String, std::collections::BTreeMap<String, Option<String>>)>>>;
    let submitted: BatchLog = Rc::new(RefCell::new(Vec::new()));
    let capture = submitted.clone();
    let mut batch_rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 20,
            "body": {
                "Ask": {
                    "prompt_id": "srq-batch-1",
                    "generation": 1,
                    "question": {
                        "ClarifyBatch": {
                            "questions": [
                                {"qid": "q0", "question": "Pick a color?", "choices": ["Blue (Recommended)", "Red"], "multi_select": false},
                                {"qid": "q1", "question": "Pick a size?", "choices": ["Small (Recommended)", "Large"], "multi_select": false}
                            ],
                            "answers": {}
                        }
                    },
                    "settled": false
                }
            }
        }
    ]))
    .unwrap();
    let refuse = std::cell::Cell::new(true);
    let (handle, view) = open_cards_window(
        cx,
        batch_rows.clone(),
        Rc::new(|_, _, _, _| true),
        Rc::new(move |id, ans, _, _| {
            let hermes_ui::BatchAnswer::Submit(ans) = ans else {
                return true;
            };
            if refuse.replace(false) {
                return false;
            }
            capture.borrow_mut().push((id.to_owned(), ans));
            true
        }),
    );

    drive(cx, handle, |window, _| {
        assert!(
            window.find("transcript-ask").bounds().size.width <= px(tokens::CARD_MAX_WIDTH + 0.5)
        );
        assert_eq!(
            window.find("card-batch-progress").label(),
            Some("Question 1 of 2")
        );
        assert!(window.try_find("card-batch-next").is_some());
        assert!(window.try_find("card-batch-submit").is_none());
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-batch-open",
    );

    resize_window(cx, handle, 620.0, 560.0);
    set_zoom(cx, handle, &view, 1.5);
    drive(cx, handle, |_, cx| {
        view.read(cx).transcript().clone().update(cx, |chat, cx| {
            chat.set_activity(
                &Activity::Working {
                    tool: "clarify".into(),
                },
                cx,
            );
        });
    });
    advance(cx, handle, 300);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("transcript-working").is_none());
        let progress = window.find("card-batch-progress").bounds();
        assert!(progress.top() >= px(75.0), "{progress:?}");
        assert!(window.find("card-batch-next").bounds().bottom() < px(470.0));
    });
    set_zoom(cx, handle, &view, 1.0);
    resize_window(cx, handle, tokens::WINDOW_WIDTH, tokens::WINDOW_HEIGHT);

    drive(cx, handle, |window, cx| {
        window.click(("card-batch-choice", 0usize), cx);
        window.click("card-batch-next", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("card-batch-progress").label(),
            Some("Question 2 of 2")
        );
        assert!(window.try_find("card-batch-submit").is_some());
        window.click("card-batch-back", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("card-batch-progress").label(),
            Some("Question 1 of 2")
        );
        assert_eq!(
            window.find(("card-batch-choice", 0usize)).selected(),
            Some(true)
        );
        window.click(("card-batch-choice", 1usize), cx);
    });
    let mut replay = batch_rows.clone();
    let mut replay_lock = |cx: &mut HeadlessAppContext, value: Option<&str>| {
        let hermes_core::RowBody::Ask {
            question: hermes_core::Question::ClarifyBatch { answers, .. },
            ..
        } = &mut replay[0].body
        else {
            unreachable!()
        };
        answers.insert("q0".into(), value.map(str::to_owned));
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| this.set_rows(&replay, cx));
        });
    };
    replay_lock(cx, Some("Blue (Recommended)"));
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find(("card-batch-choice", 1usize)).selected(),
            Some(true)
        );
    });
    replay_lock(cx, None);
    drive(cx, handle, |window, cx| {
        assert_ne!(
            window.find(("card-batch-choice", 1usize)).selected(),
            Some(true)
        );
        window.click(("card-batch-choice", 0usize), cx);
        window.click("card-batch-next", cx);
    });
    drive(cx, handle, |window, cx| {
        window.click(("card-batch-choice", 1usize), cx);
        window.click("card-batch-submit", cx);
    });
    assert!(submitted.borrow().is_empty());
    drive(cx, handle, |window, cx| {
        window.click("card-batch-submit", cx)
    });
    assert_eq!(submitted.borrow().len(), 1);
    assert_eq!(submitted.borrow()[0].0, "srq-batch-1");
    assert_eq!(
        submitted.borrow()[0].1.get("q0").and_then(|v| v.as_deref()),
        Some("Blue (Recommended)")
    );
    assert_eq!(
        submitted.borrow()[0].1.get("q1").and_then(|v| v.as_deref()),
        Some("Large")
    );

    drive(cx, handle, |window, cx| {
        window.click("card-batch-skip", cx);
    });
    assert_eq!(submitted.borrow().len(), 1);

    let mut reset_prompt = |cx: &mut HeadlessAppContext, id: &str| {
        submitted.borrow_mut().clear();
        let hermes_core::RowBody::Ask { prompt_id, .. } = &mut batch_rows[0].body else {
            unreachable!()
        };
        *prompt_id = id.to_owned();
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| this.set_rows(&batch_rows, cx));
        });
    };
    for (id, first, last, color, size) in [
        ("skip-first", "escape", "enter", None, Some("Large")),
        ("skip-last", "enter", "escape", Some("Blue"), None),
        ("skip-both", "escape", "escape", None, None),
    ] {
        reset_prompt(cx, id);
        drive(cx, handle, |window, cx| {
            assert_eq!(
                window.find("card-batch-progress").label(),
                Some("Question 1 of 2")
            );
            window.click("card-batch-input", cx);
            window.input("Blue", cx);
            window.press(first, cx);
        });
        assert!(submitted.borrow().is_empty(), "{id}");
        drive(cx, handle, |window, cx| {
            assert_eq!(
                window.find("card-batch-progress").label(),
                Some("Question 2 of 2")
            );
            window.click("card-batch-input", cx);
            window.input("Large", cx);
            window.press(last, cx);
            window.press("enter", cx);
            window.press("escape", cx);
            window.click("card-batch-skip-all", cx);
        });
        let answers = std::collections::BTreeMap::from([
            ("q0".to_owned(), color.map(str::to_owned)),
            ("q1".to_owned(), size.map(str::to_owned)),
        ]);
        assert_eq!(submitted.borrow().as_slice(), [(id.to_owned(), answers)]);
    }

    reset_prompt(cx, "skip-all");
    drive(cx, handle, |window, cx| {
        window.click(("card-batch-choice", 0usize), cx);
        window.click("card-batch-skip-all", cx);
        window.press("escape", cx);
    });
    assert_eq!(
        submitted.borrow().as_slice(),
        [("skip-all".to_owned(), std::collections::BTreeMap::new())]
    );

    let batch_settled: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 20,
            "body": {
                "Ask": {
                    "prompt_id": "srq-batch-1",
                    "generation": 1,
                    "question": {
                        "ClarifyBatch": {
                            "questions": [
                                {"qid": "q0", "question": "Pick a color?", "choices": ["Blue (Recommended)", "Red"], "multi_select": false},
                                {"qid": "q1", "question": "Pick a size?", "choices": ["Small (Recommended)", "Large"], "multi_select": false}
                            ],
                            "outcome": "submitted",
                            "answers": {"q0": "Blue", "q1": "Large"}
                        }
                    },
                    "settled": true
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&batch_settled, cx));
    });
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("transcript-ask-settled").label(),
            Some("Submitted")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-batch-settled",
    );

    submitted.borrow_mut().clear();
    let form_rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 21,
            "body": {
                "Ask": {
                    "prompt_id": "srq-form-1",
                    "generation": 1,
                    "question": {
                        "ClarifyBatch": {
                            "questions": [
                                {"qid": "f0", "question": "Project name", "choices": [], "multi_select": false},
                                {"qid": "f1", "question": "Owner handle", "choices": [], "multi_select": false}
                            ],
                            "answers": {}
                        }
                    },
                    "settled": false
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&form_rows, cx));
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-form-open",
    );
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("card-form").is_some());
        assert!(window.try_find("card-batch").is_none());
        assert_eq!(
            window
                .find(("card-form-input", 0usize))
                .bounds()
                .size
                .height,
            px(tokens::CARD_INPUT_HEIGHT)
        );
        window.click(("card-form-input", 0usize), cx);
        window.input("apollo", cx);
        window.press("enter", cx);
        window.input("hari", cx);
        window.press("enter", cx);
        window.press("enter", cx);
        window.press("escape", cx);
    });
    assert_eq!(submitted.borrow().len(), 1);
    assert_eq!(
        submitted.borrow()[0].1.get("f0").and_then(|v| v.as_deref()),
        Some("apollo")
    );
    assert_eq!(
        submitted.borrow()[0].1.get("f1").and_then(|v| v.as_deref()),
        Some("hari")
    );

    let form_settled: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 21,
            "body": {
                "Ask": {
                    "prompt_id": "srq-form-1",
                    "generation": 1,
                    "question": {
                        "ClarifyBatch": {
                            "questions": [
                                {"qid": "f0", "question": "Project name", "choices": [], "multi_select": false},
                                {"qid": "f1", "question": "Owner handle", "choices": [], "multi_select": false}
                            ],
                            "outcome": "submitted",
                            "answers": {"f0": "apollo", "f1": "hari"}
                        }
                    },
                    "settled": true
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&form_settled, cx));
    });
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("transcript-ask-settled").label(),
            Some("Submitted form")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-form-settled",
    );
}

fn assert_cards_masked_secret_and_sudo(cx: &mut HeadlessAppContext) {
    let answers: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let capture = answers.clone();
    let secret_rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 30,
            "body": {
                "Ask": {
                    "prompt_id": "srq-sec-1",
                    "generation": 1,
                    "question": {
                        "Masked": {
                            "kind": "Secret",
                            "label": "API_TOKEN",
                            "detail": "Enter token for API access"
                        }
                    },
                    "settled": false
                }
            }
        }
    ]))
    .unwrap();
    let (handle, view) = open_cards_window(
        cx,
        secret_rows,
        Rc::new(move |id, value, _, _| {
            capture.borrow_mut().push((id.to_owned(), value.to_owned()));
            true
        }),
        Rc::new(|_, _, _, _| true),
    );

    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-masked-open",
    );

    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("card-masked-input").role(),
            Some(Role::PasswordInput)
        );
        assert_eq!(
            window.find("card-masked-reveal").label(),
            Some("Show value")
        );
        window.click("card-masked-input", cx);
        window.input("top-secret-42", cx);
        assert_eq!(window.find("card-masked-input").value(), None);
        window.click("card-masked-reveal", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("card-masked-reveal").label(),
            Some("Hide value")
        );
        assert_eq!(window.find("card-masked-input").value(), None);
        window.click("card-masked-submit", cx);
        window.press("escape", cx);
    });
    assert_eq!(
        answers.borrow().as_slice(),
        [("srq-sec-1".to_owned(), "top-secret-42".to_owned())]
    );

    let secret_settled: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 30,
            "body": {
                "Ask": {
                    "prompt_id": "srq-sec-1",
                    "generation": 1,
                    "question": {
                        "Masked": {
                            "kind": "Secret",
                            "label": "API_TOKEN",
                            "detail": "Enter token for API access"
                        }
                    },
                    "settled": true
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&secret_settled, cx));
    });
    drive(cx, handle, |window, _| {
        assert_eq!(
            window.find("transcript-ask-settled").label(),
            Some("Secret submitted")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-masked-settled",
    );

    answers.borrow_mut().clear();
    let sudo_rows: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 31,
            "body": {
                "Ask": {
                    "prompt_id": "srq-sudo-1",
                    "generation": 1,
                    "question": {
                        "Masked": {
                            "kind": "Sudo",
                            "label": "sudo",
                            "detail": "sudo systemctl restart demo"
                        }
                    },
                    "settled": false
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&sudo_rows, cx));
    });
    drive(cx, handle, |window, cx| {
        window.click("card-masked-input", cx);
        window.press("escape", cx);
    });
    assert_eq!(
        answers.borrow().as_slice(),
        [("srq-sudo-1".to_owned(), String::new())]
    );
}

fn assert_cards_subagent_and_checklist(cx: &mut HeadlessAppContext) {
    let rows_v1: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 40,
            "body": {
                "Subagent": {
                    "id": "sa-0-build",
                    "title": "Verify workspace tests",
                    "status": "Running"
                }
            }
        },
        {
            "id": 41,
            "body": {
                "Checklist": {
                    "revision": 1,
                    "items": [
                        {"id": "1", "content": "Inspect workspace", "status": "Completed", "parent": null},
                        {"id": "2", "content": "Run checks", "status": "InProgress", "parent": null},
                        {"id": "3", "content": "Open PR", "status": "Pending", "parent": null},
                        {"id": "4", "content": "Old step", "status": "Cancelled", "parent": null}
                    ]
                }
            }
        }
    ]))
    .unwrap();
    let (handle, view) = open_cards_window(
        cx,
        rows_v1,
        Rc::new(|_, _, _, _| true),
        Rc::new(|_, _, _, _| true),
    );

    let collapsed_h: f32 = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.find("card-subagent").bounds().size.width
                    <= px(tokens::CARD_MAX_WIDTH + 0.5)
            );
            assert_eq!(
                window.find("card-subagent-avatar").bounds().size,
                size(px(24.0), px(24.0))
            );
            assert_eq!(window.find("card-subagent-status").label(), Some("Running"));
            assert_eq!(window.find("card-subagent-toggle").expanded(), Some(false));
            assert!(window.try_find("card-subagent-detail").is_none());
            assert_eq!(window.find("card-checklist-count").label(), Some("1 / 3"));
            assert_eq!(
                window.find(("card-checklist-item", 0usize)).label(),
                Some("Inspect workspace, done")
            );
            assert_eq!(
                window.find(("card-checklist-item", 1usize)).label(),
                Some("Run checks, in progress")
            );
            assert_eq!(
                window.find(("card-checklist-item", 2usize)).label(),
                Some("Open PR, pending")
            );
            assert_eq!(
                window.find(("card-checklist-item", 3usize)).label(),
                Some("Old step, cancelled")
            );
            window.find("card-subagent").bounds().size.height.into()
        })
        .unwrap();

    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-status-running",
    );

    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_clock(NOW_UNIX, 0, 0.0, cx));
    });
    let status_bounds = cx
        .update_window(handle, |_, window, _| {
            window.find("card-subagent-status").bounds()
        })
        .unwrap();
    let shimmer_a = crop_bounds(cx, handle, status_bounds);
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_clock(NOW_UNIX, 0, 0.4, cx));
    });
    let shimmer_b = crop_bounds(cx, handle, status_bounds);
    assert!(
        shimmer_a != shimmer_b,
        "running subagent status must animate shimmer with avatar_t"
    );

    drive(cx, handle, |window, cx| {
        window.click("card-subagent-toggle", cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("card-subagent-toggle").expanded(), Some(true));
        assert!(window.try_find("card-subagent-detail").is_some());
        let expanded_h: f32 = window.find("card-subagent").bounds().size.height.into();
        assert!(expanded_h > collapsed_h);
    });

    let rows_v2: Vec<Row> = serde_json::from_value(serde_json::json!([
        {
            "id": 40,
            "body": {
                "Subagent": {
                    "id": "sa-0-build",
                    "title": "Verify workspace tests",
                    "status": "Completed"
                }
            }
        },
        {
            "id": 41,
            "body": {
                "Checklist": {
                    "revision": 2,
                    "items": [
                        {"id": "1", "content": "Inspect workspace", "status": "Completed", "parent": null},
                        {"id": "2", "content": "Run checks", "status": "Completed", "parent": null},
                        {"id": "3", "content": "Open PR", "status": "InProgress", "parent": null},
                        {"id": "4", "content": "Old step", "status": "Cancelled", "parent": null}
                    ]
                }
            }
        }
    ]))
    .unwrap();
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_rows(&rows_v2, cx));
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("card-subagent-status").label(), Some("Done"));
        assert_eq!(window.find_all("card-checklist").len(), 1);
        assert_eq!(window.find("card-checklist-count").label(), Some("2 / 3"));
        assert_eq!(
            window.find(("card-checklist-item", 1usize)).label(),
            Some("Run checks, done")
        );
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "cards-status-done",
    );
}

fn crop_bounds(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    bounds: Bounds<Pixels>,
) -> Vec<[u8; 4]> {
    let shot = cx.capture_screenshot(handle).unwrap();
    let x0 = (f32::from(bounds.origin.x) * SCALE_2X).floor().max(0.0) as u32;
    let y0 = (f32::from(bounds.origin.y) * SCALE_2X).floor().max(0.0) as u32;
    let x1 = ((f32::from(bounds.right()) * SCALE_2X).ceil() as u32).min(shot.width());
    let y1 = ((f32::from(bounds.bottom()) * SCALE_2X).ceil() as u32).min(shot.height());
    let mut pixels = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            pixels.push(shot.get_pixel(x, y).0);
        }
    }
    pixels
}

fn assert_first_launch_rows_and_subrows(cx: &mut HeadlessAppContext) {
    let first = Rc::new(RefCell::new(SidebarLog::default()));
    let (launch, launch_view) =
        open_sidebar_v2_window(cx, five_bots(), "kenny", Vec::new(), None, &first);
    let elevated = hex_rgb(tokens::palette(Appearance::Light).bg_elevated);
    let tile = cx
        .update_window(launch, |_, window, _| {
            let tile = window.find("roster-row-kenny").bounds();
            assert_eq!(
                tile,
                bounds(point(px(72.0), px(70.0)), size(px(95.0), px(92.0))),
                "first launch tile"
            );
            assert_eq!(
                row_fill(window, "ada").origin,
                point(px(12.0), px(180.0)),
                "first launch row"
            );
            assert!(
                window.try_find("sidebar-chats-reveal-kenny").is_none(),
                "only the Bot Chat shows no sub-rows"
            );
            tile
        })
        .unwrap();
    assert_eq!(
        sample_pixel(cx, launch, point(tile.left() + px(4.0), tile.center().y))[..3],
        elevated,
        "selected tile fill"
    );
    let set_chats = |cx: &mut HeadlessAppContext, chats: Vec<ChatSummary>| {
        drive(cx, launch, |_, cx| {
            launch_view.update(cx, |win, cx| win.set_chats(&chats, cx));
        });
        advance(cx, launch, 200);
    };
    set_chats(cx, sample_sidebar_v2_chats());
    drive(cx, launch, |window, _| {
        assert!(
            window.try_find("chat-row-sid-run").is_some(),
            "a side chat opens the list"
        );
    });
    set_chats(cx, sample_sidebar_v2_chats()[..1].to_vec());
    drive(cx, launch, |window, _| {
        assert!(
            window.try_find("sidebar-chats-reveal-kenny").is_none(),
            "the last side chat gone collapses the list"
        );
    });
    drive(cx, launch, |window, cx| {
        mac_right_click(window, cx, tile.center())
    });
    drive(cx, launch, |window, cx| {
        window.click("ctx-bot-new-chat", cx)
    });
    assert_eq!(first.borrow().created_chats, ["kenny"]);

    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let mut bots = five_bots();
    bots[3].preview = String::new();
    let (handle, _) = open_sidebar_v2_window(
        cx,
        bots,
        "ada",
        sample_sidebar_v2_chats(),
        Some("sid-bot"),
        &log,
    );
    cx.simulate_window_scale_factor_change(handle, 1.0);
    advance(cx, handle, 200);
    drive(cx, handle, |window, _| {
        let tile = window.find("roster-row-kenny").bounds();
        assert_eq!(
            tile,
            bounds(point(px(72.0), px(70.0)), size(px(95.0), px(92.0)))
        );
        let tile_avatar = window
            .within("roster-row-kenny")
            .find("roster-avatar")
            .bounds();
        let tile_paint = window
            .within("roster-row-kenny")
            .find("roster-avatar-paint")
            .bounds();
        assert_eq!(tile_paint.size, size(px(60.0), px(60.0)), "tile paint");
        assert_eq!(
            tile_paint.center(),
            tile_avatar.center(),
            "tile paint centre"
        );

        let ada = row_fill(window, "ada");
        assert_eq!(
            ada,
            bounds(point(px(12.0), px(180.0)), size(px(215.0), px(54.0)))
        );
        let slot = window
            .within("roster-row-ada")
            .find("roster-avatar")
            .bounds();
        let paint = window
            .within("roster-row-ada")
            .find("roster-avatar-paint")
            .bounds();
        assert_eq!(paint.size, size(px(36.0), px(36.0)), "row paint");
        assert_eq!(paint.center(), slot.center(), "row paint centre");

        let tyler = row_fill(window, "tyler");
        let name = window
            .within("roster-row-tyler")
            .find("roster-name")
            .bounds();
        let preview = window
            .within("roster-row-tyler")
            .find("roster-preview")
            .bounds();
        assert_eq!(name.origin, point(px(66.0), tyler.top() + px(10.0)), "name");
        assert_eq!(
            preview.origin,
            point(px(66.0), tyler.top() + px(29.0)),
            "preview"
        );

        let jenny_slot = window
            .within("roster-row-jenny")
            .find("roster-avatar")
            .bounds();
        let jenny_name = window
            .within("roster-row-jenny")
            .find("roster-name")
            .bounds();
        assert!(
            window
                .within("roster-row-jenny")
                .try_find("roster-preview")
                .is_none()
        );
        assert_near(
            jenny_name.center().y - jenny_slot.center().y,
            0.0,
            "lone name centred",
        );

        let mut top = ada.bottom() + px(2.0);
        for id in [
            "chat-row-sid-run",
            "chat-row-sid-unread",
            "sidebar-new-chat",
        ] {
            let row = window.find(id).bounds();
            assert_eq!(row.origin, point(px(36.0), top), "{id}");
            assert_eq!(row.size.height, px(32.0), "{id}");
            assert_eq!(row.right(), ada.right(), "{id} right edge");
            top += px(34.0);
        }
    });
}

fn assert_details_divider(cx: &mut HeadlessAppContext) {
    let rows: Vec<Row> = (0..60)
        .map(|i| {
            serde_json::from_value::<Row>(serde_json::json!({
                "id": i,
                "body": {"User": {"submission_id": format!("s{i}"), "text": format!("Line {i}")}}
            }))
            .unwrap()
        })
        .collect();
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        move |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows,
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    drive(cx, handle, |window, cx| window.press("cmd-shift-i", cx));
    advance(cx, handle, 400);
    let edge = cx
        .update_window(handle, |_, window, _| {
            window.find("inspector").bounds().left()
        })
        .unwrap();
    assert_eq!(edge, px(720.0));
    let card = cx
        .update_window(handle, |_, window, _| {
            window.find("inspector-bot-card").bounds()
        })
        .unwrap();
    assert_corner_radius(cx, handle, card, 12.0, "details card");
    assert_rgb_close(
        sample_pixel(cx, handle, point(edge, px(400.0))),
        hex_rgb(0x1f1f1f),
        "details divider",
    );
    assert_rgb_close(
        sample_pixel(cx, handle, point(edge + px(1.0), px(400.0))),
        hex_rgb(tokens::DARK.bg_pane),
        "details pane beside the divider",
    );
}

fn assert_corner_radius(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    bounds: Bounds<Pixels>,
    radius: f32,
    label: &str,
) {
    let fill = sample_pixel(
        cx,
        handle,
        point(bounds.left() + px(radius), bounds.top() + px(radius * 0.5)),
    );
    let at = |t: f32| {
        point(
            bounds.left() + px(radius * t),
            bounds.top() + px(radius * t),
        )
    };
    assert_rgb_close(
        sample_pixel(cx, handle, at(0.4)),
        [fill[0], fill[1], fill[2]],
        &format!("{label} inside the {radius} corner"),
    );
    let beyond_arc = (radius - (radius + 1.0) / std::f32::consts::SQRT_2) / radius;
    let outside = sample_pixel(cx, handle, at(beyond_arc.min(0.2)));
    assert!(
        (0..3).any(|c| outside[c].abs_diff(fill[c]) > 6),
        "{label} corner should be cut at radius {radius}, got {outside:?}"
    );
}

fn assert_menu_corner_and_second_pointer(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    row: Bounds<Pixels>,
) {
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    let pointer = point(row.left() + px(24.0), row.top() + px(6.0));
    drive(cx, handle, |window, cx| {
        mac_right_click(window, cx, pointer)
    });
    let menu = cx
        .update_window(handle, |_, window, _| window.find("context-menu").bounds())
        .unwrap();
    assert_eq!(menu.origin, point(pointer.x + px(1.0), pointer.y - px(6.0)));
    let inside = point(menu.left() + px(16.0), menu.top() + px(8.0));
    let start = sample_pixel(cx, handle, inside);
    advance(cx, handle, 40);
    let middle = sample_pixel(cx, handle, inside);
    advance(cx, handle, 120);
    let end = sample_pixel(cx, handle, inside);
    assert_ne!(start, middle);
    assert_ne!(middle, end);
    assert_corner_radius(cx, handle, menu, 16.0, "context menu");
    let item = cx
        .update_window(handle, |_, window, _| {
            window.find("ctx-bot-new-chat").bounds()
        })
        .unwrap();
    drive(cx, handle, |window, cx| {
        raw_mouse(window, cx, &[mouse_move(item.center(), None)]);
    });
    assert_corner_radius(cx, handle, item, 10.0, "context menu item");
    drive(cx, handle, |window, cx| window.press("escape", cx));

    let height = (f32::from(row.bottom()) + 40.0)
        .max(f32::from(menu.size.height) + 2.0 * tokens::MENU_VIEWPORT_MARGIN);
    resize_window(cx, handle, tokens::WINDOW_WIDTH, height);
    drive(cx, handle, |window, cx| {
        mac_right_click(window, cx, row.center())
    });
    drive(cx, handle, |window, cx| {
        let menu = window.find("context-menu").bounds();
        assert_eq!(menu.bottom(), px(height - tokens::MENU_VIEWPORT_MARGIN));
        assert!(menu.top() < row.center().y - px(6.0));
        assert!(menu.top() >= px(tokens::MENU_VIEWPORT_MARGIN));
        window.press("escape", cx);
    });
    resize_window(cx, handle, tokens::WINDOW_WIDTH, tokens::WINDOW_HEIGHT);
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Light, cx));
    });
}

fn dock_preview(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> (Vec<u8>, [u8; 4]) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }
    let bounds = cx
        .update_window(handle, |_, window, _| {
            window.find("settings-dock-preview").bounds()
        })
        .unwrap();
    let top_centre = point(bounds.center().x, bounds.top() + bounds.size.height * 0.14);
    let ground = sample_pixel(cx, handle, top_centre);
    let shot = cx.capture_screenshot(handle).unwrap();
    let left = (f32::from(bounds.left()) * SCALE_2X) as u32;
    let top = (f32::from(bounds.top()) * SCALE_2X) as u32;
    let width = (f32::from(bounds.size.width) * SCALE_2X) as u32;
    let height = (f32::from(bounds.size.height) * SCALE_2X) as u32;
    let mut pixels = Vec::new();
    for y in top..top + height {
        for x in left..left + width {
            pixels.extend(shot.get_pixel(x, y).0);
        }
    }
    (pixels, ground)
}

fn assert_settings_dock_icon(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_window_sync(
        cx,
        tokens::WINDOW_WIDTH,
        tokens::WINDOW_HEIGHT,
        |window, cx| {
            cx.new(|cx| {
                BotWindow::new(
                    WindowState {
                        bots: five_bots(),
                        selected: Some("kenny".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| false,
                    window,
                    cx,
                )
            })
        },
    );
    drive(cx, handle, |window, cx| window.press("cmd-,", cx));
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        window.scroll(
            "settings-content",
            ScrollDelta::Pixels(point(px(0.0), px(-1000.0))),
            cx,
        );
    });
    drive(cx, handle, |window, _| {
        let card = window.find("settings-card").bounds();
        let preview = window.find("settings-dock-preview").bounds();
        assert!(preview.left() > window.find("settings-dock-color").bounds().right());
        assert!(
            card.contains(&preview.origin),
            "the preview scrolls into view"
        );
        assert!(
            window.try_find("settings-dock-border").is_none(),
            "a plain edge has no paper border row"
        );
        assert_eq!(
            window.find("settings-dock-edge").bounds().size.height,
            px(32.0)
        );
    });
    let (mut shown, ground) = dock_preview(cx, handle);
    assert_rgb_close(ground, hex_rgb(0x0b0b0b), "the default dock icon is black");

    let blue_ground = hex_rgb(0x0000f2);
    let picks = [
        (
            "settings-dock-color",
            "settings-dock-color-blue",
            DockIcon {
                color: DockColor::Blue,
                ..DockIcon::default()
            },
            blue_ground,
        ),
        (
            "settings-dock-body",
            "settings-dock-body-solid",
            DockIcon {
                color: DockColor::Blue,
                body: DockBody::Solid,
                edge: DockEdge::Plain,
            },
            blue_ground,
        ),
        (
            "settings-dock-edge",
            "settings-dock-edge-perforated",
            DockIcon {
                color: DockColor::Blue,
                body: DockBody::Solid,
                edge: DockEdge::Perforated { border: false },
            },
            blue_ground,
        ),
    ];
    for (dropdown, choice, expected, top) in picks {
        drive(cx, handle, |window, cx| window.click(dropdown, cx));
        drive(cx, handle, |window, cx| window.click(choice, cx));
        assert_eq!(
            cx.update(|cx| view.read(cx).user_prefs().dock_icon),
            expected
        );
        let (next, ground) = dock_preview(cx, handle);
        assert_ne!(next, shown, "{choice} changes the preview");
        assert_rgb_close(ground, top, choice);
        shown = next;
    }

    drive(cx, handle, |window, cx| {
        assert!(
            window.try_find("settings-dock-border").is_some(),
            "a perforated edge shows the paper border row"
        );
        window.click("settings-dock-border", cx);
    });
    assert_eq!(
        cx.update(|cx| view.read(cx).user_prefs().dock_icon.edge),
        DockEdge::Perforated { border: true }
    );
    let (next, ground) = dock_preview(cx, handle);
    assert_ne!(next, shown, "the paper border changes the preview");
    assert_rgb_close(ground, hex_rgb(0xf2f2f2), "the paper border is the ink");
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "settings-dock-icon",
    );

    drive(cx, handle, |window, cx| {
        window.click("settings-dock-edge", cx)
    });
    drive(cx, handle, |window, cx| {
        window.click("settings-dock-edge-plain", cx)
    });
    drive(cx, handle, |window, _| {
        assert!(
            window.try_find("settings-dock-border").is_none(),
            "going back to a plain edge removes the paper border row"
        );
    });
    assert_eq!(
        cx.update(|cx| view.read(cx).user_prefs().dock_icon.edge),
        DockEdge::Plain
    );
    resize_window(cx, handle, tokens::WINDOW_WIDTH, 540.0);
    set_zoom(cx, handle, &view, 1.5);
    drive(cx, handle, |window, cx| {
        window.scroll(
            "settings-content",
            ScrollDelta::Pixels(point(px(0.0), px(-2000.0))),
            cx,
        );
    });
    drive(cx, handle, |window, cx| {
        window.click("settings-dock-edge", cx)
    });
    drive(cx, handle, |window, cx| {
        let edge = window.find("settings-dock-edge").bounds();
        let menu = window.find("context-menu").bounds();
        assert_near(menu.right() - edge.right(), 0.0, "scrolled dropdown right");
        assert_near(
            (edge.top() - menu.bottom()).max(menu.top() - edge.bottom()),
            6.0,
            "zoomed dropdown clears its button above or below",
        );
        window.click("settings-dock-edge-plain", cx);
    });
    set_zoom(cx, handle, &view, 1.0);
}

fn assert_settings_radii(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
) {
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
    });
    let theme = cx
        .update_window(handle, |_, window, _| {
            window.find("settings-theme").bounds()
        })
        .unwrap();
    drive(cx, handle, |window, cx| {
        raw_mouse(window, cx, &[mouse_move(theme.center(), None)]);
    });
    for (id, radius) in [
        ("settings-card", 24.0),
        ("settings-card-Appearance", 24.0),
        ("settings-tab-general", 8.0),
        ("settings-theme", 8.0),
        ("settings-send-key-cmd", 4.0),
    ] {
        let bounds = cx
            .update_window(handle, |_, window, _| window.find(id).bounds())
            .unwrap();
        assert_corner_radius(cx, handle, bounds, radius, id);
    }
    drive(cx, handle, |window, cx| {
        raw_mouse(window, cx, &[mouse_move(point(px(4.0), px(4.0)), None)]);
    });
    drive(cx, handle, |_, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Light, cx));
    });
}

const LONG_CODE_REPLY: &str = "One long line.\n\n```rust\nlet sentence = \"this single line of code runs far past the right edge of the bubble so the block has to scroll it sideways instead of wrapping or widening the bubble\";\n```";

fn assert_chat_pane_at_every_zoom_and_width(cx: &mut HeadlessAppContext) {
    for width in [800.0, 1040.0, 1400.0] {
        for zoom in [1.0, 1.2, 1.5] {
            assert_chat_pane_holds(cx, width, zoom);
        }
    }
    tokens::set_zoom(1.0);
}

fn assert_chat_pane_holds(cx: &mut HeadlessAppContext, width: f32, zoom: f32) {
    let mut rows: Vec<serde_json::Value> = (0..16)
        .map(|i| {
            serde_json::json!({"id": i + 1, "body": {"Assistant": {
                "turn_id": format!("f-{i}"), "segment": 0,
                "text": "Filler reply that gives the transcript something to scroll.", "streaming": false
            }}})
        })
        .collect();
    rows.push(serde_json::json!({"id": 20, "body": {"User": {"submission_id": "s-z", "text": "Show me both"}}}));
    for (id, text) in [(21, TWELVE_COLUMNS), (22, LONG_CODE_REPLY)] {
        rows.push(serde_json::json!({"id": id, "body": {"Assistant": {
            "turn_id": "t-z", "segment": id, "text": text, "streaming": false
        }}}));
    }
    let rows: Vec<Row> = serde_json::from_value(serde_json::Value::Array(rows)).unwrap();
    let (handle, view) = open_window_sync(cx, width, tokens::WINDOW_HEIGHT, move |window, cx| {
        cx.new(|cx| {
            BotWindow::new(
                WindowState {
                    bots: five_bots(),
                    selected: Some("kenny".to_owned()),
                    rows,
                    link: Link::Online,
                    server: "hermes.example.com".to_owned(),
                    now_unix: NOW_UNIX,
                    utc_offset: 0,
                    avatar_t: SAMPLE_T,
                    prefs: WindowPrefs::default(),
                },
                |_, _, _| false,
                window,
                cx,
            )
        })
    });
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| {
            let prefs = UserPrefs {
                zoom,
                ..this.user_prefs()
            };
            this.set_user_prefs(prefs, window, cx);
        });
    });
    advance(cx, handle, 400);
    let at = format!("width {width} zoom {zoom}");
    let z = |v: f32| px(v * zoom);
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() <= 0.5;

    drive(cx, handle, |window, _| {
        let pane = window.find("transcript").bounds();
        let code = window.find("block-code").bounds();
        let code_body = window.find(("block-code-body", 1usize)).bounds();
        let code_text = window.find(("block-code-text", 1usize)).bounds();
        assert!(
            code.left() >= pane.left() && code.right() <= pane.right(),
            "{at}: code block leaves the pane"
        );
        assert!(
            code_text.size.width > code_body.size.width,
            "{at}: the long line must scroll inside the block"
        );
        assert!(
            near(
                code_body.right(),
                code.right() - px(tokens::BORDER_HAIRLINE)
            ) || code_body.right() <= code.right(),
            "{at}"
        );
        let composer = window.find("composer").bounds();
        assert!(
            near(composer.size.height, z(44.0)),
            "{at}: one line is {:?}",
            composer.size.height
        );
        assert!(
            near(composer.center().x, pane.center().x),
            "{at}: composer is centred in the pane"
        );
        assert!(
            composer.left() >= pane.left() && composer.right() <= pane.right(),
            "{at}"
        );
    });

    drive(cx, handle, |_, cx| {
        let transcript = view.read(cx).transcript().read(cx);
        transcript.list_state().scroll_to(ListOffset {
            item_ix: 17,
            offset_in_item: px(0.0),
        });
        view.update(cx, |_, cx| cx.notify());
    });
    advance(cx, handle, 300);
    drive(cx, handle, |window, _| {
        let pane = window.find("transcript").bounds();
        let card = window.find("block-table").bounds();
        assert!(
            card.left() >= pane.left() && card.right() <= pane.right(),
            "{at}: table card leaves the pane"
        );
        assert!(
            window.try_find(("block-table-scroll", 1usize)).is_some(),
            "{at}: twelve columns scroll inside the card"
        );
    });

    drive(cx, handle, |_, cx| {
        let transcript = view.read(cx).transcript().read(cx);
        transcript.list_state().scroll_to(ListOffset {
            item_ix: 0,
            offset_in_item: px(0.0),
        });
        view.update(cx, |_, cx| cx.notify());
    });
    advance(cx, handle, 300);
    drive(cx, handle, |window, _| {
        let btn = window
            .try_find("scroll-to-bottom")
            .unwrap_or_else(|| panic!("{at}: no scroll button"))
            .bounds();
        let composer = window.find("composer").bounds();
        assert!(
            near(btn.size.width, z(32.0)),
            "{at}: scroll button is {:?}",
            btn.size
        );
        assert!(
            near(btn.center().x, composer.center().x),
            "{at}: scroll button is centred"
        );
        assert!(
            near(composer.top() - btn.bottom(), z(tokens::SCROLL_BTN_GAP)),
            "{at}: scroll button gap"
        );
        let pill = window.find("chat-header-identity").bounds();
        let fade = window.find("transcript-top-fade").bounds();
        assert!(
            fade.top() <= pill.top() && fade.bottom() >= pill.bottom(),
            "{at}: the fade must cover the pill band, fade {fade:?} pill {pill:?}"
        );
    });

    let heights = [
        ("one\ntwo", None, 96.0),
        ("1\n2\n3\n4\n5\n6\n7\n8", None, 176.0),
        ("", Some("notes.txt"), 120.0),
    ];
    for (text, file, expected) in heights {
        drive(cx, handle, |window, cx| {
            view.update(cx, |this, cx| {
                this.composer()
                    .update(cx, |composer, cx| composer.set_text(text, window, cx));
                let attachments: Vec<Attachment> = file
                    .map(|name| Attachment {
                        name: name.to_owned(),
                        mime: "text/plain".to_owned(),
                        path: format!("/tmp/{name}"),
                    })
                    .into_iter()
                    .collect();
                this.set_attachments(&attachments, cx);
            });
        });
        advance(cx, handle, 400);
        drive(cx, handle, |window, _| {
            let composer = window.find("composer").bounds();
            let pane = window.find("transcript").bounds();
            assert!(
                near(composer.size.height, z(expected)),
                "{at}: {text:?} {file:?} is {:?}",
                composer.size.height
            );
            assert!(
                near(composer.center().x, pane.center().x),
                "{at}: composer stays centred"
            );
        });
    }
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        &format!("zoom-{zoom}-width-{width}"),
    );
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
}

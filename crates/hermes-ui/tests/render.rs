use std::cell::RefCell;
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
use hermes_avatar::{Color, Identity, Shape, State, pose, still};
use hermes_core::{
    Activity, Attention, BotSummary, ChatSummary, Creation, Link, Plugin, Routine, Row, Session,
};
use hermes_proto::{Envelope, Event, Inbound, Json, MessageComplete, MessageDelta, decode};
use hermes_ui::{
    Appearance, Avatar, BotLook, BotWindow, ConnectView, MessageSearchHit, Shell, SidebarActions,
    WindowPrefs, WindowState, tokens,
};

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
        is_default,
        look_shape: String::new(),
        look_color: String::new(),
        hidden: false,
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
        shape: Shape::DEFAULT_POOL[0],
        color: Color::DEFAULT_POOL[0],
        seed: 0,
    };
    let hero_pose = still(hero_id);
    for eye in hero_pose.eyes {
        let px_x = ((PAD + eye.center.x * LARGE_SIZE) * SCALE_2X).round() as u32;
        let px_y = ((hero_y + eye.center.y * LARGE_SIZE) * SCALE_2X).round() as u32;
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

fn assert_layout_and_roster(window: &mut Window, bots: &[BotSummary], selected: &str) {
    assert_window_constants();
    assert_eq!(window.find("sidebar").bounds().size.width, px(280.0));
    assert_eq!(window.find("sidebar-search").bounds().size.height, px(32.0));

    let mut unpinned_bounds = Vec::new();
    for bot in bots {
        let row_id = format!("roster-row-{}", bot.profile);
        let row = window.find(row_id.clone());
        assert_eq!(row.selected(), Some(bot.profile == selected));
        let avatar = window.within(row_id.clone()).find("roster-avatar").bounds();
        let expected_av = if bot.pinned { 60.0 } else { 36.0 };
        assert_eq!(avatar.size, size(px(expected_av), px(expected_av)));
        if !bot.pinned {
            assert_eq!(row.bounds().size.height, px(49.0));
            unpinned_bounds.push(row.bounds());
        }
        let has_unread = window.within(row_id).try_find("roster-unread").is_some();
        assert_eq!(has_unread, bot.attention != Attention::None);
    }

    for pair in unpinned_bounds.windows(2) {
        assert_eq!(pair[1].origin.y - pair[0].bottom(), px(2.0));
    }
}

fn assert_transcript_tools_and_banner(window: &mut Window, view: &Entity<BotWindow>, cx: &mut App) {
    assert_eq!(window.find_all("transcript-user").len(), 1);
    assert_eq!(window.find_all("transcript-tools").len(), 1);
    assert_eq!(window.find_all("transcript-assistant").len(), 1);

    assert_eq!(window.find("transcript-tools").expanded(), Some(false));
    assert!(window.find_all("transcript-tool-call").is_empty());

    window.click("transcript-tools", cx);
    assert_eq!(window.find("transcript-tools").expanded(), Some(true));
    let calls = window.find_all("transcript-tool-call");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].label(), Some("terminal"));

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
                    move |text, _, _| sent_capture.borrow_mut().push(text),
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
    assert_rgb_close(dark_pane_px, hex_rgb(0x161616), "dark pane");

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
                    |_, _, _| {},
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
        assert_eq!(window.find("sidebar").bounds().size.width, px(280.0));
        let toggle = window.find("sidebar-toggle").bounds();
        let new_bot = window.find("sidebar-new-bot").bounds();
        assert_eq!(toggle.size, size(px(36.0), px(36.0)));
        assert_eq!(new_bot.size, size(px(36.0), px(36.0)));
        assert_eq!(new_bot.origin.x - toggle.right(), px(6.0));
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
        assert!(window.try_find("sidebar-search").is_none());
        let new_bot = window.find("sidebar-new-bot").bounds();
        let plugins = window.find("sidebar-plugins").bounds();
        let account = window.find("sidebar-account").bounds();
        assert!(new_bot.bottom() < plugins.top());
        assert!(plugins.bottom() < account.top());
    });
    assert!(saved_prefs.borrow().last().unwrap().sidebar_compact);

    save(cx, handle, &view, BotWindow::set_appearance, "rail");

    drive(cx, handle, |window, cx| {
        window.hover("roster-row-kenny", cx);
    });
    advance(cx, handle, 150);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("rail-tooltip").label(), Some("Kenny"));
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
        assert_eq!(window.find("sidebar").bounds().size.width, px(280.0));
        assert!(window.try_find("sidebar-search").is_some());
    });

    drive(cx, handle, |window, cx| {
        window.click("sidebar-toggle", cx);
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
        assert!(window.try_find("sidebar-search").is_none());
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
                    |_, _, _| {},
                    window,
                    cx,
                )
            })
        },
    );
    drive(cx, reopened, |window, cx| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(88.0));
        window.click("sidebar-toggle", cx);
    });
    advance(cx, reopened, 220);
    drive(cx, reopened, |window, _| {
        assert_eq!(window.find("sidebar").bounds().size.width, px(340.0));
    });
}

fn assert_pinned_tiles_and_star_badge(cx: &mut HeadlessAppContext) {
    let bots = vec![
        make_bot("p0", "Main", "Hello", true, true),
        make_bot("p1", "Two", "Second", true, false),
        make_bot("p2", "Three", "Third", true, false),
        make_bot("p3", "Four", "Fourth", true, false),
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
                        selected: Some("p0".to_owned()),
                        rows: Vec::new(),
                        link: Link::Online,
                        server: "hermes.example.com".to_owned(),
                        now_unix: NOW_UNIX,
                        utc_offset: 0,
                        avatar_t: SAMPLE_T,
                        prefs: WindowPrefs::default(),
                    },
                    |_, _, _| {},
                    window,
                    cx,
                )
            })
        },
    );

    drive(cx, handle, |window, _| {
        let pinned = window.find("sidebar-pinned").bounds();
        let regular = window.find("roster-row-u0").bounds();
        assert!(pinned.bottom() <= regular.top());

        let t0 = window.find("roster-row-p0").bounds();
        let t1 = window.find("roster-row-p1").bounds();
        let t2 = window.find("roster-row-p2").bounds();
        let t3 = window.find("roster-row-p3").bounds();
        assert_eq!(t0.origin.y, t1.origin.y);
        assert_eq!(t1.origin.y, t2.origin.y);
        assert!(t3.origin.y > t0.bottom());

        for id in [
            "roster-row-p0",
            "roster-row-p1",
            "roster-row-p2",
            "roster-row-p3",
        ] {
            let av = window.within(id).find("roster-avatar").bounds();
            assert_eq!(av.size, size(px(60.0), px(60.0)));
        }
        assert!(
            window
                .within("roster-row-p0")
                .try_find("roster-star-badge")
                .is_some()
        );
        assert!(
            window
                .within("roster-row-p1")
                .try_find("roster-star-badge")
                .is_none()
        );
    });
    save(cx, handle, &view, BotWindow::set_appearance, "pinned");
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
                    |_, _, _| {},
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
        let pill_cx: f32 = pill.center().x.into();
        let col_cx: f32 = col.center().x.into();
        assert!((pill_cx - col_cx).abs() <= 1.0);
        assert_eq!(
            window.find("chat-header-avatar").bounds().size,
            size(px(24.0), px(24.0))
        );
        assert!(window.try_find("chat-header-chevron").is_none());
        let details_btn = window.find("chat-header-inspector").bounds();
        assert!(details_btn.size.width > px(36.0));
        assert!(window.try_find("chat-header-inspector-label").is_some());
    });

    drive(cx, handle, |window, cx| {
        window.hover("chat-header-identity", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("chat-header-chevron").is_some());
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
        assert!(window.try_find("chat-header-inspector-label").is_none());
        assert_eq!(
            window.find("chat-header-inspector").bounds().size,
            size(px(36.0), px(36.0))
        );
    });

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
        assert!(window.try_find("chat-header-inspector-label").is_none());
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
        assert!(window.try_find("chat-header-inspector-label").is_none());
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "details-overlay-512",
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
    let bot_color = Identity::from_name("kenny").color;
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
                    |_, _, _| {},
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

        assert!(u0.right() > pane.center().x);
        assert!(b0.left() < pane.center().x);

        assert_eq!(emoji_u.size.height, px(38.0));
        assert_eq!(emoji_b.size.height, px(38.0));
    });

    for appearance in [Appearance::Light, Appearance::Dark] {
        drive(cx, handle, |_, cx| {
            view.update(cx, |this, cx| this.set_appearance(appearance, cx));
        });
        let (u0, emoji_u) = cx
            .update_window(handle, |_, window, _| {
                let users = window.find_all("transcript-user");
                (users[0].bounds(), users[2].bounds())
            })
            .unwrap();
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
                    move |text, _, _| sent_capture.borrow_mut().push(text),
                    window,
                    cx,
                )
            })
        },
    );

    drive(cx, handle, |window, _| {
        let comp = window.find("composer").bounds();
        assert_eq!(comp.size.width, px(640.0));
        assert_eq!(comp.size.height, px(44.0));
        assert!(window.try_find("composer-controls-row").is_none());
        assert_eq!(
            window.find("composer-attach").bounds().size,
            size(px(28.0), px(28.0))
        );
        let send = window.find("composer-send").bounds();
        assert_eq!(send.size, size(px(28.0), px(28.0)));
        let model = window.find("composer-model");
        assert_eq!(model.label(), Some("claude-sonnet-4"));
        assert!(model.bounds().right() < send.left());
    });

    resize_window(cx, handle, 760.0, 760.0);
    advance(cx, handle, 250);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.width, px(448.0));
    });

    resize_window(cx, handle, 512.0, 760.0);
    advance(cx, handle, 250);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.width, px(392.0));
    });

    resize_window(cx, handle, 1040.0, 760.0);
    advance(cx, handle, 250);

    drive(cx, handle, |window, cx| {
        window.click("composer-input", cx);
        window.input("Hello", cx);
    });
    advance(cx, handle, 80);
    let mid_h: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("composer").bounds().size.height.into()
        })
        .unwrap();
    assert!(
        mid_h > 44.0 && mid_h < 76.0,
        "composer should animate height over 300ms, got {mid_h}"
    );
    advance(cx, handle, 260);
    drive(cx, handle, |window, _| {
        let input_row = window.find("composer-input-row").bounds();
        let controls_row = window.find("composer-controls-row").bounds();
        assert!(input_row.bottom() <= controls_row.top() + px(0.5));
        assert!(window.find("composer").bounds().size.height >= px(76.0));
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "composer-expanded",
    );

    drive(cx, handle, |window, cx| {
        window.press("shift-enter", cx);
        window.input("line 2", cx);
    });
    assert!(sent.borrow().is_empty());
    advance(cx, handle, 350);
    let two_line_h: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("composer").bounds().size.height.into()
        })
        .unwrap();
    assert!(
        two_line_h >= 95.0,
        "shift-enter should grow composer: {two_line_h}"
    );

    for line in 3..=8 {
        drive(cx, handle, |window, cx| {
            window.press("shift-enter", cx);
            window.input(&format!("line {line}"), cx);
        });
    }
    advance(cx, handle, 350);
    let capped_h: f32 = cx
        .update_window(handle, |_, window, _| {
            window.find("composer").bounds().size.height.into()
        })
        .unwrap();
    assert!(
        capped_h <= 180.0,
        "composer must cap at 6 lines then scroll, got {capped_h}"
    );

    drive(cx, handle, |window, cx| {
        window.press("enter", cx);
    });
    assert_eq!(sent.borrow().len(), 1);
    assert!(sent.borrow()[0].contains('\n'));
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert_eq!(window.find("composer").bounds().size.height, px(44.0));
    });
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
                    |_, _, _| {},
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
    });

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
        assert_eq!(btn.size, size(px(32.0), px(32.0)));
        let btn_cx: f32 = btn.center().x.into();
        let pane_cx: f32 = pane.center().x.into();
        assert!((btn_cx - pane_cx).abs() <= 1.0);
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
            is_default: false,
            look_shape: String::new(),
            look_color: String::new(),
            hidden: false,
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
            is_default: false,
            look_shape: String::new(),
            look_color: String::new(),
            hidden: false,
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
            is_default: false,
            look_shape: String::new(),
            look_color: String::new(),
            hidden: false,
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
                    |_, _, _| {},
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
                    |_, _, _| {},
                    window,
                    cx,
                );
                view.set_on_answer(
                    Rc::new(move |prompt_id, choice, _, _| {
                        capture
                            .borrow_mut()
                            .push((prompt_id.to_owned(), choice.to_owned()));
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

    let sent: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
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
                    move |text, _, _| sent_capture.borrow_mut().push(text),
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
    assert_eq!(sent.borrow().as_slice(), ["queued message"]);

    cx.update_window(handle, |_, window, cx| {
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
        assert_eq!(window.find("transcript-working").label(), Some("terminal"));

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
                    |_, _, _| {},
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
        assert_eq!(avatar.size.width, px(128.0));
        assert_eq!(avatar.size.height, px(128.0));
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
                |_, _, _| {},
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
    let dark = cx.capture_screenshot(handle).unwrap();
    assert!(
        !has_light_block(dark.as_raw(), dark.width() as usize),
        "dark markdown paints a light block"
    );
    save(cx, handle, &view, BotWindow::set_appearance, "markdown");
}

fn assert_bubbles_and_banners_fit_at_all_widths(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_markdown_window(cx, tokens::WINDOW_WIDTH, 2600.0);
    for (win_w, expected_max) in [(1040.0, 560.0), (760.0, 358.4), (512.0, 310.0)] {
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
            for bubble in bubbles {
                assert!(
                    bubble.size.width <= px(expected_max + 0.5) && bubble.right() < pane.right(),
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
        window.click("chat-header-inspector", cx);
    });
    advance(cx, handle, 350);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let pane = window.find("transcript").bounds();
        assert_eq!(pane.size.width, px(440.0));
        for id in ["transcript-user", "transcript-assistant"] {
            for bubble in window.find_all(id) {
                let b = bubble.bounds();
                assert!(
                    b.size.width <= px(326.5) && b.right() < pane.right(),
                    "docked 440px pane bubble exceeded 326px: {b:?}"
                );
            }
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

fn has_light_block(rgba: &[u8], width: usize) -> bool {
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
        assert!(window.try_find("connect-error").is_none());
        window.click("connect-submit", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(submitted.borrow().is_empty());

    cx.update_window(handle, |_, window, cx| {
        window.click("connect-url", cx);
        window.input("ws://127.0.0.1:8642", cx);
        window.click("connect-submit", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(submitted.borrow().is_empty());

    cx.update_window(handle, |_, window, cx| {
        window.click("connect-token", cx);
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
    created: &Rc<RefCell<Vec<(String, String)>>>,
    asked: &Rc<RefCell<Vec<&'static str>>>,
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
                    |_, _, _| {},
                    window,
                    cx,
                );
                view.set_on_create(Rc::new(move |name, description, _, _| {
                    created
                        .borrow_mut()
                        .push((name.to_owned(), description.to_owned()));
                }));
                for (wire, name) in [
                    (
                        BotWindow::set_on_inspect as fn(&mut BotWindow, _),
                        "inspect",
                    ),
                    (BotWindow::set_on_plugins, "plugins"),
                    (BotWindow::set_on_sign_out, "sign out"),
                ] {
                    let asked = asked.clone();
                    wire(
                        &mut view,
                        Rc::new(move |_, _| asked.borrow_mut().push(name)),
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
            window.find("sidebar-new-bot").bounds().size,
            size(px(36.0), px(36.0))
        );
        assert_eq!(
            window.find("composer-attach").bounds().size,
            size(px(28.0), px(28.0))
        );
        assert_eq!(
            window.find("chat-header-identity").bounds().size.height,
            px(40.0)
        );
        for row in ["sidebar-plugins", "sidebar-account"] {
            assert_eq!(window.find(row).bounds().size.height, px(40.0), "{row}");
        }
        assert_eq!(
            window.find("sidebar-account").label(),
            Some("hermes.example.com")
        );
        window.click("sidebar-search-input", cx);
        window.input("ADA", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find_all_by_role(Role::ListItem).len(), 1);
        assert!(window.try_find("roster-row-ada").is_some());
        window.input("zzz", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.find_all_by_role(Role::ListItem).is_empty());
        assert!(window.try_find("sidebar-no-matches").is_some());
        window.press("escape", cx);
    });
    drive(cx, handle, |window, _| {
        assert_eq!(window.find_all_by_role(Role::ListItem).len(), 5);
        assert!(window.try_find("sidebar-no-matches").is_none());
    });
}

fn assert_new_bot_dialog(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    created: &Rc<RefCell<Vec<(String, String)>>>,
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
        (enter_start_w - 360.0 * 0.97).abs() <= 1.0,
        "dialog should start at scale 0.97, got width {enter_start_w}"
    );
    advance(cx, handle, 220);
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("new-bot").role(), Some(Role::Dialog));
        assert_eq!(window.find("new-bot-card").bounds().size.width, px(360.0));
        window.click("new-bot-create", cx);
        window.input("scout", cx);
        window.click("new-bot-description", cx);
        window.input("Finds things", cx);
        window.press("enter", cx);
    });
    assert_eq!(
        created.borrow().as_slice(),
        [("scout".to_owned(), "Finds things".to_owned())]
    );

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

    drive(cx, handle, |window, cx| {
        window.click("new-bot-name", cx);
        window.input("2", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("new-bot-error").is_none());
        window.press("enter", cx);
    });
    assert_eq!(created.borrow().len(), 2);
    assert_eq!(created.borrow()[1].0, "scout2");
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
            dismiss(window, cx);
        });
        advance(cx, handle, 80);
        let exiting_w: f32 = cx
            .update_window(handle, |_, window, _| {
                window.find("new-bot-card").bounds().size.width.into()
            })
            .unwrap();
        assert!(
            exiting_w < 360.0,
            "dialog should scale down during 160ms exit, got {exiting_w}"
        );
        advance(cx, handle, 120);
        drive(cx, handle, |window, _| {
            assert!(window.try_find("new-bot").is_none());
        });
    }
    assert_eq!(created.borrow().len(), 2);
}

fn assert_details_panel(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    asked: &Rc<RefCell<Vec<&'static str>>>,
) {
    let routines = [
        Routine {
            id: "a".to_owned(),
            name: "Morning brief".to_owned(),
            schedule: "Every day at 9:00 AM".to_owned(),
            enabled: true,
            next_run: None,
            state: "scheduled".to_owned(),
            last_run: None,
            last_status: None,
            prompt_preview: String::new(),
        },
        Routine {
            id: "b".to_owned(),
            name: "Weekly review".to_owned(),
            schedule: "Every Friday at 5:00 PM".to_owned(),
            enabled: false,
            next_run: None,
            state: "scheduled".to_owned(),
            last_run: None,
            last_status: None,
            prompt_preview: String::new(),
        },
    ];
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector").is_none());
        window.click("chat-header-inspector", cx);
    });
    assert_eq!(asked.borrow().as_slice(), ["inspect"]);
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
        assert_eq!(row.size.height, px(48.0));
    });
    save(cx, handle, view, BotWindow::set_appearance, "inspector");

    drive(cx, handle, |window, cx| window.click("roster-row-ada", cx));
    assert_eq!(asked.borrow().as_slice(), ["inspect", "inspect"]);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("inspector-routines").is_none());
        assert!(window.try_find("inspector-description").is_none());
        window.click("inspector-close", cx);
    });
    advance(cx, handle, 350);
    drive(cx, handle, |window, _| {
        assert!(window.try_find("inspector").is_none());
        assert!(window.try_find("chat-header-inspector").is_some());
    });
}

fn assert_pages(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    view: &Entity<BotWindow>,
    asked: &Rc<RefCell<Vec<&'static str>>>,
) {
    let plugins = [
        Plugin {
            name: "browser".to_owned(),
            version: "1.0.0".to_owned(),
            enabled: true,
        },
        Plugin {
            name: "disk-cleanup".to_owned(),
            version: "0.2.0".to_owned(),
            enabled: false,
        },
    ];
    asked.borrow_mut().clear();
    drive(cx, handle, |window, cx| window.click("sidebar-plugins", cx));
    assert_eq!(asked.borrow().as_slice(), ["plugins"]);
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("chat-pane").is_none());
        assert!(window.try_find("plugins-page").is_some());
        assert!(labels(window, "plugin-row").is_empty());
        view.update(cx, |this, cx| this.set_plugins(Some(&plugins), cx));
    });
    drive(cx, handle, |window, _| {
        assert_eq!(
            labels(window, "plugin-row"),
            ["browser, On", "disk-cleanup, Off"]
        );
    });
    save(cx, handle, view, BotWindow::set_appearance, "plugins");
    drive(cx, handle, |window, cx| {
        view.update(cx, |this, cx| {
            this.set_plugins(None, cx);
            this.set_link(Link::Offline, window, cx);
        });
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("plugins-offline").is_some());
        view.update(cx, |this, cx| this.set_link(Link::Online, window, cx));
    });
    assert_eq!(asked.borrow().as_slice(), ["plugins", "plugins"]);

    drive(cx, handle, |window, cx| window.click("sidebar-account", cx));
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("plugins-page").is_none());
        assert_eq!(
            window.find("settings-server").label(),
            Some("hermes.example.com")
        );
        assert_eq!(window.find("settings-status").label(), Some("Connected"));
        window.click("settings-sign-out", cx);
    });
    assert_eq!(asked.borrow().last(), Some(&"sign out"));
    save(cx, handle, view, BotWindow::set_appearance, "settings");

    drive(cx, handle, |window, cx| {
        window.click("roster-row-kenny", cx)
    });
    drive(cx, handle, |window, _| {
        assert!(window.try_find("settings-page").is_none());
        assert!(window.try_find("chat-pane").is_some());
        assert_eq!(window.find("roster-row-kenny").selected(), Some(true));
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
    assert_pages(cx, handle, &view, &asked);
}

#[derive(Default)]
struct SidebarLog {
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
    searched: Vec<String>,
    created_with_look: Vec<(String, String, BotLook)>,
}

fn recording_sidebar_actions(log: &Rc<RefCell<SidebarLog>>) -> SidebarActions {
    SidebarActions {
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
        on_message_search: Some(Rc::new({
            let log = log.clone();
            move |q, _, _| log.borrow_mut().searched.push(q.to_owned())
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
            is_default: true,
            look_shape: "heart".to_owned(),
            look_color: "cyan".to_owned(),
            hidden: false,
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
            is_default: false,
            look_shape: "star".to_owned(),
            look_color: "violet".to_owned(),
            hidden: false,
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
            is_default: false,
            look_shape: "cloud".to_owned(),
            look_color: "blue".to_owned(),
            hidden: true,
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
            running: false,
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
            unread: false,
            running: true,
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
            running: false,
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
            running: false,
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
                    |_, _, _| {},
                    window,
                    cx,
                );
                win.set_sidebar_actions(actions);
                win.set_on_create_with_look(Rc::new(move |name, desc, look, _, _| {
                    log_create.borrow_mut().created_with_look.push((
                        name.to_owned(),
                        desc.to_owned(),
                        look,
                    ));
                }));
                win.set_chats(&chats, cx);
                win.set_selected_chat(selected_chat, cx);
                win
            })
        },
    );
    cx.simulate_window_scale_factor_change(handle, SCALE_2X);
    drive(cx, handle, |_, _| {});
    (handle, view)
}

fn assert_sidebar_v2_chats_sections_hidden_and_search(cx: &mut HeadlessAppContext) {
    let log = Rc::new(RefCell::new(SidebarLog::default()));
    let (handle, view) = open_sidebar_v2_window(
        cx,
        sample_sidebar_v2_bots(),
        "main",
        sample_sidebar_v2_chats(),
        Some("sid-bot"),
        &log,
    );

    drive(cx, handle, |window, _| {
        let bot_bounds = window.find("roster-row-main").bounds();
        let bot_chat = window.find("chat-row-sid-bot").bounds();
        let run_chat = window.find("chat-row-sid-run").bounds();
        let unread_chat = window.find("chat-row-sid-unread").bounds();
        let new_chat = window.find("sidebar-new-chat").bounds();

        assert!(window.try_find("chat-row-sid-cron").is_none());
        assert!(window.try_find("chat-running-sid-run").is_some());
        assert!(window.try_find("chat-pinned-sid-run").is_some());
        assert!(window.try_find("chat-unread-sid-unread").is_some());

        assert!(bot_chat.top() < run_chat.top());
        assert!(run_chat.top() < unread_chat.top());
        assert!(unread_chat.top() < new_chat.top());
        assert_eq!(bot_chat.size.height, px(tokens::CHAT_SUBROW_HEIGHT));
        assert_eq!(
            bot_chat.left(),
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
                let chat_row = window.find("chat-row-sid-bot").bounds();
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

    drive(cx, handle, |window, cx| {
        window.click("sidebar-search-input", cx);
        window.input("deploy", cx);
    });
    assert!(!log.borrow().searched.is_empty());
    drive(cx, handle, |_, cx| {
        view.update(cx, |win, cx| {
            win.set_message_search_results(
                vec![MessageSearchHit {
                    profile: "main".to_owned(),
                    session_id: "sid-run".to_owned(),
                    title: "Deploy check".to_owned(),
                    snippet: "deploy succeeded on staging".to_owned(),
                }],
                cx,
            );
        });
    });
    save(
        cx,
        handle,
        &view,
        BotWindow::set_appearance,
        "sidebar-search-hits",
    );
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("sidebar-message-results").is_some());
        window.click("search-hit-sid-run", cx);
    });
    assert_eq!(
        log.borrow().selected_chats.last(),
        Some(&("main".to_owned(), "sid-run".to_owned()))
    );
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
        window.right_click("chat-row-sid-bot", cx);
    });
    drive(cx, handle, |window, cx| {
        let menu = window.find("context-menu").bounds();
        assert!(menu.size.width >= px(tokens::MENU_MIN_WIDTH));
        assert_eq!(
            window.find("ctx-chat-rename").bounds().size.height,
            px(tokens::MENU_ROW_HEIGHT)
        );
        assert!(window.try_find("ctx-chat-pin").is_some());
        assert!(window.try_find("ctx-chat-unread").is_some());
        assert!(window.try_find("ctx-chat-delete").is_none());
        window.press("escape", cx);
    });

    drive(cx, handle, |window, cx| {
        window.right_click("chat-row-sid-run", cx);
    });
    save(cx, handle, &view, BotWindow::set_appearance, "ctx-chat");
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("ctx-chat-delete").is_some());
        window.click("ctx-chat-rename", cx);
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
            "ctx-bot-edit-avatar",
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
        assert!(window.try_find("context-submenu").is_some());
        assert!(window.try_find("ctx-section-opt-Work").is_some());
        assert!(window.try_find("ctx-section-new").is_some());
        assert!(window.try_find("ctx-section-remove").is_some());
    });
    save(cx, handle, &view, BotWindow::set_appearance, "ctx-bot-menu");

    drive(cx, handle, |window, cx| {
        window.click("ctx-bot-edit-avatar", cx);
    });
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("avatar-editor").role(), Some(Role::Dialog));
        assert_eq!(
            window.find("avatar-editor-card").bounds().size.width,
            px(tokens::CONNECT_CARD_WIDTH)
        );
        assert_eq!(
            window.find("avatar-editor-preview").bounds().size,
            size(
                px(tokens::AVATAR_EDITOR_PREVIEW_SIZE),
                px(tokens::AVATAR_EDITOR_PREVIEW_SIZE)
            )
        );
        for shape in Shape::PICKER {
            let id = SharedString::from(format!("avatar-editor-shape-{}", shape.as_str()));
            assert_eq!(
                window.find(id).bounds().size,
                size(px(tokens::PICKER_SHAPE_CELL), px(tokens::PICKER_SHAPE_CELL))
            );
        }
        for color in Color::ALL {
            let id = SharedString::from(format!("avatar-editor-color-{}", color.as_str()));
            assert_eq!(
                window.find(id).bounds().size,
                size(
                    px(tokens::PICKER_COLOR_SWATCH),
                    px(tokens::PICKER_COLOR_SWATCH)
                )
            );
        }
        window.click("avatar-editor-preview", cx);
        window.click("avatar-editor-shape-heart", cx);
        window.click("avatar-editor-color-violet", cx);
    });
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
            size(
                px(tokens::NEW_BOT_PREVIEW_SIZE),
                px(tokens::NEW_BOT_PREVIEW_SIZE)
            )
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
            String::new(),
            BotLook {
                shape: "hex".to_owned(),
                desktop_shape: "hexagon".to_owned(),
                color: "green".to_owned(),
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
        window.click("sidebar-toggle", cx);
    });
    advance(cx, handle, 240);
    drive(cx, handle, |window, cx| {
        assert_eq!(
            window.find("sidebar").bounds().size.width,
            px(tokens::SIDEBAR_RAIL_WIDTH)
        );
        window.click("roster-row-main", cx);
    });
    drive(cx, handle, |window, _| {
        let pop = window.find("rail-chats-popover").bounds();
        assert_eq!(
            pop.left(),
            px(tokens::SIDEBAR_RAIL_WIDTH + tokens::RAIL_POPOVER_OFFSET_X)
        );
        assert_eq!(pop.size.width, px(tokens::RAIL_POPOVER_WIDTH));
        assert!(window.try_find("rail-chat-row-sid-bot").is_some());
        assert!(window.try_find("rail-chat-row-sid-run").is_some());
        assert!(window.try_find("rail-new-chat").is_some());
    });
    save(cx, handle, &view, BotWindow::set_appearance, "rail-popover");

    drive(cx, handle, |window, cx| {
        window.press("escape", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("rail-chats-popover").is_none());
        window.right_click("roster-row-dev", cx);
    });
    drive(cx, handle, |window, cx| {
        assert!(window.try_find("context-menu").is_some());
        window.press("escape", cx);
        window.click("sidebar-toggle", cx);
    });
    advance(cx, handle, 240);

    let (from, to) = cx
        .update_window(handle, |_, window, _| {
            (
                window.find("roster-row-p2").bounds().center(),
                window.find("roster-row-main").bounds().center(),
            )
        })
        .unwrap();
    drive(cx, handle, |window, cx| {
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
    });
    drive(cx, handle, |window, _| {
        let ind = window.find("sidebar-drop-indicator").bounds();
        assert_eq!(ind.size.width, px(tokens::DROP_INDICATOR_HEIGHT));
        assert!(ind.size.height > px(20.0));
    });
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

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(hermes_ui::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    render_shell(&mut cx);
    render_avatars(&mut cx);
    render_window_and_assert(&mut cx);
    assert_sidebar_resize_rail_and_persistence(&mut cx);
    assert_pinned_tiles_and_star_badge(&mut cx);
    assert_header_and_details_responsive(&mut cx);
    assert_bubbles_tint_emoji_and_grouping(&mut cx);
    assert_composer_shape_model_and_keys(&mut cx);
    assert_scroll_to_bottom_and_motion(&mut cx);
    assert_roster_ordering_and_streaming_tail(&mut cx);
    assert_approval_card_answers(&mut cx);
    assert_stop_button_and_working_indicator(&mut cx);
    assert_empty_chat(&mut cx);
    render_markdown(&mut cx);
    assert_bubbles_and_banners_fit_at_all_widths(&mut cx);
    assert_connect_view(&mut cx);
    assert_dialog_details_and_pages(&mut cx);
    assert_sidebar_v2_chats_sections_hidden_and_search(&mut cx);
    assert_sidebar_v2_context_menus_and_dialogs(&mut cx);
    assert_sidebar_v2_rail_popover_and_drag_indicator(&mut cx);
}

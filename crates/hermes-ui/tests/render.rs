use std::cell::RefCell;
use std::collections::HashSet;
use std::future::Future as _;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use hermes_avatar::{Color, Identity, Shape, State, pose, still};
use hermes_core::{Activity, Attention, BotSummary, Creation, Link, Plugin, Routine, Row, Session};
use hermes_proto::{Envelope, Event, Inbound, Json, MessageComplete, MessageDelta, decode};
use hermes_ui::{Appearance, Avatar, BotWindow, ConnectView, Shell, WindowState};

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
const REFERENCE_WINDOW_WIDTH: f32 = 1024.0;
const REFERENCE_PANE_WIDTH: f32 = 424.0;
const REFERENCE_BUBBLE_MAX_WIDTH: f32 = 300.0;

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

fn five_bots() -> Vec<BotSummary> {
    vec![
        BotSummary {
            profile: "kenny".to_owned(),
            name: "Kenny".to_owned(),
            preview: "The command printed fixture.".to_owned(),
            last_active_unix: Some(NOW_UNIX - 120),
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
        BotSummary {
            profile: "ada".to_owned(),
            name: "Ada".to_owned(),
            preview: "Drafted the release checklist for Friday".to_owned(),
            last_active_unix: Some(NOW_UNIX - 600),
            activity: Activity::Working {
                tool: "terminal".to_owned(),
            },
            attention: Attention::Unread,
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
            profile: "tyler".to_owned(),
            name: "Tyler".to_owned(),
            preview: "Waiting on your approval to deploy".to_owned(),
            last_active_unix: Some(NOW_UNIX - 3_600),
            activity: Activity::Thinking {
                status: "analyzing".to_owned(),
            },
            attention: Attention::NeedsAnswer,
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
            profile: "jenny".to_owned(),
            name: "Jenny".to_owned(),
            preview: "Morning briefing is scheduled for 8 AM".to_owned(),
            last_active_unix: Some(NOW_UNIX - 86_400),
            activity: Activity::Streaming,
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
            profile: "milo".to_owned(),
            name: "Milo".to_owned(),
            preview: "Cleaned up the staging bucket".to_owned(),
            last_active_unix: Some(NOW_UNIX - 259_200),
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
    ]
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

fn assert_layout_and_roster(window: &mut Window, bots: &[BotSummary], selected: &str) {
    let sidebar_bounds = window.find("sidebar").bounds();
    assert_eq!(sidebar_bounds.size.width, px(280.0));

    let search_bounds = window.find("sidebar-search").bounds();
    assert_eq!(search_bounds.size.height, px(32.0));

    let mut row_bounds = Vec::new();
    for bot in bots {
        let row_id = format!("roster-row-{}", bot.profile);
        let row = window.find(row_id.clone());
        assert_eq!(row.bounds().size.height, px(54.0));
        assert_eq!(row.selected(), Some(bot.profile == selected));

        let avatar = window.within(row_id.clone()).find("roster-avatar");
        assert_eq!(avatar.bounds().size.width, px(36.0));
        assert_eq!(avatar.bounds().size.height, px(36.0));
        assert_eq!(avatar.bounds().origin.x - row.bounds().origin.x, px(8.0));
        assert_eq!(avatar.bounds().origin.y - row.bounds().origin.y, px(9.0));

        let unread = window.within(row_id).try_find("roster-unread");
        match bot.attention {
            Attention::None => assert!(unread.is_none()),
            Attention::Unread | Attention::NeedsAnswer => assert!(unread.is_some()),
        }
        row_bounds.push(row.bounds());
    }

    for pair in row_bounds.windows(2) {
        let gap = pair[1].origin.y - (pair[0].origin.y + pair[0].size.height);
        assert_eq!(gap, px(4.0));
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

    let (handle, view) = open_window_sync(cx, 1024.0, 768.0, move |window, cx| {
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
                },
                move |text, _, _| sent_capture.borrow_mut().push(text),
                window,
                cx,
            )
        })
    });

    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let light_shot = cx.capture_screenshot(handle).unwrap();
    let light_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("window.png");
    light_shot.save(&light_path).unwrap();
    println!("{}", light_path.display());

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Dark, cx));
        window.render_frame(cx);
    })
    .unwrap();
    let dark_shot = cx.capture_screenshot(handle).unwrap();
    let dark_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("window-dark.png");
    dark_shot.save(&dark_path).unwrap();
    println!("{}", dark_path.display());

    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |this, cx| this.set_appearance(Appearance::Light, cx));
        window.render_frame(cx);
        assert_layout_and_roster(window, &bots, "kenny");
        assert_transcript_tools_and_banner(window, &view, cx);
    })
    .unwrap();

    assert_composer_submit(cx, handle, &sent);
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

    let (handle, view) = open_window_sync(cx, 1024.0, 768.0, move |window, cx| {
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
                },
                |_, _, _| {},
                window,
                cx,
            )
        })
    });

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

    let (handle, view) = open_window_sync(cx, 1024.0, 768.0, move |window, cx| {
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
    });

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

    let (handle, view) = open_window_sync(cx, 1024.0, 768.0, move |window, cx| {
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
    });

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
    let (handle, view) = open_window_sync(cx, 1024.0, 768.0, move |window, cx| {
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
                },
                |_, _, _| {},
                window,
                cx,
            )
        })
    });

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
    open_window_sync(cx, REFERENCE_WINDOW_WIDTH, height, move |window, cx| {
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
                },
                |_, _, _| {},
                window,
                cx,
            )
        })
    })
}

fn render_markdown(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_markdown_window(cx, 1700.0);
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

fn assert_bubbles_and_banners_fit_the_reference_pane(cx: &mut HeadlessAppContext) {
    let (handle, view) = open_markdown_window(cx, 2600.0);
    drive(cx, handle, |window, cx| {
        window.click("chat-header-inspector", cx)
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let pane = window.find("transcript").bounds();
        assert_eq!(pane.size.width, px(REFERENCE_PANE_WIDTH));
        let bubbles = ["transcript-user", "transcript-assistant"]
            .into_iter()
            .flat_map(|id| window.find_all(id))
            .map(|bubble| bubble.bounds())
            .collect::<Vec<_>>();
        assert_eq!(bubbles.len(), 4);
        for bubble in bubbles {
            assert!(
                bubble.size.width <= px(REFERENCE_BUBBLE_MAX_WIDTH + 0.5)
                    && bubble.right() < pane.right(),
                "a bubble is wider than the reference allows in its pane: {bubble:?}"
            );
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
    for link in [Link::Connecting, Link::Offline, Link::Refused] {
        drive(cx, handle, |window, cx| {
            view.update(cx, |view, cx| view.set_link(link, window, cx));
        });
        cx.update_window(handle, |_, window, _| {
            let banner = window.find("link-banner").bounds();
            let label = window.find("link-banner-label").bounds();
            assert!(
                label.right() < banner.right(),
                "the {link:?} banner does not fit the reference pane"
            );
        })
        .unwrap();
    }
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

    let (handle, view) = open_window_sync(cx, 1024.0, 768.0, move |window, cx| {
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
    });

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
    open_window_sync(cx, 1024.0, 768.0, move |window, cx| {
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
    })
}

fn assert_chrome_and_search(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
    drive(cx, handle, |window, cx| {
        for button in [
            "sidebar-new-bot",
            "chat-header-inspector",
            "composer-attach",
        ] {
            assert_eq!(window.find(button).bounds().size, size(px(28.0), px(28.0)));
        }
        assert_eq!(window.find("chat-header").bounds().size.height, px(44.0));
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
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("new-bot").role(), Some(Role::Dialog));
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
        drive(cx, handle, |window, cx| {
            assert!(window.try_find("new-bot").is_some());
            dismiss(window, cx);
        });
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
            state: "paused".to_owned(),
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
    drive(cx, handle, |window, cx| {
        assert_eq!(window.find("inspector").bounds().size.width, px(320.0));
        assert!(window.try_find("chat-header-inspector").is_none());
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
    assert_roster_ordering_and_streaming_tail(&mut cx);
    assert_approval_card_answers(&mut cx);
    assert_stop_button_and_working_indicator(&mut cx);
    assert_empty_chat(&mut cx);
    render_markdown(&mut cx);
    assert_bubbles_and_banners_fit_the_reference_pane(&mut cx);
    assert_connect_view(&mut cx);
    assert_dialog_details_and_pages(&mut cx);
}

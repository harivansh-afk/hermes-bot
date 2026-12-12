use std::fs;
use std::path::PathBuf;

use hermes_avatar::{DockBody, DockColor, DockEdge, DockIcon};
use hermes_cache::{Cache, SavedPrefs, SavedTheme};
use hermes_core::{Client, SavedBot, SavedRoster};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn roster() -> SavedRoster {
    SavedRoster {
        selected: Some("../escape".to_owned()),
        bots: vec![SavedBot {
            profile: "../escape".to_owned(),
            name: "Escape".to_owned(),
            preview: "hello".to_owned(),
            last_active_unix: Some(1),
            stored_session: Some("s1".to_owned()),
            unread: true,
            description: "Escapes".to_owned(),
            model: "fake-model".to_owned(),
            look_shape: "star".to_owned(),
            look_color: "blue".to_owned(),
            look_extras: Vec::new(),
            pinned: Some(true),
            pin_order: Some(0),
            section_id: Some("sec-1".to_owned()),
            section_name: Some("Work".to_owned()),
            hidden: false,
        }],
    }
}

#[test]
fn what_is_stored_is_what_is_read_and_nothing_leaves_the_directory() {
    let dir = scratch("roundtrip");
    let cache = Cache::open(&dir).expect("cache opens");
    assert_eq!(cache.roster(), None);
    cache.store_roster(&roster()).expect("roster stores");
    cache.store_chat("../escape", &[]).expect("chat stores");
    assert_eq!(cache.roster(), Some(roster()));
    assert_eq!(cache.chat("../escape"), Some(Vec::new()));
    assert!(!dir.parent().expect("parent").join("escape.json").exists());

    let mut client = Client::new(1);
    client.restore(Cache::open(&dir).expect("reopens").roster().expect("kept"));
    let bot = &client.bots()[0];
    assert_eq!(bot.name, "Escape");
    assert_eq!(bot.look_shape, "star");
    assert_eq!(bot.look_color, "blue");
    assert!(bot.pinned);
    assert_eq!(bot.pin_order, Some(0));
    assert_eq!(bot.section.as_deref(), Some("Work"));
    assert!(!bot.hidden);
}

#[test]
fn schema_reset_migrates_drafts_and_only_sign_out_removes_them() {
    let dir = scratch("schema");
    let cache = Cache::open(&dir).expect("cache opens");
    cache.store_roster(&roster()).expect("roster stores");
    let drafts = [("bot/chat".to_owned(), "still writing".to_owned())].into();
    cache.store_drafts(&drafts).unwrap();
    fs::write(dir.join("schema_version"), "0").expect("version rewrites");
    let support = scratch("durable");
    let cache = Cache::open_with_support(&dir, &support).unwrap();
    assert_eq!(cache.roster(), None);
    assert_eq!(cache.drafts(), drafts);
    fs::remove_dir_all(&dir).unwrap();
    let cache = Cache::open_with_support(&dir, &support).unwrap();
    assert_eq!(cache.drafts(), drafts);
    cache.clear().unwrap();
    assert!(
        Cache::open_with_support(&dir, &support)
            .unwrap()
            .drafts()
            .is_empty()
    );
}

#[test]
fn a_torn_file_reads_as_absent() {
    let dir = scratch("torn");
    let cache = Cache::open(&dir).expect("cache opens");
    fs::write(dir.join("roster.json"), "{\"selected\":").expect("torn write");
    assert_eq!(cache.roster(), None);
}

#[test]
fn a_roster_written_before_bots_had_descriptions_still_loads() {
    let dir = scratch("older");
    Cache::open(&dir).expect("cache opens");
    fs::write(
        dir.join("roster.json"),
        r#"{"selected":"default","bots":[{"profile":"default","name":"default","preview":"hi","last_active_unix":1,"stored_session":null,"unread":false}]}"#,
    )
    .expect("roster writes");
    let roster = Cache::open(&dir).expect("reopens").roster().expect("loads");
    assert_eq!(roster.bots[0].profile, "default");
    assert_eq!(roster.bots[0].description, "");
}

#[test]
fn window_prefs_roundtrip() {
    let dir = scratch("prefs");
    let cache = Cache::open(&dir).expect("cache opens");
    assert_eq!(cache.prefs(), None);
    let prefs = SavedPrefs {
        sidebar_width: 340.0,
        sidebar_compact: true,
        details_width: 360.0,
        theme: SavedTheme::Dark,
        accent_follows_bot: false,
        send_with_cmd_enter: true,
        queue_while_busy: true,
        notifications: false,
        notification_sound: false,
        zoom: 1.3,
        dock_icon: DockIcon {
            color: DockColor::White,
            body: DockBody::Solid,
            edge: DockEdge::Perforated { border: true },
        },
    };
    cache.store_prefs(prefs).expect("prefs store");
    assert_eq!(Cache::open(&dir).expect("reopens").prefs(), Some(prefs));
}

#[test]
fn older_prefs_json_loads_with_defaults_for_new_fields() {
    let dir = scratch("prefs-older");
    Cache::open(&dir).expect("cache opens");
    fs::write(
        dir.join("prefs.json"),
        r#"{"sidebar_width":300.0,"sidebar_compact":false,"details_width":320.0}"#,
    )
    .expect("prefs write");
    let prefs = Cache::open(&dir)
        .expect("reopens")
        .prefs()
        .expect("prefs load");
    assert_eq!(prefs.sidebar_width, 300.0);
    assert_eq!(prefs.theme, SavedTheme::System);
    assert!(prefs.accent_follows_bot);
    assert!(!prefs.send_with_cmd_enter);
    assert!(!prefs.queue_while_busy);
    assert!(!prefs.notifications);
    assert!(prefs.notification_sound);
    assert_eq!(prefs.zoom, 1.0);
    assert_eq!(prefs.dock_icon, DockIcon::default());
}

#[test]
fn drafts_roundtrip_with_window_prefs() {
    let dir = scratch("drafts");
    let cache = Cache::open(&dir).expect("cache opens");
    let prefs = SavedPrefs {
        sidebar_width: 300.0,
        sidebar_compact: false,
        details_width: 340.0,
        ..SavedPrefs::default()
    };
    cache.store_prefs(prefs).expect("prefs store");
    let mut drafts = std::collections::BTreeMap::new();
    drafts.insert("chat-a".to_owned(), "hello draft".to_owned());
    drafts.insert("chat-b".to_owned(), String::new());
    cache.store_drafts(&drafts).expect("drafts store");

    let reopened = Cache::open(&dir).expect("reopens");
    assert_eq!(reopened.prefs(), Some(prefs));
    assert_eq!(
        reopened.drafts().get("chat-a").map(String::as_str),
        Some("hello draft")
    );
    assert!(!reopened.drafts().contains_key("chat-b"));

    let updated = SavedPrefs {
        sidebar_width: 320.0,
        sidebar_compact: true,
        details_width: 360.0,
        ..SavedPrefs::default()
    };
    reopened.store_prefs(updated).expect("prefs update");
    let reopened = Cache::open(&dir).expect("reopens again");
    assert_eq!(reopened.prefs(), Some(updated));
    assert_eq!(
        reopened.drafts().get("chat-a").map(String::as_str),
        Some("hello draft")
    );
}

#[test]
fn every_dock_icon_roundtrips() {
    let dir = scratch("dock-icon");
    let cache = Cache::open(&dir).expect("cache opens");
    for color in [DockColor::Black, DockColor::Blue, DockColor::White] {
        for body in [DockBody::Halftone, DockBody::Solid] {
            for edge in [
                DockEdge::Plain,
                DockEdge::Perforated { border: false },
                DockEdge::Perforated { border: true },
            ] {
                let prefs = SavedPrefs {
                    dock_icon: DockIcon { color, body, edge },
                    ..SavedPrefs::default()
                };
                cache.store_prefs(prefs).expect("prefs store");
                assert_eq!(cache.prefs(), Some(prefs));
            }
        }
    }
}

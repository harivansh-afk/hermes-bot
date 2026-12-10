use std::fs;
use std::path::PathBuf;

use hermes_cache::Cache;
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
    assert_eq!(client.bots()[0].name, "Escape");
}

#[test]
fn another_schema_version_empties_the_directory() {
    let dir = scratch("schema");
    let cache = Cache::open(&dir).expect("cache opens");
    cache.store_roster(&roster()).expect("roster stores");
    fs::write(dir.join("schema_version"), "0").expect("version rewrites");
    let cache = Cache::open(&dir).expect("cache reopens");
    assert_eq!(cache.roster(), None);
}

#[test]
fn a_torn_file_reads_as_absent() {
    let dir = scratch("torn");
    let cache = Cache::open(&dir).expect("cache opens");
    fs::write(dir.join("roster.json"), "{\"selected\":").expect("torn write");
    assert_eq!(cache.roster(), None);
}

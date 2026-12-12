use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hermes_avatar::{DockBody, DockColor, DockEdge, DockIcon};
use hermes_core::{Row, SavedRoster};
use serde_json::{Value, json};

const SCHEMA_VERSION: &str = "2";
const VERSION_FILE: &str = "schema_version";
const ROSTER_FILE: &str = "roster.json";
const PREFS_FILE: &str = "prefs.json";
const BOTS_DIR: &str = "bots";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SavedTheme {
    #[default]
    System,
    Light,
    Dark,
}

impl SavedTheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SavedPrefs {
    pub sidebar_width: f32,
    pub sidebar_compact: bool,
    pub details_width: f32,
    pub theme: SavedTheme,
    pub accent_follows_bot: bool,
    pub send_with_cmd_enter: bool,
    pub queue_while_busy: bool,
    pub notifications: bool,
    pub notification_sound: bool,
    pub zoom: f32,
    pub dock_icon: DockIcon,
}

impl Default for SavedPrefs {
    fn default() -> Self {
        Self {
            sidebar_width: 240.0,
            sidebar_compact: false,
            details_width: 320.0,
            theme: SavedTheme::System,
            accent_follows_bot: true,
            send_with_cmd_enter: false,
            queue_while_busy: false,
            notifications: false,
            notification_sound: true,
            zoom: 1.0,
            dock_icon: DockIcon::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("cache file system error: {0}")]
    Io(#[from] io::Error),
    #[error("cache encoding error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct Cache {
    dir: PathBuf,
    prefs: PathBuf,
}

impl Cache {
    pub fn open(dir: &Path) -> Result<Self, CacheError> {
        Self::open_with_support(dir, dir)
    }

    pub fn open_with_support(dir: &Path, support: &Path) -> Result<Self, CacheError> {
        fs::create_dir_all(support)?;
        let prefs = support.join(PREFS_FILE);
        let legacy = dir.join(PREFS_FILE);
        if legacy != prefs && legacy.try_exists()? {
            if !prefs.try_exists()? {
                fs::rename(&legacy, &prefs)?;
            } else {
                fs::remove_file(legacy)?;
            }
        }
        let version = dir.join(VERSION_FILE);
        let current = fs::read_to_string(&version).ok();
        let bots = dir.join(BOTS_DIR);
        if current.as_deref() != Some(SCHEMA_VERSION) {
            if bots.try_exists()? {
                fs::remove_dir_all(&bots)?;
            }
            let roster = dir.join(ROSTER_FILE);
            if roster.try_exists()? {
                fs::remove_file(roster)?;
            }
            fs::create_dir_all(&bots)?;
            fs::write(&version, SCHEMA_VERSION)?;
        } else {
            fs::create_dir_all(bots)?;
        }
        Ok(Self {
            dir: dir.to_owned(),
            prefs,
        })
    }

    pub fn roster(&self) -> Option<SavedRoster> {
        let bytes = fs::read(self.dir.join(ROSTER_FILE)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn chat(&self, profile: &str) -> Option<Vec<Row>> {
        let bytes = fs::read(self.chat_path(profile)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn prefs(&self) -> Option<SavedPrefs> {
        let bytes = fs::read(&self.prefs).ok()?;
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        let defaults = SavedPrefs::default();
        Some(SavedPrefs {
            sidebar_width: value.get("sidebar_width")?.as_f64()? as f32,
            sidebar_compact: value.get("sidebar_compact")?.as_bool()?,
            details_width: value.get("details_width")?.as_f64()? as f32,
            theme: value
                .get("theme")
                .and_then(Value::as_str)
                .map_or(defaults.theme, SavedTheme::parse),
            accent_follows_bot: value
                .get("accent_follows_bot")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.accent_follows_bot),
            send_with_cmd_enter: value
                .get("send_with_cmd_enter")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.send_with_cmd_enter),
            queue_while_busy: value
                .get("queue_while_busy")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.queue_while_busy),
            notifications: value
                .get("notifications")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.notifications),
            notification_sound: value
                .get("notification_sound")
                .and_then(Value::as_bool)
                .unwrap_or(defaults.notification_sound),
            zoom: value
                .get("zoom")
                .and_then(Value::as_f64)
                .map_or(defaults.zoom, |zoom| zoom as f32),
            dock_icon: value
                .get("dock_icon")
                .map_or(defaults.dock_icon, dock_icon_from),
        })
    }

    pub fn store_roster(&self, roster: &SavedRoster) -> Result<(), CacheError> {
        self.replace(&self.dir.join(ROSTER_FILE), &serde_json::to_vec(roster)?)
    }

    pub fn store_chat(&self, profile: &str, rows: &[Row]) -> Result<(), CacheError> {
        self.replace(&self.chat_path(profile), &serde_json::to_vec(rows)?)
    }

    pub fn store_prefs(&self, prefs: SavedPrefs) -> Result<(), CacheError> {
        let existing_drafts = self.drafts();
        let mut payload = json!({
            "sidebar_width": prefs.sidebar_width,
            "sidebar_compact": prefs.sidebar_compact,
            "details_width": prefs.details_width,
            "theme": prefs.theme.as_str(),
            "accent_follows_bot": prefs.accent_follows_bot,
            "send_with_cmd_enter": prefs.send_with_cmd_enter,
            "queue_while_busy": prefs.queue_while_busy,
            "notifications": prefs.notifications,
            "notification_sound": prefs.notification_sound,
            "zoom": prefs.zoom,
            "dock_icon": dock_icon_json(prefs.dock_icon),
        });
        if !existing_drafts.is_empty()
            && let Some(obj) = payload.as_object_mut()
        {
            obj.insert("drafts".to_owned(), serde_json::to_value(existing_drafts)?);
        }
        self.replace(&self.prefs, &serde_json::to_vec(&payload)?)
    }

    pub fn drafts(&self) -> BTreeMap<String, String> {
        let Some(bytes) = fs::read(&self.prefs).ok() else {
            return BTreeMap::new();
        };
        let Some(value) = serde_json::from_slice::<Value>(&bytes).ok() else {
            return BTreeMap::new();
        };
        value
            .get("drafts")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(k, v)| {
                        let text = v.as_str()?;
                        (!text.is_empty()).then(|| (k.clone(), text.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn store_drafts(&self, drafts: &BTreeMap<String, String>) -> Result<(), CacheError> {
        let mut payload = fs::read(&self.prefs)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        if let Some(obj) = payload.as_object_mut() {
            let filtered: BTreeMap<&String, &String> =
                drafts.iter().filter(|(_, v)| !v.is_empty()).collect();
            obj.insert("drafts".to_owned(), serde_json::to_value(filtered)?);
        }
        self.replace(&self.prefs, &serde_json::to_vec(&payload)?)
    }

    pub fn clear(self) -> Result<(), CacheError> {
        if self.prefs.try_exists()? {
            fs::remove_file(self.prefs)?;
        }
        fs::remove_dir_all(self.dir)?;
        Ok(())
    }

    fn chat_path(&self, profile: &str) -> PathBuf {
        let name: String = profile.bytes().map(|byte| format!("{byte:02x}")).collect();
        self.dir.join(BOTS_DIR).join(format!("{name}.json"))
    }

    fn replace(&self, path: &Path, bytes: &[u8]) -> Result<(), CacheError> {
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, path)?;
        Ok(())
    }
}

fn dock_icon_json(icon: DockIcon) -> Value {
    let color = match icon.color {
        DockColor::Black => "black",
        DockColor::Blue => "blue",
        DockColor::White => "white",
    };
    let body = match icon.body {
        DockBody::Halftone => "halftone",
        DockBody::Solid => "solid",
    };
    let (edge, border) = match icon.edge {
        DockEdge::Plain => ("plain", false),
        DockEdge::Perforated { border } => ("perforated", border),
    };
    json!({ "color": color, "body": body, "edge": edge, "border": border })
}

fn dock_icon_from(value: &Value) -> DockIcon {
    let field = |key: &str| value.get(key).and_then(Value::as_str);
    DockIcon {
        color: match field("color") {
            Some("blue") => DockColor::Blue,
            Some("white") => DockColor::White,
            _ => DockColor::Black,
        },
        body: match field("body") {
            Some("solid") => DockBody::Solid,
            _ => DockBody::Halftone,
        },
        edge: match field("edge") {
            Some("perforated") => DockEdge::Perforated {
                border: value
                    .get("border")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            },
            _ => DockEdge::Plain,
        },
    }
}

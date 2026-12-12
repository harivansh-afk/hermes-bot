use std::collections::BTreeMap;

use hermes_proto::{Json, ProfileRow, ProfilesConfigureParams};

pub(crate) const KEY_HERMES_BOT: &str = "hermes-bot";
pub(crate) const KEY_HERMES_BOTS: &str = "hermes-bots";
const KEY_EXTRAS: &str = "extras";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotLook {
    pub shape: String,
    pub desktop_shape: String,
    pub color: String,
    pub extras: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BotMetaPatch {
    Look(BotLook),
    Pin {
        pin_order: Option<u64>,
    },
    Unpin,
    Section {
        section_id: Option<String>,
        section_name: Option<String>,
    },
    Hidden(bool),
    Rename(String),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct BotMeta {
    pub(crate) shape: String,
    pub(crate) color: String,
    pub(crate) extras: Vec<String>,
    pub(crate) pinned: Option<bool>,
    pub(crate) pin_order: Option<u64>,
    pub(crate) section_id: Option<String>,
    pub(crate) section_name: Option<String>,
    pub(crate) hidden: bool,
    pub(crate) display_name: Option<String>,
    pub(crate) raw_bot: Json,
    pub(crate) raw_bots: Json,
    pub(crate) rev_bot: u64,
    pub(crate) rev_bots: u64,
}

impl BotMeta {
    pub(crate) fn from_profile(row: &ProfileRow) -> Self {
        let bot_obj = row
            .ui_meta
            .as_ref()
            .and_then(|meta| meta.get(KEY_HERMES_BOT))
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or_else(empty_object);
        let bots_obj = row
            .ui_meta
            .as_ref()
            .and_then(|meta| meta.get(KEY_HERMES_BOTS))
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or_else(empty_object);

        let shape = str_field(&bot_obj, "shape")
            .or_else(|| str_field(&bots_obj, "shape"))
            .unwrap_or_default();
        let color = str_field(&bot_obj, "color")
            .or_else(|| str_field(&bots_obj, "color"))
            .unwrap_or_default();
        let extras = bot_obj
            .get(KEY_EXTRAS)
            .and_then(Json::as_array)
            .map(|names| {
                names
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let pinned = bool_field(&bot_obj, "pinned").or_else(|| bool_field(&bots_obj, "pinned"));
        let pin_order = bot_obj.get("pin_order").and_then(Json::as_u64);
        let section_id =
            str_field(&bot_obj, "section_id").or_else(|| str_field(&bots_obj, "sectionId"));
        let section_name =
            str_field(&bot_obj, "section_name").or_else(|| str_field(&bots_obj, "sectionName"));
        let hidden = bool_field(&bot_obj, "hidden")
            .or_else(|| bool_field(&bots_obj, "hidden"))
            .unwrap_or(false);
        let display_name =
            str_field(&bot_obj, "display_name").or_else(|| str_field(&bots_obj, "title"));

        Self {
            shape,
            color,
            extras,
            pinned,
            pin_order,
            section_id,
            section_name,
            hidden,
            display_name,
            raw_bot: bot_obj,
            raw_bots: bots_obj,
            rev_bot: row
                .ui_meta_revisions
                .get(KEY_HERMES_BOT)
                .copied()
                .unwrap_or(0),
            rev_bots: row
                .ui_meta_revisions
                .get(KEY_HERMES_BOTS)
                .copied()
                .unwrap_or(0),
        }
    }

    pub(crate) fn apply_patch(&mut self, patch: &BotMetaPatch) {
        if !self.raw_bot.is_object() {
            self.raw_bot = empty_object();
        }
        if !self.raw_bots.is_object() {
            self.raw_bots = empty_object();
        }
        match patch {
            BotMetaPatch::Look(BotLook {
                shape,
                desktop_shape,
                color,
                extras,
            }) => {
                self.shape.clone_from(shape);
                self.color.clone_from(color);
                self.extras.clone_from(extras);
                set_str(&mut self.raw_bot, "shape", shape);
                set_str(&mut self.raw_bot, "color", color);
                if extras.is_empty() {
                    remove_key(&mut self.raw_bot, KEY_EXTRAS);
                } else {
                    set_val(&mut self.raw_bot, KEY_EXTRAS, Json::from(extras.clone()));
                }
                set_str(&mut self.raw_bots, "shape", desktop_shape);
                set_str(&mut self.raw_bots, "color", color);
            }
            BotMetaPatch::Pin { pin_order } => {
                self.pinned = Some(true);
                self.pin_order = *pin_order;
                set_val(&mut self.raw_bot, "pinned", Json::Bool(true));
                set_opt_u64(&mut self.raw_bot, "pin_order", *pin_order);
                set_val(&mut self.raw_bots, "pinned", Json::Bool(true));
            }
            BotMetaPatch::Unpin => {
                self.pinned = Some(false);
                self.pin_order = None;
                set_val(&mut self.raw_bot, "pinned", Json::Bool(false));
                remove_key(&mut self.raw_bot, "pin_order");
                set_val(&mut self.raw_bots, "pinned", Json::Bool(false));
            }
            BotMetaPatch::Section {
                section_id,
                section_name,
            } => {
                self.section_id.clone_from(section_id);
                self.section_name.clone_from(section_name);
                set_opt_str(&mut self.raw_bot, "section_id", section_id.as_deref());
                set_opt_str(&mut self.raw_bot, "section_name", section_name.as_deref());
                set_opt_str(&mut self.raw_bots, "sectionId", section_id.as_deref());
                set_opt_str(&mut self.raw_bots, "sectionName", section_name.as_deref());
            }
            BotMetaPatch::Hidden(hidden) => {
                self.hidden = *hidden;
                set_val(&mut self.raw_bot, "hidden", Json::Bool(*hidden));
                set_val(&mut self.raw_bots, "hidden", Json::Bool(*hidden));
            }
            BotMetaPatch::Rename(name) => {
                self.display_name = (!name.is_empty()).then(|| name.clone());
                set_opt_str(
                    &mut self.raw_bot,
                    "display_name",
                    self.display_name.as_deref(),
                );
                set_opt_str(&mut self.raw_bots, "title", self.display_name.as_deref());
            }
        }
    }

    pub(crate) fn configure_params(&self, profile: &str) -> ProfilesConfigureParams {
        let mut ui_meta = BTreeMap::new();
        ui_meta.insert(KEY_HERMES_BOT.to_owned(), self.raw_bot.clone());
        ui_meta.insert(KEY_HERMES_BOTS.to_owned(), self.raw_bots.clone());
        let mut expected = BTreeMap::new();
        expected.insert(KEY_HERMES_BOT.to_owned(), self.rev_bot);
        expected.insert(KEY_HERMES_BOTS.to_owned(), self.rev_bots);
        ProfilesConfigureParams {
            name: profile.to_owned(),
            ui_meta: Some(ui_meta),
            ui_meta_expected_revisions: Some(expected),
            description: None,
            model: None,
            provider: None,
            confirm_expensive_model: false,
        }
    }

    pub(crate) fn update_revisions(&mut self, revisions: &BTreeMap<String, u64>) {
        if let Some(&rev) = revisions.get(KEY_HERMES_BOT) {
            self.rev_bot = rev;
        }
        if let Some(&rev) = revisions.get(KEY_HERMES_BOTS) {
            self.rev_bots = rev;
        }
    }
}

pub(crate) fn empty_object() -> Json {
    Json::Object(Default::default())
}

pub(crate) fn json_object<const N: usize>(entries: [(&str, Json); N]) -> Json {
    let mut obj = empty_object();
    if let Json::Object(map) = &mut obj {
        for (key, value) in entries {
            map.insert(key.to_owned(), value);
        }
    }
    obj
}

fn str_field(obj: &Json, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn bool_field(obj: &Json, key: &str) -> Option<bool> {
    obj.get(key).and_then(Json::as_bool)
}

fn set_val(obj: &mut Json, key: &str, value: Json) {
    if let Json::Object(map) = obj {
        map.insert(key.to_owned(), value);
    }
}

fn set_str(obj: &mut Json, key: &str, value: &str) {
    set_val(obj, key, Json::String(value.to_owned()));
}

fn set_opt_str(obj: &mut Json, key: &str, value: Option<&str>) {
    match value {
        Some(v) if !v.is_empty() => set_str(obj, key, v),
        _ => remove_key(obj, key),
    }
}

fn set_opt_u64(obj: &mut Json, key: &str, value: Option<u64>) {
    match value {
        Some(v) => set_val(obj, key, Json::from(v)),
        None => remove_key(obj, key),
    }
}

fn remove_key(obj: &mut Json, key: &str) {
    if let Json::Object(map) = obj {
        map.remove(key);
    }
}

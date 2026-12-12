use std::rc::Rc;

use gpui_kit::{
    base::input::{InputAccessibility, InputBase, InputEvent, InputState},
    prelude::FluentBuilder as _,
    *,
};
use hermes_core::{ModelChoice, ModelConfirm};

use crate::form::field_editor_style;
use crate::icon::{Icon, icon};
use crate::sidebar::ClickHandler;
use crate::surface::PopoverSurface as _;
use crate::tokens::px;
use crate::tokens::{self, Appearance, Palette};

pub type PickModelHandler = Rc<dyn Fn(&str, &ModelChoice, bool, &mut Window, &mut App)>;
pub(crate) type ChooseModelHandler = Rc<dyn Fn(ModelChoice, &mut Window, &mut App)>;

const FILTER_PLACEHOLDER: &str = "Filter models...";
const LOADING_MODELS: &str = "Loading models...";
const NO_MATCHING_MODELS: &str = "No matching models";

pub(crate) struct ModelMenu {
    filter: Entity<InputState>,
    models: Vec<ModelChoice>,
    current_model: String,
    highlighted: usize,
    appearance: Appearance,
    on_choose: ChooseModelHandler,
    on_close: ClickHandler,
    _subscription: Subscription,
}

impl ModelMenu {
    pub(crate) fn new(
        models: Vec<ModelChoice>,
        current_model: String,
        appearance: Appearance,
        on_choose: ChooseModelHandler,
        on_close: ClickHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(FILTER_PLACEHOLDER);
            input.set_editor_style(field_editor_style(appearance));
            input.set_accessibility(
                InputAccessibility::new(Some(Role::SearchInput))
                    .with_label(Some(FILTER_PLACEHOLDER.into()))
                    .with_placeholder(Some(FILTER_PLACEHOLDER.into()))
                    .with_value_exposed(true),
            );
            input
        });
        let handle = filter.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        let subscription = cx.subscribe_in(
            &filter,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.highlighted = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.pick_highlighted(window, cx),
                _ => {}
            },
        );
        let highlighted = models
            .iter()
            .position(|choice| choice.model == current_model)
            .unwrap_or(0);
        Self {
            filter,
            models,
            current_model,
            highlighted,
            appearance,
            on_choose,
            on_close,
            _subscription: subscription,
        }
    }

    pub(crate) fn set_models(&mut self, models: &[ModelChoice], cx: &mut Context<Self>) {
        if self.models == models {
            return;
        }
        self.models = models.to_vec();
        let filtered_len = self.filtered_indices(cx).len();
        if filtered_len == 0 {
            self.highlighted = 0;
        } else if self.highlighted >= filtered_len {
            self.highlighted = filtered_len - 1;
        }
        cx.notify();
    }

    pub(crate) fn set_current_model(&mut self, model: String, cx: &mut Context<Self>) {
        if self.current_model == model {
            return;
        }
        self.current_model = model;
        cx.notify();
    }

    pub(crate) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        self.filter.update(cx, |state, cx| {
            state.set_editor_style(field_editor_style(appearance));
            cx.notify();
        });
        cx.notify();
    }

    fn filtered_indices(&self, cx: &App) -> Vec<usize> {
        let query = self.filter.read(cx).value().trim().to_ascii_lowercase();
        filter_model_indices(&self.models, &query)
    }

    fn move_highlight(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.filtered_indices(cx).len();
        if count == 0 {
            self.highlighted = 0;
            return;
        }
        let next = (self.highlighted as isize + delta).rem_euclid(count as isize) as usize;
        self.highlighted = next;
        cx.notify();
    }

    fn pick_highlighted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filtered = self.filtered_indices(cx);
        let Some(&idx) = filtered.get(self.highlighted) else {
            return;
        };
        self.pick_index(idx, window, cx);
    }

    fn pick_index(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.models.get(idx).cloned() else {
            return;
        };
        (self.on_choose)(choice, window, cx);
        (self.on_close)(window, cx);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "down" => {
                cx.stop_propagation();
                self.move_highlight(1, cx);
            }
            "up" => {
                cx.stop_propagation();
                self.move_highlight(-1, cx);
            }
            "escape" => {
                cx.stop_propagation();
                (self.on_close)(window, cx);
            }
            _ => {}
        }
    }
}

impl Render for ModelMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let filter_handle = self.filter.read(cx).focus_handle(cx);
        let filter_focused = filter_handle.is_focused(window);
        let filtered = self.filtered_indices(cx);
        let highlighted = self.highlighted.min(filtered.len().saturating_sub(1));
        let groups = group_by_provider(&self.models, &filtered);
        let entity = cx.entity();

        let list_body = if groups.is_empty() {
            let empty_text = if self.models.is_empty() {
                LOADING_MODELS
            } else {
                NO_MATCHING_MODELS
            };
            div()
                .id("model-menu-empty")
                .test_support()
                .px(px(tokens::ROUTINE_ROW_PAD_X))
                .py(px(tokens::ROUTINE_ROW_PAD_Y))
                .text_size(px(tokens::FONT_SIZE_SM))
                .line_height(px(tokens::LINE_HEIGHT_SM))
                .text_color(rgba(palette.text_tertiary))
                .child(empty_text)
                .into_any_element()
        } else {
            let mut flat_pos = 0usize;
            let mut group_elements = Vec::with_capacity(groups.len());
            for (group_idx, group) in groups.into_iter().enumerate() {
                let mut rows = Vec::with_capacity(group.indices.len());
                for model_idx in group.indices {
                    let pos = flat_pos;
                    flat_pos += 1;
                    let choice = &self.models[model_idx];
                    let is_current = choice.model == self.current_model;
                    let is_highlighted = pos == highlighted;
                    rows.push(model_row(
                        pos,
                        model_idx,
                        choice,
                        is_current,
                        is_highlighted,
                        palette,
                        entity.clone(),
                    ));
                }
                group_elements.push(provider_group(group_idx, group.provider, rows, palette));
            }
            div()
                .id("model-menu-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(tokens::MENU_GAP))
                .children(group_elements)
                .into_any_element()
        };

        div()
            .id("model-menu")
            .test_support()
            .role(Role::Menu)
            .aria_label("Choose model")
            .w(px(tokens::MODEL_MENU_WIDTH))
            .max_h(px(tokens::MODEL_MENU_MAX_HEIGHT))
            .p(px(tokens::MENU_PAD))
            .rounded(px(tokens::RADIUS_MENU))
            .popover_surface(palette)
            .flex()
            .flex_col()
            .gap(px(tokens::MENU_GAP))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(Self::handle_key))
            .child(
                InputBase::new("model-menu-filter")
                    .semantic_owner(self.filter.entity_id())
                    .focused(filter_focused)
                    .h(px(tokens::SEARCH_HEIGHT))
                    .w_full()
                    .px(px(tokens::SEARCH_PAD_LEFT))
                    .rounded(px(tokens::RADIUS_MD))
                    .bg(rgba(palette.bg_secondary))
                    .border(px(tokens::BORDER_HAIRLINE))
                    .border_color(rgba(if filter_focused {
                        palette.border_primary
                    } else {
                        palette.border_tertiary
                    }))
                    .text_size(px(tokens::FONT_SIZE_SM))
                    .line_height(px(tokens::LINE_HEIGHT_SM))
                    .text_color(rgb(palette.text_primary))
                    .child(self.filter.clone()),
            )
            .child(list_body)
            .popover_enter("model-enter")
    }
}

fn provider_group(
    group_idx: usize,
    provider: String,
    rows: Vec<AnyElement>,
    palette: Palette,
) -> AnyElement {
    let heading = display_provider_name(&provider);
    div()
        .flex()
        .flex_col()
        .gap(px(tokens::ROUTINE_LIST_GAP))
        .child(
            div()
                .id(("model-menu-provider", group_idx))
                .test_support()
                .role(Role::Label)
                .aria_label(heading.clone())
                .px(px(tokens::ROUTINE_ROW_PAD_X))
                .pt(px(4.0))
                .pb(px(2.0))
                .text_size(px(tokens::FONT_SIZE_XS))
                .line_height(px(tokens::LINE_HEIGHT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(palette.text_tertiary))
                .child(heading),
        )
        .children(rows)
        .into_any_element()
}

fn model_row(
    flat_pos: usize,
    model_idx: usize,
    choice: &ModelChoice,
    is_current: bool,
    is_highlighted: bool,
    palette: Palette,
    entity: Entity<ModelMenu>,
) -> AnyElement {
    let show_subtitle = choice.label != choice.model && choice.label != short_model(&choice.model);
    let subtitle = choice.model.clone();
    let label = choice.label.clone();
    div()
        .id(("model-menu-item", flat_pos))
        .test_support()
        .role(Role::MenuItem)
        .aria_label(label.clone())
        .aria_selected(is_current)
        .h(px(tokens::MENU_ROW_HEIGHT))
        .px(px(tokens::MENU_ROW_PAD_X))
        .rounded(px(tokens::RADIUS_MENU_ITEM))
        .when(is_highlighted, |d| d.bg(rgba(palette.bg_active)))
        .hover(|s| s.bg(rgba(palette.bg_hover)))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(tokens::MENU_GAP))
        .on_click(move |_, window, cx| {
            entity.update(cx, |this, cx| this.pick_index(model_idx, window, cx));
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::MENU_GAP))
                .child(
                    div()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_BASE))
                        .line_height(px(tokens::LINE_HEIGHT_BASE))
                        .text_color(rgb(palette.text_primary))
                        .child(label),
                )
                .when(show_subtitle, |d| {
                    d.child(
                        div()
                            .truncate()
                            .text_size(px(tokens::FONT_SIZE_XS))
                            .line_height(px(tokens::LINE_HEIGHT_XS))
                            .text_color(rgba(palette.text_tertiary))
                            .child(subtitle),
                    )
                }),
        )
        .when(is_current, |d| {
            d.child(
                div()
                    .id("model-menu-check")
                    .test_support()
                    .flex_shrink_0()
                    .child(icon(
                        Icon::Check,
                        tokens::ROUTINE_ICON_SIZE,
                        tokens::ROUTINE_ICON_SIZE,
                        rgb(palette.accent_primary),
                    )),
            )
        })
        .into_any_element()
}

#[derive(Default)]
pub(crate) struct ModelState {
    pub models: Vec<ModelChoice>,
    pub current: String,
    pub on_open: Option<ClickHandler>,
    pub on_pick: Option<PickModelHandler>,
    pub on_dismiss_confirm: Option<ClickHandler>,
    pub confirm: Option<ModelConfirm>,
    pub menu: Option<(Entity<ModelMenu>, Bounds<Pixels>)>,
}

impl ModelState {
    pub(crate) fn label(&self, model: &str) -> String {
        self.models
            .iter()
            .find(|choice| choice.model == model)
            .map_or_else(
                || short_model(model).to_owned(),
                |choice| choice.label.clone(),
            )
    }
}

pub(crate) fn short_model(model: &str) -> &str {
    model
        .trim()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim()
}

pub(crate) struct ProviderGroup {
    pub(crate) provider: String,
    pub(crate) indices: Vec<usize>,
}

pub(crate) fn filter_model_indices(models: &[ModelChoice], query_lower: &str) -> Vec<usize> {
    if query_lower.is_empty() {
        return (0..models.len()).collect();
    }
    models
        .iter()
        .enumerate()
        .filter(|(_, choice)| {
            choice.label.to_ascii_lowercase().contains(query_lower)
                || choice.model.to_ascii_lowercase().contains(query_lower)
                || choice.provider.to_ascii_lowercase().contains(query_lower)
        })
        .map(|(idx, _)| idx)
        .collect()
}

pub(crate) fn group_by_provider(models: &[ModelChoice], indices: &[usize]) -> Vec<ProviderGroup> {
    let mut groups: Vec<ProviderGroup> = Vec::new();
    for &idx in indices {
        let provider = &models[idx].provider;
        if let Some(existing) = groups.iter_mut().find(|group| group.provider == *provider) {
            existing.indices.push(idx);
        } else {
            groups.push(ProviderGroup {
                provider: provider.clone(),
                indices: vec![idx],
            });
        }
    }
    groups
}

fn display_provider_name(provider: &str) -> String {
    let trimmed = provider.strip_prefix("custom:").unwrap_or(provider).trim();
    if trimmed.is_empty() {
        "Default".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_model_indices, group_by_provider, short_model};
    use hermes_core::ModelChoice;

    #[test]
    fn short_model_takes_last_path_segment() {
        assert_eq!(short_model("anthropic/claude-sonnet-4"), "claude-sonnet-4");
        assert_eq!(short_model("openrouter/openai/gpt-5"), "gpt-5");
        assert_eq!(short_model("fake-model"), "fake-model");
        assert_eq!(short_model("provider/model/"), "model");
        assert_eq!(short_model("  "), "");
    }

    fn sample_models() -> Vec<ModelChoice> {
        vec![
            ModelChoice {
                label: "a1".to_owned(),
                model: "alpha-1".to_owned(),
                provider: "custom:agents-alpha".to_owned(),
            },
            ModelChoice {
                label: "alpha-2".to_owned(),
                model: "alpha-2".to_owned(),
                provider: "custom:agents-alpha".to_owned(),
            },
            ModelChoice {
                label: "fake-model".to_owned(),
                model: "fake-model".to_owned(),
                provider: "custom".to_owned(),
            },
        ]
    }

    #[test]
    fn groups_preserve_provider_order_and_filter_by_label_model_or_provider() {
        let models = sample_models();
        let all = filter_model_indices(&models, "");
        let groups = group_by_provider(&models, &all);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].provider, "custom:agents-alpha");
        assert_eq!(groups[0].indices, vec![0, 1]);
        assert_eq!(groups[1].provider, "custom");
        assert_eq!(groups[1].indices, vec![2]);

        let filtered = filter_model_indices(&models, "a1");
        assert_eq!(filtered, vec![0]);

        let by_provider = filter_model_indices(&models, "agents-alpha");
        assert_eq!(by_provider, vec![0, 1]);
    }
}

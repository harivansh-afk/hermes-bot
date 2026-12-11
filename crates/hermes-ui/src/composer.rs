use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{
    base::{
        RoleOverride,
        input::{
            InputAccessibility, InputBase, InputEditorStyle, InputEvent, Position, TextareaState,
        },
        motion::{Easing, MotionStatus, Transition, TransitionState},
    },
    prelude::FluentBuilder as _,
    *,
};
use hermes_avatar::Color;
use hermes_core::{Attachment, ModelChoice, SlashCommand};

use crate::icon::{Icon, icon};
use crate::model_menu::{ModelMenu, PickModelHandler};
use crate::motion::{RoundButton, round_button};
use crate::settings::BusySend;
use crate::sidebar::ClickHandler;
use crate::tokens::px;
use crate::tokens::{self, Appearance, BotAccent, Palette};

pub type SendHandler = Box<dyn Fn(String, &mut Window, &mut App)>;
pub type SendAttachmentsHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;
pub type InterruptHandler = Rc<dyn Fn(&mut Window, &mut App)>;
pub type DetachHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
pub type PasteImageHandler = Rc<dyn Fn(String, Vec<u8>, &mut Window, &mut App)>;
pub type PathsHandler = Rc<dyn Fn(Vec<PathBuf>, &mut Window, &mut App)>;
pub type DraftChangeHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;

const MAX_SLASH_ITEMS: usize = 8;

pub struct Composer {
    input: Entity<TextareaState>,
    appearance: Appearance,
    bot_color: Color,
    model: String,
    pending_model: Option<String>,
    models: Vec<ModelChoice>,
    model_menu: Option<Entity<ModelMenu>>,
    attach_menu_open: bool,
    attachments: Vec<Attachment>,
    reply: Option<String>,
    commands: Vec<SlashCommand>,
    slash_index: usize,
    slash_dismissed: Option<String>,
    running: bool,
    busy_send: BusySend,
    send_with_cmd_enter: bool,
    pane_width: f32,
    height: f32,
    soft_wrap: bool,
    height_motion: TransitionState<f32>,
    radius_motion: TransitionState<f32>,
    stop_fade: TransitionState<f32>,
    ready_fade: TransitionState<f32>,
    on_send: SendHandler,
    on_send_with_attachments: Option<SendAttachmentsHandler>,
    on_interrupt: Option<InterruptHandler>,
    on_open_models: Option<ClickHandler>,
    on_pick_model: Option<PickModelHandler>,
    on_pick_file: Option<ClickHandler>,
    on_pick_image: Option<ClickHandler>,
    on_detach: Option<DetachHandler>,
    on_paste_image: Option<PasteImageHandler>,
    on_drop_paths: Option<PathsHandler>,
    on_open_commands: Option<ClickHandler>,
    on_draft_change: Option<DraftChangeHandler>,
    _subscription: Subscription,
}

impl Composer {
    pub fn new(
        placeholder: impl Into<SharedString>,
        appearance: Appearance,
        on_send: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx)
                .placeholder(placeholder.clone())
                .auto_grow(1, tokens::COMPOSER_MAX_ROWS)
                .soft_wrap(false)
                .submit_on_enter(true);
            state.set_editor_style(editor_style(appearance));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_placeholder(Some(placeholder))
                    .with_value_exposed(true),
            );
            state
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { secondary, shift } => {
                    this.handle_enter(*secondary, *shift, window, cx)
                }
                InputEvent::Change => this.handle_input_change(window, cx),
                _ => {}
            },
        );
        Self {
            input,
            appearance,
            bot_color: Color::Blue,
            model: String::new(),
            pending_model: None,
            models: Vec::new(),
            model_menu: None,
            attach_menu_open: false,
            attachments: Vec::new(),
            reply: None,
            commands: Vec::new(),
            slash_index: 0,
            slash_dismissed: None,
            running: false,
            busy_send: BusySend::default(),
            send_with_cmd_enter: false,
            pane_width: tokens::WINDOW_WIDTH - tokens::SIDEBAR_DEFAULT_WIDTH,
            height: tokens::COMPOSER_COLLAPSED_HEIGHT,
            soft_wrap: false,
            height_motion: TransitionState::default(),
            radius_motion: TransitionState::default(),
            stop_fade: TransitionState::default(),
            ready_fade: TransitionState::default(),
            on_send: Box::new(on_send),
            on_send_with_attachments: None,
            on_interrupt: None,
            on_open_models: None,
            on_pick_model: None,
            on_pick_file: None,
            on_pick_image: None,
            on_detach: None,
            on_paste_image: None,
            on_drop_paths: None,
            on_open_commands: None,
            on_draft_change: None,
            _subscription: subscription,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.input.read(cx).value().to_string();
        if current == text {
            return;
        }
        let owned = text.to_owned();
        self.input.update(cx, |state, cx| {
            state.set_value(owned, window, cx);
        });
        self.slash_dismissed = None;
        self.slash_index = 0;
        cx.notify();
    }

    pub fn prefill(
        &mut self,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        let end = end_position(&text);
        self.input.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.set_cursor_position(end, window, cx);
        });
        self.slash_dismissed = None;
        self.slash_index = 0;
        cx.notify();
    }

    pub fn set_reply(&mut self, reply: Option<String>, cx: &mut Context<Self>) {
        let cleaned = reply.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty());
        if self.reply == cleaned {
            return;
        }
        self.reply = cleaned;
        cx.notify();
    }

    pub fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.appearance == appearance {
            return;
        }
        self.appearance = appearance;
        self.input.update(cx, |state, cx| {
            state.set_editor_style(editor_style(appearance));
            cx.notify();
        });
        if let Some(menu) = &self.model_menu {
            menu.update(cx, |menu, cx| menu.set_appearance(appearance, cx));
        }
        cx.notify();
    }

    pub fn set_bot_color(&mut self, color: Color, cx: &mut Context<Self>) {
        if self.bot_color == color {
            return;
        }
        self.bot_color = color;
        cx.notify();
    }

    pub fn set_model(&mut self, model: String, cx: &mut Context<Self>) {
        if self.model == model {
            return;
        }
        self.model = model.clone();
        if let Some(menu) = &self.model_menu {
            menu.update(cx, |menu, cx| menu.set_current_model(model, cx));
        }
        cx.notify();
    }

    pub fn set_pending_model(&mut self, pending: Option<String>, cx: &mut Context<Self>) {
        if self.pending_model == pending {
            return;
        }
        self.pending_model = pending;
        cx.notify();
    }

    pub fn set_models(&mut self, models: &[ModelChoice], cx: &mut Context<Self>) {
        if self.models == models {
            return;
        }
        self.models = models.to_vec();
        if let Some(menu) = &self.model_menu {
            menu.update(cx, |menu, cx| menu.set_models(models, cx));
        }
        cx.notify();
    }

    pub fn set_attachments(&mut self, attachments: &[Attachment], cx: &mut Context<Self>) {
        if self.attachments == attachments {
            return;
        }
        self.attachments = attachments.to_vec();
        cx.notify();
    }

    pub fn set_commands(&mut self, commands: &[SlashCommand], cx: &mut Context<Self>) {
        if self.commands == commands {
            return;
        }
        self.commands = commands.to_vec();
        cx.notify();
    }

    pub fn set_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if self.running == running {
            return;
        }
        self.running = running;
        cx.notify();
    }

    pub fn set_busy_send(&mut self, busy_send: BusySend) {
        self.busy_send = busy_send;
    }

    pub fn set_pane_width(&mut self, width: f32, cx: &mut Context<Self>) {
        if (self.pane_width - width).abs() > 0.5 {
            self.pane_width = width;
            cx.notify();
        }
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn set_send_with_cmd_enter(&mut self, cmd_enter: bool, cx: &mut Context<Self>) {
        if self.send_with_cmd_enter == cmd_enter {
            return;
        }
        self.send_with_cmd_enter = cmd_enter;
        self.input
            .update(cx, |state, cx| state.set_submit_on_enter(!cmd_enter, cx));
        cx.notify();
    }

    pub fn set_on_interrupt(&mut self, handler: InterruptHandler) {
        self.on_interrupt = Some(handler);
    }

    pub fn set_on_send_with_attachments(&mut self, handler: SendAttachmentsHandler) {
        self.on_send_with_attachments = Some(handler);
    }

    pub fn set_on_open_models(&mut self, handler: ClickHandler) {
        self.on_open_models = Some(handler);
    }

    pub fn set_on_pick_model(&mut self, handler: PickModelHandler) {
        self.on_pick_model = Some(handler);
    }

    pub fn set_on_pick_file(&mut self, handler: ClickHandler) {
        self.on_pick_file = Some(handler);
    }

    pub fn set_on_pick_image(&mut self, handler: ClickHandler) {
        self.on_pick_image = Some(handler);
    }

    pub fn set_on_detach(&mut self, handler: DetachHandler) {
        self.on_detach = Some(handler);
    }

    pub fn set_on_paste_image(&mut self, handler: PasteImageHandler) {
        self.on_paste_image = Some(handler);
    }

    pub fn set_on_drop_paths(&mut self, handler: PathsHandler) {
        self.on_drop_paths = Some(handler);
    }

    pub fn set_on_open_commands(&mut self, handler: ClickHandler) {
        self.on_open_commands = Some(handler);
    }

    pub fn set_on_draft_change(&mut self, handler: DraftChangeHandler) {
        self.on_draft_change = Some(handler);
    }

    pub fn close_popups(&mut self, cx: &mut Context<Self>) {
        let changed = self.model_menu.take().is_some() || self.attach_menu_open;
        self.attach_menu_open = false;
        if changed {
            cx.notify();
        }
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = placeholder.into();
        self.input.update(cx, |state, cx| {
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_placeholder(Some(placeholder.clone()))
                    .with_value_exposed(true),
            );
            state.set_placeholder(placeholder, window, cx);
        });
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.input.read(cx).value().to_string();
        if raw.trim().is_empty() && self.attachments.is_empty() {
            return;
        }
        let body = match self.reply.take() {
            Some(quote) => format_reply_payload(&quote, &raw),
            None => raw,
        };
        self.input.update(cx, |state, cx| state.clean(window, cx));
        self.slash_dismissed = None;
        self.slash_index = 0;
        if let Some(handler) = self.on_draft_change.clone() {
            handler(String::new(), window, cx);
        }
        if self.running && self.busy_send == BusySend::Interrupt {
            self.interrupt(window, cx);
        }
        if let Some(handler) = self.on_send_with_attachments.clone() {
            handler(body, window, cx);
        } else {
            (self.on_send)(body, window, cx);
        }
        cx.notify();
    }

    fn handle_enter(
        &mut self,
        secondary: bool,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let should_submit = if self.send_with_cmd_enter {
            secondary
        } else {
            !shift
        };
        if !should_submit {
            return;
        }
        if self.apply_slash_selection(window, cx) {
            return;
        }
        self.submit(window, cx);
    }

    fn handle_input_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.input.read(cx).value().to_string();
        if let Some(dismissed) = &self.slash_dismissed
            && dismissed != &value
        {
            self.slash_dismissed = None;
        }
        if slash_query(&value).is_some()
            && self.commands.is_empty()
            && let Some(handler) = self.on_open_commands.clone()
        {
            handler(window, cx);
        }
        self.slash_index = 0;
        if let Some(handler) = self.on_draft_change.clone() {
            handler(value, window, cx);
        }
        cx.notify();
    }

    fn toggle_model_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attach_menu_open = false;
        if self.model_menu.take().is_some() {
            self.focus(window, cx);
            cx.notify();
            return;
        }
        if let Some(handler) = self.on_open_models.clone() {
            handler(window, cx);
        }
        let entity = cx.entity();
        let on_pick: PickModelHandler = match self.on_pick_model.clone() {
            Some(handler) => handler,
            None => Rc::new(|_, _, _, _| {}),
        };
        let on_close: ClickHandler = Rc::new(move |window, cx| {
            entity.update(cx, |this, cx| {
                this.model_menu = None;
                this.focus(window, cx);
                cx.notify();
            });
        });
        let models = self.models.clone();
        let current = self.model.clone();
        let appearance = self.appearance;
        self.model_menu =
            Some(cx.new(|cx| {
                ModelMenu::new(models, current, appearance, on_pick, on_close, window, cx)
            }));
        cx.notify();
    }

    fn toggle_attach_menu(&mut self, cx: &mut Context<Self>) {
        self.model_menu = None;
        self.attach_menu_open = !self.attach_menu_open;
        cx.notify();
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attach_menu_open = false;
        if let Some(handler) = self.on_pick_file.clone() {
            handler(window, cx);
        }
        cx.notify();
    }

    fn pick_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.attach_menu_open = false;
        if let Some(handler) = self.on_pick_image.clone() {
            handler(window, cx);
        }
        cx.notify();
    }

    fn detach(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_detach.clone() {
            handler(path, window, cx);
        }
    }

    fn interrupt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_interrupt.clone() {
            handler(window, cx);
        }
    }

    fn active_slash_matches(&self, raw_value: &str) -> Vec<usize> {
        if self.slash_dismissed.as_deref() == Some(raw_value) {
            return Vec::new();
        }
        let Some(query) = slash_query(raw_value) else {
            return Vec::new();
        };
        filter_slash_commands(&self.commands, query)
    }

    fn apply_slash_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let raw = self.input.read(cx).value().to_string();
        let matches = self.active_slash_matches(&raw);
        let Some(&idx) = matches.get(self.slash_index) else {
            return false;
        };
        self.insert_slash_command(idx, window, cx);
        true
    }

    fn insert_slash_command(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cmd) = self.commands.get(idx) else {
            return;
        };
        let inserted = format!("{} ", cmd.name);
        self.prefill(inserted.clone(), window, cx);
        if let Some(handler) = self.on_draft_change.clone() {
            handler(inserted, window, cx);
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let paste_chord = (event.keystroke.modifiers.platform || event.keystroke.modifiers.control)
            && key.eq_ignore_ascii_case("v");
        if paste_chord && self.try_paste_clipboard_attachment(window, cx) {
            cx.stop_propagation();
            return;
        }
        let raw = self.input.read(cx).value().to_string();
        let matches = self.active_slash_matches(&raw);
        if !matches.is_empty() {
            match key {
                "down" => {
                    cx.stop_propagation();
                    self.slash_index = (self.slash_index + 1) % matches.len();
                    cx.notify();
                    return;
                }
                "up" => {
                    cx.stop_propagation();
                    self.slash_index = (self.slash_index + matches.len() - 1) % matches.len();
                    cx.notify();
                    return;
                }
                "escape" => {
                    cx.stop_propagation();
                    self.slash_dismissed = Some(raw);
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }
        if key == "escape" {
            if self.attach_menu_open {
                cx.stop_propagation();
                self.attach_menu_open = false;
                cx.notify();
            } else if self.reply.take().is_some() {
                cx.stop_propagation();
                cx.notify();
            }
        }
    }

    fn try_paste_clipboard_attachment(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    if let Some(handler) = self.on_paste_image.clone() {
                        let filename = image_filename(image.format());
                        handler(filename, image.bytes().to_vec(), window, cx);
                        return true;
                    }
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    if let Some(handler) = self.on_drop_paths.clone() {
                        handler(paths.paths().to_vec(), window, cx);
                        return true;
                    }
                }
                ClipboardEntry::String(_) => {}
            }
        }
        false
    }

    fn display_model_name(&self) -> (String, bool) {
        if let Some(pending) = &self.pending_model {
            return (self.resolve_label(pending), true);
        }
        (self.resolve_label(&self.model), false)
    }

    fn resolve_label(&self, model: &str) -> String {
        if let Some(choice) = self.models.iter().find(|c| c.model == model) {
            return choice.label.clone();
        }
        short_model(model).to_owned()
    }
}

impl Composer {
    fn measure_rows(&self, text: &str, label: &str, window: &Window) -> Option<usize> {
        let capsule_w = tokens::chat_column_width(self.pane_width);
        let font = window.text_style().font();
        let run = |len: usize| TextRun {
            len,
            font: font.clone(),
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let system = window.text_system();
        let label_w = if label.is_empty() {
            0.0
        } else {
            let shaped = system.shape_line(
                SharedString::from(label.to_owned()),
                px(tokens::FONT_SIZE_XS),
                &[run(label.len())],
                None,
            );
            tokens::unzoom(shaped.width) + tokens::COMPOSER_GAP
        };
        let one_row_w = capsule_w
            - 2.0 * (tokens::COMPOSER_PAD_X + tokens::COMPOSER_GAP + tokens::COMPOSER_BUTTON_SIZE)
            - label_w;
        if !text.contains('\n') {
            let shaped = system.shape_line(
                SharedString::from(text.to_owned()),
                px(tokens::FONT_SIZE_LG),
                &[run(text.len())],
                None,
            );
            if tokens::unzoom(shaped.width) <= one_row_w {
                return None;
            }
        }
        let wrap_w = capsule_w - 2.0 * tokens::COMPOSER_TEXT_PAD_X;
        let rows = system
            .shape_text(
                SharedString::from(text.to_owned()),
                px(tokens::FONT_SIZE_LG),
                &[run(text.len())],
                Some(px(wrap_w)),
                None,
            )
            .map_or(1, |lines| {
                lines
                    .iter()
                    .map(|line| line.wrap_boundaries().len() + 1)
                    .sum()
            });
        Some(rows.clamp(1, tokens::COMPOSER_MAX_ROWS))
    }

    fn sync_soft_wrap(&mut self, soft_wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.soft_wrap == soft_wrap {
            return;
        }
        self.soft_wrap = soft_wrap;
        self.input
            .update(cx, |state, cx| state.set_soft_wrap(soft_wrap, window, cx));
    }

    fn input_field(&self, focused: bool, palette: Palette) -> InputBase {
        let input_entity = self.input.clone();
        InputBase::new("composer-input")
            .semantic_owner(self.input.entity_id())
            .role(RoleOverride::Presentational)
            .focused(focused)
            .flex_1()
            .min_w_0()
            .max_h(px(
                tokens::COMPOSER_MAX_ROWS as f32 * tokens::LINE_HEIGHT_BASE
            ))
            .text_size(px(tokens::FONT_SIZE_LG))
            .line_height(px(tokens::LINE_HEIGHT_BASE))
            .text_color(rgb(palette.text_primary))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let handle = input_entity.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            })
            .child(self.input.clone())
    }

    fn popups(&self, raw_value: &str, palette: Palette, cx: &mut Context<Self>) -> Div {
        let entity = cx.entity();
        let slash_matches = self.active_slash_matches(raw_value);
        let slash_popup = (!slash_matches.is_empty()).then(|| {
            slash_menu(
                &self.commands,
                &slash_matches,
                self.slash_index,
                palette,
                entity.clone(),
            )
        });
        let attach_popup = self.attach_menu_open.then(|| {
            attach_menu(
                self.attachments.len() < tokens::COMPOSER_MAX_ATTACHMENTS,
                palette,
                entity,
            )
        });
        let above = |d: Div| {
            d.absolute()
                .bottom_full()
                .pb(px(tokens::COMPOSER_MENU_OFFSET))
                .occlude()
        };
        div()
            .when_some(attach_popup, |d, popup| {
                d.child(above(div()).left_0().child(popup))
            })
            .when_some(self.model_menu.clone(), |d, menu| {
                d.child(above(div()).right_0().child(menu))
            })
            .when_some(slash_popup, |d, popup| {
                d.child(above(div()).left_0().right_0().child(popup))
            })
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = tokens::palette(self.appearance);
        let accent = tokens::bot_accent(self.bot_color, self.appearance);
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let raw_value = self.input.read(cx).value().to_string();
        let has_payload = !raw_value.trim().is_empty() || !self.attachments.is_empty();
        let show_stop = self.running && !has_payload;
        let (model_label, is_pending) = self.display_model_name();
        let wrapped_rows = self.measure_rows(&raw_value, &model_label, window);
        let expanded =
            wrapped_rows.is_some() || !self.attachments.is_empty() || self.reply.is_some();
        self.sync_soft_wrap(expanded, window, cx);
        self.height = expanded_height(
            expanded.then(|| wrapped_rows.unwrap_or(1)),
            !self.attachments.is_empty(),
            self.reply.is_some(),
        );
        let target_radius = if expanded {
            tokens::RADIUS_COMPOSER_WRAPPED
        } else {
            tokens::RADIUS_COMPOSER_COLLAPSED
        };

        let policy =
            Transition::new(tokens::DURATION_COMPOSER).easing(tokens::composer_spring_easing());
        let height_sample = self
            .height_motion
            .sample(self.height, policy.clone(), window, cx);
        let animated_height = height_sample.value;
        let animating_height = matches!(
            height_sample.status,
            MotionStatus::Delayed | MotionStatus::Running
        );
        let animated_radius = self
            .radius_motion
            .sample(target_radius, policy, window, cx)
            .value;
        let stop_alpha = self
            .stop_fade
            .sample(
                if show_stop { 1.0 } else { 0.0 },
                Transition::new(tokens::DURATION_STOP_MORPH).easing(Easing::EaseOut),
                window,
                cx,
            )
            .value
            .clamp(0.0, 1.0);
        let ready_alpha = self
            .ready_fade
            .sample(
                if has_payload { 1.0 } else { 0.0 },
                Transition::new(tokens::DURATION_SEND_FILL).easing(Easing::EaseOut),
                window,
                cx,
            )
            .value
            .clamp(0.0, 1.0);

        let entity = cx.entity();
        let attach_entity = entity.clone();
        let attach_btn = round_button(
            RoundButton {
                id: "composer-attach",
                label: "Attach".into(),
                size: tokens::COMPOSER_BUTTON_SIZE,
                bg: rgba(palette.bg_secondary).into(),
                hover_bg: rgba(palette.bg_secondary_hover).into(),
                border: Some(rgba(palette.border_tertiary).into()),
                shadows: Vec::new(),
                enabled: true,
            },
            icon(
                Icon::Plus,
                tokens::COMPOSER_PLUS_SIZE,
                tokens::COMPOSER_PLUS_SIZE,
                rgba(palette.icon_secondary),
            ),
            Some(Box::new(move |_, cx| {
                attach_entity.update(cx, |this, cx| this.toggle_attach_menu(cx));
            })),
            window,
            cx,
        );
        let trailing_btn = action_button(
            ActionButtonSpec {
                show_stop,
                has_payload,
                running: self.running,
                stop_alpha,
                ready_alpha,
                palette,
                accent,
            },
            entity.clone(),
            window,
            cx,
        );
        let trailing_controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(tokens::COMPOSER_GAP))
            .flex_shrink_0()
            .when(!model_label.is_empty(), |d| {
                d.child(model_trigger(
                    model_label,
                    is_pending,
                    palette,
                    entity.clone(),
                ))
            })
            .child(trailing_btn);
        let input_field = self.input_field(focused, palette);
        let reply_bar = self
            .reply
            .as_deref()
            .map(|quote| reply_banner(quote, accent, palette, entity.clone()));
        let attach_strip = (!self.attachments.is_empty())
            .then(|| attachment_strip(&self.attachments, palette, entity.clone()));

        let inside = |outer: f32| px(outer - tokens::BORDER_HAIRLINE);
        let frame = div()
            .id("composer")
            .test_support()
            .w_full()
            .min_h(px(animated_height))
            .rounded(px(animated_radius))
            .bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_secondary))
            .shadow(tokens::composer_shadows(palette))
            .occlude()
            .when(wrapped_rows.is_none(), |d| d.key_context("ComposerOneLine"))
            .capture_key_down(cx.listener(Self::handle_key_down));

        let frame = if expanded {
            frame
                .when(animating_height, |d| {
                    d.h(px(animated_height)).overflow_hidden()
                })
                .flex()
                .flex_col()
                .children(reply_bar)
                .children(attach_strip)
                .child(
                    div()
                        .id("composer-input-row")
                        .test_support()
                        .w_full()
                        .pt(inside(tokens::COMPOSER_TEXT_TOP_PAD))
                        .pb(px(tokens::COMPOSER_TEXT_ROW_GAP))
                        .px(inside(tokens::COMPOSER_TEXT_PAD_X))
                        .flex()
                        .child(input_field),
                )
                .child(
                    div()
                        .id("composer-controls-row")
                        .test_support()
                        .w_full()
                        .h(inside(tokens::COMPOSER_COLLAPSED_HEIGHT))
                        .pt(px(tokens::BORDER_HAIRLINE))
                        .flex_shrink_0()
                        .px(inside(tokens::COMPOSER_PAD_X))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(attach_btn)
                        .child(trailing_controls),
                )
        } else {
            frame
                .h(px(animated_height))
                .px(inside(tokens::COMPOSER_PAD_X))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::COMPOSER_GAP))
                .child(attach_btn)
                .child(input_field)
                .child(trailing_controls)
        };

        let container = self
            .popups(&raw_value, palette, cx)
            .relative()
            .w_full()
            .max_w(px(tokens::CHAT_COLUMN_MAX_WIDTH))
            .child(frame);

        div()
            .w_full()
            .px(px(tokens::CHAT_COLUMN_MARGIN))
            .pb(px(tokens::COMPOSER_BOTTOM_INSET))
            .flex()
            .flex_row()
            .justify_center()
            .child(container)
    }
}

struct ActionButtonSpec {
    show_stop: bool,
    has_payload: bool,
    running: bool,
    stop_alpha: f32,
    ready_alpha: f32,
    palette: Palette,
    accent: BotAccent,
}

fn action_button(
    spec: ActionButtonSpec,
    entity: Entity<Composer>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let idle_fill: Hsla = rgb(tokens::COMPOSER_SEND_IDLE_FILL).into();
    let send_bg = lerp_hsla(idle_fill, rgb(spec.accent.cta_bg).into(), spec.ready_alpha);
    let send_hover = lerp_hsla(
        idle_fill,
        rgb(spec.accent.cta_bg_hover).into(),
        spec.ready_alpha,
    );
    let arrow = Rgba::from(lerp_hsla(
        rgba(tokens::COMPOSER_SEND_IDLE_ICON).into(),
        rgb(spec.palette.text_on_primary).into(),
        spec.ready_alpha,
    ));
    let stop_bg: Hsla = rgb(spec.palette.danger_primary).into();
    let stop_hover: Hsla = rgb(spec.palette.danger_primary_hover).into();
    let bg = lerp_hsla(send_bg, stop_bg, spec.stop_alpha);
    let hover_bg = lerp_hsla(send_hover, stop_hover, spec.stop_alpha);
    let state_marker = match (spec.has_payload, spec.running) {
        (false, false) => "composer-state-send-disabled",
        (true, false) => "composer-state-send-ready",
        (false, true) => "composer-state-stop",
        (true, true) => "composer-state-send-running",
    };

    let glyph = div()
        .id(state_marker)
        .test_support()
        .relative()
        .w(px(tokens::COMPOSER_SEND_ICON_SIZE))
        .h(px(tokens::COMPOSER_SEND_ICON_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .when(spec.stop_alpha < 0.99, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(1.0 - spec.stop_alpha)
                    .child(icon(
                        Icon::ArrowUp,
                        tokens::COMPOSER_SEND_ICON_SIZE,
                        tokens::COMPOSER_SEND_ICON_SIZE,
                        arrow,
                    )),
            )
        })
        .when(spec.stop_alpha > 0.01, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(spec.stop_alpha)
                    .child(
                        div()
                            .w(px(tokens::COMPOSER_STOP_ICON_SIZE))
                            .h(px(tokens::COMPOSER_STOP_ICON_SIZE))
                            .rounded(px(tokens::COMPOSER_STOP_ICON_RADIUS))
                            .bg(rgb(spec.palette.text_on_primary)),
                    ),
            )
        });

    let (id, label, enabled) = if spec.show_stop {
        ("composer-stop", "Stop", true)
    } else {
        ("composer-send", "Send message", spec.has_payload)
    };
    let is_stop = spec.show_stop;

    round_button(
        RoundButton {
            id,
            label: label.into(),
            size: tokens::COMPOSER_BUTTON_SIZE,
            bg,
            hover_bg,
            border: (spec.ready_alpha < 0.5 && spec.stop_alpha < 0.5)
                .then(|| rgba(spec.palette.border_tertiary).into()),
            shadows: Vec::new(),
            enabled,
        },
        glyph,
        Some(Box::new(move |window, cx| {
            entity.update(cx, |this, cx| {
                if is_stop {
                    this.interrupt(window, cx);
                } else {
                    this.submit(window, cx);
                }
            });
        })),
        window,
        cx,
    )
}

fn model_trigger(
    label: String,
    pending: bool,
    palette: Palette,
    entity: Entity<Composer>,
) -> impl IntoElement {
    let text_color = if pending {
        rgba(palette.text_quaternary)
    } else {
        rgba(palette.text_tertiary)
    };
    let aria = if pending {
        format!("{label} (pending)")
    } else {
        label.clone()
    };
    div()
        .id("composer-model")
        .test_support()
        .role(Role::Button)
        .aria_label(aria)
        .cursor_pointer()
        .whitespace_nowrap()
        .text_size(px(tokens::FONT_SIZE_XS))
        .line_height(px(tokens::LINE_HEIGHT_XS))
        .text_color(text_color)
        .hover(|s| s.text_color(rgb(palette.text_primary)))
        .on_click(move |_, window, cx| {
            entity.update(cx, |this, cx| this.toggle_model_menu(window, cx));
        })
        .child(
            div()
                .id(if pending {
                    "composer-model-pending"
                } else {
                    "composer-model-label"
                })
                .test_support()
                .child(label),
        )
}

fn attach_menu(can_attach: bool, palette: Palette, entity: Entity<Composer>) -> AnyElement {
    let file_entity = entity.clone();
    let image_entity = entity;
    div()
        .id("composer-attach-menu")
        .test_support()
        .role(Role::Menu)
        .aria_label("Attach")
        .w(px(tokens::COMPOSER_MENU_WIDTH))
        .p(px(tokens::MENU_PAD - tokens::BORDER_HAIRLINE))
        .rounded(px(tokens::RADIUS_OVERLAY))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::popover_shadows(palette))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(attach_menu_row(
            "composer-attach-file",
            "Attach file",
            Icon::Paperclip,
            can_attach,
            palette,
            move |window, cx| {
                file_entity.update(cx, |this, cx| this.pick_file(window, cx));
            },
        ))
        .child(attach_menu_row(
            "composer-attach-image",
            "Attach image",
            Icon::Image,
            can_attach,
            palette,
            move |window, cx| {
                image_entity.update(cx, |this, cx| this.pick_image(window, cx));
            },
        ))
        .into_any_element()
}

fn attach_menu_row(
    id: &'static str,
    label: &'static str,
    glyph: Icon,
    enabled: bool,
    palette: Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(Role::MenuItem)
        .aria_label(label)
        .h(px(tokens::MENU_ROW_HEIGHT))
        .px(px(tokens::ROUTINE_ROW_PAD_X))
        .rounded(px(tokens::RADIUS_ROW))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(tokens::ROUTINE_ROW_GAP))
        .text_size(px(tokens::FONT_SIZE_BASE))
        .line_height(px(tokens::LINE_HEIGHT_BASE))
        .text_color(if enabled {
            rgb(palette.text_primary)
        } else {
            rgba(palette.text_quaternary)
        })
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .on_click(move |_, window, cx| on_click(window, cx))
        })
        .child(icon(
            glyph,
            tokens::ROUTINE_ICON_SIZE,
            tokens::ROUTINE_ICON_SIZE,
            rgba(palette.icon_secondary),
        ))
        .child(label)
}

fn reply_banner(
    quote: &str,
    accent: BotAccent,
    palette: Palette,
    entity: Entity<Composer>,
) -> AnyElement {
    let preview = quote.lines().next().unwrap_or(quote).trim().to_owned();
    div()
        .id("composer-reply")
        .test_support()
        .w_full()
        .pt(px(8.0))
        .px(px(tokens::COMPOSER_TEXT_PAD_X))
        .child(
            div()
                .h(px(tokens::COMPOSER_REPLY_BAR_HEIGHT))
                .px(px(8.0))
                .rounded(px(tokens::RADIUS_MD))
                .bg(rgba(palette.bg_secondary))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(2.0))
                        .h(px(14.0))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(rgb(accent.cta_bg)),
                )
                .child(
                    div()
                        .id("composer-reply-text")
                        .test_support()
                        .role(Role::Label)
                        .aria_label(preview.clone())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgba(palette.text_secondary))
                        .child(preview),
                )
                .child(
                    div()
                        .id("composer-reply-close")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Cancel reply")
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |this, cx| this.set_reply(None, cx));
                        })
                        .child(icon(Icon::Close, 10.0, 10.0, rgba(palette.icon_secondary))),
                ),
        )
        .into_any_element()
}

fn attachment_strip(
    attachments: &[Attachment],
    palette: Palette,
    entity: Entity<Composer>,
) -> AnyElement {
    div()
        .id("composer-attachments")
        .test_support()
        .w_full()
        .pt(px(8.0))
        .px(px(tokens::COMPOSER_TEXT_PAD_X))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(6.0))
        .children(attachments.iter().enumerate().map(|(index, att)| {
            let is_image = att.mime.starts_with("image/");
            let remove_path = att.path.clone();
            let remove_entity = entity.clone();
            let leading = if is_image {
                let path = PathBuf::from(&att.path);
                let thumb = if path.is_file() {
                    img(path)
                        .w(px(tokens::COMPOSER_ATTACH_THUMB_SIZE))
                        .h(px(tokens::COMPOSER_ATTACH_THUMB_SIZE))
                        .rounded(px(tokens::RADIUS_SM))
                        .object_fit(ObjectFit::Cover)
                        .into_any_element()
                } else {
                    div()
                        .w(px(tokens::COMPOSER_ATTACH_THUMB_SIZE))
                        .h(px(tokens::COMPOSER_ATTACH_THUMB_SIZE))
                        .rounded(px(tokens::RADIUS_SM))
                        .bg(rgba(palette.bg_active))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(
                            Icon::Image,
                            tokens::ROUTINE_ICON_SIZE,
                            tokens::ROUTINE_ICON_SIZE,
                            rgba(palette.icon_secondary),
                        ))
                        .into_any_element()
                };
                div()
                    .id(("composer-attachment-thumb", index))
                    .test_support()
                    .flex_shrink_0()
                    .child(thumb)
                    .into_any_element()
            } else {
                icon(
                    Icon::Paperclip,
                    tokens::ROUTINE_ICON_SIZE,
                    tokens::ROUTINE_ICON_SIZE,
                    rgba(palette.icon_secondary),
                )
                .into_any_element()
            };

            div()
                .id(("composer-attachment", index))
                .test_support()
                .role(Role::ListItem)
                .aria_label(att.name.clone())
                .h(px(tokens::COMPOSER_ATTACH_CHIP_HEIGHT))
                .max_w(px(180.0))
                .px(px(8.0))
                .rounded(px(tokens::RADIUS_ROW))
                .bg(rgba(palette.bg_secondary))
                .border(px(tokens::BORDER_HAIRLINE))
                .border_color(rgba(palette.border_tertiary))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(leading)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgb(palette.text_primary))
                        .child(att.name.clone()),
                )
                .child(
                    div()
                        .id(("composer-attachment-remove", index))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(format!("Remove {}", att.name))
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded_full()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(palette.bg_hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, window, cx| {
                            remove_entity
                                .update(cx, |this, cx| this.detach(&remove_path, window, cx));
                        })
                        .child(icon(Icon::Close, 9.0, 9.0, rgba(palette.icon_secondary))),
                )
        }))
        .into_any_element()
}

fn slash_menu(
    commands: &[SlashCommand],
    matches: &[usize],
    selected: usize,
    palette: Palette,
    entity: Entity<Composer>,
) -> AnyElement {
    let highlighted = selected.min(matches.len().saturating_sub(1));
    div()
        .id("composer-slash-menu")
        .test_support()
        .role(Role::Menu)
        .aria_label("Slash commands")
        .w_full()
        .max_h(px(tokens::COMPOSER_SLASH_MAX_HEIGHT))
        .overflow_y_scroll()
        .p(px(tokens::MENU_PAD))
        .rounded(px(tokens::RADIUS_OVERLAY))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .shadow(tokens::popover_shadows(palette))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(matches.iter().enumerate().map(|(pos, &cmd_idx)| {
            let cmd = &commands[cmd_idx];
            let click_entity = entity.clone();
            div()
                .id(("composer-slash-item", pos))
                .test_support()
                .role(Role::MenuItem)
                .aria_label(cmd.name.clone())
                .h(px(tokens::MENU_ROW_HEIGHT))
                .px(px(tokens::ROUTINE_ROW_PAD_X))
                .rounded(px(tokens::RADIUS_ROW))
                .when(pos == highlighted, |d| d.bg(rgba(palette.bg_active)))
                .hover(|s| s.bg(rgba(palette.bg_hover)))
                .cursor_pointer()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(tokens::ROUTINE_ROW_GAP))
                .on_click(move |_, window, cx| {
                    click_entity.update(cx, |this, cx| {
                        this.insert_slash_command(cmd_idx, window, cx);
                    });
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(tokens::FONT_SIZE_SM))
                        .line_height(px(tokens::LINE_HEIGHT_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child(cmd.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(tokens::FONT_SIZE_XS))
                        .line_height(px(tokens::LINE_HEIGHT_XS))
                        .text_color(rgba(palette.text_secondary))
                        .child(cmd.description.clone()),
                )
        }))
        .into_any_element()
}

fn expanded_height(text_rows: Option<usize>, has_attachments: bool, has_reply: bool) -> f32 {
    let Some(rows) = text_rows else {
        return tokens::COMPOSER_COLLAPSED_HEIGHT;
    };
    let extra_reply = if has_reply {
        tokens::COMPOSER_REPLY_BAR_HEIGHT + 8.0
    } else {
        0.0
    };
    let extra_attach = if has_attachments {
        tokens::COMPOSER_ATTACH_CHIP_HEIGHT + 8.0
    } else {
        0.0
    };
    tokens::COMPOSER_TEXT_TOP_PAD
        + rows as f32 * tokens::LINE_HEIGHT_BASE
        + tokens::COMPOSER_TEXT_ROW_GAP
        + tokens::COMPOSER_COLLAPSED_HEIGHT
        + extra_reply
        + extra_attach
}

fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t <= 0.001 {
        return a;
    }
    if t >= 0.999 {
        return b;
    }
    let ra = Rgba::from(a);
    let rb = Rgba::from(b);
    Rgba {
        r: ra.r + (rb.r - ra.r) * t,
        g: ra.g + (rb.g - ra.g) * t,
        b: ra.b + (rb.b - ra.b) * t,
        a: ra.a + (rb.a - ra.a) * t,
    }
    .into()
}

fn end_position(text: &str) -> Position {
    let line = text.bytes().filter(|&b| b == b'\n').count() as u32;
    let col = text
        .rsplit('\n')
        .next()
        .map_or(0, |tail| tail.chars().count()) as u32;
    Position::new(line, col)
}

fn slash_query(value: &str) -> Option<&str> {
    let rest = value.strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

fn filter_slash_commands(commands: &[SlashCommand], query: &str) -> Vec<usize> {
    let lower = query.to_ascii_lowercase();
    commands
        .iter()
        .enumerate()
        .filter(|(_, cmd)| {
            if lower.is_empty() {
                return true;
            }
            let bare = cmd.name.strip_prefix('/').unwrap_or(&cmd.name);
            bare.to_ascii_lowercase().contains(&lower)
                || cmd.description.to_ascii_lowercase().contains(&lower)
        })
        .take(MAX_SLASH_ITEMS)
        .map(|(idx, _)| idx)
        .collect()
}

pub(crate) fn format_reply_payload(quote: &str, text: &str) -> String {
    let quoted = quote
        .lines()
        .map(|line| format!("> {}", line.trim()))
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        quoted
    } else {
        format!("{quoted}\n\n{text}")
    }
}

fn image_filename(format: ImageFormat) -> String {
    let ext = match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
        ImageFormat::Svg => "svg",
        ImageFormat::Ico => "ico",
        ImageFormat::Pnm => "pnm",
    };
    format!("pasted.{ext}")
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

fn editor_style(appearance: Appearance) -> InputEditorStyle {
    let palette = tokens::palette(appearance);
    InputEditorStyle {
        foreground: rgb(palette.text_primary).into(),
        muted_foreground: rgba(palette.text_quaternary).into(),
        background: transparent_black(),
        border: transparent_black(),
        selection: rgba(palette.accent_selection).into(),
        caret: rgb(palette.text_primary).into(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        end_position, filter_slash_commands, format_reply_payload, short_model, slash_query,
    };
    use hermes_core::SlashCommand;

    #[test]
    fn short_model_takes_last_path_segment() {
        assert_eq!(short_model("anthropic/claude-sonnet-4"), "claude-sonnet-4");
        assert_eq!(short_model("openrouter/openai/gpt-5"), "gpt-5");
        assert_eq!(short_model("fake-model"), "fake-model");
        assert_eq!(short_model("provider/model/"), "model");
        assert_eq!(short_model("  "), "");
    }

    #[test]
    fn reply_payload_formats_markdown_blockquote() {
        assert_eq!(
            format_reply_payload("line 1\nline 2", "my reply"),
            "> line 1\n> line 2\n\nmy reply"
        );
        assert_eq!(format_reply_payload("quoted", ""), "> quoted");
    }

    #[test]
    fn slash_query_and_filter_match_prefix_only() {
        assert_eq!(slash_query("/"), Some(""));
        assert_eq!(slash_query("/he"), Some("he"));
        assert_eq!(slash_query("/help arg"), None);
        assert_eq!(slash_query("hello /help"), None);

        let commands = vec![
            SlashCommand {
                name: "/help".to_owned(),
                description: "Show help".to_owned(),
                category: "Info".to_owned(),
            },
            SlashCommand {
                name: "/new".to_owned(),
                description: "Start fresh".to_owned(),
                category: "Session".to_owned(),
            },
        ];
        assert_eq!(filter_slash_commands(&commands, "he"), vec![0]);
        assert_eq!(filter_slash_commands(&commands, ""), vec![0, 1]);
    }

    #[test]
    fn end_position_points_to_tail_of_single_and_multiline_text() {
        let single = end_position("Set up a routine: ");
        assert_eq!((single.line, single.character), (0, 18));
        let multi = end_position("first\nsecond");
        assert_eq!((multi.line, multi.character), (1, 6));
    }
}

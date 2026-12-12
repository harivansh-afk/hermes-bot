use gpui_kit::{
    Animation, AnimationExt, Bounds, ElementId, Hsla, IntoElement, Styled, canvas, fill, point,
    rgb, rgba, size,
};

use crate::tokens::{self, Palette, px};

pub(crate) trait PopoverSurface: Styled {
    fn popover_enter(self, id: impl Into<ElementId>) -> impl IntoElement
    where
        Self: IntoElement + 'static,
    {
        self.with_animation(id, Animation::new(tokens::DURATION_POPOVER), |el, t| {
            el.opacity(1.0 - (1.0 - t).powi(3))
        })
    }

    fn popover_surface(self, palette: Palette) -> Self {
        self.bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_HAIRLINE))
            .border_color(rgba(palette.border_secondary))
            .shadow(tokens::popover_shadows(palette))
    }
}

impl<E: Styled> PopoverSurface for E {}

pub(crate) enum Fade {
    Top,
    Bottom,
}

pub(crate) fn vertical_fade(color: u32, edge: Fade) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let rows = f32::from(bounds.size.height).ceil();
            let pane: Hsla = rgb(color).into();
            for row in 0..rows as usize {
                let top = bounds.top() + gpui_kit::px(row as f32);
                let strip = Bounds::new(
                    point(bounds.left(), top),
                    size(bounds.size.width, gpui_kit::px(1.0)),
                );
                let t = (row as f32 + 0.5) / rows;
                let alpha = match edge {
                    Fade::Top => 1.0 - t,
                    Fade::Bottom => t,
                };
                window.paint_quad(fill(strip, pane.opacity(alpha)));
            }
        },
    )
    .size_full()
}

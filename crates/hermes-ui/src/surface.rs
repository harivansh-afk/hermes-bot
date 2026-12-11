use gpui_kit::{Styled, rgb, rgba};

use crate::tokens::{self, Palette, px};

pub(crate) trait PopoverSurface: Styled {
    fn popover_surface(self, palette: Palette) -> Self {
        self.bg(rgb(palette.bg_elevated))
            .border(px(tokens::BORDER_CONTROL))
            .border_color(rgba(palette.border_secondary))
            .shadow(tokens::popover_shadows(palette))
    }
}

impl<E: Styled> PopoverSurface for E {}

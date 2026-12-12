use gpui_kit::{prelude::FluentBuilder as _, *};

use crate::tokens::{self, Palette, px};

const MAX_DEPTH: usize = 12;
const MAX_BYTES: usize = 1024;
const DISPLAY_SIZE: f32 = 18.0;

pub(super) fn render(tex: &str, closed: bool, palette: Palette) -> AnyElement {
    let content = match typeset(tex, closed, palette.text_primary) {
        Some(row) => row.id("block-math-formula").test_support(),
        None => div()
            .id("block-math-tex")
            .test_support()
            .font_family("Menlo")
            .text_size(px(tokens::FONT_SIZE_SM))
            .line_height(px(tokens::LINE_HEIGHT_SM))
            .child(tex.to_owned()),
    };
    div()
        .id("block-math")
        .test_support()
        .w_full()
        .rounded(px(tokens::RADIUS_ROW))
        .bg(rgb(palette.bg_elevated))
        .border(px(tokens::BORDER_HAIRLINE))
        .border_color(rgba(palette.border_secondary))
        .text_color(rgb(palette.text_primary))
        .px(px(tokens::CODE_PAD_X))
        .py(px(tokens::CODE_PAD_Y))
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .flex()
        .child(
            content
                .role(Role::Group)
                .aria_label(tex.to_owned())
                .flex_shrink_0()
                .min_w_full()
                .justify_center()
                .whitespace_nowrap(),
        )
        .into_any_element()
}

fn typeset(tex: &str, closed: bool, ink: u32) -> Option<Div> {
    if !closed || tex.len() > MAX_BYTES {
        return None;
    }
    let mut parser = Parser { rest: tex, ink };
    let formula = parser.row(DISPLAY_SIZE, 0)?;
    parser.rest.is_empty().then_some(formula)
}

struct Parser<'a> {
    rest: &'a str,
    ink: u32,
}

impl Parser<'_> {
    fn row(&mut self, size: f32, depth: usize) -> Option<Div> {
        let mut row = div().flex().items_center();
        let mut empty = true;
        while !self.rest.trim_start().is_empty() && !self.rest.trim_start().starts_with('}') {
            let base = self.atom(size, depth)?;
            row = row.child(base);
            if self.rest.trim_start().starts_with(['^', '_']) {
                row = row.child(self.scripts((size * 0.7).max(10.0), depth + 1)?);
            }
            empty = false;
        }
        self.rest = self.rest.trim_start();
        (!empty).then_some(row)
    }

    fn scripts(&mut self, size: f32, depth: usize) -> Option<Div> {
        let (mut upper, mut lower) = (None, None);
        while self.rest.trim_start().starts_with(['^', '_']) {
            let slot = match self.next()? {
                '^' => &mut upper,
                _ => &mut lower,
            };
            if slot.is_some() {
                return None;
            }
            *slot = Some(self.atom(size, depth)?);
        }
        let line = || div().min_h(px(size * 1.2)).flex().items_center();
        Some(
            div()
                .flex()
                .flex_col()
                .child(line().children(upper))
                .child(line().children(lower)),
        )
    }

    fn next(&mut self) -> Option<char> {
        let mut chars = self.rest.trim_start().chars();
        let c = chars.next()?;
        self.rest = chars.as_str();
        Some(c)
    }

    fn atom(&mut self, size: f32, depth: usize) -> Option<Div> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let c = self.next()?;
        match c {
            '{' => {
                let group = self.row(size, depth + 1)?;
                self.rest = self.rest.strip_prefix('}')?;
                Some(group)
            }
            '\\' => self.command(size, depth + 1),
            '}' | '_' | '^' | '&' | '$' | '#' | '%' | '~' => None,
            '-' => Some(glyph("−", size)),
            _ => Some(glyph(&c.to_string(), size).when(c.is_alphabetic(), |d| d.italic())),
        }
    }

    fn command(&mut self, size: f32, depth: usize) -> Option<Div> {
        let len = self
            .rest
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        let (name, rest) = self.rest.split_at(len);
        self.rest = rest;
        match name {
            "frac" | "dfrac" => self.fraction(size, depth),
            "sqrt" if !self.rest.trim_start().starts_with('[') => {
                let body = self.atom(size, depth)?;
                Some(
                    div()
                        .flex()
                        .items_center()
                        .child(glyph("√", size * 1.25))
                        .child(
                            div()
                                .border_t(px(1.0))
                                .border_color(rgb(self.ink))
                                .child(body),
                        ),
                )
            }
            "" => match self.next()? {
                ',' | ';' | ':' => Some(div().w(px(size * 0.2))),
                c @ ('{' | '}' | '%' | '$' | '_') => Some(glyph(&c.to_string(), size)),
                _ => None,
            },
            _ => named_glyph(name, size),
        }
    }

    fn fraction(&mut self, size: f32, depth: usize) -> Option<Div> {
        let part = (size * 0.9).max(10.0);
        let numerator = self.atom(part, depth)?;
        let denominator = self.atom(part, depth)?;
        let line = || div().flex().justify_center().px(px(3.0));
        Some(
            div()
                .flex()
                .flex_col()
                .child(
                    line()
                        .border_b(px(1.0))
                        .border_color(rgb(self.ink))
                        .child(numerator),
                )
                .child(line().child(denominator)),
        )
    }
}

fn named_glyph(name: &str, size: f32) -> Option<Div> {
    match name {
        "sum" => Some(glyph("∑", size * 1.5)),
        "prod" => Some(glyph("∏", size * 1.5)),
        "int" => Some(glyph("∫", size * 1.5)),
        "sin" | "cos" | "tan" | "log" | "ln" | "lim" | "exp" => Some(glyph(name, size)),
        _ => Some(glyph(symbol(name)?, size)),
    }
}

fn glyph(text: &str, size: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.2))
        .when(
            matches!(
                text,
                "=" | "+" | "−" | "×" | "±" | "≤" | "≥" | "≠" | "≈" | "→"
            ),
            |d| d.px(px(size * 0.15)),
        )
        .child(text.to_owned())
}

fn symbol(name: &str) -> Option<&'static str> {
    const SYMBOLS: &[(&str, &str)] = &[
        ("alpha", "α"),
        ("beta", "β"),
        ("gamma", "γ"),
        ("delta", "δ"),
        ("epsilon", "ϵ"),
        ("varepsilon", "ε"),
        ("zeta", "ζ"),
        ("eta", "η"),
        ("theta", "θ"),
        ("iota", "ι"),
        ("kappa", "κ"),
        ("lambda", "λ"),
        ("mu", "μ"),
        ("nu", "ν"),
        ("xi", "ξ"),
        ("pi", "π"),
        ("rho", "ρ"),
        ("sigma", "σ"),
        ("tau", "τ"),
        ("upsilon", "υ"),
        ("phi", "ϕ"),
        ("varphi", "φ"),
        ("chi", "χ"),
        ("psi", "ψ"),
        ("omega", "ω"),
        ("Gamma", "Γ"),
        ("Delta", "Δ"),
        ("Theta", "Θ"),
        ("Lambda", "Λ"),
        ("Xi", "Ξ"),
        ("Pi", "Π"),
        ("Sigma", "Σ"),
        ("Upsilon", "Υ"),
        ("Phi", "Φ"),
        ("Psi", "Ψ"),
        ("Omega", "Ω"),
        ("cdot", "⋅"),
        ("times", "×"),
        ("pm", "±"),
        ("div", "÷"),
        ("le", "≤"),
        ("leq", "≤"),
        ("ge", "≥"),
        ("geq", "≥"),
        ("ne", "≠"),
        ("neq", "≠"),
        ("approx", "≈"),
        ("equiv", "≡"),
        ("to", "→"),
        ("rightarrow", "→"),
        ("infty", "∞"),
        ("partial", "∂"),
        ("nabla", "∇"),
        ("in", "∈"),
        ("forall", "∀"),
        ("exists", "∃"),
        ("ldots", "…"),
        ("cdots", "⋯"),
    ];
    SYMBOLS
        .iter()
        .find_map(|&(key, value)| (key == name).then_some(value))
}

use std::array::from_fn;
use std::f64::consts::PI;

type V3 = [f64; 3];

const HEAD: V3 = [384.0, 848.0, 640.0];
const EYE_APART: f64 = 0.3;
const EYE_HALF: f64 = 0.132;
const EYE_WIDE: f64 = 0.128;
const DOTS: u32 = 36;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DockIcon {
    pub color: DockColor,
    pub body: DockBody,
    pub edge: DockEdge,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DockColor {
    #[default]
    Black,
    Blue,
    White,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DockBody {
    #[default]
    Halftone,
    Solid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DockEdge {
    #[default]
    Plain,
    Perforated {
        border: bool,
    },
}

impl DockIcon {
    pub fn svg(self, px: u32) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-128 -128 1280 1280" width="{px}" height="{px}">{}</svg>"#,
            self.draw(px)
        )
    }

    fn draw(self, px: u32) -> String {
        let (ground, ink) = match self.color {
            DockColor::Black => ("#0b0b0b", "#ffffff"),
            DockColor::Blue => ("#0000f2", "#f2f2f2"),
            DockColor::White => ("#f2f2f2", "#0000f2"),
        };
        let edge = ring(512.0);
        let shape = path_of(&edge);
        let perforated = matches!(self.edge, DockEdge::Perforated { .. });
        let framed = self.edge == DockEdge::Perforated { border: true };
        let outer = if perforated {
            let fill = if framed { ink } else { ground };
            format!(
                r##"<mask id="edge"><path d="{shape}" fill="#fff"/><g fill="#000">{}</g></mask><path d="{shape}" fill="{fill}" mask="url(#edge)"/>"##,
                bites(&edge)
            )
        } else {
            format!(r#"<path d="{shape}" fill="{ground}"/>"#)
        };
        let field = if framed {
            format!(r#"<path d="{}" fill="{ground}"/>"#, path_of(&ring(446.0)))
        } else {
            String::new()
        };
        let mask = if perforated {
            r#" mask="url(#edge)""#
        } else {
            ""
        };
        let dots = match self.body {
            DockBody::Halftone => density(px),
            DockBody::Solid => 0,
        };
        format!(
            r#"{outer}{field}<clipPath id="shape"><path d="{shape}"/></clipPath><g clip-path="url(#shape)"{mask}>{}</g>"#,
            body(ink, dots, framed)
        )
    }
}

fn density(px: u32) -> u32 {
    let dots = f64::from(DOTS);
    match px {
        96.. => DOTS,
        48.. => (dots * 0.56).round() as u32,
        28.. => (dots * 0.31).round() as u32,
        _ => 0,
    }
}

fn body(ink: &str, dots: u32, flat: bool) -> String {
    let axes = Axes::new();
    let mask = format!(
        r##"<mask id="eyes" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024"><rect width="1024" height="1024" fill="#fff"/><path d="{}" fill="#000"/></mask>"##,
        axes.eyes()
    );
    let [cx, cy, r] = HEAD;
    if dots == 0 && flat {
        return format!(
            r#"{mask}<circle cx="{cx}" cy="{cy}" r="{r}" fill="{ink}" mask="url(#eyes)"/>"#
        );
    }
    if dots == 0 {
        return format!(
            r#"{mask}<radialGradient id="glow" gradientUnits="userSpaceOnUse" cx="{}" cy="{}" r="{}"><stop offset="0" stop-color="{ink}"/><stop offset=".4" stop-color="{ink}" stop-opacity=".95"/><stop offset="1" stop-color="{ink}" stop-opacity=".6"/></radialGradient><circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#glow)" mask="url(#eyes)"/>"#,
            fixed(cx + r * axes.fwd[0], 0),
            fixed(cy + r * axes.fwd[1], 0),
            r * 1.45
        );
    }
    format!(
        r#"{mask}<g mask="url(#eyes)" fill="{ink}">{}</g>"#,
        axes.halftone(1310.0 / f64::from(dots))
    )
}

struct Axes {
    fwd: V3,
    side: V3,
    up: V3,
}

impl Axes {
    fn new() -> Self {
        let fwd = unit([0.343, -0.474, 0.81]);
        let side = unit(cross(cross(fwd, [0.773, -0.349, -0.529]), fwd));
        Self {
            fwd,
            side,
            up: cross(fwd, side),
        }
    }

    fn eyes(&self) -> String {
        let (c, k) = (EYE_APART.cos(), EYE_APART.sin());
        let mut d = String::new();
        for side in [-1.0, 1.0] {
            let at: V3 = from_fn(|i| c * self.fwd[i] + side * k * self.side[i]);
            let across: V3 = from_fn(|i| c * self.side[i] - side * k * self.fwd[i]);
            for i in 0..64 {
                let top = i < 32;
                let (turn, half) = if top {
                    (0.0, EYE_HALF)
                } else {
                    (1.0, -EYE_HALF)
                };
                let t = (f64::from(i % 32) / 31.0 + turn) * PI;
                let x = EYE_WIDE * t.cos();
                let y = half + EYE_WIDE * t.sin();
                let far = hypot(&[x, y]);
                let p: V3 = from_fn(|j| {
                    far.cos() * at[j] + (far.sin() / far) * (x * across[j] + y * self.up[j])
                });
                let pen = if i == 0 { 'M' } else { 'L' };
                d += &format!(
                    "{pen}{} {}",
                    fixed(HEAD[0] + HEAD[2] * p[0], 1),
                    fixed(HEAD[1] + HEAD[2] * p[1], 1)
                );
            }
            d.push('Z');
        }
        d
    }

    fn lit(&self, x: f64, y: f64) -> f64 {
        let nx = (x - HEAD[0]) / HEAD[2];
        let ny = (y - HEAD[1]) / HEAD[2];
        let nz2 = 1.0 - nx * nx - ny * ny;
        if nz2 < 0.0 {
            return 0.0;
        }
        (nx * self.fwd[0] + ny * self.fwd[1] + nz2.sqrt() * self.fwd[2]).max(0.0)
    }

    fn halftone(&self, cell: f64) -> String {
        let mut dots = String::new();
        let mut y = cell / 2.0;
        while y < 1024.0 + cell {
            let mut x = cell / 2.0;
            while x < 1024.0 + cell {
                let lit = self.lit(x, y);
                let rim = ((HEAD[2] - hypot(&[x - HEAD[0], y - HEAD[1]])) / cell).min(1.0);
                if rim > 0.15 {
                    dots += &format!(
                        r#"<circle cx="{}" cy="{}" r="{}"/>"#,
                        fixed(x, 1),
                        fixed(y, 1),
                        fixed(cell * rim * (0.12 + 0.38 * lit.powf(1.4)), 2)
                    );
                }
                x += cell;
            }
            y += cell;
        }
        dots
    }
}

fn ring(half: f64) -> Vec<[f64; 2]> {
    (0..256)
        .map(|i| {
            let a = (f64::from(i) / 256.0) * PI * 2.0;
            let (c, k) = (a.cos(), a.sin());
            [
                512.0 + half * c.signum() * c.abs().powf(0.4),
                512.0 + half * k.signum() * k.abs().powf(0.4),
            ]
        })
        .collect()
}

fn path_of(points: &[[f64; 2]]) -> String {
    let mut d = String::new();
    for (i, [x, y]) in points.iter().enumerate() {
        let pen = if i == 0 { 'M' } else { 'L' };
        d += &format!("{pen}{} {}", fixed(*x, 1), fixed(*y, 1));
    }
    d.push('Z');
    d
}

fn bites(edge: &[[f64; 2]]) -> String {
    let next = |i: usize| edge[(i + 1) % edge.len()];
    let lens: Vec<f64> = edge
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let q = next(i);
            hypot(&[q[0] - p[0], q[1] - p[1]])
        })
        .collect();
    let total: f64 = lens.iter().sum();
    let step = total / (total / 80.0).round();
    let (mut out, mut at, mut mark) = (String::new(), 0.0, step / 2.0);
    for (i, p) in edge.iter().enumerate() {
        let q = next(i);
        while mark < at + lens[i] {
            let k = (mark - at) / lens[i];
            out += &format!(
                r#"<circle cx="{}" cy="{}" r="26"/>"#,
                fixed(p[0] + (q[0] - p[0]) * k, 1),
                fixed(p[1] + (q[1] - p[1]) * k, 1)
            );
            mark += step;
        }
        at += lens[i];
    }
    out
}

fn unit(v: V3) -> V3 {
    let length = hypot(&v);
    v.map(|k| k / length)
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn hypot(values: &[f64]) -> f64 {
    let max = values.iter().fold(0.0_f64, |max, v| max.max(v.abs()));
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut compensation) = (0.0, 0.0);
    for v in values {
        let n = v.abs() / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

fn fixed(value: f64, digits: usize) -> String {
    let scale = 10.0_f64.powi(digits as i32);
    let scaled = value.abs() * scale;
    let tie = scaled.fract() == 0.5 && value.abs().mul_add(scale, -scaled) == 0.0;
    let rounded = if tie {
        value.signum() * scaled.ceil() / scale
    } else {
        value
    };
    format!("{rounded:.digits$}")
}

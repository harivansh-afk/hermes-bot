use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use crate::types::{Cubic, Outline, Shape, Vec2};

const SAMPLES: usize = 56;
const BASE_HALF_EXTENT: f32 = 0.41;
const CENTER: f32 = 0.5;
const TWO_THIRDS: f32 = 2.0 / 3.0;

pub(crate) struct ShapeSpec {
    pub(crate) outline: Outline,
    pub(crate) eye_anchor: Vec2,
    pub(crate) eye_scale: f32,
    pub(crate) tilt_scale: f32,
}

pub(crate) fn base_shape(shape: Shape) -> ShapeSpec {
    match shape {
        Shape::Blob => smooth_spec(sample_blob(), Vec2::new(0.50, 0.49), 1.0, 0.72),
        Shape::Pebble => smooth_spec(sample_pebble(), Vec2::new(0.50, 0.50), 0.98, 0.72),
        Shape::Bean => smooth_spec(sample_bean(), Vec2::new(0.50, 0.44), 0.88, 0.90),
        Shape::Egg => smooth_spec(sample_egg(), Vec2::new(0.50, 0.52), 0.92, 0.88),
        Shape::Squircle => smooth_spec(
            sample_superellipse(1.0, 1.0, 3.6),
            Vec2::new(0.50, 0.49),
            1.0,
            1.0,
        ),
        Shape::Tablet => smooth_spec(
            sample_horizontal_stadium(1.12, 0.72),
            Vec2::new(0.50, 0.50),
            0.90,
            1.0,
        ),
        Shape::Capsule => smooth_spec(
            sample_vertical_stadium(0.70, 1.06),
            Vec2::new(0.50, 0.47),
            0.84,
            0.95,
        ),
        Shape::Cylinder => smooth_spec(
            sample_superellipse(0.78, 1.04, 5.5),
            Vec2::new(0.50, 0.48),
            0.90,
            0.95,
        ),
        Shape::Hex => poly_spec(
            &regular_polygon(6, -FRAC_PI_2),
            0.18,
            Vec2::new(0.50, 0.50),
            0.94,
            1.0,
        ),
        Shape::Gem => poly_spec(&gem_vertices(), 0.14, Vec2::new(0.50, 0.45), 0.88, 1.0),
        Shape::Crystal => poly_spec(&crystal_vertices(), 0.12, Vec2::new(0.50, 0.50), 0.80, 1.0),
        Shape::Wedge => poly_spec(&wedge_vertices(), 0.26, Vec2::new(0.50, 0.58), 0.82, 0.55),
        Shape::Shield => poly_spec(&shield_vertices(), 0.18, Vec2::new(0.50, 0.46), 0.92, 0.92),
        Shape::Dome => smooth_spec(sample_dome(), Vec2::new(0.50, 0.54), 0.94, 0.90),
        Shape::Arch => smooth_spec(sample_arch(), Vec2::new(0.50, 0.52), 0.86, 0.95),
        Shape::Cloud => smooth_spec(sample_cloud(), Vec2::new(0.50, 0.54), 0.88, 0.92),
        Shape::Teardrop => smooth_spec(sample_teardrop(), Vec2::new(0.50, 0.57), 0.88, 0.85),
        Shape::Leaf => smooth_spec(sample_leaf(), Vec2::new(0.50, 0.50), 0.78, 0.90),
        Shape::Square => poly_spec(&square_vertices(), 0.22, Vec2::new(0.50, 0.49), 0.98, 1.0),
        Shape::Sparkle => smooth_spec(sample_sparkle(), Vec2::new(0.50, 0.50), 0.78, 0.92),
        Shape::Clover => smooth_spec(sample_clover(), Vec2::new(0.50, 0.50), 0.88, 0.92),
        Shape::Flower => smooth_spec(sample_flower(), Vec2::new(0.50, 0.50), 0.88, 0.92),
        Shape::Heart => smooth_spec(sample_heart(), Vec2::new(0.50, 0.47), 0.86, 0.60),
        Shape::House => poly_spec(&house_vertices(), 0.16, Vec2::new(0.50, 0.56), 0.90, 0.95),
        Shape::Star => smooth_spec(sample_star(), Vec2::new(0.50, 0.52), 0.78, 0.92),
    }
}

fn smooth_spec(raw: Vec<Vec2>, eye_anchor: Vec2, eye_scale: f32, tilt_scale: f32) -> ShapeSpec {
    let pts = normalize_cw(raw);
    let outline = catmull_rom_closed(&pts);
    ShapeSpec {
        outline,
        eye_anchor,
        eye_scale,
        tilt_scale,
    }
}

fn poly_spec(
    verts: &[Vec2],
    corner_fraction: f32,
    eye_anchor: Vec2,
    eye_scale: f32,
    tilt_scale: f32,
) -> ShapeSpec {
    let pts = normalize_cw(verts.to_vec());
    let outline = rounded_polygon_outline(&pts, corner_fraction);
    ShapeSpec {
        outline,
        eye_anchor,
        eye_scale,
        tilt_scale,
    }
}

fn sample_parametric(f: impl Fn(f32) -> Vec2) -> Vec<Vec2> {
    (0..SAMPLES)
        .map(|i| f(TAU * (i as f32) / (SAMPLES as f32)))
        .collect()
}

fn sample_blob() -> Vec<Vec2> {
    sample_parametric(|t| {
        let r = 1.0 + 0.042 * (3.0 * t + 0.6).sin() + 0.024 * (2.0 * t - 0.8).cos();
        Vec2::new(r * t.cos(), r * t.sin())
    })
}

fn sample_pebble() -> Vec<Vec2> {
    sample_parametric(|t| {
        let r = 1.0 + 0.055 * (2.0 * t + 0.7).sin() + 0.04 * (3.0 * t - 0.4).cos();
        Vec2::new(1.08 * r * t.cos(), 0.90 * r * t.sin())
    })
}

fn sample_bean() -> Vec<Vec2> {
    let rot = -0.16_f32;
    let cr = rot.cos();
    let sr = rot.sin();
    sample_parametric(|t| {
        let c = t.cos();
        let s = t.sin();
        let indent = 0.44 * s.max(0.0).powi(4);
        let lx = 1.08 * c;
        let ly = 0.78 * s - indent;
        Vec2::new(lx * cr - ly * sr, lx * sr + ly * cr)
    })
}

fn sample_egg() -> Vec<Vec2> {
    sample_parametric(|t| {
        let s = t.sin();
        let width = 0.84 * (1.0 + 0.16 * s);
        Vec2::new(width * t.cos(), 1.04 * s)
    })
}

fn sample_superellipse(rx: f32, ry: f32, exp: f32) -> Vec<Vec2> {
    let power = 2.0 / exp;
    sample_parametric(|t| {
        let c = t.cos();
        let s = t.sin();
        Vec2::new(
            rx * c.signum() * c.abs().powf(power),
            ry * s.signum() * s.abs().powf(power),
        )
    })
}

fn sample_vertical_stadium(rx: f32, ry: f32) -> Vec<Vec2> {
    let straight = (ry - rx).max(0.0);
    let mut pts = Vec::with_capacity(SAMPLES);
    let half = SAMPLES / 2;
    for i in 0..half {
        let angle = PI + PI * (i as f32) / ((half - 1) as f32);
        pts.push(Vec2::new(rx * angle.cos(), -straight + rx * angle.sin()));
    }
    for i in 0..half {
        let angle = PI * (i as f32) / ((half - 1) as f32);
        pts.push(Vec2::new(rx * angle.cos(), straight + rx * angle.sin()));
    }
    pts
}

fn sample_horizontal_stadium(rx: f32, ry: f32) -> Vec<Vec2> {
    let straight = (rx - ry).max(0.0);
    let mut pts = Vec::with_capacity(SAMPLES);
    let half = SAMPLES / 2;
    for i in 0..half {
        let angle = -FRAC_PI_2 + PI * (i as f32) / ((half - 1) as f32);
        pts.push(Vec2::new(straight + ry * angle.cos(), ry * angle.sin()));
    }
    for i in 0..half {
        let angle = FRAC_PI_2 + PI * (i as f32) / ((half - 1) as f32);
        pts.push(Vec2::new(-straight + ry * angle.cos(), ry * angle.sin()));
    }
    pts
}

fn sample_dome() -> Vec<Vec2> {
    let mut pts = Vec::with_capacity(SAMPLES);
    let arc_count = 36;
    for i in 0..=arc_count {
        let angle = PI + PI * (i as f32) / (arc_count as f32);
        pts.push(Vec2::new(angle.cos(), 0.34 + 1.12 * angle.sin()));
    }
    let base_steps = SAMPLES - arc_count - 1;
    for i in 1..=base_steps {
        let u = (i as f32) / ((base_steps + 1) as f32);
        let x = 1.0 - 2.0 * u;
        let y = 0.34 + 0.12 * (1.0 - (x * x).powi(3));
        pts.push(Vec2::new(x, y));
    }
    pts
}

fn sample_arch() -> Vec<Vec2> {
    let rx = 0.78;
    let mut pts = Vec::with_capacity(SAMPLES);
    let arc_count = 28;
    for i in 0..=arc_count {
        let angle = PI + PI * (i as f32) / (arc_count as f32);
        pts.push(Vec2::new(rx * angle.cos(), -0.22 + rx * angle.sin()));
    }
    let side = 8;
    for i in 1..=side {
        let u = (i as f32) / (side as f32);
        pts.push(Vec2::new(rx, -0.22 + 1.18 * u));
    }
    let bottom = 11;
    for i in 1..bottom {
        let u = (i as f32) / (bottom as f32);
        pts.push(Vec2::new(rx * (1.0 - 2.0 * u), 0.96));
    }
    for i in 0..side {
        let u = (i as f32) / (side as f32);
        pts.push(Vec2::new(-rx, 0.96 - 1.18 * u));
    }
    pts
}

fn sample_cloud() -> Vec<Vec2> {
    let puffs = [
        (Vec2::new(-0.48, 0.16), 0.44),
        (Vec2::new(-0.18, -0.22), 0.52),
        (Vec2::new(0.24, -0.16), 0.46),
        (Vec2::new(0.50, 0.16), 0.42),
        (Vec2::new(-0.20, 0.18), 0.41),
        (Vec2::new(0.20, 0.18), 0.41),
    ];
    let raw = sample_circle_union(&puffs, 0.055);
    smooth_ring(raw, 1)
}

fn sample_teardrop() -> Vec<Vec2> {
    let raw = sample_parametric(|t| {
        let angle = t - FRAC_PI_2;
        let half = (angle * 0.5).sin().abs();
        let x = 0.88 * angle.sin() * (0.24 + 0.76 * half.powf(0.85));
        let tip_lift = 0.12 * (1.0 - half).powi(2);
        let y = -angle.cos() - tip_lift;
        Vec2::new(x, y)
    });
    smooth_ring(raw, 1)
}

fn sample_leaf() -> Vec<Vec2> {
    let rot = -0.55_f32;
    let cr = rot.cos();
    let sr = rot.sin();
    let raw = sample_parametric(|t| {
        let u = t.cos();
        let v = t.sin();
        let arch = (1.0 - v * v).max(0.0).powf(0.72);
        let lx = 0.70 * u.signum() * arch;
        let ly = 1.04 * v;
        Vec2::new(lx * cr - ly * sr, lx * sr + ly * cr)
    });
    smooth_ring(raw, 2)
}

fn sample_sparkle() -> Vec<Vec2> {
    sample_parametric(|t| {
        let wave = 0.5 + 0.5 * (4.0 * t).cos();
        let r = 0.64 + 0.36 * wave.powf(1.35);
        Vec2::new(r * t.cos(), r * t.sin())
    })
}

fn sample_clover() -> Vec<Vec2> {
    let lobes = [
        (Vec2::new(0.36, 0.36), 0.54),
        (Vec2::new(-0.36, 0.36), 0.54),
        (Vec2::new(-0.36, -0.36), 0.54),
        (Vec2::new(0.36, -0.36), 0.54),
    ];
    let raw = sample_circle_union(&lobes, 0.07);
    smooth_ring(raw, 1)
}

fn sample_flower() -> Vec<Vec2> {
    let mut petals = [(Vec2::ZERO, 0.0_f32); 6];
    for (i, slot) in petals.iter_mut().enumerate() {
        let angle = TAU * (i as f32) / 6.0;
        *slot = (Vec2::new(0.51 * angle.cos(), 0.51 * angle.sin()), 0.39);
    }
    let raw = sample_circle_union(&petals, 0.035);
    smooth_ring(raw, 1)
}

fn sample_heart() -> Vec<Vec2> {
    let raw = sample_parametric(|t| {
        let s = t.sin();
        let x = 16.0 * s * s * s;
        let y = -(13.0 * t.cos()
            - 4.2 * (2.0 * t).cos()
            - 1.4 * (3.0 * t).cos()
            - 0.4 * (4.0 * t).cos());
        Vec2::new(x, y.min(14.8))
    });
    smooth_ring(raw, 2)
}

fn sample_star() -> Vec<Vec2> {
    sample_parametric(|t| {
        let r = 0.77 + 0.23 * (5.0 * (t + FRAC_PI_2)).cos();
        Vec2::new(r * t.cos(), r * t.sin())
    })
}

fn sample_circle_union(circles: &[(Vec2, f32)], blend: f32) -> Vec<Vec2> {
    sample_parametric(|t| {
        let dx = t.cos();
        let dy = t.sin();
        let mut best = 0.0_f32;
        for &(center, rad) in circles {
            let proj = dx * center.x + dy * center.y;
            let disc = proj * proj - (center.x * center.x + center.y * center.y) + rad * rad;
            if disc > 0.0 {
                best = smooth_max(best, proj + disc.sqrt(), blend);
            }
        }
        Vec2::new(dx * best, dy * best)
    })
}

fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    if a == 0.0 {
        return b;
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.max(b) + h * h * k * 0.25
}

fn smooth_ring(mut pts: Vec<Vec2>, passes: usize) -> Vec<Vec2> {
    let n = pts.len();
    for _ in 0..passes {
        let prev = pts.clone();
        for i in 0..n {
            let a = prev[(i + n - 1) % n];
            let b = prev[i];
            let c = prev[(i + 1) % n];
            pts[i] = Vec2::new(
                0.22 * a.x + 0.56 * b.x + 0.22 * c.x,
                0.22 * a.y + 0.56 * b.y + 0.22 * c.y,
            );
        }
    }
    pts
}

fn regular_polygon(sides: usize, start_angle: f32) -> Vec<Vec2> {
    (0..sides)
        .map(|i| {
            let a = start_angle + TAU * (i as f32) / (sides as f32);
            Vec2::new(a.cos(), a.sin())
        })
        .collect()
}

fn square_vertices() -> Vec<Vec2> {
    regular_polygon(4, FRAC_PI_4)
}

fn gem_vertices() -> Vec<Vec2> {
    vec![
        Vec2::new(-0.56, -0.82),
        Vec2::new(0.56, -0.82),
        Vec2::new(0.98, -0.22),
        Vec2::new(0.00, 0.94),
        Vec2::new(-0.98, -0.22),
    ]
}

fn crystal_vertices() -> Vec<Vec2> {
    vec![
        Vec2::new(0.00, -1.04),
        Vec2::new(0.68, -0.44),
        Vec2::new(0.68, 0.44),
        Vec2::new(0.00, 1.04),
        Vec2::new(-0.68, 0.44),
        Vec2::new(-0.68, -0.44),
    ]
}

fn wedge_vertices() -> Vec<Vec2> {
    vec![
        Vec2::new(0.00, -0.96),
        Vec2::new(0.98, 0.80),
        Vec2::new(-0.98, 0.80),
    ]
}

fn shield_vertices() -> Vec<Vec2> {
    vec![
        Vec2::new(-0.84, -0.84),
        Vec2::new(0.00, -0.96),
        Vec2::new(0.84, -0.84),
        Vec2::new(0.84, 0.06),
        Vec2::new(0.00, 0.98),
        Vec2::new(-0.84, 0.06),
    ]
}

fn house_vertices() -> Vec<Vec2> {
    vec![
        Vec2::new(0.00, -0.96),
        Vec2::new(0.90, -0.14),
        Vec2::new(0.82, 0.88),
        Vec2::new(-0.82, 0.88),
        Vec2::new(-0.90, -0.14),
    ]
}

fn normalize_cw(mut pts: Vec<Vec2>) -> Vec<Vec2> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in &pts {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    let cx = 0.5 * (min_x + max_x);
    let cy = 0.5 * (min_y + max_y);
    let half_span = (0.5 * (max_x - min_x)).max(0.5 * (max_y - min_y)).max(1e-6);
    let scale = BASE_HALF_EXTENT / half_span;
    for p in &mut pts {
        p.x = CENTER + (p.x - cx) * scale;
        p.y = CENTER + (p.y - cy) * scale;
    }
    if signed_area(&pts) < 0.0 {
        pts.reverse();
    }
    pts
}

pub(crate) fn signed_area(pts: &[Vec2]) -> f32 {
    let n = pts.len();
    let mut sum = 0.0;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    0.5 * sum
}

fn catmull_rom_closed(pts: &[Vec2]) -> Outline {
    let n = pts.len();
    let mut segments = Vec::with_capacity(n);
    for i in 0..n {
        let p0 = pts[(i + n - 1) % n];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % n];
        let p3 = pts[(i + 2) % n];
        let c1 = Vec2::new(p1.x + (p2.x - p0.x) / 6.0, p1.y + (p2.y - p0.y) / 6.0);
        let c2 = Vec2::new(p2.x - (p3.x - p1.x) / 6.0, p2.y - (p3.y - p1.y) / 6.0);
        segments.push(Cubic { c1, c2, to: p2 });
    }
    Outline {
        start: pts[0],
        segments,
    }
}

fn rounded_polygon_outline(verts: &[Vec2], fraction: f32) -> Outline {
    let n = verts.len();
    let mut starts = Vec::with_capacity(n);
    let mut ends = Vec::with_capacity(n);
    for i in 0..n {
        let prev = verts[(i + n - 1) % n];
        let curr = verts[i];
        let next = verts[(i + 1) % n];
        starts.push(lerp_vec(curr, prev, fraction));
        ends.push(lerp_vec(curr, next, fraction));
    }
    let mut segments = Vec::with_capacity(n * 2);
    for i in 0..n {
        let v = verts[i];
        let a = starts[i];
        let b = ends[i];
        segments.push(quad_as_cubic(a, v, b));
        let next_start = starts[(i + 1) % n];
        segments.push(line_as_cubic(b, next_start));
    }
    Outline {
        start: starts[0],
        segments,
    }
}

fn lerp_vec(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn quad_as_cubic(from: Vec2, ctrl: Vec2, to: Vec2) -> Cubic {
    Cubic {
        c1: lerp_vec(from, ctrl, TWO_THIRDS),
        c2: lerp_vec(to, ctrl, TWO_THIRDS),
        to,
    }
}

fn line_as_cubic(from: Vec2, to: Vec2) -> Cubic {
    Cubic {
        c1: lerp_vec(from, to, 1.0 / 3.0),
        c2: lerp_vec(from, to, TWO_THIRDS),
        to,
    }
}

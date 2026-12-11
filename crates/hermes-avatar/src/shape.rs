use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::OnceLock;

use crate::parts::Mounts;
use crate::pose::rest_centring;
use crate::types::{Cubic, Outline, Shape, Vec2};

pub(crate) const BODY_SIZE: f32 = 0.66;
const MAX_REACH: f32 = 0.47;
const EYE_ROLL_DEG: f32 = 17.5;
const CENTER: Vec2 = Vec2::new(0.5, 0.5);
const RAYS: usize = 720;
const OUTLINE_POINTS: usize = 72;
const MARCH_STEP: f32 = 0.03;
const MARCH_LIMIT: f32 = 4.0;
const BISECT_STEPS: usize = 24;

type Sdf = fn(Vec2) -> f32;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Character {
    pub(crate) rest_roll_deg: f32,
    pub(crate) eye_roll_deg: f32,
    pub(crate) rest_look: Vec2,
    pub(crate) eye_center: Vec2,
    pub(crate) eye_size: f32,
}

#[derive(Debug)]
pub(crate) struct ShapeSpec {
    pub(crate) outline: Outline,
    pub(crate) ring: Vec<Vec2>,
    pub(crate) size: f32,
    pub(crate) character: Character,
    pub(crate) mounts: Mounts,
    pub(crate) centring: Vec2,
}

pub(crate) fn shape_spec(shape: Shape) -> &'static ShapeSpec {
    static SPECS: OnceLock<Vec<ShapeSpec>> = OnceLock::new();
    &SPECS.get_or_init(|| Shape::ALL.iter().map(|&s| build(s)).collect())[shape as usize]
}

fn build(shape: Shape) -> ShapeSpec {
    let (sdf, character) = design(shape);
    let ring = resample(&trace(sdf), OUTLINE_POINTS);
    let (ring, size) = normalize(&ring);
    let outline = catmull_rom_closed(&ring);
    ShapeSpec {
        centring: rest_centring(&outline, character),
        outline,
        mounts: Mounts::of(&ring),
        ring,
        size,
        character,
    }
}

const fn character(roll: f32, look: (f32, f32), eye_y: f32, eye_size: f32) -> Character {
    Character {
        rest_roll_deg: roll,
        eye_roll_deg: EYE_ROLL_DEG,
        rest_look: Vec2::new(look.0, look.1),
        eye_center: Vec2::new(0.0, eye_y),
        eye_size,
    }
}

fn design(shape: Shape) -> (Sdf, Character) {
    match shape {
        Shape::Blob => (
            blob,
            Character {
                eye_roll_deg: 26.5,
                ..character(22.0, (0.27, -0.18), 0.04, 1.14)
            },
        ),
        Shape::Cloud => (cloud, character(12.0, (0.22, -0.10), -0.01, 1.11)),
        Shape::Square => (square, character(20.0, (0.09, -0.03), 0.03, 1.03)),
        Shape::Sparkle => (sparkle, character(8.0, (0.12, -0.07), 0.0, 1.04)),
        Shape::Clover => (clover, character(21.0, (0.08, -0.06), -0.01, 1.01)),
        Shape::Heart => (heart, character(24.0, (0.22, -0.07), 0.03, 1.03)),
        Shape::Flower => (flower, character(21.0, (0.12, 0.0), 0.0, 1.03)),
        Shape::Teardrop => (teardrop, character(24.0, (0.265, -0.17), 0.07, 1.06)),
        Shape::Tablet => (tablet, character(14.0, (0.21, -0.10), -0.01, 1.17)),
        Shape::Wedge => (wedge, character(30.0, (0.18, -0.18), 0.0, 0.95)),
        Shape::House => (house, character(20.0, (0.085, -0.04), 0.0, 1.03)),
        Shape::Star => (star, character(18.0, (0.10, 0.0), 0.02, 1.05)),
        Shape::Hex => (hex, character(20.0, (0.11, 0.0), 0.0, 1.25)),
        _ => legacy_design(shape),
    }
}

fn legacy_design(shape: Shape) -> (Sdf, Character) {
    let plain = character(16.0, (0.16, -0.08), 0.04, 1.0);
    match shape {
        Shape::Pebble => (pebble, plain),
        Shape::Bean => (bean, character(14.0, (0.16, -0.08), -0.02, 1.0)),
        Shape::Egg => (egg, character(16.0, (0.16, -0.08), 0.08, 1.0)),
        Shape::Squircle => (squircle, plain),
        Shape::Capsule => (capsule, character(12.0, (0.10, -0.08), 0.0, 0.95)),
        Shape::Cylinder => (cylinder, character(12.0, (0.12, -0.08), 0.0, 1.0)),
        Shape::Gem => (gem, character(16.0, (0.12, -0.06), -0.10, 0.95)),
        Shape::Crystal => (crystal, character(14.0, (0.10, -0.06), 0.0, 0.9)),
        Shape::Shield => (shield, character(16.0, (0.12, -0.06), -0.06, 1.0)),
        Shape::Dome => (dome, character(16.0, (0.16, -0.10), 0.08, 1.0)),
        Shape::Arch => (arch, character(14.0, (0.12, -0.10), 0.08, 0.95)),
        _ => (leaf, character(10.0, (0.10, -0.06), 0.0, 0.9)),
    }
}

fn circle(p: Vec2, x: f32, y: f32, r: f32) -> f32 {
    (p - Vec2::new(x, y)).length() - r
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}

fn union(distances: &[f32], k: f32) -> f32 {
    distances[1..]
        .iter()
        .fold(distances[0], |acc, &d| smin(acc, d, k))
}

fn rounded_box(p: Vec2, half: Vec2, r: f32) -> f32 {
    let qx = p.x.abs() - half.x + r;
    let qy = p.y.abs() - half.y + r;
    Vec2::new(qx.max(0.0), qy.max(0.0)).length() + qx.max(qy).min(0.0) - r
}

fn polygon(p: Vec2, v: &[Vec2]) -> f32 {
    let n = v.len();
    let mut d = (p - v[0]).dot(p - v[0]);
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let e = v[j] - v[i];
        let w = p - v[i];
        let b = w - e * (w.dot(e) / e.dot(e)).clamp(0.0, 1.0);
        d = d.min(b.dot(b));
        let above = p.y >= v[i].y;
        let below = p.y < v[j].y;
        let left = e.cross(w) > 0.0;
        if above == below && below == left {
            inside = !inside;
        }
        j = i;
    }
    if inside { -d.sqrt() } else { d.sqrt() }
}

fn points(p: Vec2, count: u8, valley: f32, breadth: f32, start: f32) -> f32 {
    let a = p.y.atan2(p.x) - start;
    let tip = 1.0 - ((1.0 - (f32::from(count) * a).cos()) * 0.5).powf(breadth);
    p.length() - (valley + (1.0 - valley) * tip)
}

fn ring_of(count: usize, radius: f32, start: f32) -> impl Iterator<Item = Vec2> {
    (0..count).map(move |i| {
        let a = start + TAU * (i as f32) / (count as f32);
        Vec2::new(radius * a.cos(), radius * a.sin())
    })
}

fn blob(p: Vec2) -> f32 {
    Vec2::new(p.x / 1.04, p.y).length() - 1.0
}

fn cloud(p: Vec2) -> f32 {
    const LOBES: [(f32, f32); 6] = [
        (-60.0, 0.46),
        (-135.0, 0.38),
        (172.0, 0.34),
        (118.0, 0.36),
        (58.0, 0.36),
        (8.0, 0.36),
    ];
    LOBES
        .iter()
        .fold(circle(p, 0.0, 0.0, 0.50), |acc, &(deg, r)| {
            let (sin, cos) = deg.to_radians().sin_cos();
            smin(acc, circle(p, 0.58 * cos, 0.40 * sin, r), 0.14)
        })
}

fn square(p: Vec2) -> f32 {
    rounded_box(p, Vec2::new(0.86, 0.82), 0.30)
}

fn sparkle(p: Vec2) -> f32 {
    points(p, 4, 0.66, 1.0, 0.0)
}

fn clover(p: Vec2) -> f32 {
    union(
        &[
            circle(p, 0.42, 0.42, 0.52),
            circle(p, -0.42, 0.42, 0.52),
            circle(p, -0.42, -0.42, 0.52),
            circle(p, 0.42, -0.42, 0.52),
            circle(p, 0.0, 0.0, 0.50),
        ],
        0.14,
    )
}

fn heart(p: Vec2) -> f32 {
    let tip = [
        Vec2::new(-0.82, -0.10),
        Vec2::new(0.82, -0.10),
        Vec2::new(0.0, 0.78),
    ];
    union(
        &[
            circle(p, -0.40, -0.26, 0.50),
            circle(p, 0.40, -0.26, 0.50),
            polygon(p, &tip) - 0.16,
        ],
        0.12,
    )
}

fn flower(p: Vec2) -> f32 {
    let petals = ring_of(6, 0.60, -FRAC_PI_2).map(|c| circle(p, c.x, c.y, 0.38));
    petals.fold(circle(p, 0.0, 0.0, 0.58), |acc, d| smin(acc, d, 0.08))
}

fn teardrop(p: Vec2) -> f32 {
    let q = Vec2::new(p.x.abs(), 0.20 - p.y);
    let (r1, r2, h) = (0.66_f32, 0.30, 0.58);
    let b = (r1 - r2) / h;
    let a = (1.0 - b * b).sqrt();
    let k = q.dot(Vec2::new(-b, a));
    if k < 0.0 {
        q.length() - r1
    } else if k > a * h {
        (q - Vec2::new(0.0, h)).length() - r2
    } else {
        q.dot(Vec2::new(a, b)) - r1
    }
}

fn tablet(p: Vec2) -> f32 {
    rounded_box(p, Vec2::new(0.80, 0.54), 0.42)
}

fn wedge(p: Vec2) -> f32 {
    let tri = [
        Vec2::new(0.0, -0.56),
        Vec2::new(0.66, 0.50),
        Vec2::new(-0.66, 0.50),
    ];
    0.7 * (polygon(p, &tri) - 0.34) + 0.3 * circle(p, 0.0, 0.12, 0.80)
}

fn house(p: Vec2) -> f32 {
    let walls = [
        Vec2::new(0.0, -0.70),
        Vec2::new(0.62, -0.16),
        Vec2::new(0.58, 0.58),
        Vec2::new(-0.58, 0.58),
        Vec2::new(-0.62, -0.16),
    ];
    polygon(p, &walls) - 0.24
}

fn star(p: Vec2) -> f32 {
    points(p, 5, 0.64, 1.4, -FRAC_PI_2)
}

fn hex(p: Vec2) -> f32 {
    let corners: Vec<Vec2> = ring_of(6, 0.80, -FRAC_PI_2)
        .map(|c| Vec2::new(c.x * 1.05, c.y))
        .collect();
    polygon(p, &corners) - 0.20
}

fn pebble(p: Vec2) -> f32 {
    let q = Vec2::new(p.x / 1.12, p.y / 0.90);
    let a = q.y.atan2(q.x);
    q.length() - (1.0 + 0.05 * (2.0 * a + 0.7).sin() + 0.035 * (3.0 * a - 0.4).cos())
}

fn bean(p: Vec2) -> f32 {
    smin(
        circle(p, -0.36, 0.06, 0.56),
        circle(p, 0.38, -0.08, 0.50),
        0.30,
    )
}

fn egg(p: Vec2) -> f32 {
    let half_width = 0.84 * (1.0 + 0.16 * p.y);
    (p.x / half_width).hypot(p.y / 1.04) - 1.0
}

fn squircle(p: Vec2) -> f32 {
    rounded_box(p, Vec2::new(0.82, 0.82), 0.46)
}

fn capsule(p: Vec2) -> f32 {
    rounded_box(p, Vec2::new(0.56, 0.86), 0.56)
}

fn cylinder(p: Vec2) -> f32 {
    rounded_box(p, Vec2::new(0.66, 0.86), 0.22)
}

fn gem(p: Vec2) -> f32 {
    let facets = [
        Vec2::new(-0.56, -0.70),
        Vec2::new(0.56, -0.70),
        Vec2::new(0.92, -0.18),
        Vec2::new(0.0, 0.86),
        Vec2::new(-0.92, -0.18),
    ];
    polygon(p, &facets) - 0.14
}

fn crystal(p: Vec2) -> f32 {
    let facets = [
        Vec2::new(0.0, -0.96),
        Vec2::new(0.62, -0.40),
        Vec2::new(0.62, 0.40),
        Vec2::new(0.0, 0.96),
        Vec2::new(-0.62, 0.40),
        Vec2::new(-0.62, -0.40),
    ];
    polygon(p, &facets) - 0.12
}

fn shield(p: Vec2) -> f32 {
    let plate = [
        Vec2::new(-0.78, -0.78),
        Vec2::new(0.0, -0.90),
        Vec2::new(0.78, -0.78),
        Vec2::new(0.78, 0.06),
        Vec2::new(0.0, 0.92),
        Vec2::new(-0.78, 0.06),
    ];
    polygon(p, &plate) - 0.16
}

fn dome(p: Vec2) -> f32 {
    smin(
        circle(p, 0.0, -0.05, 0.82),
        rounded_box(p - Vec2::new(0.0, 0.42), Vec2::new(0.82, 0.36), 0.14),
        0.05,
    )
}

fn arch(p: Vec2) -> f32 {
    smin(
        circle(p, 0.0, -0.25, 0.66),
        rounded_box(p - Vec2::new(0.0, 0.30), Vec2::new(0.66, 0.55), 0.12),
        0.05,
    )
}

fn leaf(p: Vec2) -> f32 {
    let q = p.rotate(-0.5);
    smax(circle(q, 0.55, 0.0, 1.0), circle(q, -0.55, 0.0, 1.0), 0.2)
}

fn trace(sdf: Sdf) -> Vec<Vec2> {
    (0..RAYS)
        .map(|i| {
            let a = TAU * (i as f32) / (RAYS as f32);
            let dir = Vec2::new(a.cos(), a.sin());
            dir * exit_distance(sdf, dir)
        })
        .collect()
}

fn exit_distance(sdf: Sdf, dir: Vec2) -> f32 {
    let mut lo = 0.0;
    let mut hi = MARCH_STEP;
    while hi < MARCH_LIMIT && sdf(dir * hi) < 0.0 {
        lo = hi;
        hi += MARCH_STEP;
    }
    for _ in 0..BISECT_STEPS {
        let mid = 0.5 * (lo + hi);
        if sdf(dir * mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn resample(ring: &[Vec2], count: usize) -> Vec<Vec2> {
    let n = ring.len();
    let mut cumulative = Vec::with_capacity(n + 1);
    cumulative.push(0.0);
    for i in 0..n {
        let step = (ring[(i + 1) % n] - ring[i]).length();
        cumulative.push(cumulative[i] + step);
    }
    let total = cumulative[n];
    let mut seg = 0;
    (0..count)
        .map(|k| {
            let target = total * (k as f32) / (count as f32);
            while cumulative[seg + 1] < target {
                seg += 1;
            }
            let span = (cumulative[seg + 1] - cumulative[seg]).max(1e-9);
            let u = (target - cumulative[seg]) / span;
            ring[seg].lerp(ring[(seg + 1) % n], u)
        })
        .collect()
}

fn area_and_centroid(ring: &[Vec2]) -> (f32, Vec2) {
    let n = ring.len();
    let mut area = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let w = a.cross(b);
        area += w;
        cx += (a.x + b.x) * w;
        cy += (a.y + b.y) * w;
    }
    area *= 0.5;
    (area, Vec2::new(cx / (6.0 * area), cy / (6.0 * area)))
}

fn normalize(ring: &[Vec2]) -> (Vec<Vec2>, f32) {
    let (area, centroid) = area_and_centroid(ring);
    let reach = ring
        .iter()
        .map(|&p| (p - centroid).length())
        .fold(0.0, f32::max);
    let scale = (BODY_SIZE / area.sqrt()).min(MAX_REACH / reach);
    let points = ring
        .iter()
        .map(|&p| CENTER + (p - centroid) * scale)
        .collect();
    (points, area.sqrt() * scale)
}

#[cfg(test)]
pub(crate) fn signed_area(pts: &[Vec2]) -> f32 {
    let n = pts.len();
    (0..n).map(|i| pts[i].cross(pts[(i + 1) % n])).sum::<f32>() * 0.5
}

fn catmull_rom_closed(pts: &[Vec2]) -> Outline {
    let n = pts.len();
    let segments = (0..n)
        .map(|i| {
            let p0 = pts[(i + n - 1) % n];
            let p1 = pts[i];
            let p2 = pts[(i + 1) % n];
            let p3 = pts[(i + 2) % n];
            Cubic {
                c1: p1 + (p2 - p0) * (1.0 / 6.0),
                c2: p2 - (p3 - p1) * (1.0 / 6.0),
                to: p2,
            }
        })
        .collect();
    Outline {
        start: pts[0],
        segments,
    }
}

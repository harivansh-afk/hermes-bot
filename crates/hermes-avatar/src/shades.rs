use crate::path::{line, rounded};
use crate::types::{Outline, Vec2};

const REACH: f32 = 0.100;
const GAP: f32 = 0.0266;
const TOP: f32 = -0.0824;
const HEIGHT: f32 = 0.178;
const OUTER_TAPER: f32 = 0.0346;
const INNER_TAPER: f32 = 0.008;
const BRIDGE: f32 = 0.0665;
const BRIDGE_SHARE: f32 = 0.4;
const TOP_RADIUS: f32 = 0.0293;
const BOTTOM_RADIUS: f32 = 0.0731;
const BOTTOM_SHARE: f32 = 0.45;
const NOTCH_RADIUS: f32 = 0.0186;
const GLINT_INSET: f32 = 0.0824;
const GLINT_TOP: f32 = -0.0452;
const GLINT_WIDTH: f32 = 0.0372;
const GLINT_SLANT: f32 = 0.0452;
const GLINT_HEIGHT: f32 = 0.0984;

pub(crate) fn lenses(half_gap: f32, open: f32) -> Outline {
    let edge = half_gap + REACH;
    let depth = HEIGHT * open;
    let bottom = TOP + depth;
    let bridge = TOP + BRIDGE.min(depth * BRIDGE_SHARE);
    let radius = BOTTOM_RADIUS.min(depth * BOTTOM_SHARE);
    rounded(&[
        (Vec2::new(-edge, TOP), TOP_RADIUS),
        (Vec2::new(-edge + OUTER_TAPER, bottom), radius),
        (Vec2::new(-GAP - INNER_TAPER, bottom), radius),
        (Vec2::new(-GAP, bridge), NOTCH_RADIUS),
        (Vec2::new(GAP, bridge), NOTCH_RADIUS),
        (Vec2::new(GAP + INNER_TAPER, bottom), radius),
        (Vec2::new(edge - OUTER_TAPER, bottom), radius),
        (Vec2::new(edge, TOP), TOP_RADIUS),
    ])
}

pub(crate) fn glint(half_gap: f32) -> Outline {
    let left = -(half_gap + REACH) + GLINT_INSET;
    let bottom = GLINT_TOP + GLINT_HEIGHT;
    let corners = [
        Vec2::new(left, GLINT_TOP),
        Vec2::new(left + GLINT_WIDTH, GLINT_TOP),
        Vec2::new(left + GLINT_WIDTH - GLINT_SLANT, bottom),
        Vec2::new(left - GLINT_SLANT, bottom),
    ];
    Outline {
        start: corners[0],
        segments: (1..=corners.len())
            .map(|idx| line(corners[idx - 1], corners[idx % corners.len()]))
            .collect(),
    }
}

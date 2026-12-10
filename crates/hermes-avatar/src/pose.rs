use crate::motion::{MotionFrame, sample_motion, still_motion};
use crate::shape::base_shape;
use crate::types::{Cubic, Eye, Identity, Outline, Pose, State, Vec2};

const CENTER: f32 = 0.5;
const EYE_RX: f32 = 0.062;
const EYE_RY: f32 = 0.088;
const EYE_HALF_SPACING: f32 = 0.098;
const PERSPECTIVE_GAIN: f32 = 1.6;

pub fn pose(identity: Identity, state: State, t: f32) -> Pose {
    let frame = sample_motion(state, identity.seed, t);
    build_pose(identity, &frame)
}

pub fn still(identity: Identity) -> Pose {
    let frame = still_motion();
    build_pose(identity, &frame)
}

fn build_pose(identity: Identity, frame: &MotionFrame) -> Pose {
    let spec = base_shape(identity.shape);
    let body = transform_outline(&spec.outline, frame);
    let eyes = build_eyes(spec.eye_anchor, spec.eye_scale, frame);
    Pose {
        body,
        eyes,
        color: identity.color,
    }
}

fn transform_point(p: Vec2, frame: &MotionFrame) -> Vec2 {
    let dx = (p.x - CENTER) * frame.sx;
    let dy = (p.y - CENTER) * frame.sy;
    let cos_r = frame.roll.cos();
    let sin_r = frame.roll.sin();
    let rx = dx * cos_r - dy * sin_r;
    let ry = dx * sin_r + dy * cos_r;
    Vec2::new(
        (CENTER + rx + frame.tx).clamp(0.0, 1.0),
        (CENTER + ry + frame.ty).clamp(0.0, 1.0),
    )
}

fn transform_outline(outline: &Outline, frame: &MotionFrame) -> Outline {
    let start = transform_point(outline.start, frame);
    let last_idx = outline.segments.len().saturating_sub(1);
    let segments = outline
        .segments
        .iter()
        .enumerate()
        .map(|(idx, seg)| {
            let to = if idx == last_idx {
                start
            } else {
                transform_point(seg.to, frame)
            };
            Cubic {
                c1: transform_point(seg.c1, frame),
                c2: transform_point(seg.c2, frame),
                to,
            }
        })
        .collect();
    Outline { start, segments }
}

fn build_eyes(anchor: Vec2, shape_scale: f32, frame: &MotionFrame) -> [Eye; 2] {
    let spacing = EYE_HALF_SPACING * shape_scale;
    let base_rx = EYE_RX * shape_scale * frame.eye_rx_scale;
    let base_ry = EYE_RY * shape_scale * frame.eye_ry_scale;
    let gaze_shift = (frame.gaze_x * PERSPECTIVE_GAIN).clamp(-0.14, 0.14);
    let left_local = Vec2::new(
        anchor.x - spacing + frame.gaze_x * shape_scale,
        anchor.y + frame.gaze_y * shape_scale,
    );
    let right_local = Vec2::new(
        anchor.x + spacing + frame.gaze_x * shape_scale,
        anchor.y + frame.gaze_y * shape_scale,
    );
    [
        Eye {
            center: transform_point(left_local, frame),
            rx: base_rx * (1.0 + gaze_shift * 0.5),
            ry: base_ry,
            lid: frame.lid,
        },
        Eye {
            center: transform_point(right_local, frame),
            rx: base_rx * (1.0 - gaze_shift * 0.5),
            ry: base_ry,
            lid: frame.lid,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::signed_area;
    use crate::types::{Color, Shape};

    const SAMPLE_RATE_HZ: usize = 60;
    const DURATION_SECS: usize = 10;
    const TOTAL_STEPS: usize = SAMPLE_RATE_HZ * DURATION_SECS;
    const MAX_STEP_EPSILON: f32 = 0.03;

    fn sample_outline_polygon(outline: &Outline, steps_per_cubic: usize) -> Vec<Vec2> {
        let mut pts = Vec::with_capacity(outline.segments.len() * steps_per_cubic);
        let mut from = outline.start;
        for seg in &outline.segments {
            for s in 0..steps_per_cubic {
                let u = (s as f32) / (steps_per_cubic as f32);
                pts.push(eval_cubic(from, seg.c1, seg.c2, seg.to, u));
            }
            from = seg.to;
        }
        pts
    }

    fn eval_cubic(p0: Vec2, c1: Vec2, c2: Vec2, p1: Vec2, t: f32) -> Vec2 {
        let omt = 1.0 - t;
        let a = omt * omt * omt;
        let b = 3.0 * omt * omt * t;
        let c = 3.0 * omt * t * t;
        let d = t * t * t;
        Vec2::new(
            a * p0.x + b * c1.x + c * c2.x + d * p1.x,
            a * p0.y + b * c1.y + c * c2.y + d * p1.y,
        )
    }

    fn point_in_polygon(pt: Vec2, poly: &[Vec2]) -> bool {
        let mut inside = false;
        let n = poly.len();
        let mut j = n - 1;
        for i in 0..n {
            let a = poly[i];
            let b = poly[j];
            let crosses = (a.y > pt.y) != (b.y > pt.y);
            if crosses {
                let x_hit = a.x + (pt.y - a.y) * (b.x - a.x) / (b.y - a.y);
                if pt.x < x_hit {
                    inside = !inside;
                }
            }
            j = i;
        }
        inside
    }

    fn inside_unit_box(p: Vec2) -> bool {
        p.x.is_finite()
            && p.y.is_finite()
            && (0.0..=1.0).contains(&p.x)
            && (0.0..=1.0).contains(&p.y)
    }

    fn dist(a: Vec2, b: Vec2) -> f32 {
        (a.x - b.x).hypot(a.y - b.y)
    }

    #[test]
    fn identity_from_name_is_deterministic_and_never_black() {
        for i in 0..1000 {
            let name = format!("bot-profile-{i}");
            let first = Identity::from_name(&name);
            let second = Identity::from_name(&name);
            assert_eq!(first, second);
            assert_ne!(first.color, Color::Black);
            assert!(Shape::DEFAULT_POOL.contains(&first.shape));
        }
    }

    #[test]
    fn official_color_rgb_values_match_reference() {
        assert_eq!(Color::Black.rgb(), [0x00, 0x00, 0x00]);
        assert_eq!(Color::Brown.rgb(), [0x97, 0x68, 0x3D]);
        assert_eq!(Color::Red.rgb(), [0xFF, 0x26, 0x3C]);
        assert_eq!(Color::Orange.rgb(), [0xFF, 0x67, 0x00]);
        assert_eq!(Color::Yellow.rgb(), [0xFF, 0x98, 0x00]);
        assert_eq!(Color::Green.rgb(), [0x00, 0xC9, 0x72]);
        assert_eq!(Color::Cyan.rgb(), [0x00, 0xBC, 0xA6]);
        assert_eq!(Color::Blue.rgb(), [0x10, 0x84, 0xFE]);
        assert_eq!(Color::Violet.rgb(), [0x91, 0x59, 0xFE]);
        assert_eq!(Color::Magenta.rgb(), [0xFF, 0x30, 0x9B]);
        assert_eq!(Color::Gray.rgb(), [0xA3, 0xA3, 0xA3]);
    }

    #[test]
    fn still_is_deterministic_and_open() {
        for &shape in &Shape::ALL {
            let id = Identity {
                shape,
                color: Color::Blue,
                seed: 42,
            };
            let a = still(id);
            let b = still(id);
            assert_eq!(a, b);
            assert_eq!(a.eyes[0].lid, 0.0);
            assert_eq!(a.eyes[1].lid, 0.0);
        }
    }

    fn assert_pose_valid(cur: &Pose, shape: Shape, state: State, t: f32) {
        assert!(!cur.body.segments.is_empty());
        assert_eq!(cur.body.segments.last().unwrap().to, cur.body.start);
        assert!(inside_unit_box(cur.body.start));
        for seg in &cur.body.segments {
            assert!(inside_unit_box(seg.c1), "{shape:?} {state:?} t={t}");
            assert!(inside_unit_box(seg.c2), "{shape:?} {state:?} t={t}");
            assert!(inside_unit_box(seg.to), "{shape:?} {state:?} t={t}");
        }
        let poly = sample_outline_polygon(&cur.body, 6);
        assert!(signed_area(&poly) > 0.0, "{shape:?} {state:?} winding");
        for eye in &cur.eyes {
            assert!(
                point_in_polygon(eye.center, &poly),
                "eye outside {shape:?} {state:?} t={t}: {:?}",
                eye.center
            );
            assert!((0.0..=1.0).contains(&eye.lid));
        }
    }

    #[test]
    fn all_shapes_states_and_times_are_closed_bounded_cw_and_hold_eyes() {
        for &shape in &Shape::ALL {
            let id = Identity {
                shape,
                color: Color::Violet,
                seed: 0x1234_5678_9abc_def0,
            };
            for &state in &State::ALL {
                let mut prev: Option<Pose> = None;
                for step in 0..=TOTAL_STEPS {
                    let t = (step as f32) / (SAMPLE_RATE_HZ as f32);
                    let cur = pose(id, state, t);
                    assert_pose_valid(&cur, shape, state, t);
                    if let Some(p) = &prev {
                        assert_pose_continuous(p, &cur, shape, state, t);
                    }
                    prev = Some(cur);
                }
            }
        }
    }

    fn assert_pose_continuous(prev: &Pose, cur: &Pose, shape: Shape, state: State, t: f32) {
        assert!(
            dist(prev.body.start, cur.body.start) <= MAX_STEP_EPSILON,
            "start jump {shape:?} {state:?} t={t}"
        );
        for (a, b) in prev.body.segments.iter().zip(cur.body.segments.iter()) {
            assert!(
                dist(a.c1, b.c1) <= MAX_STEP_EPSILON,
                "c1 jump {shape:?} {state:?} t={t}"
            );
            assert!(
                dist(a.c2, b.c2) <= MAX_STEP_EPSILON,
                "c2 jump {shape:?} {state:?} t={t}"
            );
            assert!(
                dist(a.to, b.to) <= MAX_STEP_EPSILON,
                "to jump {shape:?} {state:?} t={t}"
            );
        }
        for (a, b) in prev.eyes.iter().zip(cur.eyes.iter()) {
            assert!(
                dist(a.center, b.center) <= MAX_STEP_EPSILON,
                "eye jump {shape:?} {state:?} t={t}"
            );
        }
    }
}

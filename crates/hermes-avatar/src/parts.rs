use crate::path::{line, mapped, quad, reversed};
use crate::types::{Cubic, Outline, Vec2};

const CENTER: Vec2 = Vec2::new(0.5, 0.5);
const SIDES: [f32; 2] = [-1.0, 1.0];
const WING_MOUNT_DEG: f32 = 78.0;
const WING_INSET: f32 = 0.08;
const WING_RAISE_DEG: f32 = -28.0;
const WING_LEVEL: f32 = 0.7;
const WING_DROOP_DEG_PER_UNIT: f32 = 400.0;
const WING_DROOP_LIMIT_DEG: f32 = 24.0;
const FEATHERS: [(f32, f32); 3] = [(0.27, -0.052), (0.205, 0.0), (0.14, 0.052)];
const FEATHER_WIDTH: f32 = 0.07;
const FEATHER_ROOT: f32 = -0.03;
const FEATHER_SWEEP: f32 = 0.018;
const FEATHER_TIP: f32 = 0.012;
const FEATHER_HEEL: f32 = 0.085;
const FEATHER_BELLY: f32 = 0.42;
const HORN_MOUNT_DEG: f32 = 33.0;
const HORN_INSET: f32 = 0.06;
const HORN_SPLAY: f32 = 0.5;
const HORN_BASE: [Vec2; 2] = [Vec2::new(-0.042, 0.03), Vec2::new(0.05, 0.03)];
const HORN_TIP: Vec2 = Vec2::new(-0.012, -0.165);
const HORN_BACK: [Vec2; 2] = [Vec2::new(-0.004, -0.03), Vec2::new(0.042, -0.105)];
const HORN_FRONT: [Vec2; 2] = [Vec2::new(0.072, -0.145), Vec2::new(0.094, -0.04)];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Mounts {
    wings: [Vec2; 2],
    horns: [Vec2; 2],
}

impl Mounts {
    pub(crate) fn of(ring: &[Vec2]) -> Self {
        let mount = |deg: f32, inset: f32| {
            let (sin, cos) = deg.to_radians().sin_cos();
            SIDES.map(|side| {
                let reach = |p: &Vec2| (*p - CENTER).dot(Vec2::new(side * sin, -cos));
                let tip = ring
                    .iter()
                    .copied()
                    .max_by(|a, b| reach(a).total_cmp(&reach(b)))
                    .unwrap_or(CENTER);
                tip.lerp(CENTER, inset)
            })
        };
        Self {
            wings: mount(WING_MOUNT_DEG, WING_INSET),
            horns: mount(HORN_MOUNT_DEG, HORN_INSET),
        }
    }

    pub(crate) fn wings(&self, roll: f32, lift: f32) -> impl Iterator<Item = Outline> + '_ {
        let droop = (-lift * WING_DROOP_DEG_PER_UNIT)
            .clamp(-WING_DROOP_LIMIT_DEG, WING_DROOP_LIMIT_DEG)
            .to_radians();
        SIDES.iter().zip(self.wings).flat_map(move |(&side, at)| {
            let angle = WING_RAISE_DEG.to_radians() - side * roll * WING_LEVEL + droop;
            FEATHERS
                .iter()
                .map(move |&(len, offset)| place(&feather(len, offset), side, angle, at))
        })
    }

    pub(crate) fn horns(&self) -> impl Iterator<Item = Outline> + '_ {
        let angle = (HORN_MOUNT_DEG * HORN_SPLAY).to_radians();
        SIDES
            .iter()
            .zip(self.horns)
            .map(move |(&side, at)| place(&horn(), side, angle, at))
    }
}

fn place(outline: &Outline, side: f32, angle: f32, at: Vec2) -> Outline {
    let put = mapped(outline, |p| {
        let turned = p.rotate(angle);
        Vec2::new(at.x + side * turned.x, at.y + turned.y)
    });
    if side < 0.0 { reversed(&put) } else { put }
}

fn feather(len: f32, offset: f32) -> Outline {
    let half = FEATHER_WIDTH / 2.0;
    let root = [
        Vec2::new(FEATHER_ROOT, offset - half),
        Vec2::new(FEATHER_ROOT, offset + half),
    ];
    let tip = Vec2::new(len, offset - half - FEATHER_SWEEP);
    let belly = Vec2::new(len - FEATHER_TIP, offset + FEATHER_WIDTH * FEATHER_BELLY);
    let heel = Vec2::new(len - FEATHER_HEEL, offset + half);
    Outline {
        start: root[0],
        segments: vec![
            line(root[0], tip),
            quad(tip, belly, heel),
            line(heel, root[1]),
            line(root[1], root[0]),
        ],
    }
}

fn horn() -> Outline {
    Outline {
        start: HORN_BASE[0],
        segments: vec![
            Cubic {
                c1: HORN_BACK[0],
                c2: HORN_BACK[1],
                to: HORN_TIP,
            },
            Cubic {
                c1: HORN_FRONT[0],
                c2: HORN_FRONT[1],
                to: HORN_BASE[1],
            },
            line(HORN_BASE[1], HORN_BASE[0]),
        ],
    }
}

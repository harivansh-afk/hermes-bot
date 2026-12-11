use crate::types::Vec2;

pub const SPRING_OMEGA: f32 = 10.0;
pub const GAZE_EASE_SECS: f32 = 0.5;

const SETTLE_POS_EPS: f32 = 1e-4;
const SETTLE_VEL_EPS: f32 = 1e-3;
const GAZE_TARGET_EPS: f32 = 1e-5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CriticallyDampedSpring {
    value: f32,
    velocity: f32,
}

impl CriticallyDampedSpring {
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
        }
    }

    pub const fn value(self) -> f32 {
        self.value
    }

    pub const fn velocity(self) -> f32 {
        self.velocity
    }

    pub fn snap(&mut self, target: f32) {
        self.value = target;
        self.velocity = 0.0;
    }

    pub fn is_settled(self, target: f32) -> bool {
        (self.value - target).abs() <= SETTLE_POS_EPS && self.velocity.abs() <= SETTLE_VEL_EPS
    }

    pub fn step(&mut self, target: f32, dt: f32) -> f32 {
        if !dt.is_finite() || dt <= 0.0 {
            return self.value;
        }
        let d = self.value - target;
        let v = self.velocity;
        let decay = (-SPRING_OMEGA * dt).exp();
        let coeff = v + SPRING_OMEGA * d;
        self.value = target + decay * (d + coeff * dt);
        self.velocity = decay * (v - SPRING_OMEGA * coeff * dt);
        if self.is_settled(target) {
            self.snap(target);
        }
        self.value
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GazeTracker {
    from: Vec2,
    current: Vec2,
    target: Vec2,
    elapsed: f32,
    active: bool,
    tracking: bool,
}

impl GazeTracker {
    pub(crate) const fn new() -> Self {
        Self {
            from: Vec2::ZERO,
            current: Vec2::ZERO,
            target: Vec2::ZERO,
            elapsed: GAZE_EASE_SECS,
            active: false,
            tracking: false,
        }
    }

    pub(crate) const fn current(self) -> Vec2 {
        self.current
    }

    pub(crate) const fn is_animating(self) -> bool {
        self.active
    }

    pub(crate) fn set_target(&mut self, next: Option<Vec2>) {
        let clamped = next.map(normalize_pointer_offset).unwrap_or(Vec2::ZERO);
        let unchanged = (clamped.x - self.target.x).abs() <= GAZE_TARGET_EPS
            && (clamped.y - self.target.y).abs() <= GAZE_TARGET_EPS;
        if unchanged {
            return;
        }
        let already_moving_to_pointer = self.active && next.is_some();
        self.from = self.current;
        self.target = clamped;
        self.elapsed = 0.0;
        self.active = true;
        self.tracking = already_moving_to_pointer;
    }

    pub(crate) fn advance(&mut self, dt: f32) {
        if !self.active || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.elapsed = (self.elapsed + dt).min(GAZE_EASE_SECS);
        let u = (self.elapsed / GAZE_EASE_SECS).clamp(0.0, 1.0);
        let eased = if self.tracking {
            cubic_bezier_y(0.22, 1.0, 0.36, 1.0, u)
        } else {
            cubic_bezier_y(0.42, 0.0, 0.58, 1.0, u)
        };
        self.current = Vec2::new(
            self.from.x + (self.target.x - self.from.x) * eased,
            self.from.y + (self.target.y - self.from.y) * eased,
        );
        if self.elapsed >= GAZE_EASE_SECS {
            self.current = self.target;
            self.active = false;
            self.tracking = false;
        }
    }
}

pub(crate) fn normalize_pointer_offset(offset: Vec2) -> Vec2 {
    let x = if offset.x.is_finite() {
        (offset.x * 0.5).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let y = if offset.y.is_finite() {
        (offset.y * 0.5).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    Vec2::new(x, y)
}

fn cubic_bezier_y(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let mut t = x;
    for _ in 0..5 {
        let bx = bezier_axis(x1, x2, t) - x;
        let dx = bezier_deriv(x1, x2, t);
        if dx.abs() < 1e-6 {
            break;
        }
        t = (t - bx / dx).clamp(0.0, 1.0);
    }
    bezier_axis(y1, y2, t)
}

fn bezier_axis(p1: f32, p2: f32, t: f32) -> f32 {
    let omt = 1.0 - t;
    3.0 * omt * omt * t * p1 + 3.0 * omt * t * t * p2 + t * t * t
}

fn bezier_deriv(p1: f32, p2: f32, t: f32) -> f32 {
    let omt = 1.0 - t;
    3.0 * omt * omt * p1 + 6.0 * omt * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
}

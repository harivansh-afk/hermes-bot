use crate::types::Vec2;

const LIMB: f32 = 0.97;
const POLE: f32 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ball {
    pub center: Vec2,
    pub radius: f32,
}

impl Ball {
    pub fn squeeze(self, at: Vec2) -> f32 {
        let lean = ((at - self.center).length() / self.radius).min(LIMB);
        (1.0 - lean * lean).sqrt()
    }

    pub fn wrap(self, at: Vec2, offset: Vec2) -> Vec2 {
        let lean = (at - self.center) * (1.0 / self.radius);
        let reach = lean.length();
        if reach < POLE {
            return at + offset;
        }
        let out = lean * (1.0 / reach);
        let across = Vec2::new(-out.y, out.x);
        let sin = reach.min(LIMB);
        let cos = (1.0 - sin * sin).sqrt();
        let flat = offset * (1.0 / self.radius);
        let (along, side) = (flat.dot(out), flat.dot(across));
        let depth = (1.0 - along * along - side * side).max(0.0).sqrt();
        let seen = out * (along * cos + depth * sin) + across * side;
        let hidden = depth * cos < along * sin;
        let on_ball = if hidden {
            seen * (1.0 / seen.length())
        } else {
            seen
        };
        self.center + on_ball * self.radius
    }
}

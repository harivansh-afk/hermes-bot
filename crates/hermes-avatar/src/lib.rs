mod ball;
mod dock;
mod motion;
mod parts;
mod path;
mod pose;
mod shades;
mod shape;
mod spring;
mod texture;
mod types;

pub use ball::Ball;
pub use dock::{DockBody, DockColor, DockEdge, DockIcon};
pub use pose::{
    AvatarRig, MAX_EYE_SHIFT_X, MAX_EYE_SHIFT_Y, MAX_PITCH_DEG, MAX_YAW_DEG, facing, pose,
    pose_with_gaze, pose_with_poke, still,
};
pub use spring::{CriticallyDampedSpring, GAZE_EASE_SECS, SPRING_OMEGA};
pub use texture::{Mark, marks};
pub use types::{
    BLEED, Color, ColorPalette, Cubic, Extras, Eye, EyeExpression, GRADIENT_ANGLE_DEG, Identity,
    Look, Outline, Poke, Pose, Shades, Shape, State, Texture, Theme, Vec2,
};

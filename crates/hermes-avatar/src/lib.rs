mod motion;
mod pose;
mod shape;
mod spring;
mod types;

pub use pose::{
    AvatarRig, MAX_EYE_SHIFT_X, MAX_EYE_SHIFT_Y, MAX_PITCH_DEG, MAX_YAW_DEG, facing, pose,
    pose_with_gaze, pose_with_poke, still,
};
pub use spring::{CriticallyDampedSpring, GAZE_EASE_SECS, SPRING_OMEGA};
pub use types::{
    BLEED, Color, ColorPalette, Cubic, Eye, EyeExpression, GRADIENT_ANGLE_DEG, Identity, Look,
    Outline, Poke, Pose, Shape, State, Theme, Vec2,
};

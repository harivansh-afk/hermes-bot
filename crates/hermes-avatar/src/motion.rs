use std::f32::consts::{PI, TAU};

use crate::types::{EyeExpression, Poke, State};

pub(crate) const NOD_PITCH_DEG: f32 = 16.0;
const BOUNCE_ANTICIPATE_END: f32 = 0.18;
const BOUNCE_AIR_END: f32 = 0.72;

pub(crate) struct StateMotion {
    pub(crate) expression: EyeExpression,
    pub(crate) breathe_amp: f32,
    pub(crate) breathe_period: f32,
    pub(crate) squash_amp: f32,
    pub(crate) squash_period: f32,
    pub(crate) bounce_amp: f32,
    pub(crate) bounce_period: f32,
    pub(crate) sway_x_amp: f32,
    pub(crate) sway_x_period: f32,
    pub(crate) roll_amp: f32,
    pub(crate) roll_period: f32,
    pub(crate) pitch_base_deg: f32,
    pub(crate) yaw_amp_deg: f32,
    pub(crate) yaw_period: f32,
    pub(crate) gaze_base_x: f32,
    pub(crate) gaze_base_y: f32,
    pub(crate) gaze_x_amp: f32,
    pub(crate) gaze_x_period: f32,
    pub(crate) gaze_y_amp: f32,
    pub(crate) gaze_y_period: f32,
    pub(crate) eye_rx_scale: f32,
    pub(crate) eye_ry_scale: f32,
    pub(crate) base_lid: f32,
    pub(crate) blink_period: f32,
    pub(crate) blink_duration: f32,
    pub(crate) burst_period: f32,
    pub(crate) burst_duty: f32,
    pub(crate) decay_rate: f32,
}

pub(crate) const STATE_MOTIONS: [StateMotion; 14] = [
    StateMotion {
        expression: EyeExpression::Neutral,
        breathe_amp: 0.0,
        breathe_period: 0.0,
        squash_amp: 0.0,
        squash_period: 0.0,
        bounce_amp: 0.0,
        bounce_period: 0.0,
        sway_x_amp: 0.0,
        sway_x_period: 0.0,
        roll_amp: 0.0,
        roll_period: 0.0,
        pitch_base_deg: 0.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.012,
        gaze_base_y: -0.008,
        gaze_x_amp: 0.0,
        gaze_x_period: 0.0,
        gaze_y_amp: 0.0,
        gaze_y_period: 0.0,
        eye_rx_scale: 1.0,
        eye_ry_scale: 1.0,
        base_lid: 0.0,
        blink_period: 3.8,
        blink_duration: 0.22,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Calm,
        breathe_amp: 0.018,
        breathe_period: 2.6,
        squash_amp: 0.010,
        squash_period: 2.6,
        bounce_amp: 0.006,
        bounce_period: 2.6,
        sway_x_amp: 0.004,
        sway_x_period: 4.0,
        roll_amp: 0.032,
        roll_period: 4.0,
        pitch_base_deg: 4.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: -0.006,
        gaze_x_amp: 0.010,
        gaze_x_period: 3.8,
        gaze_y_amp: 0.006,
        gaze_y_period: 2.6,
        eye_rx_scale: 1.04,
        eye_ry_scale: 0.94,
        base_lid: 0.0,
        blink_period: 4.2,
        blink_duration: 0.20,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Inspecting,
        breathe_amp: 0.022,
        breathe_period: 2.8,
        squash_amp: 0.016,
        squash_period: 2.8,
        bounce_amp: 0.010,
        bounce_period: 2.8,
        sway_x_amp: 0.008,
        sway_x_period: 3.4,
        roll_amp: 0.072,
        roll_period: 3.4,
        pitch_base_deg: 5.0,
        yaw_amp_deg: 6.0,
        yaw_period: 3.4,
        gaze_base_x: 0.018,
        gaze_base_y: -0.036,
        gaze_x_amp: 0.026,
        gaze_x_period: 2.6,
        gaze_y_amp: 0.010,
        gaze_y_period: 1.9,
        eye_rx_scale: 0.96,
        eye_ry_scale: 0.90,
        base_lid: 0.06,
        blink_period: 4.6,
        blink_duration: 0.20,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Neutral,
        breathe_amp: 0.024,
        breathe_period: 1.10,
        squash_amp: 0.026,
        squash_period: 1.10,
        bounce_amp: 0.014,
        bounce_period: 1.10,
        sway_x_amp: 0.010,
        sway_x_period: 2.20,
        roll_amp: 0.048,
        roll_period: 2.20,
        pitch_base_deg: 0.0,
        yaw_amp_deg: 5.0,
        yaw_period: 2.20,
        gaze_base_x: 0.008,
        gaze_base_y: -0.004,
        gaze_x_amp: 0.018,
        gaze_x_period: 1.8,
        gaze_y_amp: 0.010,
        gaze_y_period: 1.1,
        eye_rx_scale: 1.02,
        eye_ry_scale: 1.02,
        base_lid: 0.0,
        blink_period: 4.4,
        blink_duration: 0.18,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Inspecting,
        breathe_amp: 0.018,
        breathe_period: 1.4,
        squash_amp: 0.016,
        squash_period: 1.4,
        bounce_amp: 0.008,
        bounce_period: 1.4,
        sway_x_amp: 0.014,
        sway_x_period: 1.6,
        roll_amp: 0.055,
        roll_period: 1.6,
        pitch_base_deg: 2.0,
        yaw_amp_deg: 11.0,
        yaw_period: 1.6,
        gaze_base_x: 0.0,
        gaze_base_y: -0.008,
        gaze_x_amp: 0.048,
        gaze_x_period: 1.6,
        gaze_y_amp: 0.012,
        gaze_y_period: 2.4,
        eye_rx_scale: 1.00,
        eye_ry_scale: 0.96,
        base_lid: 0.0,
        blink_period: 5.2,
        blink_duration: 0.16,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Calm,
        breathe_amp: 0.014,
        breathe_period: 3.0,
        squash_amp: 0.008,
        squash_period: 3.0,
        bounce_amp: 0.005,
        bounce_period: 3.0,
        sway_x_amp: 0.006,
        sway_x_period: 2.4,
        roll_amp: 0.028,
        roll_period: 2.4,
        pitch_base_deg: -6.0,
        yaw_amp_deg: 6.0,
        yaw_period: 1.8,
        gaze_base_x: 0.0,
        gaze_base_y: 0.024,
        gaze_x_amp: 0.036,
        gaze_x_period: 1.8,
        gaze_y_amp: 0.006,
        gaze_y_period: 3.6,
        eye_rx_scale: 1.0,
        eye_ry_scale: 0.92,
        base_lid: 0.04,
        blink_period: 4.0,
        blink_duration: 0.20,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Neutral,
        breathe_amp: 0.020,
        breathe_period: 0.85,
        squash_amp: 0.044,
        squash_period: 0.85,
        bounce_amp: 0.026,
        bounce_period: 0.85,
        sway_x_amp: 0.015,
        sway_x_period: 1.70,
        roll_amp: 0.088,
        roll_period: 1.70,
        pitch_base_deg: 0.0,
        yaw_amp_deg: 6.0,
        yaw_period: 1.70,
        gaze_base_x: 0.0,
        gaze_base_y: 0.0,
        gaze_x_amp: 0.042,
        gaze_x_period: 1.10,
        gaze_y_amp: 0.014,
        gaze_y_period: 0.85,
        eye_rx_scale: 1.04,
        eye_ry_scale: 1.02,
        base_lid: 0.0,
        blink_period: 5.0,
        blink_duration: 0.16,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Squinted,
        breathe_amp: 0.016,
        breathe_period: 3.6,
        squash_amp: 0.014,
        squash_period: 3.6,
        bounce_amp: 0.008,
        bounce_period: 3.6,
        sway_x_amp: 0.010,
        sway_x_period: 4.4,
        roll_amp: 0.042,
        roll_period: 4.4,
        pitch_base_deg: -3.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: 0.018,
        gaze_x_amp: 0.018,
        gaze_x_period: 4.2,
        gaze_y_amp: 0.008,
        gaze_y_period: 3.6,
        eye_rx_scale: 1.14,
        eye_ry_scale: 0.56,
        base_lid: 0.25,
        blink_period: 3.2,
        blink_duration: 0.26,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Sad,
        breathe_amp: 0.032,
        breathe_period: 0.80,
        squash_amp: 0.024,
        squash_period: 0.80,
        bounce_amp: 0.016,
        bounce_period: 0.80,
        sway_x_amp: 0.024,
        sway_x_period: 0.40,
        roll_amp: 0.080,
        roll_period: 0.40,
        pitch_base_deg: -4.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: -0.008,
        gaze_x_amp: 0.014,
        gaze_x_period: 0.80,
        gaze_y_amp: 0.008,
        gaze_y_period: 0.80,
        eye_rx_scale: 1.08,
        eye_ry_scale: 1.02,
        base_lid: 0.0,
        blink_period: 0.0,
        blink_duration: 0.0,
        burst_period: 1.8,
        burst_duty: 0.45,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Happy,
        breathe_amp: 0.036,
        breathe_period: 0.90,
        squash_amp: 0.038,
        squash_period: 0.90,
        bounce_amp: 0.030,
        bounce_period: 0.90,
        sway_x_amp: 0.008,
        sway_x_period: 1.80,
        roll_amp: 0.055,
        roll_period: 1.80,
        pitch_base_deg: 4.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: -0.018,
        gaze_x_amp: 0.010,
        gaze_x_period: 1.80,
        gaze_y_amp: 0.012,
        gaze_y_period: 0.90,
        eye_rx_scale: 1.12,
        eye_ry_scale: 0.86,
        base_lid: 0.0,
        blink_period: 0.0,
        blink_duration: 0.0,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 1.6,
    },
    StateMotion {
        expression: EyeExpression::Happy,
        breathe_amp: 0.036,
        breathe_period: 0.90,
        squash_amp: 0.038,
        squash_period: 0.90,
        bounce_amp: 0.030,
        bounce_period: 0.90,
        sway_x_amp: 0.008,
        sway_x_period: 1.80,
        roll_amp: 0.055,
        roll_period: 1.80,
        pitch_base_deg: 4.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: -0.018,
        gaze_x_amp: 0.010,
        gaze_x_period: 1.80,
        gaze_y_amp: 0.012,
        gaze_y_period: 0.90,
        eye_rx_scale: 1.12,
        eye_ry_scale: 0.86,
        base_lid: 0.0,
        blink_period: 0.0,
        blink_duration: 0.0,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 1.6,
    },
    StateMotion {
        expression: EyeExpression::Happy,
        breathe_amp: 0.026,
        breathe_period: 1.1,
        squash_amp: 0.030,
        squash_period: 1.1,
        bounce_amp: 0.022,
        bounce_period: 1.1,
        sway_x_amp: 0.010,
        sway_x_period: 2.2,
        roll_amp: 0.065,
        roll_period: 2.2,
        pitch_base_deg: 5.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: -0.014,
        gaze_x_amp: 0.012,
        gaze_x_period: 2.2,
        gaze_y_amp: 0.010,
        gaze_y_period: 1.1,
        eye_rx_scale: 1.12,
        eye_ry_scale: 0.88,
        base_lid: 0.0,
        blink_period: 0.0,
        blink_duration: 0.0,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        expression: EyeExpression::Surprised,
        breathe_amp: 0.032,
        breathe_period: 0.70,
        squash_amp: -0.044,
        squash_period: 0.70,
        bounce_amp: 0.026,
        bounce_period: 0.70,
        sway_x_amp: 0.0,
        sway_x_period: 0.0,
        roll_amp: 0.020,
        roll_period: 0.70,
        pitch_base_deg: 8.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: -0.016,
        gaze_x_amp: 0.0,
        gaze_x_period: 0.0,
        gaze_y_amp: 0.008,
        gaze_y_period: 0.70,
        eye_rx_scale: 1.18,
        eye_ry_scale: 1.24,
        base_lid: 0.0,
        blink_period: 0.0,
        blink_duration: 0.0,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 1.8,
    },
    StateMotion {
        expression: EyeExpression::Sleepy,
        breathe_amp: 0.024,
        breathe_period: 4.8,
        squash_amp: 0.016,
        squash_period: 4.8,
        bounce_amp: 0.006,
        bounce_period: 4.8,
        sway_x_amp: 0.006,
        sway_x_period: 5.4,
        roll_amp: 0.055,
        roll_period: 5.4,
        pitch_base_deg: -7.0,
        yaw_amp_deg: 0.0,
        yaw_period: 0.0,
        gaze_base_x: 0.0,
        gaze_base_y: 0.022,
        gaze_x_amp: 0.008,
        gaze_x_period: 5.4,
        gaze_y_amp: 0.006,
        gaze_y_period: 4.8,
        eye_rx_scale: 1.06,
        eye_ry_scale: 0.78,
        base_lid: 0.54,
        blink_period: 4.6,
        blink_duration: 0.36,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct MotionFrame {
    pub(crate) sx: f32,
    pub(crate) sy: f32,
    pub(crate) tx: f32,
    pub(crate) ty: f32,
    pub(crate) roll: f32,
    pub(crate) pitch_deg: f32,
    pub(crate) yaw_deg: f32,
    pub(crate) gaze_x: f32,
    pub(crate) gaze_y: f32,
    pub(crate) eye_rx_scale: f32,
    pub(crate) eye_ry_scale: f32,
    pub(crate) lid: f32,
    pub(crate) expression: EyeExpression,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PokeDelta {
    pub(crate) dsx: f32,
    pub(crate) dsy: f32,
    pub(crate) dty: f32,
    pub(crate) droll: f32,
    pub(crate) dpitch_deg: f32,
    pub(crate) dgaze_y: f32,
}

pub(crate) const fn still_motion() -> MotionFrame {
    MotionFrame {
        sx: 1.0,
        sy: 1.0,
        tx: 0.0,
        ty: 0.0,
        roll: 0.0,
        pitch_deg: 0.0,
        yaw_deg: 0.0,
        gaze_x: 0.012,
        gaze_y: -0.008,
        eye_rx_scale: 1.0,
        eye_ry_scale: 1.0,
        lid: 0.0,
        expression: EyeExpression::Neutral,
    }
}

pub(crate) fn sample_motion(state: State, seed: u64, t: f32) -> MotionFrame {
    let time = if t.is_finite() { t.max(0.0) } else { 0.0 };
    let spec = &STATE_MOTIONS[state as usize];
    let phase = seed_phase(seed);
    let env = envelope(spec, time, phase);
    let breathe = spec.breathe_amp * env * wave(spec.breathe_period, time, phase);
    let squash = spec.squash_amp * env * wave(spec.squash_period, time, phase + 0.5 * PI);
    let blink = sample_blink(spec.blink_period, spec.blink_duration, time, phase);
    let settle = if spec.decay_rate > 0.0 {
        (-spec.decay_rate * time).exp()
    } else {
        1.0
    };
    MotionFrame {
        sx: 1.0 + breathe + squash,
        sy: 1.0 + breathe - squash,
        tx: spec.sway_x_amp * env * wave(spec.sway_x_period, time, phase),
        ty: -spec.bounce_amp * env * wave(spec.bounce_period, time, phase),
        roll: spec.roll_amp * env * wave(spec.roll_period, time, phase),
        pitch_deg: spec.pitch_base_deg * settle,
        yaw_deg: spec.yaw_amp_deg * env * wave(spec.yaw_period, time, phase),
        gaze_x: spec.gaze_base_x * settle
            + spec.gaze_x_amp * env * wave(spec.gaze_x_period, time, phase),
        gaze_y: spec.gaze_base_y * settle
            + spec.gaze_y_amp * env * wave(spec.gaze_y_period, time, phase + 1.1),
        eye_rx_scale: 1.0 + (spec.eye_rx_scale - 1.0) * settle,
        eye_ry_scale: 1.0 + (spec.eye_ry_scale - 1.0) * settle,
        lid: (spec.base_lid * settle).max(blink).clamp(0.0, 1.0),
        expression: spec.expression,
    }
}

pub(crate) fn is_idle_between_blinks(state: State, seed: u64, t: f32) -> bool {
    if state != State::Idle {
        return false;
    }
    let spec = &STATE_MOTIONS[State::Idle as usize];
    let time = if t.is_finite() { t.max(0.0) } else { 0.0 };
    let cycle_t = blink_cycle_t(spec.blink_period, time, seed_phase(seed));
    cycle_t >= spec.blink_duration
}

pub(crate) fn next_blink_in(state: State, seed: u64, t: f32) -> Option<f32> {
    let spec = &STATE_MOTIONS[state as usize];
    if spec.blink_period <= 0.0 || spec.blink_duration <= 0.0 {
        return None;
    }
    let time = if t.is_finite() { t.max(0.0) } else { 0.0 };
    let cycle_t = blink_cycle_t(spec.blink_period, time, seed_phase(seed));
    if cycle_t < spec.blink_duration {
        return Some(0.0);
    }
    Some((spec.blink_period - cycle_t).max(0.0))
}

pub(crate) fn sample_poke(poke: Poke, elapsed: f32) -> PokeDelta {
    let duration = poke.duration();
    if !elapsed.is_finite() || elapsed <= 0.0 || elapsed >= duration {
        return PokeDelta::default();
    }
    let u = (elapsed / duration).clamp(0.0, 1.0);
    match poke {
        Poke::Spin => sample_spin(u),
        Poke::Bounce => sample_bounce(u),
        Poke::Nod => sample_nod(u),
    }
}

fn sample_spin(u: f32) -> PokeDelta {
    let pop = 0.03 * (PI * u).sin();
    PokeDelta {
        dsx: pop,
        dsy: pop,
        droll: PI * (1.0 - (PI * u).cos()),
        ..PokeDelta::default()
    }
}

fn sample_bounce(u: f32) -> PokeDelta {
    if u < BOUNCE_ANTICIPATE_END {
        let v = u / BOUNCE_ANTICIPATE_END;
        let bell = (PI * v).sin();
        return PokeDelta {
            dsx: 0.08 * bell,
            dsy: -0.10 * bell,
            dty: 0.018 * bell,
            ..PokeDelta::default()
        };
    }
    if u < BOUNCE_AIR_END {
        let v = (u - BOUNCE_ANTICIPATE_END) / (BOUNCE_AIR_END - BOUNCE_ANTICIPATE_END);
        let arc = (PI * v).sin();
        return PokeDelta {
            dsx: -0.04 * arc,
            dsy: 0.06 * arc,
            dty: -0.075 * arc,
            ..PokeDelta::default()
        };
    }
    let v = (u - BOUNCE_AIR_END) / (1.0 - BOUNCE_AIR_END);
    let bell = (PI * v).sin();
    PokeDelta {
        dsx: 0.08 * bell,
        dsy: -0.10 * bell,
        dty: 0.018 * bell,
        ..PokeDelta::default()
    }
}

fn sample_nod(u: f32) -> PokeDelta {
    let bell = (PI * u).sin().powi(2);
    PokeDelta {
        dty: 0.016 * bell,
        dpitch_deg: -NOD_PITCH_DEG * bell,
        dgaze_y: 0.022 * bell,
        ..PokeDelta::default()
    }
}

fn wave(period: f32, time: f32, shift: f32) -> f32 {
    if period <= 0.0 {
        0.0
    } else {
        (TAU * time / period + shift).sin()
    }
}

fn seed_phase(seed: u64) -> f32 {
    let mixed = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40;
    TAU * (mixed as f32) / 16_777_216.0
}

fn envelope(spec: &StateMotion, time: f32, phase: f32) -> f32 {
    if spec.decay_rate > 0.0 {
        return (-spec.decay_rate * time).exp();
    }
    if spec.burst_period <= 0.0 {
        return 1.0;
    }
    let shifted = time + (phase / TAU) * spec.burst_period;
    let frac = (shifted / spec.burst_period).fract();
    if frac >= spec.burst_duty {
        return 0.0;
    }
    let u = frac / spec.burst_duty;
    0.5 - 0.5 * (TAU * u).cos()
}

fn blink_cycle_t(period: f32, time: f32, phase: f32) -> f32 {
    let offset = 0.35 + 0.5 * (phase / TAU);
    (time + offset * period).rem_euclid(period)
}

fn sample_blink(period: f32, duration: f32, time: f32, phase: f32) -> f32 {
    if period <= 0.0 || duration <= 0.0 {
        return 0.0;
    }
    let cycle_t = blink_cycle_t(period, time, phase);
    if cycle_t >= duration {
        return 0.0;
    }
    let u = cycle_t / duration;
    0.5 - 0.5 * (TAU * u).cos()
}

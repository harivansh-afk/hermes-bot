use std::f32::consts::{PI, TAU};

use crate::types::State;

pub(crate) struct StateMotion {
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

pub(crate) const STATE_MOTIONS: [StateMotion; 6] = [
    StateMotion {
        breathe_amp: 0.018,
        breathe_period: 4.0,
        squash_amp: 0.008,
        squash_period: 4.0,
        bounce_amp: 0.006,
        bounce_period: 4.0,
        sway_x_amp: 0.004,
        sway_x_period: 5.2,
        roll_amp: 0.025,
        roll_period: 5.2,
        gaze_base_x: 0.012,
        gaze_base_y: -0.008,
        gaze_x_amp: 0.022,
        gaze_x_period: 4.8,
        gaze_y_amp: 0.012,
        gaze_y_period: 3.6,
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
        breathe_amp: 0.024,
        breathe_period: 2.8,
        squash_amp: 0.018,
        squash_period: 2.8,
        bounce_amp: 0.010,
        bounce_period: 2.8,
        sway_x_amp: 0.008,
        sway_x_period: 3.4,
        roll_amp: 0.075,
        roll_period: 3.4,
        gaze_base_x: 0.018,
        gaze_base_y: -0.042,
        gaze_x_amp: 0.030,
        gaze_x_period: 2.6,
        gaze_y_amp: 0.010,
        gaze_y_period: 1.9,
        eye_rx_scale: 0.96,
        eye_ry_scale: 0.88,
        base_lid: 0.08,
        blink_period: 4.6,
        blink_duration: 0.20,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        breathe_amp: 0.020,
        breathe_period: 0.85,
        squash_amp: 0.048,
        squash_period: 0.85,
        bounce_amp: 0.028,
        bounce_period: 0.85,
        sway_x_amp: 0.016,
        sway_x_period: 1.70,
        roll_amp: 0.095,
        roll_period: 1.70,
        gaze_base_x: 0.0,
        gaze_base_y: 0.0,
        gaze_x_amp: 0.048,
        gaze_x_period: 1.10,
        gaze_y_amp: 0.016,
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
        breathe_amp: 0.016,
        breathe_period: 3.6,
        squash_amp: 0.015,
        squash_period: 3.6,
        bounce_amp: 0.008,
        bounce_period: 3.6,
        sway_x_amp: 0.012,
        sway_x_period: 4.4,
        roll_amp: 0.045,
        roll_period: 4.4,
        gaze_base_x: 0.0,
        gaze_base_y: 0.022,
        gaze_x_amp: 0.020,
        gaze_x_period: 4.2,
        gaze_y_amp: 0.008,
        gaze_y_period: 3.6,
        eye_rx_scale: 1.12,
        eye_ry_scale: 0.68,
        base_lid: 0.42,
        blink_period: 3.2,
        blink_duration: 0.26,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 0.0,
    },
    StateMotion {
        breathe_amp: 0.036,
        breathe_period: 0.80,
        squash_amp: 0.026,
        squash_period: 0.80,
        bounce_amp: 0.018,
        bounce_period: 0.80,
        sway_x_amp: 0.026,
        sway_x_period: 0.40,
        roll_amp: 0.085,
        roll_period: 0.40,
        gaze_base_x: 0.0,
        gaze_base_y: -0.010,
        gaze_x_amp: 0.016,
        gaze_x_period: 0.80,
        gaze_y_amp: 0.010,
        gaze_y_period: 0.80,
        eye_rx_scale: 1.16,
        eye_ry_scale: 1.16,
        base_lid: 0.0,
        blink_period: 0.0,
        blink_duration: 0.0,
        burst_period: 1.8,
        burst_duty: 0.45,
        decay_rate: 0.0,
    },
    StateMotion {
        breathe_amp: 0.040,
        breathe_period: 0.90,
        squash_amp: 0.042,
        squash_period: 0.90,
        bounce_amp: 0.034,
        bounce_period: 0.90,
        sway_x_amp: 0.008,
        sway_x_period: 1.80,
        roll_amp: 0.060,
        roll_period: 1.80,
        gaze_base_x: 0.0,
        gaze_base_y: -0.022,
        gaze_x_amp: 0.010,
        gaze_x_period: 1.80,
        gaze_y_amp: 0.014,
        gaze_y_period: 0.90,
        eye_rx_scale: 1.08,
        eye_ry_scale: 0.84,
        base_lid: 0.14,
        blink_period: 0.0,
        blink_duration: 0.0,
        burst_period: 0.0,
        burst_duty: 1.0,
        decay_rate: 1.6,
    },
];

pub(crate) struct MotionFrame {
    pub(crate) sx: f32,
    pub(crate) sy: f32,
    pub(crate) tx: f32,
    pub(crate) ty: f32,
    pub(crate) roll: f32,
    pub(crate) gaze_x: f32,
    pub(crate) gaze_y: f32,
    pub(crate) eye_rx_scale: f32,
    pub(crate) eye_ry_scale: f32,
    pub(crate) lid: f32,
}

pub(crate) fn still_motion() -> MotionFrame {
    MotionFrame {
        sx: 1.0,
        sy: 1.0,
        tx: 0.0,
        ty: 0.0,
        roll: 0.0,
        gaze_x: 0.012,
        gaze_y: -0.008,
        eye_rx_scale: 1.0,
        eye_ry_scale: 1.0,
        lid: 0.0,
    }
}

pub(crate) fn sample_motion(state: State, seed: u64, t: f32) -> MotionFrame {
    let time = t.max(0.0);
    let spec = &STATE_MOTIONS[state_index(state)];
    let phase = seed_phase(seed);
    let env = envelope(spec, time, phase);
    let wave = |period: f32, shift: f32| -> f32 {
        if period <= 0.0 {
            0.0
        } else {
            (TAU * time / period + shift).sin()
        }
    };
    let breathe = spec.breathe_amp * env * wave(spec.breathe_period, phase);
    let squash = spec.squash_amp * env * wave(spec.squash_period, phase + 0.5 * PI);
    let blink = sample_blink(spec.blink_period, spec.blink_duration, time, phase);
    let settle = if spec.decay_rate > 0.0 {
        (-spec.decay_rate * time).exp()
    } else {
        1.0
    };
    MotionFrame {
        sx: 1.0 + breathe + squash,
        sy: 1.0 + breathe - squash,
        tx: spec.sway_x_amp * env * wave(spec.sway_x_period, phase),
        ty: -spec.bounce_amp * env * wave(spec.bounce_period, phase),
        roll: spec.roll_amp * env * wave(spec.roll_period, phase),
        gaze_x: spec.gaze_base_x * settle + spec.gaze_x_amp * env * wave(spec.gaze_x_period, phase),
        gaze_y: spec.gaze_base_y * settle
            + spec.gaze_y_amp * env * wave(spec.gaze_y_period, phase + 1.1),
        eye_rx_scale: 1.0 + (spec.eye_rx_scale - 1.0) * settle,
        eye_ry_scale: 1.0 + (spec.eye_ry_scale - 1.0) * settle,
        lid: (spec.base_lid * settle).max(blink).clamp(0.0, 1.0),
    }
}

fn state_index(state: State) -> usize {
    match state {
        State::Idle => 0,
        State::Thinking => 1,
        State::Working => 2,
        State::Waiting => 3,
        State::Blocked => 4,
        State::Done => 5,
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

fn sample_blink(period: f32, duration: f32, time: f32, phase: f32) -> f32 {
    if period <= 0.0 || duration <= 0.0 {
        return 0.0;
    }
    let offset = 0.35 + 0.5 * (phase / TAU);
    let cycle_t = (time + offset * period).rem_euclid(period);
    if cycle_t >= duration {
        return 0.0;
    }
    let u = cycle_t / duration;
    0.5 - 0.5 * (TAU * u).cos()
}

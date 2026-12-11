use std::f32::consts::{PI, TAU};

use crate::types::{EyeExpression, Poke, State};

pub(crate) const NOD_PITCH_DEG: f32 = 16.0;
pub(crate) const CHEER_SECS: f32 = 3.0;
pub(crate) const BLINK_SECS: f32 = 0.16;
pub(crate) const IDLE_CYCLE_MIN: f32 = 4.2;
pub(crate) const IDLE_CYCLE_SPAN: f32 = 2.6;
const BOUNCE_ANTICIPATE_END: f32 = 0.18;
const BOUNCE_AIR_END: f32 = 0.72;
const IDLE_START_MIN: f32 = 0.5;
const IDLE_START_SPAN: f32 = 1.2;
const DOUBLE_BLINK_GAP: f32 = 0.10;
const GLANCE_IN: f32 = 0.28;
const GLANCE_HOLD: f32 = 1.1;
const GLANCE_OUT: f32 = 0.36;
const GLANCE_TURN_DEG: f32 = 30.0;
const PHRASE: [f32; 6] = [-1.0, 0.85, 0.0, -0.7, 1.0, 0.0];
const GLANCES: [(f32, f32); 4] = [(-0.30, 0.04), (-0.18, 0.14), (-0.06, -0.10), (0.06, 0.10)];

const SALT_PERIOD: u64 = 1;
const SALT_PHASE: u64 = 2;
const SALT_KIND: u64 = 3;
const SALT_START: u64 = 4;
const SALT_BEAT: u64 = 5;
const SALT_AMP: u64 = 6;
const SALT_BLINK: u64 = 7;
const SALT_DIP: u64 = 8;
const SALT_DRIFT: u64 = 9;

#[derive(Clone, Copy, Debug, PartialEq)]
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
    pub(crate) face: f32,
    pub(crate) expression: EyeExpression,
}

impl MotionFrame {
    pub(crate) const REST: Self = Self {
        sx: 1.0,
        sy: 1.0,
        tx: 0.0,
        ty: 0.0,
        roll: 0.0,
        pitch_deg: 0.0,
        yaw_deg: 0.0,
        gaze_x: 0.0,
        gaze_y: 0.0,
        eye_rx_scale: 1.0,
        eye_ry_scale: 1.0,
        lid: 0.0,
        face: 0.0,
        expression: EyeExpression::Neutral,
    };

    const FACING: Self = Self {
        face: 1.0,
        ..Self::REST
    };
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

#[derive(Clone, Copy)]
struct Tempo {
    beat: f32,
    swing: f32,
    amp_deg: f32,
    eye_rx: f32,
    eye_ry: f32,
    look_y: f32,
    blink_every: f32,
}

const WORKING: Tempo = Tempo {
    beat: 0.86,
    swing: 0.28,
    amp_deg: 16.0,
    eye_rx: 1.9,
    eye_ry: 1.6,
    look_y: 0.0,
    blink_every: 2.9,
};

const SEARCHING: Tempo = Tempo {
    beat: 0.76,
    amp_deg: 17.0,
    look_y: -0.03,
    ..WORKING
};

const STREAMING: Tempo = Tempo {
    beat: 0.66,
    swing: 0.24,
    amp_deg: 10.0,
    eye_rx: 1.8,
    eye_ry: 1.55,
    ..WORKING
};

const THINKING: Tempo = Tempo {
    beat: 1.1,
    swing: 0.32,
    amp_deg: 12.0,
    eye_rx: 1.75,
    eye_ry: 1.55,
    look_y: -0.08,
    blink_every: 3.3,
};

const READING: Tempo = Tempo {
    beat: 1.0,
    swing: 0.3,
    amp_deg: 8.0,
    eye_rx: 1.75,
    eye_ry: 1.45,
    look_y: 0.07,
    blink_every: 3.1,
};

#[derive(Clone, Copy)]
enum IdleEvent {
    Blink,
    DoubleBlink,
    Glance(f32, f32),
}

impl IdleEvent {
    fn duration(self) -> f32 {
        match self {
            Self::Blink => BLINK_SECS,
            Self::DoubleBlink => 2.0 * BLINK_SECS + DOUBLE_BLINK_GAP,
            Self::Glance(..) => GLANCE_IN + GLANCE_HOLD + GLANCE_OUT,
        }
    }
}

pub(crate) fn sample_motion(state: State, seed: u64, t: f32) -> MotionFrame {
    let time = if t.is_finite() { t.max(0.0) } else { 0.0 };
    match state {
        State::Idle => idle(seed, time),
        State::Listening => listening(seed, time),
        State::Thinking => busy(THINKING, seed, time),
        State::Streaming => busy(STREAMING, seed, time),
        State::Searching => busy(SEARCHING, seed, time),
        State::Reading => busy(READING, seed, time),
        State::Working => busy(WORKING, seed, time),
        State::Waiting => waiting(seed, time),
        State::Blocked => blocked(seed, time),
        State::Finished | State::Done => cheer(seed, time, true),
        State::Happy => cheer(seed, time, false),
        State::Surprised => surprised(seed, time),
        State::Sleepy => sleepy(seed, time),
    }
}

pub(crate) fn is_static(state: State, seed: u64, t: f32) -> bool {
    let time = if t.is_finite() { t.max(0.0) } else { 0.0 };
    match state {
        State::Idle => idle_event_at(seed, time).is_none(),
        State::Finished | State::Done => time >= CHEER_SECS,
        _ => false,
    }
}

pub(crate) fn next_event_in(state: State, seed: u64, t: f32) -> Option<f32> {
    let time = if t.is_finite() { t.max(0.0) } else { 0.0 };
    match state {
        State::Idle => Some(next_idle_event_in(seed, time)),
        State::Finished | State::Done if time >= CHEER_SECS => None,
        _ => Some(0.0),
    }
}

fn mix(seed: u64, salt: u64, index: u64) -> u64 {
    let mut z =
        seed ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ index.wrapping_mul(0xd1b5_4a32_d192_ed03);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn unit(seed: u64, salt: u64, index: u64) -> f32 {
    ((mix(seed, salt, index) >> 40) as f32) / 16_777_216.0
}

fn ease(x: f32) -> f32 {
    0.5 - 0.5 * (PI * x.clamp(0.0, 1.0)).cos()
}

fn bell(x: f32) -> f32 {
    if (0.0..=1.0).contains(&x) {
        (PI * x).sin().powi(2)
    } else {
        0.0
    }
}

fn blink_lid(u: f32) -> f32 {
    if !(0.0..1.0).contains(&u) {
        0.0
    } else if u < 0.4 {
        ease(u / 0.4)
    } else {
        1.0 - ease((u - 0.4) / 0.6)
    }
}

fn periodic_blink(seed: u64, t: f32, every: f32) -> f32 {
    let shifted = t + every * unit(seed, SALT_BLINK, 0);
    let cycle = (shifted / every).floor();
    let local = shifted - cycle * every;
    let start = 0.35 * every * unit(seed, SALT_BLINK, cycle as u64 + 1);
    blink_lid((local - start) / BLINK_SECS)
}

fn idle_period(seed: u64) -> f32 {
    IDLE_CYCLE_MIN + IDLE_CYCLE_SPAN * unit(seed, SALT_PERIOD, 0)
}

fn idle_event(seed: u64, cycle: u64) -> (IdleEvent, f32) {
    let start = IDLE_START_MIN + IDLE_START_SPAN * unit(seed, SALT_START, cycle);
    let roll = unit(seed, SALT_KIND, cycle);
    let event = if roll < 0.5 {
        IdleEvent::Blink
    } else if roll < 0.7 {
        IdleEvent::DoubleBlink
    } else {
        let (gx, gy) = GLANCES[(mix(seed, SALT_KIND, cycle) & 3) as usize];
        IdleEvent::Glance(gx, gy)
    };
    (event, start)
}

fn idle_clock(seed: u64, t: f32) -> (f32, u64, f32) {
    let period = idle_period(seed);
    let (first, first_start) = idle_event(seed, 0);
    let quiet_from = first_start + first.duration();
    let phase = quiet_from + (period - quiet_from) * unit(seed, SALT_PHASE, 0);
    let shifted = t + phase;
    let cycle = (shifted / period).floor();
    (period, cycle as u64, shifted - cycle * period)
}

fn idle_event_at(seed: u64, t: f32) -> Option<(IdleEvent, f32)> {
    let (_, cycle, local) = idle_clock(seed, t);
    let (event, start) = idle_event(seed, cycle);
    let u = local - start;
    (u >= 0.0 && u < event.duration()).then_some((event, u))
}

fn next_idle_event_in(seed: u64, t: f32) -> f32 {
    let (period, cycle, local) = idle_clock(seed, t);
    let (event, start) = idle_event(seed, cycle);
    if local < start {
        return start - local;
    }
    if local < start + event.duration() {
        return 0.0;
    }
    let (_, next_start) = idle_event(seed, cycle + 1);
    period - local + next_start
}

fn idle(seed: u64, t: f32) -> MotionFrame {
    let Some((event, u)) = idle_event_at(seed, t) else {
        return MotionFrame::REST;
    };
    match event {
        IdleEvent::Blink => MotionFrame {
            lid: blink_lid(u / BLINK_SECS),
            ..MotionFrame::REST
        },
        IdleEvent::DoubleBlink => MotionFrame {
            lid: blink_lid(u / BLINK_SECS)
                .max(blink_lid((u - BLINK_SECS - DOUBLE_BLINK_GAP) / BLINK_SECS)),
            ..MotionFrame::REST
        },
        IdleEvent::Glance(gx, gy) => glance(gx, gy, u),
    }
}

fn glance(gx: f32, gy: f32, u: f32) -> MotionFrame {
    let away = ease(u / GLANCE_IN) - ease((u - GLANCE_IN - GLANCE_HOLD) / GLANCE_OUT);
    MotionFrame {
        gaze_x: gx * away,
        gaze_y: gy * away,
        yaw_deg: gx * GLANCE_TURN_DEG * away,
        pitch_deg: -gy * GLANCE_TURN_DEG * away,
        lid: blink_lid(u / BLINK_SECS),
        ..MotionFrame::REST
    }
}

fn beat_target(tempo: Tempo, seed: u64, beat: u64) -> f32 {
    let offset = mix(seed, SALT_BEAT, 0) % 6;
    let shape = PHRASE[((beat + offset) % 6) as usize];
    let jitter = 0.85 + 0.3 * unit(seed, SALT_AMP, beat);
    shape * tempo.amp_deg.to_radians() * jitter
}

fn busy(tempo: Tempo, seed: u64, t: f32) -> MotionFrame {
    let shifted = t + 6.0 * tempo.beat * unit(seed, SALT_PHASE, 1) + 6.0 * tempo.beat;
    let beat = (shifted / tempo.beat).floor();
    let local = shifted - beat * tempo.beat;
    let index = beat as u64;
    let from = beat_target(tempo, seed, index - 1);
    let to = beat_target(tempo, seed, index);
    let swing = (local / tempo.swing).min(1.0);
    let roll = from + (to - from) * ease(swing);
    let push = (PI * swing).sin() * ((to - from).abs() / tempo.amp_deg.to_radians()).min(1.0);
    let dip = if to == 0.0 {
        let strength = 0.4 + 0.6 * unit(seed, SALT_DIP, index);
        strength * bell((local - tempo.swing) / (tempo.beat - tempo.swing))
    } else {
        0.0
    };
    let drift = TAU * unit(seed, SALT_DRIFT, 0);
    MotionFrame {
        sx: 1.0 + 0.02 * push,
        sy: 1.0 - 0.015 * push,
        tx: -0.09 * roll,
        ty: 0.018 * dip,
        roll,
        gaze_x: -0.28 * roll + 0.05 * (TAU * t / 2.3 + drift).sin(),
        gaze_y: tempo.look_y + 0.03 * (TAU * t / 3.1 + 2.0 * drift).sin() + 0.07 * dip,
        eye_rx_scale: tempo.eye_rx,
        eye_ry_scale: tempo.eye_ry,
        lid: periodic_blink(seed, t, tempo.blink_every),
        ..MotionFrame::FACING
    }
}

fn listening(seed: u64, t: f32) -> MotionFrame {
    let phase = TAU * unit(seed, SALT_PHASE, 2);
    MotionFrame {
        pitch_deg: -3.0 + 3.0 * (TAU * t / 2.4 + phase).sin(),
        gaze_y: 0.02 * (TAU * t / 2.4 + phase).sin(),
        eye_rx_scale: 1.12,
        eye_ry_scale: 1.12,
        lid: periodic_blink(seed, t, 3.6),
        ..MotionFrame::FACING
    }
}

fn waiting(seed: u64, t: f32) -> MotionFrame {
    let phase = TAU * unit(seed, SALT_PHASE, 3);
    let breath = (TAU * t / 3.6 + phase).sin();
    MotionFrame {
        sx: 1.0 + 0.008 * breath,
        sy: 1.0 - 0.012 * breath,
        roll: 0.04 * (TAU * t / 4.4 + phase).sin(),
        face: 0.35,
        lid: periodic_blink(seed, t, 4.2),
        expression: EyeExpression::Calm,
        ..MotionFrame::REST
    }
}

fn blocked(seed: u64, t: f32) -> MotionFrame {
    let every = 2.6;
    let shifted = t + every * unit(seed, SALT_PHASE, 4);
    let local = shifted - (shifted / every).floor() * every;
    let u = local / 0.9;
    let wiggle = if u < 1.0 {
        0.16 * (TAU * 3.2 * u).sin() * (1.0 - u).powi(2)
    } else {
        0.0
    };
    MotionFrame {
        roll: wiggle,
        ty: -0.02 * bell(u),
        eye_rx_scale: 1.15,
        eye_ry_scale: 1.1,
        lid: periodic_blink(seed, t, 3.4),
        expression: EyeExpression::Sad,
        ..MotionFrame::FACING
    }
}

fn cheer(seed: u64, t: f32, settles: bool) -> MotionFrame {
    if settles && t >= CHEER_SECS {
        return MotionFrame::REST;
    }
    let fade = if settles {
        1.0 - ease((t - (CHEER_SECS - 0.8)) / 0.8)
    } else {
        1.0
    };
    let phase = TAU * unit(seed, SALT_PHASE, 5);
    let hop = if t < 0.5 { (PI * t / 0.5).sin() } else { 0.0 };
    let land = bell((t - 0.5) / 0.24);
    MotionFrame {
        sx: 1.0 - 0.03 * hop + 0.05 * land,
        sy: 1.0 + 0.04 * hop - 0.05 * land,
        ty: -0.045 * hop + 0.01 * land,
        roll: 0.07 * (TAU * t / 1.4 + phase).sin() * fade * ease(t / 0.4),
        gaze_y: -0.04 * fade,
        face: fade,
        expression: if fade > 0.5 {
            EyeExpression::Happy
        } else {
            EyeExpression::Neutral
        },
        ..MotionFrame::REST
    }
}

fn surprised(seed: u64, t: f32) -> MotionFrame {
    let pop = 0.07 * (-5.0 * t).exp() * (TAU * 2.2 * t).sin();
    let phase = TAU * unit(seed, SALT_PHASE, 6);
    MotionFrame {
        sx: 1.0 + pop,
        sy: 1.0 + pop,
        ty: -0.01 * (TAU * t / 1.4 + phase).sin(),
        eye_rx_scale: 1.4,
        eye_ry_scale: 1.05,
        lid: periodic_blink(seed, t, 3.8),
        expression: EyeExpression::Surprised,
        ..MotionFrame::FACING
    }
}

fn sleepy(seed: u64, t: f32) -> MotionFrame {
    let phase = TAU * unit(seed, SALT_PHASE, 7);
    let breath = (TAU * t / 4.8 + phase).sin();
    MotionFrame {
        sx: 1.0 - 0.008 * breath,
        sy: 1.0 + 0.015 * breath,
        pitch_deg: -6.0,
        gaze_y: 0.05,
        face: 0.6,
        lid: 0.55_f32.max(periodic_blink(seed, t, 4.6)),
        expression: EyeExpression::Sleepy,
        ..MotionFrame::REST
    }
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
        let bell = (PI * u / BOUNCE_ANTICIPATE_END).sin();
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

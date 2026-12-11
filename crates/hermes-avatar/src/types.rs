use crate::ball::Ball;

const FNV32_OFFSET_BASIS: u32 = 2_166_136_261;
const FNV32_PRIME: u32 = 16_777_619;
const FNV64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;
const COLOR_MIX_SALT: u32 = 0x9e37_79b9;
const MAIN_BOT_ID: &str = "default";
const EXTRA_SHADES: &str = "shades";
const EXTRA_WINGS: &str = "wings";
const EXTRA_HORNS: &str = "horns";
const SHADE_DARK_LUMA: u32 = 60;
const SHADE_LIGHTEN: f32 = 0.24;
const SHADE_DARKEN: f32 = 0.32;

pub const BLEED: f32 = 1.24;
pub const GRADIENT_ANGLE_DEG: f32 = 135.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Shape {
    Blob = 0,
    Pebble = 1,
    Bean = 2,
    Egg = 3,
    Squircle = 4,
    Tablet = 5,
    Capsule = 6,
    Cylinder = 7,
    Hex = 8,
    Gem = 9,
    Crystal = 10,
    Wedge = 11,
    Shield = 12,
    Dome = 13,
    Arch = 14,
    Cloud = 15,
    Teardrop = 16,
    Leaf = 17,
    Square = 18,
    Sparkle = 19,
    Clover = 20,
    Flower = 21,
    Heart = 22,
    House = 23,
    Star = 24,
}

const SHAPE_NAMES: [&str; 25] = [
    "blob", "pebble", "bean", "egg", "squircle", "tablet", "capsule", "cylinder", "hex", "gem",
    "crystal", "wedge", "shield", "dome", "arch", "cloud", "teardrop", "leaf", "square", "sparkle",
    "clover", "flower", "heart", "house", "star",
];

const DESKTOP_SHAPES: [&str; 25] = [
    "blob", "circle", "blob", "circle", "squircle", "pill", "pill", "pill", "hexagon", "hexagon",
    "hexagon", "triangle", "triangle", "circle", "pill", "cloud", "drop", "drop", "squircle",
    "blob", "cloud", "cloud", "drop", "squircle", "blob",
];

impl Shape {
    pub const ALL: [Self; 25] = [
        Self::Blob,
        Self::Pebble,
        Self::Bean,
        Self::Egg,
        Self::Squircle,
        Self::Tablet,
        Self::Capsule,
        Self::Cylinder,
        Self::Hex,
        Self::Gem,
        Self::Crystal,
        Self::Wedge,
        Self::Shield,
        Self::Dome,
        Self::Arch,
        Self::Cloud,
        Self::Teardrop,
        Self::Leaf,
        Self::Square,
        Self::Sparkle,
        Self::Clover,
        Self::Flower,
        Self::Heart,
        Self::House,
        Self::Star,
    ];

    pub const PICKER: [Self; 13] = [
        Self::Blob,
        Self::Cloud,
        Self::Square,
        Self::Sparkle,
        Self::Clover,
        Self::Heart,
        Self::Flower,
        Self::Teardrop,
        Self::Tablet,
        Self::Wedge,
        Self::House,
        Self::Star,
        Self::Hex,
    ];

    pub const DEFAULT_POOL: [Self; 8] = [
        Self::Blob,
        Self::Pebble,
        Self::Squircle,
        Self::Tablet,
        Self::Wedge,
        Self::Hex,
        Self::Cloud,
        Self::Teardrop,
    ];

    pub const fn as_str(self) -> &'static str {
        SHAPE_NAMES[self as usize]
    }

    pub fn parse(name: &str) -> Option<Self> {
        SHAPE_NAMES
            .iter()
            .position(|&entry| entry == name)
            .map(|idx| Self::ALL[idx])
    }

    pub const fn nearest_desktop_shape(self) -> &'static str {
        DESKTOP_SHAPES[self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorPalette {
    pub gradient_start: [u8; 3],
    pub gradient_end: [u8; 3],
    pub ink: [u8; 3],
    pub user_bubble: [u8; 4],
}

#[derive(Clone, Copy)]
struct ColorSpec {
    name: &'static str,
    light: ColorPalette,
    dark: ColorPalette,
}

const COLOR_SPECS: [ColorSpec; 12] = [
    ColorSpec {
        name: "black",
        light: ColorPalette {
            gradient_start: [0x14, 0x14, 0x14],
            gradient_end: [0x14, 0x14, 0x14],
            ink: [0x00, 0x00, 0x00],
            user_bubble: [0x1C, 0x1C, 0x1C, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0xFF, 0xFF, 0xFF],
            gradient_end: [0xFF, 0xFF, 0xFF],
            ink: [0xFF, 0xFF, 0xFF],
            user_bubble: [0xF5, 0xF5, 0xF5, 0x2E],
        },
    },
    ColorSpec {
        name: "brown",
        light: ColorPalette {
            gradient_start: [0xA1, 0x6C, 0x39],
            gradient_end: [0xA1, 0x6C, 0x39],
            ink: [0xA2, 0x79, 0x52],
            user_bubble: [0x86, 0x59, 0x2E, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0xA1, 0x6C, 0x39],
            gradient_end: [0xA1, 0x6C, 0x39],
            ink: [0x85, 0x5C, 0x36],
            user_bubble: [0x8C, 0x5D, 0x31, 0xFF],
        },
    },
    ColorSpec {
        name: "red",
        light: ColorPalette {
            gradient_start: [0xFC, 0x2D, 0x3E],
            gradient_end: [0xFC, 0x2D, 0x3E],
            ink: [0xFF, 0x3E, 0x51],
            user_bubble: [0xC8, 0x25, 0x32, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0xFC, 0x2D, 0x3E],
            gradient_end: [0xFC, 0x2D, 0x3E],
            ink: [0xE0, 0x21, 0x35],
            user_bubble: [0xCF, 0x2B, 0x35, 0xFF],
        },
    },
    ColorSpec {
        name: "orange",
        light: ColorPalette {
            gradient_start: [0xFA, 0x67, 0x10],
            gradient_end: [0xFA, 0x67, 0x10],
            ink: [0xFF, 0x78, 0x1C],
            user_bubble: [0xD2, 0x55, 0x0A, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0xFA, 0x67, 0x10],
            gradient_end: [0xFA, 0x67, 0x10],
            ink: [0xFF, 0x67, 0x00],
            user_bubble: [0xCD, 0x53, 0x09, 0xFF],
        },
    },
    ColorSpec {
        name: "yellow",
        light: ColorPalette {
            gradient_start: [0xF7, 0x94, 0x10],
            gradient_end: [0xF7, 0x94, 0x10],
            ink: [0xFF, 0xAF, 0x38],
            user_bubble: [0xC2, 0x73, 0x0B, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0xF7, 0x94, 0x10],
            gradient_end: [0xF7, 0x94, 0x10],
            ink: [0xFF, 0x98, 0x00],
            user_bubble: [0xC8, 0x77, 0x0C, 0xFF],
        },
    },
    ColorSpec {
        name: "lemon",
        light: ColorPalette {
            gradient_start: [0xFF, 0xD4, 0x00],
            gradient_end: [0xFF, 0xD4, 0x00],
            ink: [0xFF, 0xD4, 0x00],
            user_bubble: [0xC2, 0x73, 0x0B, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0xFF, 0xD4, 0x00],
            gradient_end: [0xFF, 0xD4, 0x00],
            ink: [0xFF, 0xD4, 0x00],
            user_bubble: [0xC8, 0x77, 0x0C, 0xFF],
        },
    },
    ColorSpec {
        name: "green",
        light: ColorPalette {
            gradient_start: [0x14, 0xC3, 0x70],
            gradient_end: [0x14, 0xC3, 0x70],
            ink: [0x00, 0xC9, 0x72],
            user_bubble: [0x0D, 0x96, 0x55, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0x14, 0xC3, 0x70],
            gradient_end: [0x14, 0xC3, 0x70],
            ink: [0x00, 0x99, 0x57],
            user_bubble: [0x0E, 0x9F, 0x5A, 0xFF],
        },
    },
    ColorSpec {
        name: "cyan",
        light: ColorPalette {
            gradient_start: [0x15, 0xB8, 0xA4],
            gradient_end: [0x15, 0xB8, 0xA4],
            ink: [0x1C, 0xC3, 0xB0],
            user_bubble: [0x0D, 0x93, 0x81, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0x15, 0xB8, 0xA4],
            gradient_end: [0x15, 0xB8, 0xA4],
            ink: [0x00, 0xA5, 0x92],
            user_bubble: [0x0E, 0x98, 0x86, 0xFF],
        },
    },
    ColorSpec {
        name: "blue",
        light: ColorPalette {
            gradient_start: [0x17, 0x84, 0xFC],
            gradient_end: [0x17, 0x84, 0xFC],
            ink: [0x2A, 0x92, 0xFE],
            user_bubble: [0x12, 0x6F, 0xD4, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0x17, 0x84, 0xFC],
            gradient_end: [0x17, 0x84, 0xFC],
            ink: [0x0E, 0x74, 0xE0],
            user_bubble: [0x11, 0x6D, 0xD2, 0xFF],
        },
    },
    ColorSpec {
        name: "violet",
        light: ColorPalette {
            gradient_start: [0x91, 0x5B, 0xFC],
            gradient_end: [0x91, 0x5B, 0xFC],
            ink: [0xA9, 0x7E, 0xFE],
            user_bubble: [0x74, 0x42, 0xD1, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0x91, 0x5B, 0xFC],
            gradient_end: [0x91, 0x5B, 0xFC],
            ink: [0x80, 0x4E, 0xE0],
            user_bubble: [0x78, 0x45, 0xD7, 0xFF],
        },
    },
    ColorSpec {
        name: "magenta",
        light: ColorPalette {
            gradient_start: [0xFB, 0x33, 0x99],
            gradient_end: [0xFB, 0x33, 0x99],
            ink: [0xFF, 0x5E, 0xB1],
            user_bubble: [0xC8, 0x27, 0x79, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0xFB, 0x33, 0x99],
            gradient_end: [0xFB, 0x33, 0x99],
            ink: [0xE0, 0x2A, 0x88],
            user_bubble: [0xCF, 0x29, 0x7E, 0xFF],
        },
    },
    ColorSpec {
        name: "gray",
        light: ColorPalette {
            gradient_start: [0x77, 0x77, 0x77],
            gradient_end: [0x77, 0x77, 0x77],
            ink: [0x95, 0x95, 0x95],
            user_bubble: [0x1C, 0x1C, 0x1C, 0xFF],
        },
        dark: ColorPalette {
            gradient_start: [0x77, 0x77, 0x77],
            gradient_end: [0x77, 0x77, 0x77],
            ink: [0x77, 0x77, 0x77],
            user_bubble: [0xF5, 0xF5, 0xF5, 0x2E],
        },
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Color {
    Black = 0,
    Brown = 1,
    Red = 2,
    Orange = 3,
    Yellow = 4,
    Lemon = 5,
    Green = 6,
    Cyan = 7,
    Blue = 8,
    Violet = 9,
    Magenta = 10,
    Gray = 11,
}

impl Color {
    pub const ALL: [Self; 12] = [
        Self::Black,
        Self::Brown,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Lemon,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Violet,
        Self::Magenta,
        Self::Gray,
    ];

    pub const DEFAULT_POOL: [Self; 10] = [
        Self::Brown,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Violet,
        Self::Magenta,
        Self::Gray,
    ];

    pub const ROSTER: [Self; 11] = [
        Self::Brown,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Lemon,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Violet,
        Self::Magenta,
        Self::Gray,
    ];

    pub const fn as_str(self) -> &'static str {
        COLOR_SPECS[self as usize].name
    }

    pub fn parse(name: &str) -> Option<Self> {
        COLOR_SPECS
            .iter()
            .position(|spec| spec.name == name)
            .map(|idx| Self::ALL[idx])
    }

    pub const fn rgb(self) -> [u8; 3] {
        COLOR_SPECS[self as usize].light.gradient_start
    }

    pub const fn fill(self, theme: Theme) -> [u8; 3] {
        self.palette(theme).gradient_start
    }

    pub const fn palette(self, theme: Theme) -> ColorPalette {
        let spec = &COLOR_SPECS[self as usize];
        match theme {
            Theme::Light => spec.light,
            Theme::Dark => spec.dark,
        }
    }

    pub fn shade(self, theme: Theme) -> [u8; 3] {
        let fill = self.fill(theme);
        let luma = fill.iter().map(|&c| u32::from(c)).sum::<u32>() / 3;
        let (toward, weight) = if luma < SHADE_DARK_LUMA {
            (255.0, SHADE_LIGHTEN)
        } else {
            (0.0, SHADE_DARKEN)
        };
        fill.map(|c| (f32::from(c) + (toward - f32::from(c)) * weight).round() as u8)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Texture {
    #[default]
    Flat = 0,
    Halftone = 1,
}

const TEXTURE_NAMES: [&str; 2] = ["flat", "halftone"];

impl Texture {
    pub const ALL: [Self; 2] = [Self::Flat, Self::Halftone];

    pub const fn as_str(self) -> &'static str {
        TEXTURE_NAMES[self as usize]
    }

    pub fn parse(name: &str) -> Option<Self> {
        TEXTURE_NAMES
            .iter()
            .position(|&entry| entry == name)
            .map(|idx| Self::ALL[idx])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Extras {
    pub shades: bool,
    pub wings: bool,
    pub horns: bool,
    pub texture: Texture,
}

impl Extras {
    pub const NAMES: [&'static str; 4] = [
        EXTRA_SHADES,
        EXTRA_WINGS,
        EXTRA_HORNS,
        TEXTURE_NAMES[Texture::Halftone as usize],
    ];

    pub fn has(self, name: &str) -> bool {
        match name {
            EXTRA_SHADES => self.shades,
            EXTRA_WINGS => self.wings,
            EXTRA_HORNS => self.horns,
            other => self.texture != Texture::Flat && Texture::parse(other) == Some(self.texture),
        }
    }

    pub fn toggled(self, name: &str) -> Self {
        match name {
            EXTRA_SHADES => Self {
                shades: !self.shades,
                ..self
            },
            EXTRA_WINGS => Self {
                wings: !self.wings,
                ..self
            },
            EXTRA_HORNS => Self {
                horns: !self.horns,
                ..self
            },
            other => match Texture::parse(other) {
                Some(texture) if texture != self.texture => Self { texture, ..self },
                Some(_) => Self {
                    texture: Texture::Flat,
                    ..self
                },
                None => self,
            },
        }
    }

    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        names.into_iter().fold(Self::default(), |extras, name| {
            if extras.has(name) {
                extras
            } else {
                extras.toggled(name)
            }
        })
    }

    pub fn names(self) -> Vec<&'static str> {
        Self::NAMES
            .into_iter()
            .filter(|name| self.has(name))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    pub shape: Shape,
    pub color: Color,
    pub extras: Extras,
}

impl Look {
    pub fn from_id(id: &str) -> Self {
        if id == MAIN_BOT_ID {
            return Self {
                shape: Shape::Blob,
                color: Color::Black,
                extras: Extras::default(),
            };
        }
        let hash = fnv1a_32(id.as_bytes());
        let shape_idx = (avalanche_32(hash) as usize) % Shape::PICKER.len();
        let color_idx = (avalanche_32(hash ^ COLOR_MIX_SALT) as usize) % Color::ROSTER.len();
        Self {
            shape: Shape::PICKER[shape_idx],
            color: Color::ROSTER[color_idx],
            extras: Extras::default(),
        }
    }

    pub const fn nearest_desktop_shape(self) -> &'static str {
        self.shape.nearest_desktop_shape()
    }

    pub fn into_identity(self, id: &str) -> Identity {
        Identity::from_look(self, fnv1a_64(id.as_bytes()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum State {
    Idle = 0,
    Listening = 1,
    Thinking = 2,
    Streaming = 3,
    Searching = 4,
    Reading = 5,
    Working = 6,
    Waiting = 7,
    Blocked = 8,
    Finished = 9,
    Done = 10,
    Happy = 11,
    Surprised = 12,
    Sleepy = 13,
}

const STATE_NAMES: [&str; 14] = [
    "idle",
    "listening",
    "thinking",
    "streaming",
    "searching",
    "reading",
    "working",
    "waiting",
    "blocked",
    "finished",
    "done",
    "happy",
    "surprised",
    "sleepy",
];

impl State {
    pub const ALL: [Self; 14] = [
        Self::Idle,
        Self::Listening,
        Self::Thinking,
        Self::Streaming,
        Self::Searching,
        Self::Reading,
        Self::Working,
        Self::Waiting,
        Self::Blocked,
        Self::Finished,
        Self::Done,
        Self::Happy,
        Self::Surprised,
        Self::Sleepy,
    ];

    pub const fn as_str(self) -> &'static str {
        STATE_NAMES[self as usize]
    }

    pub fn parse(name: &str) -> Option<Self> {
        STATE_NAMES
            .iter()
            .position(|&entry| entry == name)
            .map(|idx| Self::ALL[idx])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum EyeExpression {
    Neutral = 0,
    Happy = 1,
    Surprised = 2,
    Inspecting = 3,
    Sad = 4,
    Sleepy = 5,
    Squinted = 6,
    Calm = 7,
}

const EXPRESSION_NAMES: [&str; 8] = [
    "neutral",
    "happy",
    "surprised",
    "inspecting",
    "sad",
    "sleepy",
    "squinted",
    "calm",
];

impl EyeExpression {
    pub const ALL: [Self; 8] = [
        Self::Neutral,
        Self::Happy,
        Self::Surprised,
        Self::Inspecting,
        Self::Sad,
        Self::Sleepy,
        Self::Squinted,
        Self::Calm,
    ];

    pub const fn as_str(self) -> &'static str {
        EXPRESSION_NAMES[self as usize]
    }

    pub fn parse(name: &str) -> Option<Self> {
        EXPRESSION_NAMES
            .iter()
            .position(|&entry| entry == name)
            .map(|idx| Self::ALL[idx])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Poke {
    Spin,
    Bounce,
    Nod,
}

impl Poke {
    pub const fn duration(self) -> f32 {
        match self {
            Self::Spin => 0.90,
            Self::Bounce => 0.62,
            Self::Nod => 0.50,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    pub shape: Shape,
    pub color: Color,
    pub extras: Extras,
    pub seed: u64,
}

impl Identity {
    pub fn from_name(name: &str) -> Self {
        Look::from_id(name).into_identity(name)
    }

    pub const fn from_look(look: Look, seed: u64) -> Self {
        Self {
            shape: look.shape,
            color: look.color,
            extras: look.extras,
            seed,
        }
    }

    pub const fn look(self) -> Look {
        Look {
            shape: self.shape,
            color: self.color,
            extras: self.extras,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    pub fn cross(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    pub fn rotate(self, angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self::new(self.x * c - self.y * s, self.x * s + self.y * c)
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl std::ops::Mul<f32> for Vec2 {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    pub c1: Vec2,
    pub c2: Vec2,
    pub to: Vec2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub start: Vec2,
    pub segments: Vec<Cubic>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub center: Vec2,
    pub rx: f32,
    pub ry: f32,
    pub lid: f32,
    pub expression: EyeExpression,
    pub tilt: f32,
    pub ball: Ball,
}

impl Eye {
    pub fn at(&self, local: Vec2) -> Vec2 {
        self.ball.wrap(self.center, local.rotate(self.tilt))
    }

    pub fn squeeze(&self) -> f32 {
        self.ball.squeeze(self.center)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shades {
    pub lenses: Outline,
    pub glint: Option<Outline>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub body: Outline,
    pub parts: Vec<Outline>,
    pub eyes: [Eye; 2],
    pub shades: Option<Shades>,
    pub color: Color,
    pub texture: Texture,
    pub pitch_deg: f32,
    pub yaw_deg: f32,
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash = FNV32_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(FNV32_PRIME);
    }
    hash
}

fn avalanche_32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^ (x >> 16)
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = FNV64_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV64_PRIME);
    }
    hash
}

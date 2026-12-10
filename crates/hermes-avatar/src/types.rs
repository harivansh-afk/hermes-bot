const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Blob,
    Pebble,
    Bean,
    Egg,
    Squircle,
    Tablet,
    Capsule,
    Cylinder,
    Hex,
    Gem,
    Crystal,
    Wedge,
    Shield,
    Dome,
    Arch,
    Cloud,
    Teardrop,
    Leaf,
    Square,
    Sparkle,
    Clover,
    Flower,
    Heart,
    House,
    Star,
}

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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Black,
    Brown,
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Violet,
    Magenta,
    Gray,
}

impl Color {
    pub const ALL: [Self; 11] = [
        Self::Black,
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

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Black => [0x00, 0x00, 0x00],
            Self::Brown => [0x97, 0x68, 0x3D],
            Self::Red => [0xFF, 0x26, 0x3C],
            Self::Orange => [0xFF, 0x67, 0x00],
            Self::Yellow => [0xFF, 0x98, 0x00],
            Self::Green => [0x00, 0xC9, 0x72],
            Self::Cyan => [0x00, 0xBC, 0xA6],
            Self::Blue => [0x10, 0x84, 0xFE],
            Self::Violet => [0x91, 0x59, 0xFE],
            Self::Magenta => [0xFF, 0x30, 0x9B],
            Self::Gray => [0xA3, 0xA3, 0xA3],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Idle,
    Thinking,
    Working,
    Waiting,
    Blocked,
    Done,
}

impl State {
    pub const ALL: [Self; 6] = [
        Self::Idle,
        Self::Thinking,
        Self::Working,
        Self::Waiting,
        Self::Blocked,
        Self::Done,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    pub shape: Shape,
    pub color: Color,
    pub seed: u64,
}

impl Identity {
    pub fn from_name(name: &str) -> Self {
        let hash = fnv1a_64(name.as_bytes());
        let shape = Shape::DEFAULT_POOL[(hash as usize) % Shape::DEFAULT_POOL.len()];
        let color = Color::DEFAULT_POOL[((hash >> 8) as usize) % Color::DEFAULT_POOL.len()];
        Self {
            shape,
            color,
            seed: hash,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub body: Outline,
    pub eyes: [Eye; 2],
    pub color: Color,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

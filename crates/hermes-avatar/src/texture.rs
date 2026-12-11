use std::f32::consts::SQRT_2;

use crate::path::{contains, ring};
use crate::types::{Eye, Pose, Texture, Vec2};

const SHADE_OFFSET: f32 = 0.14;
const SHADE_SPAN: f32 = 0.36;
const DOT_FLOOR: f32 = 0.06;
const DOT_SIZE: [f32; 2] = [0.3, 0.62];
const EYE_KEEP: Vec2 = Vec2::new(1.3, 1.45);
const HOLE_PAD: f32 = 0.5;
const EDGE_PAD: f32 = 0.2;
const MIN_CELL: f32 = 1.0 / 64.0;
const MAX_CELL: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub min: Vec2,
    pub max: Vec2,
}

pub fn marks(pose: &Pose, cell: f32) -> Vec<Mark> {
    if pose.texture == Texture::Flat || !(MIN_CELL..=MAX_CELL).contains(&cell) {
        return Vec::new();
    }
    let body = ring(&pose.body);
    let centre = body.iter().fold(Vec2::ZERO, |acc, &p| acc + p) * (1.0 / body.len() as f32);
    let holes = holes(pose, cell);
    let pad = Vec2::new(cell, cell) * HOLE_PAD;
    let edge = Vec2::new(cell, cell) * EDGE_PAD;
    let count = (1.0 / cell).floor() as u16;
    (0..count)
        .flat_map(|row| (0..count).map(move |col| (col, row)))
        .filter_map(|(col, row)| mark(pose.texture, col, row, cell, centre))
        .filter(|mark| corners(mark.min - edge, mark.max + edge).all(|p| contains(&body, p)))
        .filter(|mark| {
            !corners(mark.min - pad, mark.max + pad)
                .any(|p| holes.iter().any(|hole| contains(hole, p)))
        })
        .collect()
}

fn mark(texture: Texture, col: u16, row: u16, cell: f32, centre: Vec2) -> Option<Mark> {
    let min = Vec2::new(f32::from(col) * cell, f32::from(row) * cell);
    let size = Vec2::new(cell, cell);
    let mid = min + size * 0.5;
    let lean = mid - centre;
    let dark = (((lean.x + lean.y) / SQRT_2 + SHADE_OFFSET) / SHADE_SPAN).clamp(0.0, 1.0);
    match texture {
        Texture::Flat => None,
        Texture::Halftone => (dark >= DOT_FLOOR).then(|| {
            let half = size * (0.5 * (DOT_SIZE[0] + DOT_SIZE[1] * dark));
            Mark {
                min: mid - half,
                max: mid + half,
            }
        }),
    }
}

fn corners(min: Vec2, max: Vec2) -> impl Iterator<Item = Vec2> {
    [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)].into_iter()
}

fn holes(pose: &Pose, cell: f32) -> Vec<Vec<Vec2>> {
    match &pose.shades {
        Some(shades) => vec![ring(&shades.lenses)],
        None => pose.eyes.iter().map(|eye| eye_zone(eye, cell)).collect(),
    }
}

fn eye_zone(eye: &Eye, pad: f32) -> Vec<Vec2> {
    let half = Vec2::new(eye.rx * EYE_KEEP.x + pad, eye.ry * EYE_KEEP.y + pad);
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|&(sx, sy)| eye.center + Vec2::new(sx * half.x, sy * half.y).rotate(eye.tilt))
        .collect()
}

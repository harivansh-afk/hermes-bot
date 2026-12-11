use crate::types::{Cubic, Outline, Vec2};

pub(crate) fn line(from: Vec2, to: Vec2) -> Cubic {
    Cubic {
        c1: from.lerp(to, 1.0 / 3.0),
        c2: from.lerp(to, 2.0 / 3.0),
        to,
    }
}

pub(crate) fn quad(from: Vec2, ctrl: Vec2, to: Vec2) -> Cubic {
    Cubic {
        c1: from.lerp(ctrl, 2.0 / 3.0),
        c2: to.lerp(ctrl, 2.0 / 3.0),
        to,
    }
}

pub(crate) fn mapped(outline: &Outline, f: impl Fn(Vec2) -> Vec2) -> Outline {
    Outline {
        start: f(outline.start),
        segments: outline
            .segments
            .iter()
            .map(|seg| Cubic {
                c1: f(seg.c1),
                c2: f(seg.c2),
                to: f(seg.to),
            })
            .collect(),
    }
}

pub(crate) fn reversed(outline: &Outline) -> Outline {
    let from = |idx: usize| match idx {
        0 => outline.start,
        _ => outline.segments[idx - 1].to,
    };
    Outline {
        start: outline.start,
        segments: outline
            .segments
            .iter()
            .enumerate()
            .rev()
            .map(|(idx, seg)| Cubic {
                c1: seg.c2,
                c2: seg.c1,
                to: from(idx),
            })
            .collect(),
    }
}

pub(crate) fn rounded(corners: &[(Vec2, f32)]) -> Outline {
    let n = corners.len();
    let cut = |idx: usize| {
        let (vertex, radius) = corners[idx];
        let toward = |other: Vec2| {
            let span = other - vertex;
            let len = span.length();
            vertex + span * (radius.min(len / 2.0) / len)
        };
        (
            toward(corners[(idx + n - 1) % n].0),
            vertex,
            toward(corners[(idx + 1) % n].0),
        )
    };
    let (_, _, start) = cut(0);
    let mut at = start;
    let mut segments = Vec::with_capacity(2 * n);
    for idx in (1..n).chain([0]) {
        let (enter, vertex, leave) = cut(idx);
        segments.push(line(at, enter));
        segments.push(quad(enter, vertex, leave));
        at = leave;
    }
    Outline { start, segments }
}

pub(crate) fn controls(outline: &Outline) -> impl Iterator<Item = Vec2> + '_ {
    std::iter::once(outline.start).chain(
        outline
            .segments
            .iter()
            .flat_map(|seg| [seg.c1, seg.c2, seg.to]),
    )
}

pub(crate) fn ring(outline: &Outline) -> Vec<Vec2> {
    let open = outline.segments.len().saturating_sub(1);
    std::iter::once(outline.start)
        .chain(outline.segments[..open].iter().map(|seg| seg.to))
        .collect()
}

pub(crate) fn contains(ring: &[Vec2], p: Vec2) -> bool {
    let mut inside = false;
    let mut prev = ring[ring.len() - 1];
    for &cur in ring {
        let crosses = (cur.y > p.y) != (prev.y > p.y);
        if crosses && p.x < (prev.x - cur.x) * (p.y - cur.y) / (prev.y - cur.y) + cur.x {
            inside = !inside;
        }
        prev = cur;
    }
    inside
}

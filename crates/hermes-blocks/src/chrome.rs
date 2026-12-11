pub const CORNER_TIGHT: u8 = 6;
pub const CORNER_ROUND: u8 = 18;
pub const GAP_GROUPED: u8 = 4;
pub const GAP_BREAK: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Bubble,
    Card,
    Emoji,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corners {
    pub top_left: u8,
    pub top_right: u8,
    pub bottom_left: u8,
    pub bottom_right: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BubbleChrome {
    pub corners: Corners,
    pub gap_above: u8,
}

pub fn group_bubbles(items: &[(Sender, RowKind)]) -> Vec<BubbleChrome> {
    items
        .iter()
        .enumerate()
        .map(|(i, &(sender, kind))| {
            let prev = i.checked_sub(1).and_then(|p| items.get(p).copied());
            let next = items.get(i + 1).copied();
            let from_prev = joins_bubble(prev, (sender, kind));
            let to_next = joins_bubble(
                Some((sender, kind)),
                next.unwrap_or((Sender::System, RowKind::System)),
            );
            let corners = bubble_corners(sender, kind, from_prev, to_next);
            let gap_above = gap_after(prev, sender);
            BubbleChrome { corners, gap_above }
        })
        .collect()
}

fn joins_bubble(first: Option<(Sender, RowKind)>, second: (Sender, RowKind)) -> bool {
    let Some((first_sender, first_kind)) = first else {
        return false;
    };
    first_sender != Sender::System
        && first_sender == second.0
        && first_kind == RowKind::Bubble
        && second.1 == RowKind::Bubble
}

fn bubble_corners(sender: Sender, kind: RowKind, from_prev: bool, to_next: bool) -> Corners {
    if kind != RowKind::Bubble {
        return all_round();
    }
    let top_tight = if from_prev {
        CORNER_TIGHT
    } else {
        CORNER_ROUND
    };
    let bottom_tight = if to_next { CORNER_TIGHT } else { CORNER_ROUND };
    match sender {
        Sender::User => Corners {
            top_left: CORNER_ROUND,
            top_right: top_tight,
            bottom_left: CORNER_ROUND,
            bottom_right: bottom_tight,
        },
        Sender::Assistant => Corners {
            top_left: top_tight,
            top_right: CORNER_ROUND,
            bottom_left: bottom_tight,
            bottom_right: CORNER_ROUND,
        },
        Sender::System => all_round(),
    }
}

fn all_round() -> Corners {
    Corners {
        top_left: CORNER_ROUND,
        top_right: CORNER_ROUND,
        bottom_left: CORNER_ROUND,
        bottom_right: CORNER_ROUND,
    }
}

fn gap_after(prev: Option<(Sender, RowKind)>, sender: Sender) -> u8 {
    let Some((prev_sender, _)) = prev else {
        return 0;
    };
    if sender != Sender::System && prev_sender == sender {
        GAP_GROUPED
    } else {
        GAP_BREAK
    }
}

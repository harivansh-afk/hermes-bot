use super::{Action, Draft, parts, pick};

struct Dice(u64);

#[test]
fn keyboard_submits_once_and_leaves_button_enter_to_gpui() {
    assert_eq!(Action::from_key("enter", false), None);
    for keys in [
        ["enter", "escape", "enter", "escape"],
        ["escape", "enter", "escape", "enter"],
    ] {
        let mut draft = Draft {
            choices: vec![vec!["Blue".to_owned()], vec!["Large".to_owned()]],
            ..Draft::default()
        };
        let mut submissions = Vec::new();
        for key in keys {
            let action = Action::from_key(key, true).unwrap();
            if draft.navigate(draft.step, action) && draft.submitted {
                submissions.push(draft.choices.concat());
            }
        }
        let kept = if keys[0] == "enter" { "Blue" } else { "Large" };
        assert_eq!(submissions, [[kept]]);
    }
}

impl Dice {
    fn draw(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 as usize % limit
    }

    fn action(&mut self) -> Action {
        match self.draw(64) {
            0 => Action::SkipAll,
            1..=20 => Action::Back,
            21..=40 => Action::Next,
            _ => Action::Skip,
        }
    }
}

#[test]
fn navigation_preserves_every_other_answer() {
    for seed in 1..=8192 {
        let mut dice = Dice(seed);
        let count = dice.draw(24) + 1;
        let mut draft = Draft {
            choices: (0..count).map(|n| vec![n.to_string()]).collect(),
            ..Draft::default()
        };
        let mut skipped = 0u32;
        let mut position = 0;
        for turn in 0..128 {
            let action = dice.action();
            let stale = position + 1;
            assert!(!draft.navigate(stale, action));
            assert_eq!(draft.step, position);
            assert!(!draft.submitted);
            assert!(draft.navigate(position, action));
            if action == Action::Skip {
                skipped |= 1 << position;
            }
            let terminal =
                action == Action::SkipAll || (action != Action::Back && position == count - 1);
            assert_eq!(draft.submitted, terminal, "seed {seed} turn {turn}");
            if terminal {
                reject_repeated_actions(&mut draft);
                break;
            }
            position = if action == Action::Back {
                position.saturating_sub(1)
            } else {
                position + 1
            };
            assert_eq!(draft.step, position, "seed {seed} turn {turn}");
        }
        verify_skipped(&draft, skipped, seed);
    }
}

fn verify_skipped(draft: &Draft, skipped: u32, seed: u64) {
    for (idx, choices) in draft.choices.iter().enumerate() {
        if skipped & (1 << idx) == 0 {
            assert_eq!(choices, &[idx.to_string()], "seed {seed}");
        } else {
            assert!(choices.is_empty(), "seed {seed}");
        }
    }
}

fn reject_repeated_actions(draft: &mut Draft) {
    let before = draft.choices.clone();
    let step = draft.step;
    for action in [Action::Back, Action::SkipAll, Action::Skip, Action::Next] {
        assert!(!draft.navigate(step, action));
        assert!(draft.submitted);
        assert_eq!(draft.step, step);
        assert_eq!(draft.choices, before);
    }
}

#[test]
fn choices_and_custom_text_match_timestamp_oracle() {
    let labels = ["A, B", "A", "🚀", "B", "x\ny", "α", "\"", "\\"];
    let custom = ["  ", " A ", "🚀", "  café\n", "A, B", "[]", "\"\\", "α"];
    for seed in 1..=4096 {
        let mut dice = Dice(seed);
        let multi = seed % 2 == 0;
        let mut chosen = Vec::new();
        let mut timestamps = [0; 8];
        for tick in 1..=128 {
            let index = dice.draw(labels.len());
            pick(&mut chosen, labels[index], multi);
            if !multi {
                timestamps.fill(0);
            }
            timestamps[index] = if timestamps[index] == 0 { tick } else { 0 };
            let mut indices: Vec<_> = (0..labels.len()).filter(|&i| timestamps[i] > 0).collect();
            indices.sort_by_key(|&i| timestamps[i]);
            let mut expected: Vec<_> = indices.iter().map(|&i| labels[i]).collect();
            assert_eq!(chosen, expected, "seed {seed} tick {tick}");
            let raw = custom[dice.draw(custom.len())];
            add_custom(&mut expected, raw.trim(), multi);
            assert_eq!(
                parts(&chosen, raw, multi),
                expected,
                "seed {seed} tick {tick}"
            );
        }
    }
}

fn add_custom<'a>(expected: &mut Vec<&'a str>, text: &'a str, multi: bool) {
    if !text.is_empty() && !expected.contains(&text) {
        if !multi {
            expected.clear();
        }
        expected.push(text);
    }
}

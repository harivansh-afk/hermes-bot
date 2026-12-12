use hermes_avatar::{DockBody, DockColor, DockEdge, DockIcon};

const MADE_BY: &str = "the goldens are the reference generator's own output, made by `node tests/dock_icon/dump.mjs <hermes-dock-icon.js> tests/dock_icon`";

fn every_icon() -> Vec<(String, DockIcon)> {
    let mut icons = Vec::new();
    for (color_name, color) in [
        ("black", DockColor::Black),
        ("blue", DockColor::Blue),
        ("white", DockColor::White),
    ] {
        for (body_name, body) in [("halftone", DockBody::Halftone), ("solid", DockBody::Solid)] {
            for (edge_name, edge) in [
                ("plain", DockEdge::Plain),
                ("perforated", DockEdge::Perforated { border: false }),
                ("perforated border", DockEdge::Perforated { border: true }),
            ] {
                let icon = DockIcon { color, body, edge };
                icons.push((format!("{color_name} {body_name} {edge_name}"), icon));
            }
        }
    }
    icons
}

fn assert_matches_golden(golden: &str, px: u32) {
    let lines: Vec<&str> = golden.lines().collect();
    let icons = every_icon();
    assert_eq!(lines.len(), icons.len(), "{MADE_BY}");
    for (line, (name, icon)) in lines.iter().zip(icons) {
        let (label, expected) = line.split_once('\t').expect(MADE_BY);
        assert_eq!(label, name, "{MADE_BY}");
        let svg = icon.svg(px);
        let header = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-128 -128 1280 1280" width="{px}" height="{px}">"#
        );
        let drawn = svg
            .strip_prefix(&header)
            .and_then(|rest| rest.strip_suffix("</svg>"))
            .expect("the svg wraps the drawing in one root element");
        if drawn != expected {
            let at = drawn
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(drawn.len().min(expected.len()));
            let from = at.saturating_sub(60);
            panic!(
                "{name} at {px} px differs from the reference at byte {at}\n ours: {}\n  ref: {}\n{MADE_BY}",
                &drawn[from..(at + 60).min(drawn.len())],
                &expected[from..(at + 60).min(expected.len())]
            );
        }
    }
}

#[test]
fn every_icon_at_1024_matches_the_reference() {
    assert_matches_golden(include_str!("dock_icon/1024.txt"), 1024);
}

#[test]
fn every_icon_at_64_matches_the_reference() {
    assert_matches_golden(include_str!("dock_icon/64.txt"), 64);
}

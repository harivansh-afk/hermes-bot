pub(super) fn search<'a, Id: Copy + Eq>(
    rows: impl Iterator<Item = (Id, &'a str)>,
    query: &str,
    snippet: &str,
    current: Option<Id>,
) -> (Vec<Id>, usize) {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (Vec::new(), 0);
    }
    let snippet = snippet.trim_matches(['…', '.', ' ']).to_lowercase();
    let mut hits = Vec::new();
    let mut preferred = None;
    for (id, text) in rows {
        let text = text.to_lowercase();
        if !text.contains(&query) {
            continue;
        }
        if preferred.is_none() && !snippet.is_empty() && text.contains(&snippet) {
            preferred = Some(hits.len());
        }
        hits.push(id);
    }
    let index = hits
        .iter()
        .position(|id| Some(*id) == current)
        .or(preferred)
        .unwrap_or(0);
    (hits, index)
}

pub(super) fn step(index: usize, delta: isize, count: usize) -> Option<usize> {
    (count > 0).then(|| (index as isize + delta).rem_euclid(count as isize) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_whole_messages_and_prefers_the_server_snippet() {
        let rows = [
            (12, "café café"),
            (15, "c a f é"),
            (19, "heading\n\nA CAFÉ nearby"),
        ];
        assert_eq!(
            search(rows.into_iter(), " Café ", "…a café nearby…", None),
            (vec![12, 19], 1)
        );
        assert_eq!(search(rows.into_iter(), " ", "", None), (vec![], 0));
    }

    #[test]
    fn keeps_identity_on_prepend_and_wraps_in_both_directions() {
        let rows = [(2, "same"), (4, "same"), (9, "same")];
        assert_eq!(
            search(rows.into_iter(), "same", "", Some(4)),
            (vec![2, 4, 9], 1)
        );
        assert_eq!(step(0, -1, 3), Some(2));
        assert_eq!(step(2, 1, 3), Some(0));
        assert_eq!(step(0, -1, 0), None);
    }
}

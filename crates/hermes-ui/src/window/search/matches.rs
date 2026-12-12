pub(super) fn search<'a, Id: Copy + Eq>(
    rows: impl Iterator<Item = (Id, &'a str)>,
    query: &str,
    snippet: &str,
    current: Option<(Id, usize)>,
) -> (Vec<(Id, usize)>, usize, bool) {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (Vec::new(), 0, false);
    }
    let snippet = snippet.trim_matches(['…', '.', ' ']).to_lowercase();
    let mut hits = Vec::new();
    let mut preferred = None;
    for (id, text) in rows {
        let text = text.to_lowercase();
        let first = hits.len();
        let target = text.find(&snippet);
        for (ordinal, (start, _)) in text.match_indices(&query).enumerate() {
            if preferred.is_none()
                && target.is_some_and(|at| (at..at + snippet.len()).contains(&start))
            {
                preferred = Some(hits.len());
            }
            hits.push((id, ordinal));
        }
        if !snippet.is_empty() && target.is_some() && first < hits.len() {
            preferred.get_or_insert(first);
        }
    }
    let index = hits
        .iter()
        .position(|id| Some(*id) == current)
        .or(preferred)
        .unwrap_or(0);
    (hits, index, !snippet.is_empty() && preferred.is_none())
}

pub(super) fn step(index: usize, delta: isize, count: usize) -> Option<usize> {
    (count > 0).then(|| (index as isize + delta).rem_euclid(count as isize) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_occurrences_and_prefers_the_server_snippet() {
        let rows = [
            (12, "café café"),
            (15, "c a f é"),
            (19, "Café heading\n\nA CAFÉ nearby"),
        ];
        assert_eq!(
            search(rows.into_iter(), " Café ", "…a café nearby…", None),
            (vec![(12, 0), (12, 1), (19, 0), (19, 1)], 3, false)
        );
        assert_eq!(search(rows.into_iter(), " ", "", None), (vec![], 0, false));
        assert_eq!(
            search(rows.into_iter(), "café", "…older café…", None),
            (vec![(12, 0), (12, 1), (19, 0), (19, 1)], 0, true)
        );
    }

    #[test]
    fn keeps_identity_on_prepend_and_wraps_in_both_directions() {
        let rows = [(2, "same"), (4, "same SAME"), (9, "same")];
        assert_eq!(
            search(rows.into_iter(), "same", "", Some((4, 1))),
            (vec![(2, 0), (4, 0), (4, 1), (9, 0)], 2, false)
        );
        assert_eq!(step(0, -1, 3), Some(2));
        assert_eq!(step(2, 1, 3), Some(0));
        assert_eq!(step(0, -1, 0), None);
    }
}

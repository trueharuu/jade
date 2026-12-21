//! The smallest pattern for a set of queues. See `docs/condense.md`.

use std::collections::HashMap;
use std::collections::HashSet;

use itertools::Itertools;
use jade_core::piece::Piece;

use crate::MAX_LEN;
use crate::Pattern;
use crate::Segment;

type Queues = HashSet<Vec<Piece>>;
/// Keyed by the sorted queues, because `HashSet` does not implement `Hash`.
type Memo = HashMap<Vec<Vec<Piece>>, Segment>;

/// The smallest pattern whose expansion is `queues`, within the rules of `docs/condense.md`.
///
/// `None` when there are no queues, or a queue is empty or longer than `MAX_LEN`.
#[must_use]
pub fn condense(queues: &[Vec<Piece>]) -> Option<Pattern> {
    let set: Queues = queues.iter().cloned().collect();
    if set.is_empty() || !set.iter().all(|q| (1..=MAX_LEN).contains(&q.len())) {
        return None;
    }
    Some(Pattern(vec![best(&set, &mut Memo::new())]))
}

/// The smallest segment for `set`. The bag of queues is always a candidate.
fn best(set: &Queues, memo: &mut Memo) -> Segment {
    let mut key: Vec<Vec<Piece>> = set.iter().cloned().collect();
    key.sort_unstable_by_key(|q| q.iter().map(|&p| p as u8).collect::<Vec<u8>>());
    if let Some(segment) = memo.get(&key) {
        return segment.clone();
    }
    let mut candidates = vec![Segment::Bag(set.iter().map(|q| literal(q)).collect())];
    candidates.extend(single_candidates(set));
    candidates.extend(selection_candidates(set));
    candidates.extend(sequence_candidates(set, memo));
    candidates.extend(group_candidates(set, memo));
    let segment = candidates
        .into_iter()
        .min_by_key(Segment::size)
        .expect("the bag of queues is a candidate");
    memo.insert(key, segment.clone());
    segment
}

fn literal(queue: &[Piece]) -> Segment {
    match queue {
        [piece] => Segment::Single(*piece),
        _ => Segment::Sequence(queue.iter().map(|&p| Segment::Single(p)).collect()),
    }
}

fn singles(pieces: &[Piece]) -> Vec<Segment> {
    pieces.iter().map(|&p| Segment::Single(p)).collect()
}

/// Sets of single pieces: a bag, a wildcard, or an exclusion of the unused pieces.
fn single_candidates(set: &Queues) -> Vec<Segment> {
    if !set.iter().all(|q| q.len() == 1) {
        return Vec::new();
    }
    let used: Vec<Piece> = Piece::ALL
        .into_iter()
        .filter(|p| set.iter().any(|q| q[0] == *p))
        .collect();
    let unused: Vec<Piece> = Piece::ALL
        .into_iter()
        .filter(|p| !used.contains(p))
        .collect();
    let mut out = vec![Segment::Bag(singles(&used))];
    if used.len() == 1 {
        out.push(Segment::Single(used[0]));
    }
    if used.len() == Piece::ALL.len() {
        out.push(Segment::Wildcard);
    }
    if !unused.is_empty() {
        out.push(Segment::Except(singles(&unused)));
    }
    out
}

/// `Permute` and `Choose` over the pieces of the set. Each queue has distinct pieces.
fn selection_candidates(set: &Queues) -> Vec<Segment> {
    let n = set.iter().next().map_or(0, Vec::len);
    if n == 0 || !set.iter().all(|q| q.len() == n && q.iter().all_unique()) {
        return Vec::new();
    }
    let mut pieces: Vec<Piece> = Piece::ALL
        .into_iter()
        .filter(|p| set.iter().any(|q| q.contains(p)))
        .collect();
    pieces.sort_by_key(|&p| p as u8);
    let m = pieces.len();
    let ordered = (0..n).map(|i| m - i).product::<usize>();
    let unordered = ordered / (1..=n).product::<usize>();
    let inner = Segment::Bag(singles(&pieces));
    let mut out = Vec::new();
    if set.len() == ordered {
        out.push(Segment::Permute(Box::new(inner.clone()), n));
    }
    let ascending = set
        .iter()
        .all(|q| q.windows(2).all(|w| (w[0] as u8) < (w[1] as u8)));
    if ascending && set.len() == unordered {
        out.push(Segment::Choose(Box::new(inner), n));
    }
    out
}

/// Splits every queue at one point, when the prefixes and suffixes form the whole set.
fn sequence_candidates(set: &Queues, memo: &mut Memo) -> Vec<Segment> {
    let n = set.iter().next().map_or(0, Vec::len);
    if n < 2 || !set.iter().all(|q| q.len() == n) {
        return Vec::new();
    }
    (1..n)
        .filter_map(|k| {
            let prefixes: Queues = set.iter().map(|q| q[..k].to_vec()).collect();
            let suffixes: Queues = set.iter().map(|q| q[k..].to_vec()).collect();
            // Every queue splits into one prefix and one suffix, so equal sizes mean a full product.
            (prefixes.len() * suffixes.len() == set.len())
                .then(|| Segment::Sequence(vec![best(&prefixes, memo), best(&suffixes, memo)]))
        })
        .collect()
}

/// Groups the queues by first piece. The groups are the alternatives of a bag.
fn group_candidates(set: &Queues, memo: &mut Memo) -> Vec<Segment> {
    let mut groups: HashMap<Piece, Queues> = HashMap::new();
    for q in set {
        groups.entry(q[0]).or_default().insert(q[1..].to_vec());
    }
    if groups.len() < 2 {
        return Vec::new();
    }
    let mut items = Vec::with_capacity(groups.len());
    for (piece, tails) in groups {
        if tails.contains(&Vec::new()) {
            // An empty tail is only expressible as the piece alone.
            if tails.len() > 1 {
                return Vec::new();
            }
            items.push(Segment::Single(piece));
        } else {
            items.push(Segment::Sequence(vec![
                Segment::Single(piece),
                best(&tails, memo),
            ]));
        }
    }
    vec![Segment::Bag(items)]
}

impl Segment {
    /// The number of AST nodes. The search minimises it.
    fn size(&self) -> usize {
        match self {
            Self::Single(_) | Self::Wildcard => 1,
            Self::Sequence(terms) | Self::Bag(terms) | Self::Except(terms) => {
                1 + terms.iter().map(Self::size).sum::<usize>()
            }
            Self::Permute(inner, _) | Self::Choose(inner, _) | Self::All(inner) => 1 + inner.size(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queues(src: &str) -> Vec<Vec<Piece>> {
        Pattern::parse(src).expect("pattern parses").expand()
    }

    #[test]
    fn round_trip_keeps_the_set() {
        for src in [
            "T",
            "TI",
            "[TI],[JL]",
            "[^TI]",
            "*c2",
            "T;I",
            "[TIJ][LOS]",
            "[JLO]!",
            "*p4",
            "T*p4",
        ] {
            let set = queues(src);
            let condensed = condense(&set).expect("queues are not empty");
            assert_eq!(condensed.expand(), set, "{src} changed");
        }
    }

    #[test]
    fn one_queue_is_a_literal() {
        let set = queues("TI");
        assert_eq!(condense(&set), Pattern::parse("TI").ok());
    }

    #[test]
    fn all_seven_singles_is_a_wildcard() {
        let set = queues("*");
        let condensed = condense(&set).expect("queues are not empty");
        assert_eq!(condensed.expand(), set);
        assert_eq!(condensed.0[0].size(), 1);
    }

    #[test]
    fn rejects_empty_and_long_input() {
        assert!(condense(&[]).is_none());
        assert!(condense(&[vec![Piece::T; MAX_LEN + 1]]).is_none());
    }
}

//! The smallest pattern for a set of queues. See `docs/condense.md`.

use std::collections::HashMap;

use jade_core::piece::Piece;

use crate::Comparator;
use crate::Condition;
use crate::MAX_LEN;
use crate::Pattern;
use crate::Segment;

/// One queue. Bits `3i..3i+3` hold piece `i`. Bits from 64 hold the length.
type Code = u128;

const LEN_SHIFT: u32 = 64;

/// Sorted, without duplicates.
type Set = Vec<Code>;
type Memo = HashMap<Set, Segment>;

/// The smallest pattern whose expansion is `queues`, within the rules of `docs/condense.md`.
///
/// `None` when there are no queues, or a queue is empty or longer than `MAX_LEN`.
#[must_use]
pub fn condense(queues: &[Vec<Piece>]) -> Option<Pattern> {
    if queues.is_empty() || !queues.iter().all(|q| (1..=MAX_LEN).contains(&q.len())) {
        return None;
    }
    let mut set: Set = queues.iter().map(|q| encode(q)).collect();
    set.sort_unstable();
    set.dedup();
    Some(Pattern(alternatives(best(&set, &mut Memo::new()))))
}

/// Writes a bag of sequences as top-level alternatives, `A;B` rather than `[(A)(B)]`.
fn alternatives(segment: Segment) -> Vec<Segment> {
    match segment {
        Segment::Bag(items) if items.iter().any(|s| matches!(s, Segment::Sequence(_))) => items,
        other => vec![other],
    }
}

fn encode(queue: &[Piece]) -> Code {
    queue
        .iter()
        .enumerate()
        .fold((queue.len() as Code) << LEN_SHIFT, |code, (i, &p)| {
            code | (p as Code) << (3 * i)
        })
}

fn len_of(code: Code) -> usize {
    usize::try_from(code >> LEN_SHIFT).expect("a code holds at most MAX_LEN pieces")
}

/// The raw value of piece `i`. Equal to `piece as u8`.
fn field(code: Code, i: usize) -> u8 {
    ((code >> (3 * i)) & 7) as u8
}

fn piece_of(value: u8) -> Piece {
    Piece::ALL
        .into_iter()
        .find(|&p| p as u8 == value)
        .expect("a queue code holds only pieces")
}

/// The first `k` pieces.
fn prefix(code: Code, k: usize) -> Code {
    (code & ((1 << (3 * k)) - 1)) | ((k as Code) << LEN_SHIFT)
}

/// The pieces after the first `k`.
fn suffix(code: Code, k: usize) -> Code {
    let rest = len_of(code) - k;
    ((code >> (3 * k)) & ((1 << (3 * rest)) - 1)) | ((rest as Code) << LEN_SHIFT)
}

fn sorted(mut codes: Vec<Code>) -> Set {
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// The smallest segment for `set`. The bag of queues is always a candidate.
fn best(set: &[Code], memo: &mut Memo) -> Segment {
    if let Some(segment) = memo.get(set) {
        return segment.clone();
    }
    let mut candidates = match set {
        [only] => vec![literal(*only)],
        _ => vec![Segment::Bag(set.iter().map(|&c| literal(c)).collect())],
    };
    candidates.extend(single_candidates(set));
    candidates.extend(selection_candidates(set));
    candidates.extend(filter_candidates(set));
    candidates.extend(sequence_candidates(set, memo));
    candidates.extend(group_candidates(set, memo));
    let segment = candidates
        .into_iter()
        .min_by_key(Segment::size)
        .expect("the bag of queues is a candidate");
    memo.insert(set.to_vec(), segment.clone());
    segment
}

fn literal(code: Code) -> Segment {
    let pieces: Vec<Segment> = (0..len_of(code))
        .map(|i| Segment::Single(piece_of(field(code, i))))
        .collect();
    match <[Segment; 1]>::try_from(pieces) {
        Ok([single]) => single,
        Err(pieces) => Segment::Sequence(pieces),
    }
}

/// Joins segments in order. A sequence part gives its terms, so the result stays flat.
fn concat(parts: Vec<Segment>) -> Segment {
    let mut terms = Vec::new();
    for part in parts {
        match part {
            Segment::Sequence(inner) => terms.extend(inner),
            other => terms.push(other),
        }
    }
    Segment::Sequence(terms)
}

fn singles(pieces: &[Piece]) -> Vec<Segment> {
    pieces.iter().map(|&p| Segment::Single(p)).collect()
}

/// The pieces whose bits are set in `mask`, in `Piece::ALL` order.
fn pieces_in(mask: u8) -> Vec<Piece> {
    Piece::ALL
        .into_iter()
        .filter(|&p| mask >> (p as u8) & 1 == 1)
        .collect()
}

/// Sets of single pieces: a bag, a wildcard, or an exclusion of the unused pieces.
fn single_candidates(set: &[Code]) -> Vec<Segment> {
    if !set.iter().all(|&c| len_of(c) == 1) {
        return Vec::new();
    }
    let used = pieces_in(set.iter().fold(0, |mask, &c| mask | 1 << field(c, 0)));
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

/// The length of the queues, and the pieces they use, if every queue has distinct pieces.
/// The pieces are in `Piece` discriminant order.
fn distinct_pool(set: &[Code]) -> Option<(usize, Vec<Piece>)> {
    let n = len_of(*set.first()?);
    let mut union = 0_u8;
    for &c in set {
        let mask = (0..n).fold(0_u8, |mask, i| mask | 1 << field(c, i));
        if len_of(c) != n || mask.count_ones() as usize != n {
            return None;
        }
        union |= mask;
    }
    let mut pieces = pieces_in(union);
    pieces.sort_by_key(|&p| p as u8);
    Some((n, pieces))
}

/// Every ordered selection of `n` of the pieces, as `All` or `Permute`.
fn selection(n: usize, pieces: &[Piece]) -> Segment {
    let inner = Box::new(if pieces.len() == Piece::ALL.len() {
        Segment::Wildcard
    } else {
        Segment::Bag(singles(pieces))
    });
    if n == pieces.len() {
        Segment::All(inner)
    } else {
        Segment::Permute(inner, n)
    }
}

/// `Permute`, or `All` when every piece is used, for a set of all selections.
fn selection_candidates(set: &[Code]) -> Vec<Segment> {
    let Some((n, pieces)) = distinct_pool(set) else {
        return Vec::new();
    };
    let m = pieces.len();
    let ordered = (0..n).map(|i| m - i).product::<usize>();
    if set.len() != ordered {
        return Vec::new();
    }
    vec![selection(n, &pieces)]
}

/// Marks a piece that a queue lacks.
const ABSENT: usize = usize::MAX;

/// The index of each piece in `queue`, or `ABSENT`.
fn positions(queue: &[Piece]) -> [usize; Piece::ALL.len()] {
    let mut at = [ABSENT; Piece::ALL.len()];
    for (i, &p) in queue.iter().enumerate() {
        at[p as usize] = i;
    }
    at
}

/// A single-piece test: `a?`, or `a<b` when `b` is set. `negated` inverts it.
#[derive(Clone, Copy)]
struct Atom {
    a: Piece,
    b: Option<Piece>,
    negated: bool,
}

impl Atom {
    /// The same truth as the matching `Condition`, read from piece positions.
    fn holds(self, at: &[usize; Piece::ALL.len()]) -> bool {
        let found = match self.b {
            None => at[self.a as usize] != ABSENT,
            Some(b) => {
                let (ia, ib) = (at[self.a as usize], at[b as usize]);
                ia != ABSENT && ib != ABSENT && ia < ib
            }
        };
        found != self.negated
    }

    fn condition(self) -> Condition {
        let single = |p: Piece| Box::new(Pattern(vec![Segment::Single(p)]));
        let base = match self.b {
            None => Condition::Exists(single(self.a)),
            Some(b) => Condition::Order(single(self.a), single(b), Comparator::Lt),
        };
        if self.negated {
            Condition::Not(Box::new(base))
        } else {
            base
        }
    }
}

/// Atoms over `pieces`, and their negations.
fn atoms(pieces: &[Piece]) -> Vec<Atom> {
    let mut out = Vec::new();
    for &a in pieces {
        for negated in [false, true] {
            out.push(Atom {
                a,
                b: None,
                negated,
            });
        }
        for &b in pieces.iter().filter(|&&b| b != a) {
            for negated in [false, true] {
                out.push(Atom {
                    a,
                    b: Some(b),
                    negated,
                });
            }
        }
    }
    out
}

/// A filter over every ordering of the pieces, for a set that keeps some of them.
/// One atomic condition must select exactly the set.
fn filter_candidates(set: &[Code]) -> Vec<Segment> {
    let Some((n, pieces)) = distinct_pool(set) else {
        return Vec::new();
    };
    if n != pieces.len() || set.len() == (1..=n).product::<usize>() {
        return Vec::new();
    }
    let domain = selection(n, &pieces);
    let queues = domain.expand();
    let codes: Vec<Code> = queues.iter().map(|q| encode(q)).collect();
    let positions: Vec<_> = queues.iter().map(|q| positions(q)).collect();
    atoms(&pieces)
        .into_iter()
        .filter(|atom| {
            let mut kept = 0;
            for (code, at) in codes.iter().zip(&positions) {
                if atom.holds(at) {
                    if set.binary_search(code).is_err() {
                        return false;
                    }
                    kept += 1;
                }
            }
            kept == set.len()
        })
        .map(|atom| Segment::Filter(Box::new(domain.clone()), atom.condition()))
        .collect()
}

/// Splits every queue at one point, when the prefixes and suffixes form the whole set.
fn sequence_candidates(set: &[Code], memo: &mut Memo) -> Vec<Segment> {
    let Some(&first) = set.first() else {
        return Vec::new();
    };
    let n = len_of(first);
    if n < 2 || !set.iter().all(|&c| len_of(c) == n) {
        return Vec::new();
    }
    (1..n)
        .filter_map(|k| {
            let prefixes = sorted(set.iter().map(|&c| prefix(c, k)).collect());
            let suffixes = sorted(set.iter().map(|&c| suffix(c, k)).collect());
            // Every queue splits into one prefix and one suffix, so equal sizes mean a full product.
            (prefixes.len() * suffixes.len() == set.len())
                .then(|| concat(vec![best(&prefixes, memo), best(&suffixes, memo)]))
        })
        .collect()
}

/// Groups the queues by first piece. The groups are the alternatives of a bag.
fn group_candidates(set: &[Code], memo: &mut Memo) -> Vec<Segment> {
    let mut groups: Vec<Vec<Code>> = vec![Vec::new(); Piece::ALL.len()];
    for &c in set {
        groups[field(c, 0) as usize].push(suffix(c, 1));
    }
    let groups: Vec<(Piece, Set)> = Piece::ALL
        .into_iter()
        .filter_map(|p| {
            let tails = std::mem::take(&mut groups[p as usize]);
            (!tails.is_empty()).then(|| (p, sorted(tails)))
        })
        .collect();
    if groups.len() < 2 {
        return Vec::new();
    }
    let mut items = Vec::with_capacity(groups.len());
    for (p, tails) in groups {
        let piece = Segment::Single(p);
        if tails.contains(&0) {
            // An empty tail is only expressible as the piece alone.
            if tails.len() > 1 {
                return Vec::new();
            }
            items.push(piece);
        } else {
            items.push(concat(vec![piece, best(&tails, memo)]));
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
            Self::Filter(inner, condition) => 1 + inner.size() + condition_size(condition),
        }
    }
}

/// The number of condition nodes, and of pattern nodes in its operands.
fn condition_size(condition: &Condition) -> usize {
    match condition {
        Condition::And(parts) | Condition::Or(parts) => {
            1 + parts.iter().map(condition_size).sum::<usize>()
        }
        Condition::Not(inner) => 1 + condition_size(inner),
        Condition::Order(a, b, _) => 1 + pattern_size(a) + pattern_size(b),
        Condition::Count(a, _, _) | Condition::Exists(a) | Condition::Position(a, _, _) => {
            1 + pattern_size(a)
        }
    }
}

fn pattern_size(pattern: &Pattern) -> usize {
    pattern.0.iter().map(Segment::size).sum()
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

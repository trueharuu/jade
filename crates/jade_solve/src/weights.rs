//! Two-line PC counts for each hold piece and bag residue. See `docs/weights.md`.

use jade_core::piece::Piece;

use crate::oqb::Bag;

/// Pieces drawn after the hold piece. A two-line PC places 5 of the 6.
const DRAWS: usize = 5;

/// I, J, L and O counts of each 5-piece set that makes a two-line PC. Each set works in every
/// order.
const SETS: [[u8; 4]; 14] = [
    [4, 0, 0, 1],
    [3, 1, 1, 0],
    [2, 2, 0, 1],
    [2, 0, 2, 1],
    [2, 0, 0, 3],
    [1, 3, 1, 0],
    [1, 1, 3, 0],
    [1, 1, 1, 2],
    [0, 4, 0, 1],
    [0, 2, 2, 1],
    [0, 2, 0, 3],
    [0, 0, 4, 1],
    [0, 0, 2, 3],
    [0, 0, 0, 5],
];

/// Whether `queue` can make a two-line PC from an empty board. The first piece is the hold piece.
/// Order does not matter, because hold can keep any one piece to the end.
#[must_use]
pub fn two_line(queue: [Piece; DRAWS + 1]) -> bool {
    let counts =
        [Piece::I, Piece::J, Piece::L, Piece::O].map(|p| queue.iter().filter(|&&q| q == p).count());
    SETS.iter()
        .any(|set| set.iter().zip(counts).all(|(&n, c)| usize::from(n) <= c))
}

/// The next queues that can make a two-line PC, for each residue and hold piece.
pub struct Weights([[u32; Piece::NB]; 128]);

impl Weights {
    #[must_use]
    pub fn new() -> Self {
        let mut rows = [[0; Piece::NB]; 128];
        for (bits, row) in (0..).zip(&mut rows).skip(1) {
            for hold in Piece::ALL {
                row[hold as usize] = count(&mut [hold; DRAWS + 1], 1, Bag(bits));
            }
        }
        Self(rows)
    }

    /// The count for `hold` and `residue`, out of [`total`].
    #[must_use]
    pub fn get(&self, hold: Piece, residue: Bag) -> u32 {
        self.0[usize::from(residue.0)][hold as usize]
    }
}

impl Default for Weights {
    fn default() -> Self {
        Self::new()
    }
}

/// The number of next queues from `residue`.
#[must_use]
pub fn total(residue: Bag) -> u32 {
    let mut left = residue.0.count_ones();
    (0..DRAWS).fold(1, |total, _| {
        let total = total * left;
        left = if left == 1 { 7 } else { left - 1 };
        total
    })
}

fn count(queue: &mut [Piece; DRAWS + 1], len: usize, bag: Bag) -> u32 {
    if len == queue.len() {
        return u32::from(two_line(*queue));
    }
    bag.pieces()
        .map(|piece| {
            queue[len] = piece;
            count(queue, len + 1, bag.draw(piece))
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use jade_core::board::Board;

    use super::*;
    use crate::Queue;
    use crate::memo::Solver;
    use crate::takes;
    use crate::tiling::tilings;

    fn bag(text: &str) -> Bag {
        let pieces: Vec<Piece> = text
            .chars()
            .map(|c| c.try_into().expect("a piece"))
            .collect();
        Bag::new(&pieces)
    }

    /// Every way to choose `left` pieces from `Piece::ALL[from..]`, as counts.
    fn multisets(from: usize, left: u8, counts: &mut [u8; 7], visit: &mut impl FnMut([u8; 7])) {
        if from == 6 {
            counts[6] = left;
            visit(*counts);
            return;
        }
        for n in 0..=left {
            counts[from] = n;
            multisets(from + 1, left - n, counts, visit);
        }
    }

    #[test]
    fn sets_match_tilings() {
        let mut seen = 0;
        multisets(0, 5, &mut [0; 7], &mut |counts| {
            let ijlo = [Piece::I, Piece::J, Piece::L, Piece::O].map(|p| counts[p as usize]);
            let listed = ijlo.iter().sum::<u8>() == 5 && SETS.contains(&ijlo);
            let tiles = tilings(Board::<4>::empty(), counts)
                .iter()
                .any(|t| t.h == 2);
            assert_eq!(listed, tiles, "{counts:?}");
            seen += 1;
        });
        assert_eq!(seen, 462);
    }

    /// A search with movegen and hold that drops every board with a cell above row 1.
    fn search(solver: &mut Solver<4>, queue: Queue) -> bool {
        let rows = Board::<4>::lines(2).bits();
        let mut front = HashSet::from([(0, None, 0)]);
        for _ in 0..5 {
            let mut next = HashSet::new();
            for (board, hold, pos) in front {
                for take in takes(queue, pos, hold).into_iter().flatten() {
                    for child in solver.moves(Board::from_bits(board), take.piece) {
                        let after = child.after.bits();
                        if after & !rows == 0 {
                            next.insert((after, take.hold, take.next));
                        }
                    }
                }
            }
            front = next;
        }
        front.iter().any(|&(board, ..)| board == rows)
    }

    #[test]
    fn rule_matches_movegen() {
        let mut solver = Solver::default();
        let mut found = [0; 2];
        // The stride has no factor of 7, so every position varies.
        for mut code in (0..7usize.pow(6)).step_by(1999) {
            let queue = [(); 6].map(|()| {
                let piece = Piece::ALL[code % 7];
                code /= 7;
                piece
            });
            let want = search(&mut solver, Queue::new(&queue).expect("six pieces"));
            assert_eq!(two_line(queue), want, "{queue:?}");
            found[usize::from(want)] += 1;
        }
        assert!(found.iter().all(|&n| n > 0), "{found:?}");
    }

    #[test]
    fn counts() {
        let weights = Weights::new();
        // `O*p5`.
        assert_eq!(weights.get(Piece::O, Bag::FULL), 360);
        assert_eq!(total(Bag::FULL), 2520);
        // `[IJLO]!*p2`, split by hold piece.
        for (hold, rest) in [
            (Piece::I, "JLO"),
            (Piece::J, "ILO"),
            (Piece::L, "IJO"),
            (Piece::O, "IJL"),
        ] {
            assert_eq!(weights.get(hold, bag(rest)), 108);
            assert_eq!(total(bag(rest)), 252);
        }
        // Every queue.
        assert_eq!(weights.get(Piece::O, bag("IJLO")), total(bag("IJLO")));
        assert_eq!(weights.get(Piece::O, bag("TSZ")), 0);
    }
}

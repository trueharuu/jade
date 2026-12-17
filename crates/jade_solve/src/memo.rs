//! Search B: a memo of the best score still to come from each state.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::hash::Hasher;

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_core::spin::Spin;
use jade_core::spin::Spins;
use jade_nav::movegen;
use jade_score::State;

use crate::Best;
use crate::Queue;
use crate::Step;
use crate::Take;
use crate::columns;
use crate::pivot_shift;
use crate::takes;

/// Board (40 bits), hold (3), queue position (5), B2B (1) and combo + 1 (15). The table hashes this word.
type Key = u64;

fn key(board: Board<4>, hold: Option<Piece>, pos: usize, state: State) -> Key {
    let hold = hold.map_or(7, |p| p as u64);
    let combo = state.combo.map_or(0, |c| u64::from(c) + 1);
    debug_assert!(pos < 32 && combo < 1 << 15);
    board.bits() | hold << 40 | (pos as u64) << 43 | u64::from(state.b2b) << 48 | combo << 49
}

/// One multiply. The key is one word, so `SipHash` costs more than it gains.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn write(&mut self, _: &[u8]) {
        unreachable!("only `u64` keys are hashed");
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

type Table<V> = HashMap<u64, V, BuildHasherDefault<KeyHasher>>;

/// Best score still to come, and the first take and step. `None`: no path ends in a PC.
type Value = Option<(u32, Take, Step)>;

/// One placement of a piece on a board, with its result.
#[derive(Clone, Copy)]
struct Child {
    step: Step,
    /// Board after `clearshift`, before a PC resets it.
    after: Board<4>,
    lines: u32,
    pc: bool,
}

/// Search B with a field cache. The cache keeps the placements of each (board, piece) across
/// calls, so later calls on the same boards skip movegen. The memo lives for one call only.
#[derive(Default)]
pub struct Solver {
    /// (board, piece) to a range of `children`.
    fields: Table<(u32, u32)>,
    children: Vec<Child>,
    memo: Table<Value>,
    /// Column-profile answers: (empty columns, piece counts, one spare) to "can cover".
    columns: Table<bool>,
}

impl Solver {
    /// The best path that ends in a PC, or `None` if no path does.
    pub fn best(
        &mut self,
        board: Board<4>,
        hold: Option<Piece>,
        queue: Queue,
        state: State,
    ) -> Option<Best> {
        self.memo.clear();
        let (score, ..) = self.value(queue, board, hold, 0, state)?;
        let mut steps = Vec::new();
        let (mut board, mut hold, mut pos, mut state) = (board, hold, 0, state);
        // After a PC the walk goes on only if the memo found a later PC.
        while let Some((_, take, step)) = self.value(queue, board, hold, pos, state) {
            steps.push(step);
            let after = Board::from_bits(board.bits() | step.cells()).clearshift();
            let (lines, pc) = jade_score::clear(board, after);
            (state, _) = state.apply(step.spin, lines, pc);
            (board, hold, pos) = (
                if pc { Board::empty() } else { after },
                take.hold,
                take.next,
            );
        }
        Some(Best { score, steps })
    }

    /// The column-profile test for the next PC, at each PC height. With hold, the pieces of the
    /// next `n` placements come from the first `n + 1` available, less one. `false`: no path
    /// reaches a PC.
    fn can_cover(
        &mut self,
        queue: Queue,
        board: Board<4>,
        hold: Option<Piece>,
        pos: usize,
    ) -> bool {
        let filled = board.bits().count_ones();
        (1..=4u32).any(|h| {
            let Some(cells) = (10 * h)
                .checked_sub(filled)
                .filter(|c| c % 4 == 0 && *c > 0)
            else {
                return false;
            };
            let Some(cols) = columns::missing(board, h) else {
                return false;
            };
            let need = cells as usize / 4;
            let mut counts = [0u8; 7];
            let mut have = 0;
            for piece in hold
                .into_iter()
                .chain((pos..).map_while(|i| queue.get(i)))
                .take(need + 1)
            {
                counts[piece as usize] += 1;
                have += 1;
            }
            have >= need && self.fits(cols, counts, have > need)
        })
    }

    /// `columns::fits`, with one piece left out if `spare`. Cached across calls.
    fn fits(&mut self, cols: u32, mut counts: [u8; 7], spare: bool) -> bool {
        let key = u64::from(cols)
            | counts
                .iter()
                .enumerate()
                .fold(0, |acc, (p, &n)| acc | u64::from(n) << (30 + 4 * p))
            | u64::from(spare) << 58;
        if let Some(&found) = self.columns.get(&key) {
            return found;
        }
        let found = if spare {
            (0..7).any(|p| {
                if counts[p] == 0 {
                    return false;
                }
                counts[p] -= 1;
                let found = columns::fits(cols, &mut counts);
                counts[p] += 1;
                found
            })
        } else {
            columns::fits(cols, &mut counts)
        };
        self.columns.insert(key, found);
        found
    }

    /// The range of `children` for `piece` on `board`. Runs movegen on the first request only.
    fn field(&mut self, board: Board<4>, piece: Piece) -> (u32, u32) {
        let key = board.bits() | (piece as u64) << 40;
        if let Some(&range) = self.fields.get(&key) {
            return range;
        }
        let start = u32::try_from(self.children.len()).expect("fewer than 2^32 children");
        let sets = movegen::placements_spin(board, piece, Spins::T);
        for (spin, set) in [Spin::None, Spin::Mini, Spin::Full].into_iter().zip(sets) {
            for (rot, pivots) in set.iter().enumerate() {
                let shift = pivot_shift(piece, rot);
                let mut bits = pivots.bits();
                while bits != 0 {
                    let step = Step {
                        piece,
                        rot: u8::try_from(rot).expect("rotation is below 4"),
                        origin: u8::try_from(bits.trailing_zeros() - shift)
                            .expect("origin is below 64"),
                        spin,
                    };
                    bits &= bits - 1;
                    let after = Board::from_bits(board.bits() | step.cells()).clearshift();
                    let (lines, pc) = jade_score::clear(board, after);
                    self.children.push(Child {
                        step,
                        after,
                        lines,
                        pc,
                    });
                }
            }
        }
        let end = u32::try_from(self.children.len()).expect("fewer than 2^32 children");
        self.fields.insert(key, (start, end));
        (start, end)
    }

    fn value(
        &mut self,
        queue: Queue,
        board: Board<4>,
        hold: Option<Piece>,
        pos: usize,
        state: State,
    ) -> Value {
        let key = key(board, hold, pos, state);
        if let Some(&value) = self.memo.get(&key) {
            return value;
        }
        if !self.can_cover(queue, board, hold, pos) {
            self.memo.insert(key, None);
            return None;
        }
        let mut best: Value = None;
        for take in takes(queue, pos, hold).into_iter().flatten() {
            let (start, end) = self.field(board, take.piece);
            for i in start..end {
                let child = self.children[i as usize];
                let (next, event) = state.apply(child.step.spin, child.lines, child.pc);
                let rest = if child.pc {
                    let more = self.value(queue, Board::empty(), take.hold, take.next, next);
                    Some(more.map_or(0, |(s, ..)| s))
                } else {
                    self.value(queue, child.after, take.hold, take.next, next)
                        .map(|(s, ..)| s)
                };
                if let Some(rest) = rest {
                    let score = event.score() + rest;
                    if best.is_none_or(|(b, ..)| score > b) {
                        best = Some((score, take, child.step));
                    }
                }
            }
        }
        self.memo.insert(key, best);
        best
    }
}

/// [`Solver::best`] with a new, empty cache.
#[must_use]
pub fn best(board: Board<4>, hold: Option<Piece>, queue: Queue, state: State) -> Option<Best> {
    Solver::default().best(board, hold, queue, state)
}

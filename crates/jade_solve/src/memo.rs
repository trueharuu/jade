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

/// Best score still to come, and the first take and step. `None`: no path ends in a PC.
type Value = Option<(u32, Take, Step)>;

/// The best path that ends in a PC, or `None` if no path does.
#[must_use]
pub fn best(board: Board<4>, hold: Option<Piece>, queue: Queue, state: State) -> Option<Best> {
    let mut search = Search {
        queue,
        memo: HashMap::default(),
    };
    let (score, ..) = search.value(board, hold, 0, state)?;
    let mut steps = Vec::new();
    let (mut board, mut hold, mut pos, mut state) = (board, hold, 0, state);
    // After a PC the walk goes on only if the memo found a later PC.
    while let Some((_, take, step)) = search.value(board, hold, pos, state) {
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

struct Search {
    queue: Queue,
    memo: HashMap<Key, Value, BuildHasherDefault<KeyHasher>>,
}

impl Search {
    fn value(&mut self, board: Board<4>, hold: Option<Piece>, pos: usize, state: State) -> Value {
        let key = key(board, hold, pos, state);
        if let Some(&value) = self.memo.get(&key) {
            return value;
        }
        let mut best: Value = None;
        for take in takes(self.queue, pos, hold).into_iter().flatten() {
            let sets = movegen::placements_spin(board, take.piece, Spins::T);
            for (spin, set) in [Spin::None, Spin::Mini, Spin::Full].into_iter().zip(sets) {
                for (rot, pivots) in set.iter().enumerate() {
                    let shift = pivot_shift(take.piece, rot);
                    let mut bits = pivots.bits();
                    while bits != 0 {
                        let step = Step {
                            piece: take.piece,
                            rot: u8::try_from(rot).expect("rotation is below 4"),
                            origin: u8::try_from(bits.trailing_zeros() - shift)
                                .expect("origin is below 64"),
                            spin,
                        };
                        bits &= bits - 1;
                        let after = Board::from_bits(board.bits() | step.cells()).clearshift();
                        let (lines, pc) = jade_score::clear(board, after);
                        let (next, event) = state.apply(spin, lines, pc);
                        let rest = if pc {
                            let more = self.value(Board::empty(), take.hold, take.next, next);
                            Some(more.map_or(0, |(s, ..)| s))
                        } else {
                            self.value(after, take.hold, take.next, next)
                                .map(|(s, ..)| s)
                        };
                        if let Some(rest) = rest {
                            let score = event.score() + rest;
                            if best.is_none_or(|(b, ..)| score > b) {
                                best = Some((score, take, step));
                            }
                        }
                    }
                }
            }
        }
        self.memo.insert(key, best);
        best
    }
}

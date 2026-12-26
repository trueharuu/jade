//! Search A: every path, no memo, no pruning. The test reference. Use short queues only.

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_core::spin::Spin;
use jade_core::spin::Spins;
use jade_nav::movegen;
use jade_score::State;

use crate::Best;
use crate::Path;
use crate::Queue;
use crate::Step;
use crate::memo::Outcome;
use crate::pivot_shift;
use crate::takes;

/// The best path that ends in a PC, or `None` if no path does. Ties keep the first path found.
#[must_use]
pub fn best<const H: usize>(board: Board<H>, queue: Queue, state: State) -> Option<Best> {
    let mut search = Search {
        queue,
        best: None,
        partial: false,
        pc_best: None,
        path: Vec::new(),
    };
    search.run(board, None, 0, state, 0, false);
    search.best
}

struct Search<const H: usize> {
    queue: Queue,
    best: Option<Best>,
    /// Partial mode: every path with a placement is a candidate, ranked by (has a PC, score).
    partial: bool,
    pc_best: Option<Best>,
    path: Vec<Step>,
}

impl<const H: usize> Search<H> {
    fn run(
        &mut self,
        board: Board<H>,
        hold: Option<Piece>,
        pos: usize,
        state: State,
        acc: u32,
        had_pc: bool,
    ) {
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
                        let acc = acc + event.score();
                        self.path.push(step);
                        if self.partial {
                            let slot = if had_pc || pc {
                                &mut self.pc_best
                            } else {
                                &mut self.best
                            };
                            if slot.as_ref().is_none_or(|b| acc > b.score) {
                                *slot = Some(Best {
                                    score: acc,
                                    steps: Path::from(&self.path[..]),
                                });
                            }
                        }
                        if pc && !self.partial {
                            if self.best.as_ref().is_none_or(|b| acc > b.score) {
                                self.best = Some(Best {
                                    score: acc,
                                    steps: Path::from(&self.path[..]),
                                });
                            }
                            self.run(Board::empty(), take.hold, take.next, next, acc, true);
                        } else if pc {
                            self.run(Board::empty(), take.hold, take.next, next, acc, true);
                        } else {
                            self.run(after, take.hold, take.next, next, acc, had_pc);
                        }
                        self.path.pop();
                    }
                }
            }
        }
    }
}

/// The best path with a PC, else the best path without one. Any path with a placement counts,
/// so a PC path scores its tail too. `None` if no piece can be placed.
#[must_use]
pub fn outcome<const H: usize>(board: Board<H>, queue: Queue, state: State) -> Option<Outcome> {
    let mut search = Search {
        queue,
        best: None,
        partial: true,
        pc_best: None,
        path: Vec::new(),
    };
    search.run(board, None, 0, state, 0, false);
    search
        .pc_best
        .map(Outcome::Pc)
        .or_else(|| search.best.map(Outcome::Partial))
}

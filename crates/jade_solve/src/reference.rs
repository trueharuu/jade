//! Search A: every path, no memo, no pruning. The test reference. Use short queues only.

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_core::spin::Spin;
use jade_core::spin::Spins;
use jade_nav::movegen;
use jade_score::State;

use crate::Best;
use crate::Queue;
use crate::Step;
use crate::pivot_shift;
use crate::takes;

/// The best path that ends in a PC, or `None` if no path does. Ties keep the first path found.
#[must_use]
pub fn best(board: Board<4>, hold: Option<Piece>, queue: Queue, state: State) -> Option<Best> {
    let mut search = Search {
        queue,
        best: None,
        path: Vec::new(),
    };
    search.run(board, hold, 0, state, 0);
    search.best
}

struct Search {
    queue: Queue,
    best: Option<Best>,
    path: Vec<Step>,
}

impl Search {
    fn run(&mut self, board: Board<4>, hold: Option<Piece>, pos: usize, state: State, acc: u32) {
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
                        if pc {
                            if self.best.as_ref().is_none_or(|b| acc > b.score) {
                                self.best = Some(Best {
                                    score: acc,
                                    steps: self.path.clone(),
                                });
                            }
                            self.run(Board::empty(), take.hold, take.next, next, acc);
                        } else {
                            self.run(after, take.hold, take.next, next, acc);
                        }
                        self.path.pop();
                    }
                }
            }
        }
    }
}

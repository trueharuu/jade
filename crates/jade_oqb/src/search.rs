//! Decision search.

use jade_core::board::Board;
use jade_core::list::List;
use jade_core::piece::Piece;
use jade_core::placement::Move;
use jade_core::queue::Queue;
use jade_core::spin::Spin;

use jade_score::event::Event;
use jade_solve::moves::moves;
use jade_solve::rules::outside_playfield;
use jade_solve::rules::pieces_to_goal;
use jade_solve::rules::pruned;
use jade_solve::saves::Saves;

use crate::Decision;
use crate::bag::Bag;
use crate::score_suffix;

use rayon::prelude::*;
use smallvec::SmallVec;

#[derive(Clone, Copy)]
struct ScoreState {
    b2b: bool,
    combo: Option<u32>,
    acc: u64,
}

#[derive(Clone, Copy)]
struct RootJob {
    field: Board,
    piece: Piece,
    mv: Move,
    state: ScoreState,
    hold: Option<Piece>,
}

#[derive(Clone)]
struct SearchContext {
    saves: Saves,
    hold_enabled: bool,
    strict: bool,
    partial: bool,
}

/// Root best.
pub struct RootBest {
    decision: Decision,
    job: usize,
}

/// Decision search.
pub struct DecisionSearch {
    context: SearchContext,
    initial_hold: Option<Piece>,
}

impl DecisionSearch {
    /// New search.
    #[must_use]
    pub const fn new(
        saves: Saves,
        hold_enabled: bool,
        strict: bool,
        partial: bool,
        initial_hold: Option<Piece>,
    ) -> Self {
        Self {
            context: SearchContext {
                saves,
                hold_enabled,
                strict,
                partial,
            },
            initial_hold,
        }
    }

    /// Solve.
    #[must_use]
    pub fn solve(&self, field: Board, mut queue: Queue, bag: Bag, cutoffs: &[u64]) -> Decision {
        assert!(
            !cutoffs.is_empty(),
            "decision search needs at least one cutoff"
        );
        assert!(
            cutoffs.len() == 1 || !queue.is_empty(),
            "decision search needs a visible queue piece before a cutoff"
        );

        self.context
            .tree_imperfect(
                field,
                &mut queue,
                bag,
                self.initial_hold,
                ScoreState {
                    b2b: false,
                    combo: None,
                    acc: 0,
                },
                0,
                cutoffs,
            )
            .expect("top-level decision job cannot be cancelled")
    }
}

impl SearchContext {
    fn enough_to_score(&self, cells: u32, queue_len: usize, hold: Option<Piece>) -> bool {
        // A held piece fills the reserved hold slot, so it counts as known
        // without another queue piece. Strict mode removes the reservation and
        // stops when the field, queue, and hold have exactly enough pieces.
        let hold_count = usize::from(self.hold_enabled && hold.is_some());
        let extra = usize::from(self.hold_enabled && !self.strict);
        let need = pieces_to_goal(cells, false) + extra;
        queue_len + hold_count >= need
    }

    fn tree_imperfect(
        &self,
        field: Board,
        queue: &mut Queue,
        mut bag: Bag,
        hold: Option<Piece>,
        state: ScoreState,
        depth: usize,
        cutoffs: &[u64],
    ) -> Option<Decision> {
        let enough = self.enough_to_score(field.popcount(), queue.len(), hold);
        if depth >= cutoffs.len().saturating_sub(1) || enough {
            let opts = jade_score::Options {
                saves: self.saves,
                hold_enabled: self.hold_enabled,
                initial_hold: hold,
                initial_b2b: state.b2b,
                initial_combo: state.combo,
                partial: self.partial,
            };
            let (cost, steps, events, pc) =
                score_suffix(field, *queue, opts, List::new(), state.acc);
            return Some(match steps {
                Some(steps) if pc => Decision::solve(
                    cost,
                    0,
                    1,
                    field,
                    *queue,
                    hold,
                    state.b2b,
                    state.combo,
                    steps,
                    events,
                ),
                Some(steps) => Decision::partial(
                    cost,
                    0,
                    1,
                    field,
                    *queue,
                    hold,
                    state.b2b,
                    state.combo,
                    steps,
                    events,
                ),
                None => Decision::capped(cost, 0, 1),
            });
        }
        if bag.is_empty() {
            bag = Bag::full();
        }

        let front = queue.as_slice().first().copied()?;
        queue.pop_front();

        let result = if depth == 0 {
            Some(self.tree_root_parallel(field, front, hold, state, queue, bag, cutoffs))
        } else {
            Some(self.tree_after_front(field, front, hold, state, queue, depth, bag, cutoffs))
        };

        queue.push_front(front);
        result
    }

    fn place_active_piece(
        &self,
        field: Board,
        front: Piece,
        hold: Option<Piece>,
        state: ScoreState,
        queue: &mut Queue,
        depth: usize,
        bag: Bag,
        cutoffs: &[u64],
        mut best: Decision,
        child_cap: u64,
    ) -> Decision {
        for mv in &moves::<true>(field, front) {
            let mut next = field;
            next |= mv.mask();
            next = next.clearshift();
            if outside_playfield(next) || pruned(next) {
                continue;
            }
            let bound = bag.count() as u64 * child_cap * max_leaf_score(next.popcount());
            if bound <= best.cost() {
                continue;
            }
            let new_state = update_state(&state, field, mv);
            let candidate =
                self.tree_action(next, front, mv, hold, new_state, queue, depth, bag, cutoffs);
            if candidate.cost() > best.cost() {
                best = candidate;
            }
        }
        best
    }

    fn place_held_piece(
        &self,
        field: Board,
        front: Piece,
        hold: Option<Piece>,
        state: ScoreState,
        queue: &mut Queue,
        depth: usize,
        bag: Bag,
        cutoffs: &[u64],
        mut best: Decision,
        child_cap: u64,
    ) -> Decision {
        if let Some(h) = hold {
            if h != front {
                for mv in &moves::<true>(field, h) {
                    let mut next = field;
                    next |= mv.mask();
                    next = next.clearshift();
                    if outside_playfield(next) || pruned(next) {
                        continue;
                    }
                    let bound = bag.count() as u64 * child_cap * max_leaf_score(next.popcount());
                    if bound <= best.cost() {
                        continue;
                    }
                    let new_state = update_state(&state, field, mv);
                    let candidate = self.tree_action(
                        next,
                        h,
                        mv,
                        Some(front),
                        new_state,
                        queue,
                        depth,
                        bag,
                        cutoffs,
                    );
                    if candidate.cost() > best.cost() {
                        best = candidate;
                    }
                }
            }
        } else if !queue.as_slice().is_empty() {
            let next_piece = queue.as_slice()[0];
            let mut temp_queue = *queue;
            temp_queue.pop_front();
            for mv in &moves::<true>(field, next_piece) {
                let mut next = field;
                next |= mv.mask();
                next = next.clearshift();
                if outside_playfield(next) || pruned(next) {
                    continue;
                }
                let new_state = update_state(&state, field, mv);
                let mut q = temp_queue;
                let candidate = self.tree_action(
                    next,
                    next_piece,
                    mv,
                    Some(front),
                    new_state,
                    &mut q,
                    depth,
                    bag,
                    cutoffs,
                );
                if candidate.cost() > best.cost() {
                    best = candidate;
                }
            }
        }
        best
    }

    fn tree_after_front(
        &self,
        field: Board,
        front: Piece,
        hold: Option<Piece>,
        state: ScoreState,
        queue: &mut Queue,
        depth: usize,
        bag: Bag,
        cutoffs: &[u64],
    ) -> Decision {
        let mut best = Decision::capped(0, cutoffs[depth], 1);
        // Cutoff-derived bound for pruning. Actual leaf counts are tracked on
        // each decision after children are attached.
        let child_cap = if depth + 1 < cutoffs.len() {
            cutoffs[depth + 1]
        } else {
            1
        };

        best = self.place_active_piece(
            field, front, hold, state, queue, depth, bag, cutoffs, best, child_cap,
        );

        if self.hold_enabled {
            best = self.place_held_piece(
                field, front, hold, state, queue, depth, bag, cutoffs, best, child_cap,
            );
        }

        best
    }

    fn tree_action(
        &self,
        next_field: Board,
        placed_piece: Piece,
        mv: Move,
        hold: Option<Piece>,
        state: ScoreState,
        queue: &mut Queue,
        depth: usize,
        bag: Bag,
        cutoffs: &[u64],
    ) -> Decision {
        let mut decision = Decision::branch(next_field, placed_piece, mv, cutoffs[depth], 0);
        let mut pieces = Queue::new();
        for p in bag.pieces() {
            pieces.push(p);
        }
        let pieces: SmallVec<[Piece; 7]> = pieces.as_slice().iter().copied().collect();

        let cells = next_field.popcount();
        let last_level = depth + 1 >= cutoffs.len().saturating_sub(1)
            || self.enough_to_score(cells, queue.len() + 1, hold);

        let collected: Vec<(Piece, Option<Decision>)> = if last_level {
            pieces
                .par_iter()
                .copied()
                .map(|piece| {
                    let mut q = *queue;
                    q.push_back(piece);
                    let opts = jade_score::Options {
                        saves: self.saves,
                        hold_enabled: self.hold_enabled,
                        initial_hold: hold,
                        initial_b2b: state.b2b,
                        initial_combo: state.combo,
                        partial: self.partial,
                    };
                    let (cost, steps, events, pc) =
                        score_suffix(next_field, q, opts, List::new(), state.acc);
                    let child = match steps {
                        Some(steps) if pc => Decision::solve(
                            cost,
                            0,
                            1,
                            next_field,
                            q,
                            hold,
                            state.b2b,
                            state.combo,
                            steps,
                            events,
                        ),
                        Some(steps) => Decision::partial(
                            cost,
                            0,
                            1,
                            next_field,
                            q,
                            hold,
                            state.b2b,
                            state.combo,
                            steps,
                            events,
                        ),
                        None => Decision::capped(cost, 0, 1),
                    };
                    (piece, Some(child))
                })
                .collect()
        } else {
            pieces
                .par_iter()
                .copied()
                .map(|piece| {
                    let mut q = *queue;
                    q.push_back(piece);
                    let child = self.tree_imperfect(
                        next_field,
                        &mut q,
                        bag.remove(piece),
                        hold,
                        state,
                        depth + 1,
                        cutoffs,
                    );
                    (piece, child)
                })
                .collect()
        };
        let results: SmallVec<[(Piece, Option<Decision>); 7]> = SmallVec::from_vec(collected);

        let mut leaves = 0;
        for (piece, child) in results {
            let Some(child) = child else {
                continue;
            };
            decision.set_cost(decision.cost() + child.cost());
            leaves += child.leaves();
            decision.set_child(piece, child);
        }
        decision.set_leaves(leaves);

        decision
    }

    fn tree_root_parallel(
        &self,
        field: Board,
        front: Piece,
        hold: Option<Piece>,
        state: ScoreState,
        queue: &Queue,
        bag: Bag,
        cutoffs: &[u64],
    ) -> Decision {
        let mut jobs: SmallVec<[RootJob; 16]> = SmallVec::new();

        for mv in &moves::<true>(field, front) {
            let mut next = field;
            next |= mv.mask();
            next = next.clearshift();
            if outside_playfield(next) || pruned(next) {
                continue;
            }
            let new_state = update_state(&state, field, mv);
            jobs.push(RootJob {
                field: next,
                piece: front,
                mv,
                state: new_state,
                hold,
            });
        }

        if self.hold_enabled {
            if let Some(h) = hold {
                if h != front {
                    for mv in &moves::<true>(field, h) {
                        let mut next = field;
                        next |= mv.mask();
                        next = next.clearshift();
                        if outside_playfield(next) || pruned(next) {
                            continue;
                        }
                        let new_state = update_state(&state, field, mv);
                        jobs.push(RootJob {
                            field: next,
                            piece: h,
                            mv,
                            state: new_state,
                            hold: Some(front),
                        });
                    }
                }
            } else if !queue.as_slice().is_empty() {
                let next_piece = queue.as_slice()[0];
                for mv in &moves::<true>(field, next_piece) {
                    let mut next = field;
                    next |= mv.mask();
                    next = next.clearshift();
                    if outside_playfield(next) || pruned(next) {
                        continue;
                    }
                    let new_state = update_state(&state, field, mv);
                    jobs.push(RootJob {
                        field: next,
                        piece: next_piece,
                        mv,
                        state: new_state,
                        hold: Some(front),
                    });
                }
            }
        }

        if jobs.is_empty() {
            return Decision::capped(0, cutoffs[0], 1);
        }

        let mut best = RootBest {
            decision: Decision::capped(0, cutoffs[0], 1),
            job: usize::MAX,
        };

        let candidates: Vec<(usize, Decision)> = jobs
            .par_iter()
            .copied()
            .enumerate()
            .map(|(job_index, job)| (job_index, self.tree_root_job(job, queue, bag, cutoffs)))
            .collect();

        for (job_index, candidate) in candidates {
            if root_candidate_wins(candidate.cost(), job_index, best.decision.cost(), best.job) {
                best.decision = candidate;
                best.job = job_index;
            }
        }

        best.decision
    }

    fn tree_root_job(&self, job: RootJob, queue: &Queue, bag: Bag, cutoffs: &[u64]) -> Decision {
        let queue = *queue;
        let mut decision = Decision::branch(job.field, job.piece, job.mv, cutoffs[0], 0);

        let mut pieces = Queue::new();
        for p in bag.pieces() {
            pieces.push(p);
        }
        let mut results: SmallVec<[(Piece, Option<Decision>); 7]> = SmallVec::new();
        for &piece in pieces.as_slice() {
            let mut q = queue;
            q.push_back(piece);
            let child = self.tree_imperfect(
                job.field,
                &mut q,
                bag.remove(piece),
                job.hold,
                job.state,
                1,
                cutoffs,
            );
            results.push((piece, child));
        }

        let mut leaves = 0;
        for (piece, child) in results {
            let Some(child) = child else {
                continue;
            };
            decision.set_cost(decision.cost() + child.cost());
            leaves += child.leaves();
            decision.set_child(piece, child);
        }
        decision.set_leaves(leaves);

        decision
    }
}

fn update_state(state: &ScoreState, board: Board, mv: Move) -> ScoreState {
    let lines = (board | mv.mask()).line_clears() - board.line_clears();
    let lines = lines.max(0) as u32;
    let difficult = mv.spin() != Spin::None || lines == 4;
    let combo_val = if lines > 0 {
        Some(state.combo.map_or(0, |c| c + 1))
    } else {
        None
    };
    let event = Event {
        b2b: if lines > 0 {
            state.b2b && difficult
        } else {
            false
        },
        combo: combo_val,
        spin: mv.spin(),
        lines,
        pc: false,
    };
    ScoreState {
        b2b: if lines > 0 { difficult } else { state.b2b },
        combo: combo_val,
        acc: state.acc + u64::from(event.score()),
    }
}

const fn max_leaf_score(cells: u32) -> u64 {
    let r = pieces_to_goal(cells, false) as u64;
    if r == 0 { 5400 } else { 2400 * (r - 1) + 5400 }
}

const fn root_candidate_wins(
    candidate_cost: u64,
    candidate_job: usize,
    best_cost: u64,
    best_job: usize,
) -> bool {
    candidate_cost > best_cost || (candidate_cost == best_cost && candidate_job < best_job)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(hold_enabled: bool, strict: bool) -> SearchContext {
        SearchContext {
            saves: Saves::empty(),
            hold_enabled,
            strict,
            partial: false,
        }
    }

    #[test]
    fn held_piece_counts_toward_stop_condition() {
        let context = context(true, false);
        let cells = 0;
        let k = pieces_to_goal(cells, false);

        assert!(context.enough_to_score(cells, k, Some(Piece::T)));
        assert!(!context.enough_to_score(cells, k, None));
        assert!(context.enough_to_score(cells, k + 1, None));
    }

    #[test]
    fn strict_removes_reserved_piece() {
        let context = context(true, true);
        let cells = 0;
        let k = pieces_to_goal(cells, false);

        assert!(context.enough_to_score(cells, k, Some(Piece::T)));
        assert!(context.enough_to_score(cells, k, None));
    }

    #[test]
    fn disabled_hold_does_not_reserve_a_piece() {
        let context = context(false, false);
        let cells = 0;
        let k = pieces_to_goal(cells, false);

        assert!(context.enough_to_score(cells, k, Some(Piece::T)));
        assert!(context.enough_to_score(cells, k, None));
    }

    #[test]
    fn root_job_leaves_sum_child_leaves() {
        let context = context(false, false);
        let field = Board::empty();
        let front = Piece::T;
        let state = ScoreState {
            b2b: false,
            combo: None,
            acc: 0,
        };
        let mv = moves::<true>(field, front)
            .iter()
            .find(|mv| {
                let mut next = field;
                next |= mv.mask();
                next = next.clearshift();
                !outside_playfield(next) && !pruned(next)
            })
            .expect("empty field has a legal placement");
        let mut next = field;
        next |= mv.mask();
        next = next.clearshift();
        let job = RootJob {
            field: next,
            piece: front,
            mv,
            state: update_state(&state, field, mv),
            hold: None,
        };

        let decision = context.tree_root_job(job, &Queue::new(), Bag::full(), &[1]);

        assert_eq!(decision.leaves(), 7);
    }
}

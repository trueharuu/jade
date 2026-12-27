//! Best-PC scores over queues, grouped by the events of their best paths. See `docs/pattern.md`.

use std::collections::BTreeMap;

use jade_core::board::Board;
use jade_score::State;
use jade_score::clear;

use crate::Best;
use crate::Queue;
use crate::Step;
use crate::memo::Solver;

/// Totals over all queues.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mean {
    /// Queues with a PC.
    pub pcs: usize,
    pub queues: usize,
    /// Mean best-PC score over all queues. A queue with no PC scores 0.
    pub score: f64,
}

/// The PC queues whose best paths give the same event labels, with the best path of the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The event label of each placement, as in the fumen comments.
    pub events: Vec<String>,
    pub queues: Vec<Queue>,
    pub best: Best,
}

/// The result of [`score_queues`].
#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    pub mean: Mean,
    /// In order of their event labels.
    pub groups: Vec<Group>,
}

/// The best-PC scores of `queues`. A queue with no PC scores 0. Returns `None` for no queues, or
/// as soon as the failed queues pass the most that `cutoff` allows.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn score_queues<const H: usize>(
    solver: &mut Solver<H>,
    board: Board<H>,
    queues: &[Queue],
    cutoff: Option<f64>,
) -> Option<Scored> {
    let total = queues.len();
    if total == 0 {
        return None;
    }
    let allowed_fails = cutoff.map_or(usize::MAX, |rate| {
        let need = ((rate * total as f64) - 1e-9).ceil().max(0.0) as usize;
        total.saturating_sub(need)
    });

    // A placement fills 4 empty cells. The lowest PC that holds every cell needs the fewest pieces.
    let pieces_for_pc = (1..=H).find_map(|h| {
        let target = Board::<H>::lines(h).bits();
        let empty = (target & !board.bits()).count_ones() as usize;
        (board.bits() & !target == 0 && empty > 0 && empty % 4 == 0).then_some(empty / 4)
    });

    let mut sum: u64 = 0;
    let (mut fails, mut pcs) = (0, 0);
    let mut groups: BTreeMap<Vec<String>, Group> = BTreeMap::new();
    for &queue in queues {
        let reachable = pieces_for_pc.is_some_and(|n| n <= queue.len());
        let found = if reachable {
            solver.best(board, queue, State::default())
        } else {
            None
        };
        let Some(best) = found else {
            fails += 1;
            if fails > allowed_fails {
                return None;
            }
            continue;
        };
        sum += u64::from(best.score);
        pcs += 1;
        let events = event_labels(board, &best.steps);
        groups
            .entry(events.clone())
            .or_insert_with(|| Group {
                events,
                queues: Vec::new(),
                best,
            })
            .queues
            .push(queue);
    }
    Some(Scored {
        mean: Mean {
            pcs,
            queues: total,
            score: sum as f64 / total as f64,
        },
        groups: groups.into_values().collect(),
    })
}

/// The label of each placement on `steps`, as `score_fumen` writes them.
fn event_labels<const H: usize>(board: Board<H>, steps: &[Step]) -> Vec<String> {
    let (mut board, mut state) = (board, State::default());
    steps
        .iter()
        .map(|step| {
            let after = Board::from_bits(board.bits() | step.cells()).clearshift();
            let (lines, pc) = clear(board, after);
            let (next, event) = state.apply(step.spin, lines, pc);
            (board, state) = (if pc { Board::empty() } else { after }, next);
            event.to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jade_core::piece::Piece;

    use super::*;
    use crate::fixture;

    /// The jigsaw `T*p4` run has 587 PCs out of 840 queues.
    const JIGSAW_RATE: f64 = 587.0 / 840.0;

    fn jigsaw(queues: &[Queue], cutoff: Option<f64>) -> Option<Scored> {
        score_queues(&mut Solver::<4>::default(), fixture::JIGSAW, queues, cutoff)
    }

    #[test]
    fn cutoff_at_the_rate_keeps_the_scores() {
        let queues = fixture::t_p4();
        let uncut = jigsaw(&queues, None).expect("no cutoff");
        assert_eq!(uncut.mean.pcs, 587);
        let at = jigsaw(&queues, Some(JIGSAW_RATE)).expect("cutoff at the rate");
        assert_eq!(uncut, at);
    }

    #[test]
    fn groups_hold_every_pc_queue_once() {
        let queues = fixture::t_p4();
        let scored = jigsaw(&queues, None).expect("no cutoff");
        let grouped: usize = scored.groups.iter().map(|g| g.queues.len()).sum();
        assert_eq!(grouped, scored.mean.pcs);
        assert!(scored.groups.len() > 1);
    }

    #[test]
    fn cutoff_above_the_rate_prunes() {
        let queues = fixture::t_p4();
        assert_eq!(jigsaw(&queues, Some(JIGSAW_RATE + 0.001)), None);
    }

    #[test]
    fn two_line_pcs_count() {
        use Piece::I;
        use Piece::J;
        use Piece::L;
        use Piece::O;
        let mut pieces = [O, O, I, J, L];
        let mut queues = Vec::new();
        for _ in 0..pieces.len() {
            queues.push(Queue::new(&pieces).expect("five pieces"));
            pieces.rotate_left(1);
        }
        // Too short for any PC.
        queues.push(Queue::new(&pieces[..4]).expect("four pieces"));
        let scored = score_queues(&mut Solver::<4>::default(), Board::empty(), &queues, None)
            .expect("no cutoff");
        assert_eq!((scored.mean.pcs, scored.mean.queues), (5, 6));
    }

    #[test]
    fn no_queues_has_no_score() {
        assert_eq!(
            score_queues(&mut Solver::<4>::default(), fixture::JIGSAW, &[], None),
            None
        );
    }
}

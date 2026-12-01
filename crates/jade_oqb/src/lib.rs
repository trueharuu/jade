//! OQB.

pub mod bag;
pub mod decision;
pub mod search;

/// Bag.
pub use bag::Bag;
pub mod serde;

use jade_core::board::Board;
use jade_core::list::List;
use jade_core::piece::Piece;
use jade_core::placement::Move;
use jade_core::queue::CAP;
use jade_core::queue::Queue;
use jade_score::event::Event;
use jade_solve::saves::Saves;

use crate::decision::Decision;
use crate::search::DecisionSearch;

/// Cutoffs.
#[must_use]
pub fn cutoffs(placed: usize, see: usize, bag: Bag) -> Vec<u64> {
    // Each level consumes one visible piece and reveals one bag piece. The
    // suffix can finish after `CAP - placed - see` levels, because `CAP` is
    // the goal piece count plus the hold. Add one level for the root cutoff.
    // `CAP` is 11 in a four-row build and 16 in a six-row build.
    let count = (CAP + 1).saturating_sub(placed + see).max(1);
    let mut cutoffs = vec![0u64; count];
    *cutoffs.last_mut().expect("at least one cutoff") = 1;

    for i in (0..count - 1).rev() {
        let n = (bag.count() + 7 - i) % 7;
        cutoffs[i] = cutoffs[i + 1] * if n == 0 { 7 } else { n as u64 };
    }

    cutoffs
}

/// Score suffix.
#[must_use]
pub fn score_suffix(
    field: Board,
    queue: Queue,
    opts: jade_score::Options,
    initial_events: List<Event, CAP>,
    initial_acc: u64,
) -> (u64, Option<List<Move, CAP>>, List<Event, CAP>, bool) {
    let result = opts.best(field, queue.as_slice());
    match result {
        Some(r) => {
            let mut events = initial_events;
            events.extend(r.events);
            let pc = r.events.iter().last().is_some_and(|e| e.pc);
            (initial_acc + u64::from(r.score), Some(r.moves), events, pc)
        }
        None => (0, None, List::new(), false),
    }
}

/// OQB.
#[must_use]
pub fn oqb(
    field: Board,
    queue: Queue,
    bag: Bag,
    initial_hold: Option<Piece>,
    strict: bool,
    partial: bool,
) -> Decision {
    let placed = field.popcount() as usize / 4;
    let see = queue.len();
    let cutoffs = crate::cutoffs(placed, see, bag);
    let search = DecisionSearch::new(Saves::empty(), true, strict, partial, initial_hold);
    search.solve(field, queue, bag, &cutoffs)
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    /// The cutoff count must follow the queue capacity of the active build.
    /// A four-row build has one cutoff here; a six-row build needs five.
    #[test]
    fn cutoffs_follow_queue_capacity() {
        let bag = Bag::from_str("SZ").unwrap();
        let cutoffs = cutoffs(6, 6, bag);

        #[cfg(feature = "six-line")]
        assert_eq!(cutoffs.len(), 5);
        #[cfg(not(feature = "six-line"))]
        assert_eq!(cutoffs.len(), 1);

        assert_eq!(cutoffs.last(), Some(&1));
    }
}

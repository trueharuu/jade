//! Gap between a leaf bound and the exact leaf score. Step 1 of `docs/oqb-pruning.md`.
//!
//! Run: `cargo run -q --release -p jade_solve --example bound_gap -- <bound>`.
//! With a number, every queue uses that constant. Without one, each queue uses the state-aware
//! bound: the best total of `k` placements from the start state, ignoring the board.
//! The state-aware bound is valid, because it allows every event the board might not allow.

use std::collections::HashMap;
use std::env;

use jade_core::board::Board;
use jade_core::spin::Spin;
use jade_score::State;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::memo::Solver;

fn main() {
    let queues: Vec<(&str, Board<4>, Vec<Queue>)> = vec![
        ("PCO jlo_p4", fixture::PCO, fixture::jlo_p4()),
        ("jigsaw t_p4", fixture::JIGSAW, fixture::t_p4()),
    ];
    let constant: Option<u32> = env::args()
        .nth(1)
        .map(|a| a.parse().expect("bound is a u32"));

    let mut solver = Solver::<4>::default();
    for (name, board, qs) in queues {
        let k = qs.first().map_or(0, |q| q.len());
        let scores: Vec<Option<u32>> = qs
            .into_iter()
            .map(|q| solver.best(board, q, State::default()).map(|b| b.score))
            .collect();
        let bounds = match constant {
            Some(c) => vec![c; scores.len()],
            None => vec![best_total(k, State::default(), &mut HashMap::new()); scores.len()],
        };
        report(name, &scores, &bounds);
    }
}

/// The largest total of `k` placements from `state`, with every event allowed at every step.
fn best_total(k: usize, state: State, memo: &mut HashMap<(usize, State), u32>) -> u32 {
    if k == 0 {
        return 0;
    }
    if let Some(&v) = memo.get(&(k, state)) {
        return v;
    }
    let mut best = 0;
    for spin in [Spin::None, Spin::Mini, Spin::Full] {
        for lines in 0..=4 {
            for pc in [false, true] {
                if pc && lines == 0 {
                    continue;
                }
                let (next, event) = state.apply(spin, lines, pc);
                let total = event.score() + best_total(k - 1, next, memo);
                best = best.max(total);
            }
        }
    }
    memo.insert((k, state), best);
    best
}

fn report(name: &str, scores: &[Option<u32>], bounds: &[u32]) {
    let mut exact: Vec<u32> = scores.iter().flatten().copied().collect();
    let missing = scores.len() - exact.len();
    exact.sort_unstable();
    let Some(&max) = exact.last() else {
        println!("{name}: no PC in {} queues", scores.len());
        return;
    };
    let violations = scores
        .iter()
        .zip(bounds)
        .filter(|(s, b)| s.is_some_and(|s| s > **b))
        .count();
    let mut gaps: Vec<u32> = scores
        .iter()
        .zip(bounds)
        .filter_map(|(s, b)| s.map(|s| b.saturating_sub(s)))
        .collect();
    gaps.sort_unstable();
    let mean = gaps.iter().map(|&g| u64::from(g)).sum::<u64>() / gaps.len() as u64;
    println!(
        "{name}: {} queues, {missing} without PC, exact max {max}\n  \
         gap min {} median {} mean {mean} max {}\n  \
         queues above bound: {violations}",
        scores.len(),
        gaps[0],
        gaps[gaps.len() / 2],
        gaps[gaps.len() - 1],
    );
}

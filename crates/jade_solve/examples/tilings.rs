//! Step 1 of `docs/tilings-first.md`: tiling counts and listing time per queue.
//!
//! Run: `cargo run -q --release -p jade_solve --example tilings`.

#![allow(clippy::cast_precision_loss, reason = "ratios for display only")]

use std::collections::HashMap;
use std::time::Instant;

use jade_core::board::Board;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::tiling;

fn run(name: &str, board: Board<4>, queues: &[Queue]) {
    let mut by_set: HashMap<[u8; 7], usize> = HashMap::new();
    let start = Instant::now();
    let mut total = 0;
    let mut max = 0;
    for &q in queues {
        let mut counts = [0u8; 7];
        for p in (0..q.len()).filter_map(|i| q.get(i)) {
            counts[p as usize] += 1;
        }
        let n = tiling::tilings(board, counts).len();
        by_set.insert(counts, n);
        total += n;
        max = max.max(n);
    }
    let time = start.elapsed().as_secs_f64();
    println!(
        "{name:8} queues {:>5}  multisets {:>4}  tilings per queue: mean {:>7.1}, max {:>5}  listing {:>8.1} µs per queue",
        queues.len(),
        by_set.len(),
        total as f64 / queues.len() as f64,
        max,
        time * 1e6 / queues.len() as f64,
    );
}

fn main() {
    run("jigsaw", fixture::JIGSAW, &fixture::t_p4());
    let pco: Vec<Queue> = fixture::jlo_p4().into_iter().step_by(100).collect();
    run("pco/100", fixture::PCO, &pco);
}

//! Step 2 of `docs/best-score.md`: what search A visits, and how long it takes.
//!
//! Run: `cargo run -q --release -p jade_solve --example stats`.

#![allow(clippy::cast_precision_loss, reason = "ratios for display only")]

use std::collections::HashMap;
use std::collections::HashSet;
use std::time::Instant;

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::spin::Spin;
use jade_core::spin::Spins;
use jade_nav::movegen;
use jade_score::State;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::memo;
use jade_solve::reference;
use jade_solve::takes;

#[derive(Default)]
struct Stats {
    nodes: u64,
    movegen: u64,
    placements: u64,
    /// (board, hold, pos, b2b, combo).
    states: HashSet<(u64, u8, u8, bool, Option<u32>)>,
    /// (board, hold, pos): the reachability key.
    positions: HashSet<(u64, u8, u8)>,
    boards: HashSet<u64>,
    /// (board, piece) to its distinct child count, after best-label collapse.
    fields: HashMap<(u64, u8), u32>,
}

fn hold_code(hold: Option<Piece>) -> u8 {
    hold.map_or(7, |p| p as u8)
}

fn pivot_shift(piece: Piece, rot: usize) -> u32 {
    let (px, py) = PIVOT[piece as usize][rot];
    u32::from(py.unsigned_abs()) * 10 + u32::from(px.unsigned_abs())
}

/// Same tree as `reference::best`.
fn walk(
    s: &mut Stats,
    queue: Queue,
    board: Board<4>,
    hold: Option<Piece>,
    pos: usize,
    state: State,
) {
    s.nodes += 1;
    let pos8 = u8::try_from(pos).expect("queue position is below 22");
    s.states
        .insert((board.bits(), hold_code(hold), pos8, state.b2b, state.combo));
    s.positions.insert((board.bits(), hold_code(hold), pos8));
    s.boards.insert(board.bits());
    for take in takes(queue, pos, hold).into_iter().flatten() {
        s.movegen += 1;
        let sets = movegen::placements_spin(board, take.piece, Spins::T);
        let mut children = HashSet::new();
        for (spin, set) in [Spin::None, Spin::Mini, Spin::Full].into_iter().zip(sets) {
            for (rot, pivots) in set.iter().enumerate() {
                let shift = pivot_shift(take.piece, rot);
                let mut bits = pivots.bits();
                while bits != 0 {
                    let cells = MASK[take.piece as usize][rot] << (bits.trailing_zeros() - shift);
                    bits &= bits - 1;
                    s.placements += 1;
                    children.insert(cells);
                    let after = Board::from_bits(board.bits() | cells).clearshift();
                    let (lines, pc) = jade_score::clear(board, after);
                    let (next, _) = state.apply(spin, lines, pc);
                    let child = if pc { Board::empty() } else { after };
                    walk(s, queue, child, take.hold, take.next, next);
                }
            }
        }
        let n = u32::try_from(children.len()).expect("fewer than 2^32 children");
        s.fields.insert((board.bits(), take.piece as u8), n);
    }
}

fn parse(text: &str) -> Vec<Piece> {
    text.chars()
        .map(|c| Piece::try_from(c).expect("queue of T I J L O S Z"))
        .collect()
}

fn run(name: &str, board: u64, text: &str) {
    let queue = Queue::new(&parse(text)).expect("short queue");
    let board = Board::from_bits(board);
    let start = Instant::now();
    let best = reference::best(board, None, queue, State::default());
    let time = start.elapsed();
    let memo_start = Instant::now();
    let memo_score = memo::best(board, None, queue, State::default()).map_or(0, |b| b.score);
    let memo_time = memo_start.elapsed();
    assert_eq!(memo_score, best.as_ref().map_or(0, |b| b.score));
    let mut s = Stats::default();
    walk(&mut s, queue, board, None, 0, State::default());
    let children: u64 = s.fields.values().map(|&n| u64::from(n)).sum();
    println!(
        "{name:8} {text:12} {:>9.3} s  memo {:>7.3} s  score {:>5}  nodes {:>11}  states {:>9}  positions {:>9}  boards {:>8}  fields {:>8}  movegen {:>10}  placements/call {:>5.1}  children/field {:>5.1}",
        time.as_secs_f64(),
        memo_time.as_secs_f64(),
        best.map_or(0, |b| b.score),
        s.nodes,
        s.states.len(),
        s.positions.len(),
        s.boards.len(),
        s.fields.len(),
        s.movegen,
        s.placements as f64 / s.movegen as f64,
        children as f64 / s.fields.len() as f64,
    );
}

/// Search B alone, on queues too long for A.
fn run_memo(name: &str, board: u64, text: &str) {
    let queue = Queue::new(&parse(text)).expect("short queue");
    let start = Instant::now();
    let best = memo::best(Board::from_bits(board), None, queue, State::default());
    println!(
        "{name:8} {text:12} {:>9.3} s  score {:>5}  (memo)",
        start.elapsed().as_secs_f64(),
        best.map_or(0, |b| b.score)
    );
}

fn main() {
    for text in ["TIJL", "TIJLO"] {
        run("empty", 0, text);
    }
    for text in ["TIJLO", "TSZLJ", "TIJLOS", "TSZLJO"] {
        run("jigsaw", fixture::JIGSAW.bits(), text);
    }
    for text in [
        "TIJLOS",
        "TIJLOSZ",
        "TIJLOSZT",
        "TIJLOSZTI",
        "TIJLOSZTIJ",
        "TIJLOSZTIJL",
    ] {
        run_memo("empty", 0, text);
    }
}

//! Boards per second of `placements`: CPU serial, CPU `placements_x4`, and GPU batches.
//!
//! Boards are a perft frontier of `TIJLOSZ` from an empty board, so they match real work.
//! Run with `cargo run -q --release -p jade_gpu --example throughput`.

use std::hint::black_box;
use std::time::Duration;
use std::time::Instant;

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_gpu::Gpu;
use jade_nav::movegen::placements;
use jade_nav::movegen::placements_x4;

const QUEUE: [Piece; 7] = [
    Piece::T,
    Piece::I,
    Piece::J,
    Piece::L,
    Piece::O,
    Piece::S,
    Piece::Z,
];
const LIMIT: usize = 1 << 20;
const RUNS: usize = 3;

/// The first frontier with at least `LIMIT` boards, cut to `LIMIT`, and the piece it waits for.
fn frontier<const H: usize>() -> (Vec<Board<H>>, Piece) {
    let mut boards = vec![Board::<H>::empty()];
    for (depth, &piece) in QUEUE.iter().enumerate() {
        if boards.len() >= LIMIT || depth == QUEUE.len() - 1 {
            boards.truncate(LIMIT);
            return (boards, piece);
        }
        let mut next = Vec::new();
        for &board in &boards {
            for (rot, placed) in placements(board, piece).iter().enumerate() {
                let mut bits = placed.bits();
                while bits != 0 {
                    let pivot = bits.trailing_zeros() as usize;
                    let (px, py) = PIVOT[piece as usize][rot];
                    let origin = pivot
                        - (usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs()));
                    let cells = MASK[piece as usize][rot] << origin;
                    next.push(Board::from_bits(board.bits() | cells).clearshift());
                    bits &= bits - 1;
                }
            }
        }
        boards = next;
    }
    unreachable!("the loop returns at the last piece")
}

fn best(mut run: impl FnMut()) -> Duration {
    (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .min()
        .expect("RUNS is not zero")
}

fn report(name: &str, boards: usize, time: Duration) {
    let rate =
        f64::from(u32::try_from(boards).expect("batch fits in u32")) / time.as_secs_f64() / 1e6;
    println!("{name:>16}: {boards:>8} boards in {time:>10.2?}, {rate:>7.2}M boards/s");
}

fn measure<const H: usize>() {
    let (boards, next) = frontier::<H>();
    println!(
        "H={H}, {} boards, frontier waits for {next:?}",
        boards.len()
    );
    let Some(gpu) = Gpu::<H>::new() else {
        println!("no hardware GPU adapter found, GPU skipped");
        return;
    };
    for piece in QUEUE {
        println!("{piece:?}");
        let time = best(|| {
            for &b in &boards {
                black_box(placements(black_box(b), piece));
            }
        });
        report("cpu serial", boards.len(), time);
        let time = best(|| {
            for chunk in boards.as_chunks::<4>().0 {
                black_box(placements_x4(black_box(*chunk), piece));
            }
        });
        report("cpu x4", boards.len() / 4 * 4, time);
        let mut batch = 1 << 14;
        while batch <= boards.len() {
            let time = best(|| {
                for chunk in boards.chunks(batch) {
                    black_box(gpu.placements_batch(black_box(chunk), piece));
                }
            });
            report(&format!("gpu batch {batch}"), boards.len(), time);
            batch <<= 3;
        }
    }
}

fn main() {
    measure::<4>();
    measure::<6>();
}

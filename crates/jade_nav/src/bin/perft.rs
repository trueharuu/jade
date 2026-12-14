//! Counts placement sequences for a queue on an empty board, with time and nodes/s.
//!
//! Matches the cobra and fusion perft baselines at depths the board height allows.
//! Distinct cell sets are counted, so rotations that cover the same cells count once.

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_nav::movegen;
use jade_nav::oracle;
use std::time::Instant;

/// Cells of one placement. `pivot` is a bit index of the output of `placements`.
fn cells(piece: Piece, rot: usize, pivot: usize) -> u64 {
    let (px, py) = PIVOT[piece as usize][rot];
    let origin = pivot - (usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs()));
    MASK[piece as usize][rot] << origin
}

/// Distinct cell sets of every placement of `piece` on `board`.
fn successors<const H: usize>(board: Board<H>, piece: Piece, oracle: bool) -> Vec<u64> {
    let placed = if oracle {
        oracle::placements(board, piece)
    } else {
        movegen::placements(board, piece)
    };
    let mut out = Vec::new();
    for (rot, placed) in placed.iter().enumerate() {
        let mut bits = placed.bits();
        while bits != 0 {
            out.push(cells(piece, rot, bits.trailing_zeros() as usize));
            bits &= bits - 1;
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Returns the leaf count. `nodes` counts every placement generated, at every ply.
fn perft<const H: usize>(board: Board<H>, queue: &[Piece], oracle: bool, nodes: &mut u64) -> u64 {
    let Some((&piece, rest)) = queue.split_first() else {
        return 1;
    };
    let next = successors(board, piece, oracle);
    *nodes += next.len() as u64;
    if rest.is_empty() {
        return next.len() as u64;
    }
    next.iter()
        .map(|&cells| {
            let board = Board::<H>::from_bits(board.bits() | cells).clearshift();
            perft(board, rest, oracle, nodes)
        })
        .sum()
}

fn parse_queue(text: &str) -> Option<Vec<Piece>> {
    let queue = text
        .chars()
        .map(|c| match c.to_ascii_uppercase() {
            'T' => Some(Piece::T),
            'I' => Some(Piece::I),
            'J' => Some(Piece::J),
            'L' => Some(Piece::L),
            'O' => Some(Piece::O),
            'S' => Some(Piece::S),
            'Z' => Some(Piece::Z),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!queue.is_empty()).then_some(queue)
}

/// Usage: `perft <queue> [oracle]`, for example `perft IOLJSZT`.
///
/// The queue uses the letters T I J L O S Z. The `oracle` flag uses the BFS oracle.
#[expect(clippy::cast_precision_loss, reason = "the rate is for display only")]
fn main() {
    let mut args = std::env::args().skip(1);
    let Some(queue) = args.next().and_then(|text| parse_queue(&text)) else {
        eprintln!("usage: perft <queue of T I J L O S Z> [oracle]");
        return;
    };
    let oracle = args.next().is_some_and(|arg| arg == "oracle");

    let mut nodes = 0;
    let start = Instant::now();
    let count = perft(Board::<6>::empty(), &queue, oracle, &mut nodes);
    let secs = start.elapsed().as_secs_f64();
    println!("Count: {count}");
    println!("Nodes: {nodes}");
    println!("Time: {secs:.3}s");
    println!("Nodes/s: {:.0}", nodes as f64 / secs);
}

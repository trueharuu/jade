//! Counts placement sequences for a queue on an empty board, with time and nodes/s.
//!
//! Matches the cobra and fusion perft baselines at depths the board height allows.
//! Distinct cell sets are counted, so rotations that cover the same cells count once.

use clap::Parser;
use clap::ValueEnum;
use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_nav::movegen;
use jade_nav::oracle;
use rayon::prelude::*;
use std::time::Instant;

/// Cells of one placement. `pivot` is a bit index of the output of `placements`.
fn cells(piece: Piece, rot: usize, pivot: usize) -> u64 {
    let (px, py) = PIVOT[piece as usize][rot];
    let origin = pivot - (usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs()));
    MASK[piece as usize][rot] << origin
}

/// Writes the distinct cell sets of every placement of `piece` on `board` into `out`.
fn successors<const H: usize>(board: Board<H>, piece: Piece, oracle: bool, out: &mut Vec<u64>) {
    let placed = if oracle {
        oracle::placements(board, piece)
    } else {
        movegen::placements(board, piece)
    };
    out.clear();
    for (rot, placed) in placed.iter().enumerate() {
        let mut bits = placed.bits();
        while bits != 0 {
            out.push(cells(piece, rot, bits.trailing_zeros() as usize));
            bits &= bits - 1;
        }
    }
    out.sort_unstable();
    out.dedup();
}

/// Returns the leaf count. `nodes` counts every placement generated, at every ply.
///
/// `bufs` holds one reusable buffer per ply of `queue`.
fn perft<const H: usize>(
    board: Board<H>,
    queue: &[Piece],
    oracle: bool,
    nodes: &mut u64,
    bufs: &mut [Vec<u64>],
) -> u64 {
    let Some((&piece, rest)) = queue.split_first() else {
        return 1;
    };
    let (next, deeper) = bufs
        .split_first_mut()
        .expect("one buffer per ply of the queue");
    successors(board, piece, oracle, next);
    *nodes += next.len() as u64;
    if rest.is_empty() {
        return next.len() as u64;
    }
    next.iter()
        .map(|&cells| {
            let board = Board::<H>::from_bits(board.bits() | cells).clearshift();
            perft(board, rest, oracle, nodes, deeper)
        })
        .sum()
}

/// Expands up to three plies serially, then counts the subtrees in parallel.
/// Returns the leaf count and the nodes, as `perft` does.
fn perft_parallel<const H: usize>(board: Board<H>, queue: &[Piece], oracle: bool) -> (u64, u64) {
    let split = queue.len().min(3);
    let mut nodes = 0;
    let mut boards = vec![board];
    for &piece in &queue[..split] {
        boards = boards
            .iter()
            .flat_map(|&board| {
                let mut next = Vec::new();
                successors(board, piece, oracle, &mut next);
                nodes += next.len() as u64;
                next.into_iter()
                    .map(move |cells| Board::<H>::from_bits(board.bits() | cells).clearshift())
            })
            .collect();
    }
    let rest = &queue[split..];
    let (count, subtree_nodes) = boards
        .par_iter()
        .map_init(
            || vec![Vec::new(); rest.len()],
            |bufs, &board| {
                let mut subtree_nodes = 0;
                let count = perft(board, rest, oracle, &mut subtree_nodes, bufs);
                (count, subtree_nodes)
            },
        )
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    (count, nodes + subtree_nodes)
}

fn parse_queue(text: &str) -> Result<Vec<Piece>, String> {
    if text.is_empty() {
        return Err("the queue is empty".to_owned());
    }
    text.chars()
        .map(|c| match c.to_ascii_uppercase() {
            'T' => Ok(Piece::T),
            'I' => Ok(Piece::I),
            'J' => Ok(Piece::J),
            'L' => Ok(Piece::L),
            'O' => Ok(Piece::O),
            'S' => Ok(Piece::S),
            'Z' => Ok(Piece::Z),
            other => Err(format!("unknown piece `{other}`")),
        })
        .collect()
}

/// Counts placement sequences for a queue on an empty board, with time and nodes/s.
#[derive(Parser)]
struct Cli {
    /// Pieces in order, from T I J L O S Z. For example `IOLJSZT`.
    #[arg(value_parser = |text: &str| parse_queue(text).map(|_| text.to_owned()))]
    queue: String,
    /// Count with the BFS oracle instead of movegen.
    #[arg(long)]
    oracle: bool,
    /// Count the subtrees on all cores.
    #[arg(long)]
    parallel: bool,
    /// Board height in rows.
    #[arg(long, value_enum, default_value = "4")]
    height: Height,
}

#[derive(Clone, Copy, ValueEnum)]
enum Height {
    #[value(name = "4")]
    Four,
    #[value(name = "6")]
    Six,
}

/// Monomorphised per height, so the height stays a const in movegen.
#[expect(clippy::cast_precision_loss, reason = "the rate is for display only")]
fn run<const H: usize>(queue: &[Piece], oracle: bool, parallel: bool) {
    let start = Instant::now();
    let (count, nodes) = if parallel {
        perft_parallel(Board::<H>::empty(), queue, oracle)
    } else {
        let mut nodes = 0;
        let mut bufs = vec![Vec::new(); queue.len()];
        let count = perft(Board::<H>::empty(), queue, oracle, &mut nodes, &mut bufs);
        (count, nodes)
    };
    let secs = start.elapsed().as_secs_f64();
    println!(
        "perft_{H}({}) {}",
        queue
            .iter()
            .map(|p| format!("{p:?}"))
            .collect::<Vec<_>>()
            .concat(),
        if parallel { "parallel" } else { "serial" }
    );
    println!("Count: {count}");
    println!("Nodes: {nodes}");
    println!("Time: {secs:.3}s");

    // humanise the output
    let nps = nodes as f64 / secs;
    if nps >= 1e9 {
        println!("Nodes/s: {:.3}B", nps / 1e9);
    } else if nps >= 1e6 {
        println!("Nodes/s: {:.3}M", nps / 1e6);
    } else if nps >= 1e3 {
        println!("Nodes/s: {:.3}K", nps / 1e3);
    } else {
        println!("Nodes/s: {nps:.0}");
    }
}

fn main() {
    let cli = Cli::parse();
    let queue = parse_queue(&cli.queue).expect("clap checked the queue");
    match cli.height {
        Height::Four => run::<4>(&queue, cli.oracle, cli.parallel),
        Height::Six => run::<6>(&queue, cli.oracle, cli.parallel),
    }
}

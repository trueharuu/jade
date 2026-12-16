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

/// Placements of up to four `parents`, one array per parent.
fn placed<const H: usize>(parents: &[Board<H>], piece: Piece, oracle: bool) -> [[Board<H>; 4]; 4] {
    let mut lanes = [Board::empty(); 4];
    lanes[..parents.len()].copy_from_slice(parents);
    if oracle {
        lanes.map(|board| oracle::placements(board, piece))
    } else {
        movegen::placements_x4(lanes, piece)
    }
}

/// Fills `cells_buf` with the distinct cell sets of one parent's placements.
fn distinct_cells<const H: usize>(placed: &[Board<H>; 4], piece: Piece, cells_buf: &mut Vec<u64>) {
    cells_buf.clear();
    for (rot, placed) in placed.iter().enumerate() {
        let mut bits = placed.bits();
        while bits != 0 {
            cells_buf.push(cells(piece, rot, bits.trailing_zeros() as usize));
            bits &= bits - 1;
        }
    }
    cells_buf.sort_unstable();
    cells_buf.dedup();
}

/// Appends the child boards of up to four `parents`, all with `piece` next.
///
/// Children of one parent are distinct by cell set, before rows clear.
fn successors<const H: usize>(
    parents: &[Board<H>],
    piece: Piece,
    oracle: bool,
    cells_buf: &mut Vec<u64>,
    children: &mut Vec<Board<H>>,
) {
    for (parent, placed) in parents.iter().zip(placed(parents, piece, oracle)) {
        distinct_cells(&placed, piece, cells_buf);
        children.extend(
            cells_buf
                .iter()
                .map(|&cells| Board::<H>::from_bits(parent.bits() | cells).clearshift()),
        );
    }
}

/// Counts the children of up to four `parents` without building them.
fn leaves<const H: usize>(
    parents: &[Board<H>],
    piece: Piece,
    oracle: bool,
    cells_buf: &mut Vec<u64>,
) -> u64 {
    let mut total = 0;
    for placed in &placed(parents, piece, oracle)[..parents.len()] {
        distinct_cells(placed, piece, cells_buf);
        total += cells_buf.len() as u64;
    }
    total
}

/// Reusable storage for one ply.
#[derive(Clone, Default)]
struct Ply<const H: usize> {
    children: Vec<Board<H>>,
    cells: Vec<u64>,
}

/// Returns the leaf count of `boards` after `queue`. `nodes` counts every placement
/// generated, at every ply.
///
/// `bufs` holds one `Ply` per ply of `queue`.
fn perft<const H: usize>(
    boards: &[Board<H>],
    queue: &[Piece],
    oracle: bool,
    nodes: &mut u64,
    bufs: &mut [Ply<H>],
) -> u64 {
    let Some((&piece, rest)) = queue.split_first() else {
        return boards.len() as u64;
    };
    let (ply, deeper) = bufs
        .split_first_mut()
        .expect("one buffer per ply of the queue");
    let mut total = 0;
    for group in boards.chunks(4) {
        if rest.is_empty() {
            let count = leaves(group, piece, oracle, &mut ply.cells);
            *nodes += count;
            total += count;
            continue;
        }
        ply.children.clear();
        successors(group, piece, oracle, &mut ply.cells, &mut ply.children);
        *nodes += ply.children.len() as u64;
        total += perft(&ply.children, rest, oracle, nodes, deeper);
    }
    total
}

/// Expands up to three plies serially, then counts the subtrees in parallel.
/// Returns the leaf count and the nodes, as `perft` does.
fn perft_parallel<const H: usize>(queue: &[Piece], oracle: bool) -> (u64, u64) {
    let split = queue.len().min(3);
    let mut nodes = 0;
    let mut boards = vec![Board::<H>::empty()];
    let mut cells = Vec::new();
    for &piece in &queue[..split] {
        let mut next = Vec::new();
        for group in boards.chunks(4) {
            successors(group, piece, oracle, &mut cells, &mut next);
        }
        nodes += next.len() as u64;
        boards = next;
    }
    let rest = &queue[split..];
    let (count, subtree_nodes) = boards
        .par_chunks(4)
        .map_init(
            || vec![Ply::default(); rest.len()],
            |bufs, group| {
                let mut subtree_nodes = 0;
                let count = perft(group, rest, oracle, &mut subtree_nodes, bufs);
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
        perft_parallel::<H>(queue, oracle)
    } else {
        let mut nodes = 0;
        let mut bufs = vec![Ply::<H>::default(); queue.len()];
        let count = perft(&[Board::empty()], queue, oracle, &mut nodes, &mut bufs);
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

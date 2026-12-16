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
use jade_gpu::Gpu;
use jade_nav::movegen;
use jade_nav::oracle;
use rayon::prelude::*;
use std::time::Duration;
use std::time::Instant;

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

/// Appends the child boards of up to four `parents`, all with `piece` next.
fn successors<const H: usize>(
    parents: &[Board<H>],
    piece: Piece,
    oracle: bool,
    out: &mut Vec<Board<H>>,
) {
    for (&parent, placed) in parents.iter().zip(placed(parents, piece, oracle)) {
        children(parent, &placed, piece, out);
    }
}

/// Per piece and rotation, the first rotation with the same mask.
///
/// Equal cells need an equal mask and an equal origin, so rotations group by mask.
const LEADER: [[usize; 4]; 7] = {
    let mut out = [[0; 4]; 7];
    let mut p = 0;
    while p < 7 {
        let mut rot = 0;
        while rot < 4 {
            let mut first = 0;
            while MASK[p][first] != MASK[p][rot] {
                first += 1;
            }
            out[p][rot] = first;
            rot += 1;
        }
        p += 1;
    }
    out
};

/// Origin sets of one board's placements, indexed by rotation. Each distinct cell set is one
/// bit: rotation `r` holds `MASK[piece][r]` placements, and is empty unless `r` is a leader.
fn origins<const H: usize>(placed: &[Board<H>; 4], piece: Piece) -> [u64; 4] {
    let p = piece as usize;
    let mut out = [0; 4];
    for (rot, placed) in placed.iter().enumerate() {
        let (px, py) = PIVOT[p][rot];
        let shift = u32::from(py.unsigned_abs()) * 10 + u32::from(px.unsigned_abs());
        out[LEADER[p][rot]] |= placed.bits() >> shift;
    }
    out
}

/// The number of distinct cell sets among one board's placements.
fn distinct_count<const H: usize>(placed: &[Board<H>; 4], piece: Piece) -> u64 {
    origins(placed, piece)
        .iter()
        .map(|o| u64::from(o.count_ones()))
        .sum()
}

/// Appends one child of `parent` per distinct cell set, with full rows cleared.
fn children<const H: usize>(
    parent: Board<H>,
    placed: &[Board<H>; 4],
    piece: Piece,
    out: &mut Vec<Board<H>>,
) {
    for (mask, mut bits) in MASK[piece as usize].iter().zip(origins(placed, piece)) {
        while bits != 0 {
            let cells = mask << bits.trailing_zeros();
            out.push(Board::from_bits(parent.bits() | cells).clearshift());
            bits &= bits - 1;
        }
    }
}

/// Counts the children of up to four `parents` without building them.
fn leaves<const H: usize>(parents: &[Board<H>], piece: Piece, oracle: bool) -> u64 {
    placed(parents, piece, oracle)[..parents.len()]
        .iter()
        .map(|placed| distinct_count(placed, piece))
        .sum()
}

/// Returns the leaf count of `boards` after `queue`. `nodes` counts every placement
/// generated, at every ply.
///
/// `bufs` holds one child buffer per ply of `queue`.
fn perft<const H: usize>(
    boards: &[Board<H>],
    queue: &[Piece],
    oracle: bool,
    nodes: &mut u64,
    bufs: &mut [Vec<Board<H>>],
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
            let count = leaves(group, piece, oracle);
            *nodes += count;
            total += count;
            continue;
        }
        ply.clear();
        successors(group, piece, oracle, ply);
        *nodes += ply.len() as u64;
        total += perft(ply, rest, oracle, nodes, deeper);
    }
    total
}

/// Expands up to three plies serially, then counts the subtrees in parallel.
/// Returns the leaf count and the nodes, as `perft` does.
fn perft_parallel<const H: usize>(queue: &[Piece], oracle: bool) -> (u64, u64) {
    let split = queue.len().min(3);
    let mut nodes = 0;
    let mut boards = vec![Board::<H>::empty()];
    for &piece in &queue[..split] {
        let mut next = Vec::new();
        for group in boards.chunks(4) {
            successors(group, piece, oracle, &mut next);
        }
        nodes += next.len() as u64;
        boards = next;
    }
    let rest = &queue[split..];
    let (count, subtree_nodes) = boards
        .par_chunks(4)
        .map_init(
            || vec![Vec::new(); rest.len()],
            |bufs, group| {
                let mut subtree_nodes = 0;
                let count = perft(group, rest, oracle, &mut subtree_nodes, bufs);
                (count, subtree_nodes)
            },
        )
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    (count, nodes + subtree_nodes)
}

/// Boards per GPU dispatch. Smaller batches lose throughput, see `docs/movegen-gpu.md`.
const GPU_BATCH: usize = 1 << 18;
const CHILD_CHUNK: usize = 1 << 12;

/// `perft` with `placements` on the GPU, a batch of `GPU_BATCH` boards at a time.
///
/// Depth-first over batches, so memory stays near `GPU_BATCH` boards per ply.
/// `wait` adds up the time spent in GPU calls. `bufs` holds one child buffer per ply.
fn perft_gpu<const H: usize>(
    gpu: &Gpu<H>,
    boards: &[Board<H>],
    queue: &[Piece],
    nodes: &mut u64,
    wait: &mut Duration,
    bufs: &mut [Vec<Board<H>>],
) -> u64 {
    let Some((&piece, rest)) = queue.split_first() else {
        return boards.len() as u64;
    };
    let (next, deeper) = bufs
        .split_first_mut()
        .expect("one buffer per ply of the queue");
    let mut total = 0;
    for batch in boards.chunks(GPU_BATCH) {
        let start = Instant::now();
        if let &[second] = rest {
            let (children, count) = gpu.two_ply(batch, piece, second);
            *wait += start.elapsed();
            *nodes += children + count;
            total += count;
            continue;
        }
        if rest.is_empty() && piece != Piece::O {
            let count = gpu.leaves(batch, piece);
            *wait += start.elapsed();
            *nodes += count;
            total += count;
            continue;
        }
        // O has no kicks, and the CPU is faster for it.
        let placed = if piece == Piece::O {
            batch
                .par_iter()
                .map(|&b| movegen::placements(b, piece))
                .collect()
        } else {
            let placed = gpu.placements_batch(batch, piece);
            *wait += start.elapsed();
            placed
        };
        if rest.is_empty() {
            let count: u64 = placed.par_iter().map(|p| distinct_count(p, piece)).sum();
            *nodes += count;
            total += count;
            continue;
        }
        // Chunks keep the child order, so runs are deterministic.
        let parts: Vec<Vec<Board<H>>> = batch
            .par_chunks(CHILD_CHUNK)
            .zip(placed.par_chunks(CHILD_CHUNK))
            .map(|(parents, placed)| {
                let mut out = Vec::new();
                for (parent, placed) in parents.iter().zip(placed) {
                    children(*parent, placed, piece, &mut out);
                }
                out
            })
            .collect();
        next.clear();
        for part in &parts {
            next.extend_from_slice(part);
        }
        *nodes += next.len() as u64;
        total += perft_gpu(gpu, next, rest, nodes, wait, deeper);
    }
    total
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
    /// Generate placements on the GPU, in large batches. O stays on the CPU.
    #[arg(long, conflicts_with_all = ["oracle", "parallel"])]
    gpu: bool,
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
fn run<const H: usize>(queue: &[Piece], oracle: bool, parallel: bool, gpu: bool) {
    // Pipelines compile outside the timed region. An empty batch compiles the two-ply pair.
    let gpu = gpu.then(|| {
        let gpu = Gpu::<H>::new().expect("--gpu needs a hardware GPU adapter");
        if let [.., first, second] = *queue {
            let _ = gpu.two_ply(&[], first, second);
        }
        gpu
    });
    let mut wait = Duration::ZERO;
    let start = Instant::now();
    let (count, nodes) = if let Some(gpu) = &gpu {
        let mut nodes = 0;
        let mut bufs = vec![Vec::new(); queue.len()];
        let count = perft_gpu(
            gpu,
            &[Board::empty()],
            queue,
            &mut nodes,
            &mut wait,
            &mut bufs,
        );
        (count, nodes)
    } else if parallel {
        perft_parallel::<H>(queue, oracle)
    } else {
        let mut nodes = 0;
        let mut bufs = vec![Vec::<Board<H>>::new(); queue.len()];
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
        if gpu.is_some() {
            "gpu"
        } else if parallel {
            "parallel"
        } else {
            "serial"
        }
    );
    println!("Count: {count}");
    println!("Nodes: {nodes}");
    println!("Time: {secs:.3}s");
    if gpu.is_some() {
        println!("GPU wait: {:.3}s", wait.as_secs_f64());
    }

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
        Height::Four => run::<4>(&queue, cli.oracle, cli.parallel, cli.gpu),
        Height::Six => run::<6>(&queue, cli.oracle, cli.parallel, cli.gpu),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECES: [Piece; 7] = [
        Piece::T,
        Piece::I,
        Piece::J,
        Piece::L,
        Piece::O,
        Piece::S,
        Piece::Z,
    ];

    /// The distinct cell sets of one board's placements, by listing and sorting.
    fn distinct_cells<const H: usize>(placed: &[Board<H>; 4], piece: Piece) -> Vec<u64> {
        let p = piece as usize;
        let mut cells = Vec::new();
        for (rot, placed) in placed.iter().enumerate() {
            let (px, py) = PIVOT[p][rot];
            let shift = usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs());
            let mut bits = placed.bits();
            while bits != 0 {
                cells.push(MASK[p][rot] << (bits.trailing_zeros() as usize - shift));
                bits &= bits - 1;
            }
        }
        cells.sort_unstable();
        cells.dedup();
        cells
    }

    fn matches_listing<const H: usize>() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut got = Vec::new();
        for _ in 0..5000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let rows = (state >> 60) as usize % (H + 1);
            let board = Board::<H>::from_bits(state & ((1 << (10 * rows)) - 1));
            for piece in PIECES {
                let placed = movegen::placements(board, piece);
                let cells = distinct_cells(&placed, piece);
                let mut want: Vec<_> = cells
                    .iter()
                    .map(|&c| Board::<H>::from_bits(board.bits() | c).clearshift())
                    .collect();
                got.clear();
                children(board, &placed, piece, &mut got);
                want.sort_unstable();
                got.sort_unstable();
                assert_eq!(got, want, "H={H} {piece:?} {board:?}");
                assert_eq!(distinct_count(&placed, piece), cells.len() as u64);
            }
        }
    }

    #[test]
    fn children_match_listed_cells() {
        matches_listing::<4>();
        matches_listing::<6>();
    }
}

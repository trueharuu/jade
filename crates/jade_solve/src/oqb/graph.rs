//! Live placements shared by OQB leaves with the same queue prefix.

use std::ops::Range;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::Piece;
use jade_score::State;

use crate::Best;
use crate::Path;
use crate::Queue;
use crate::memo::Child;
use crate::memo::Table;
use crate::memo::placements;
use crate::takes;

const SHARDS: usize = 64;
const CHUNK: usize = 1 << 16;
const CHUNKS: usize = 1 << 14;
/// Cells on the largest board. Sizes the shape table, which is indexed by a hole.
const CELLS: usize = 60;

struct Edge<const H: usize> {
    child: Child<H>,
    next: usize,
}

/// Append-only slots. A slot is written once, before its index is shared with another worker.
type Chunk<T> = Box<[OnceLock<T>]>;

struct Slots<T> {
    chunks: Box<[OnceLock<Chunk<T>>]>,
    len: AtomicUsize,
}

impl<T> Slots<T> {
    fn new() -> Self {
        Self {
            chunks: (0..CHUNKS).map(|_| OnceLock::new()).collect(),
            len: AtomicUsize::new(0),
        }
    }

    fn get(&self, i: usize) -> &T {
        let chunk = self.chunks[i / CHUNK]
            .get()
            .expect("chunk is set before its indices are shared");
        chunk[i % CHUNK]
            .get()
            .expect("slot is set before its index is shared")
    }

    fn push(&self, item: T) -> usize {
        let i = self.len.fetch_add(1, Ordering::Relaxed);
        self.store(i, item);
        i
    }

    /// Stores `items` in consecutive slots and returns the first index.
    fn extend(&self, items: Vec<T>) -> usize {
        let base = self.len.fetch_add(items.len(), Ordering::Relaxed);
        for (offset, item) in items.into_iter().enumerate() {
            self.store(base + offset, item);
        }
        base
    }

    fn store(&self, i: usize, item: T) {
        let chunk =
            self.chunks[i / CHUNK].get_or_init(|| (0..CHUNK).map(|_| OnceLock::new()).collect());
        assert!(chunk[i % CHUNK].set(item).is_ok(), "slot is written once");
    }
}

/// The node store of one graph key. Every worker of one build shares it.
pub(super) struct Shared<const H: usize> {
    /// Board key to node id. Node 0 is dead. A lock covers one lookup or one insert only.
    shards: [Mutex<Table<u128, usize>>; SHARDS],
    nodes: Slots<[Range<usize>; 7]>,
    edges: Slots<Edge<H>>,
    shapes: [Vec<u64>; CELLS],
}

impl<const H: usize> Shared<H> {
    pub(super) fn new() -> Self {
        let shared = Self {
            shards: std::array::from_fn(|_| Mutex::new(Table::default())),
            nodes: Slots::new(),
            edges: Slots::new(),
            shapes: shapes(),
        };
        shared.nodes.push(Default::default());
        shared
    }

    fn shard(&self, key: u128) -> &Mutex<Table<u128, usize>> {
        let folded = key as u64 ^ (key >> 64) as u64;
        &self.shards[(folded.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as usize]
    }

    fn lookup(&self, key: u128) -> Option<usize> {
        self.shard(key)
            .lock()
            .expect("shard is not poisoned")
            .get(&key)
            .copied()
    }

    // Two workers can build the same board. Keep the first id. The other nodes stay unused.
    fn insert(&self, key: u128, id: usize) -> usize {
        *self
            .shard(key)
            .lock()
            .expect("shard is not poisoned")
            .entry(key)
            .or_insert(id)
    }
}

pub(super) struct Graph<const H: usize> {
    shared: Arc<Shared<H>>,
    prefix: Vec<Piece>,
    start: usize,
    cover: Table<u64, bool>,
}

fn columns(bits: u64) -> u64 {
    (0..6).fold(0, |acc, r| acc | bits >> (10 * r)) & 0x3ff
}

/// Column 0 of each row, up to 6 rows.
const FIRST_ROWS: u64 = 0x0004_0100_4010_0401;

// Cover the lowest hole in the leftmost column first. This keeps the frontier short.
fn first(bits: u64) -> usize {
    let col = columns(bits).trailing_zeros();
    (bits & (FIRST_ROWS << col)).trailing_zeros() as usize
}

fn shapes() -> [Vec<u64>; CELLS] {
    let mut shapes: [Vec<u64>; CELLS] = std::array::from_fn(|_| Vec::new());
    // Rows between two parts of a piece can clear before it locks.
    for rotations in MASK {
        for mask in rotations {
            let width = 64 - columns(mask).leading_zeros();
            for rows in 1u32..16 {
                let mut rest = mask;
                let mut cells = 0;
                for r in 0..4 {
                    if rows >> r & 1 != 0 {
                        cells |= (rest & 0x3ff) << (10 * r);
                        rest >>= 10;
                    }
                }
                if rest != 0 {
                    continue;
                }
                // Every height, so a cover works on any row of the board.
                let top = cells.ilog2() as usize / 10;
                for base in 0..6 - top {
                    for col in 0..=10 - width {
                        let bits = cells << (10 * base + col as usize);
                        let list = &mut shapes[first(bits)];
                        if !list.contains(&bits) {
                            list.push(bits);
                        }
                    }
                }
            }
        }
    }
    shapes
}

impl<const H: usize> Graph<H> {
    // Pieces in one reset cycle. A board of H lines holds `10 * H / 4` pieces.
    const CYCLE: usize = 10 * H / 4;

    pub(super) fn sharing(shared: Arc<Shared<H>>, prefix: &[Piece], start: usize) -> Self {
        Self {
            shared,
            prefix: prefix.to_vec(),
            start,
            cover: Table::default(),
        }
    }

    // Ignore queue and reachability. Every PC must still tile the holes.
    fn covers(&mut self, left: u64) -> bool {
        if left == 0 {
            return true;
        }
        if let Some(&answer) = self.cover.get(&left) {
            return answer;
        }
        let first = first(left);
        let mut answer = false;
        for i in 0..self.shared.shapes[first].len() {
            let cells = self.shared.shapes[first][i];
            if left & cells == cells && self.covers(left ^ cells) {
                answer = true;
                break;
            }
        }
        self.cover.insert(left, answer);
        answer
    }

    // Node zero has no live edges. A PC edge can end there.
    fn node(&mut self, board: Board<H>, placed: usize) -> usize {
        let limit = placed - self.start + 2;
        // The limit and the prefix tail hold every restriction below this node.
        // A limit of four or more means no restriction.
        let tail = if limit <= self.prefix.len() {
            self.prefix.iter().fold(0, |code, &p| code << 3 | p as u64)
        } else {
            0
        };
        let key = u128::from(board.bits())
            | (placed as u128) << 60
            | (limit.min(4) as u128) << 64
            | u128::from(tail) << 67;
        if let Some(id) = self.shared.lookup(key) {
            return id;
        }
        let cells = board.bits().count_ones() as usize;
        let two_lines = Board::<H>::lines(2).bits();
        // Past the first reset, a board under 20 cells can only reach a two-line PC.
        let after_reset = placed >= 5 && cells < 20 && cells + 4 * (Self::CYCLE - placed) < 40;
        let short = board.bits() <= two_lines && self.covers(two_lines ^ board.bits());
        if !short && (after_reset || !self.covers(Board::<H>::full().bits() ^ board.bits())) {
            return 0;
        }
        let mut ranges: [Range<usize>; 7] = Default::default();
        let mut live = false;
        for p in Piece::ALL {
            if limit <= self.prefix.len() && !self.prefix[..limit].contains(&p) {
                continue;
            }
            let mut found = Vec::new();
            placements(board, p, |child| {
                let next = if child.pc {
                    // A PC resets the board. The cycle continues only if a two-line PC still fits.
                    if placed + 6 <= Self::CYCLE {
                        self.node(Board::empty(), placed + 1)
                    } else {
                        0
                    }
                } else if placed + 1 == Self::CYCLE {
                    0
                } else {
                    self.node(child.after, placed + 1)
                };
                if child.pc || next != 0 {
                    found.push(Edge { child, next });
                }
            });
            if !found.is_empty() {
                let len = found.len();
                let start = self.shared.edges.extend(found);
                ranges[p as usize] = start..start + len;
                live = true;
            }
        }
        let id = if live {
            self.shared.nodes.push(ranges)
        } else {
            0
        };
        self.shared.insert(key, id)
    }

    pub(super) fn best(&mut self, board: Board<H>, queue: Queue, state: State) -> Option<Best> {
        let id = self.node(board, self.start);
        if id == 0 {
            return None;
        }
        let mut search = Search {
            graph: self,
            queue,
            best: None,
            path: Path::default(),
        };
        search.run(id, None, 0, state, 0);
        search.best
    }
}

struct Search<'a, const H: usize> {
    graph: &'a Graph<H>,
    queue: Queue,
    best: Option<Best>,
    path: Path,
}

impl<const H: usize> Search<'_, H> {
    fn run(&mut self, id: usize, hold: Option<Piece>, pos: usize, state: State, acc: u32) {
        let graph = self.graph;
        for take in takes(self.queue, pos, hold).into_iter().flatten() {
            let range = graph.shared.nodes.get(id)[take.piece as usize].clone();
            for i in range {
                let edge = graph.shared.edges.get(i);
                let child = edge.child;
                let (next, event) = state.apply(child.step.spin, child.lines, child.pc);
                let acc = acc + event.score();
                self.path.push(child.step);
                if child.pc && self.best.as_ref().is_none_or(|b| acc > b.score) {
                    self.best = Some(Best {
                        score: acc,
                        steps: self.path,
                    });
                }
                if edge.next != 0 {
                    self.run(edge.next, take.hold, take.next, next, acc);
                }
                self.path.len -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use jade_core::board::Board;
    use jade_core::piece::Piece;
    use jade_score::State;

    use std::sync::Arc;

    use super::Graph;
    use super::Shared;
    use crate::Queue;
    use crate::memo::Solver;

    #[test]
    fn two_line_pc_and_continuations_match_solver() {
        let board = Board::<4>::from_bits(0xff | 0xff << 10);
        let mut graph = Graph::<4>::sharing(Arc::new(Shared::<4>::new()), &[Piece::O, Piece::O], 4);
        let mut solver = Solver::<4>::default();
        let state = State {
            b2b: true,
            combo: Some(1),
        };
        for piece in Piece::ALL {
            let mut pieces = [Piece::O; 7];
            pieces[2..].fill(piece);
            let queue = Queue::new(&pieces).expect("seven pieces");
            assert_eq!(
                graph.best(board, queue, state),
                solver.best(board, queue, state),
                "{piece:?}"
            );
        }
    }

    #[test]
    fn six_line_pc_and_continuations_match_solver() {
        let board = Board::<6>::from_bits(0x1ff | 0x1ff << 10 | 0x1ff << 20 | 0x1ff << 30);
        let pieces = [Piece::I, Piece::O, Piece::T, Piece::L];
        let mut graph = Graph::<6>::sharing(Arc::new(Shared::<6>::new()), &pieces[..3], 9);
        let mut solver = Solver::<6>::default();
        let state = State::default();
        for len in 3..=pieces.len() {
            let queue = Queue::new(&pieces[..len]).expect("queue of up to four pieces");
            assert_eq!(
                graph.best(board, queue, state),
                solver.best(board, queue, state),
                "{len} pieces"
            );
        }
    }
}

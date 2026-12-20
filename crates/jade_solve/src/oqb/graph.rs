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

struct Edge {
    child: Child,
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
pub(super) struct Shared {
    /// Board key to node id. Node 0 is dead. A lock covers one lookup or one insert only.
    shards: [Mutex<Table<usize>>; SHARDS],
    nodes: Slots<[Range<usize>; 7]>,
    edges: Slots<Edge>,
    shapes: [Vec<u64>; 40],
}

impl Shared {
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

    fn shard(&self, key: u64) -> &Mutex<Table<usize>> {
        &self.shards[(key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as usize]
    }

    fn lookup(&self, key: u64) -> Option<usize> {
        self.shard(key)
            .lock()
            .expect("shard is not poisoned")
            .get(&key)
            .copied()
    }

    // Two workers can build the same board. Keep the first id. The other nodes stay unused.
    fn insert(&self, key: u64, id: usize) -> usize {
        *self
            .shard(key)
            .lock()
            .expect("shard is not poisoned")
            .entry(key)
            .or_insert(id)
    }
}

/// One store per graph key. Built once per search, then shared by every worker.
pub(super) type Registry = Mutex<Table<Arc<Shared>>>;

pub(super) fn shared_for(registry: &Registry, key: u64) -> Arc<Shared> {
    let mut stores = registry.lock().expect("registry is not poisoned");
    Arc::clone(stores.entry(key).or_insert_with(|| Arc::new(Shared::new())))
}

pub(super) struct Graph {
    shared: Arc<Shared>,
    prefix: Vec<Piece>,
    start: usize,
    cover: Table<bool>,
}

fn columns(bits: u64) -> u64 {
    (bits | bits >> 10 | bits >> 20 | bits >> 30) & 0x3ff
}

// Cover the lowest hole in the leftmost column first. This keeps the frontier short.
fn first(bits: u64) -> usize {
    let col = columns(bits).trailing_zeros();
    (bits & (0x4010_0401 << col)).trailing_zeros() as usize
}

fn shapes() -> [Vec<u64>; 40] {
    let mut shapes: [Vec<u64>; 40] = std::array::from_fn(|_| Vec::new());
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
                for col in 0..=10 - width {
                    let bits = cells << col;
                    let list = &mut shapes[first(bits)];
                    if !list.contains(&bits) {
                        list.push(bits);
                    }
                }
            }
        }
    }
    shapes
}

impl Graph {
    pub(super) fn sharing(shared: Arc<Shared>, prefix: &[Piece], start: usize) -> Self {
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
    fn node(&mut self, board: Board<4>, placed: usize) -> usize {
        // A two-line PC resets the board but still uses five pieces.
        let key = board.bits() | ((placed as u64) << 40);
        if let Some(id) = self.shared.lookup(key) {
            return id;
        }
        let after_reset = placed >= 5 && board.bits().count_ones() < 20;
        let short = board.bits() <= Board::<4>::lines(2).bits()
            && self.covers(Board::<4>::lines(2).bits() ^ board.bits());
        if !short && (after_reset || !self.covers(Board::<4>::full().bits() ^ board.bits())) {
            return 0;
        }
        // Hold can expose at most one extra piece.
        let limit = placed - self.start + 2;
        let mut ranges: [Range<usize>; 7] = Default::default();
        let mut live = false;
        for p in Piece::ALL {
            if limit <= self.prefix.len() && !self.prefix[..limit].contains(&p) {
                continue;
            }
            let mut found = Vec::new();
            placements(board, p, |child| {
                let next = if child.pc {
                    if placed == 4 {
                        self.node(Board::empty(), 5)
                    } else {
                        0
                    }
                } else if placed == 9 {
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

    pub(super) fn best(&mut self, board: Board<4>, queue: Queue, state: State) -> Option<Best> {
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

struct Search<'a> {
    graph: &'a Graph,
    queue: Queue,
    best: Option<Best>,
    path: Path,
}

impl Search<'_> {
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
        let board = Board::from_bits(0xff | 0xff << 10);
        let mut graph = Graph::sharing(Arc::new(Shared::new()), &[Piece::O, Piece::O], 4);
        let mut solver = Solver::default();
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
}

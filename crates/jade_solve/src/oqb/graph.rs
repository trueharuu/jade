//! Live placements shared by OQB leaves with the same queue prefix.

use std::ops::Range;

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

struct Edge {
    child: Child,
    next: usize,
}

pub(super) struct Graph {
    prefix: Vec<Piece>,
    start: usize,
    boards: Table<usize>,
    nodes: Vec<[Range<usize>; 7]>,
    edges: Vec<Edge>,
    cover: Table<bool>,
    shapes: [Vec<u64>; 40],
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
    pub(super) fn new(prefix: &[Piece], start: usize) -> Self {
        Self {
            prefix: prefix.to_vec(),
            start,
            boards: Table::default(),
            nodes: vec![Default::default()],
            edges: Vec::new(),
            cover: Table::default(),
            shapes: shapes(),
        }
    }

    // A PC during reveals can consume more of the known queue.
    pub(super) fn accepts(&self, queue: Queue) -> bool {
        self.prefix
            .iter()
            .enumerate()
            .all(|(i, &p)| queue.get(i) == Some(p))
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
        for i in 0..self.shapes[first].len() {
            let cells = self.shapes[first][i];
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
        if let Some(&id) = self.boards.get(&key) {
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
                let start = self.edges.len();
                self.edges.extend(found);
                ranges[p as usize] = start..self.edges.len();
                live = true;
            }
        }
        let id = if live {
            self.nodes.push(ranges);
            self.nodes.len() - 1
        } else {
            0
        };
        self.boards.insert(key, id);
        id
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
        for take in takes(self.queue, pos, hold).into_iter().flatten() {
            let range = &self.graph.nodes[id][take.piece as usize];
            for edge in &self.graph.edges[range.clone()] {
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

    use super::Graph;
    use crate::Queue;
    use crate::memo::Solver;

    #[test]
    fn two_line_pc_and_continuations_match_solver() {
        let board = Board::from_bits(0xff | 0xff << 10);
        let mut graph = Graph::new(&[Piece::O, Piece::O], 4);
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

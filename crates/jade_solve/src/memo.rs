//! Search B: a memo of the best score still to come from each state.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::hash::Hasher;

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_core::spin::Spin;
use jade_core::spin::Spins;
use jade_nav::movegen;
use jade_score::State;

use crate::Best;
use crate::Path;
use crate::Queue;
use crate::Step;
use crate::Take;
use crate::pivot_shift;
use crate::takes;

/// Board (40 bits), hold (3), queue position (5), B2B (1) and combo + 1 (15). The table hashes this word.
type Key = u64;

fn key(board: Board<4>, hold: Option<Piece>, pos: usize, state: State) -> Key {
    let hold = hold.map_or(7, |p| p as u64);
    let combo = state.combo.map_or(0, |c| u64::from(c) + 1);
    debug_assert!(pos < 32 && combo < 1 << 15);
    board.bits() | hold << 40 | (pos as u64) << 43 | u64::from(state.b2b) << 48 | combo << 49
}

/// One multiply. The key is one word, so `SipHash` costs more than it gains.
#[derive(Default)]
pub(crate) struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn write(&mut self, _: &[u8]) {
        unreachable!("only `u64` keys are hashed");
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

pub(crate) type Table<V> = HashMap<u64, V, BuildHasherDefault<KeyHasher>>;

/// A live node's children: `edges[start..]`, grouped by piece in `Piece` order. `ends[p]`
/// is the end of piece `p`'s group, counted from `start`.
#[derive(Clone, Copy)]
struct Live {
    start: u32,
    ends: [u16; 7],
}

impl Live {
    const fn is_dead(self) -> bool {
        self.ends[6] == 0
    }

    /// The range of `edges` for `piece`.
    fn range(self, piece: Piece) -> (u32, u32) {
        let p = piece as usize;
        let lo = if p == 0 { 0 } else { self.ends[p - 1] };
        (
            self.start + u32::from(lo),
            self.start + u32::from(self.ends[p]),
        )
    }
}

/// Best score still to come, and the first take and step. `None`: no path ends in a PC.
type Value = Option<(u32, Take, Step)>;

/// Best partial score still to come, and the first take and step. `None`: no placement.
type Tail = (u32, Option<(Take, Step)>);

/// The result of `Solver::outcome`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The path has a PC.
    Pc(Best),
    /// No path has a PC.
    Partial(Best),
}

/// One placement of a piece on a board, with its result.
#[derive(Clone, Copy)]
pub(crate) struct Child {
    pub(crate) step: Step,
    /// Board after `clearshift`, before a PC resets it.
    pub(crate) after: Board<4>,
    pub(crate) lines: u32,
    pub(crate) pc: bool,
}

/// Search B with a field cache. The cache keeps the placements of each (board, piece) across
/// calls, so later calls on the same boards skip movegen. The memo lives for one call only.
#[derive(Default)]
pub struct Solver {
    /// (board, piece) to a range of `children`.
    /// Per board, the child range of each piece. `None` until movegen runs for that piece.
    fields: Table<[Option<(u32, u32)>; 7]>,
    children: Vec<Child>,
    memo: Table<Value>,
    /// `live` answers: board (40 bits) and 7 piece counts of 3 bits.
    live: Table<Live>,
    /// Indices into `children`.
    edges: Vec<u32>,
    /// Partial mode, for one call: the value after a PC is a partial tail.
    partial: bool,
    tails: Table<Tail>,
}

impl Solver {
    /// The best path that ends in a PC, or `None` if no path does. Hold starts empty: to start
    /// with a piece in hold, put it at the front of the queue. The two give the same orders.
    pub fn best(&mut self, board: Board<4>, queue: Queue, state: State) -> Option<Best> {
        self.memo.clear();
        self.partial = false;
        let (score, ..) = self.value(queue, board, None, 0, state)?;
        let steps = self.walk(queue, board, state, false);
        Some(Best { score, steps })
    }

    /// Every legal placement of `piece` on `board`, from the field cache.
    pub(crate) fn moves(&mut self, board: Board<4>, piece: Piece) -> &[Child] {
        let (start, end) = self.field(board, piece);
        &self.children[start as usize..end as usize]
    }

    /// The best path with a PC, or else the best partial path. After the last PC, the pieces
    /// left score as a partial path. `None` if no piece can be placed. See `docs/partial.md`.
    pub fn outcome(&mut self, board: Board<4>, queue: Queue, state: State) -> Option<Outcome> {
        self.memo.clear();
        self.tails.clear();
        self.partial = true;
        if let Some((score, ..)) = self.value(queue, board, None, 0, state) {
            let steps = self.walk(queue, board, state, false);
            return Some(Outcome::Pc(Best { score, steps }));
        }
        let (score, first) = self.tail(queue, board, None, 0, state);
        first?;
        let steps = self.walk(queue, board, state, true);
        Some(Outcome::Partial(Best { score, steps }))
    }

    /// Follows the memo from the root. In partial mode the walk follows `tails` after a PC.
    fn walk(
        &mut self,
        queue: Queue,
        mut board: Board<4>,
        mut state: State,
        mut in_tail: bool,
    ) -> Path {
        let mut steps = Path::default();
        let mut hold = None;
        let mut pos = 0;
        loop {
            let next = if in_tail {
                self.tail(queue, board, hold, pos, state).1
            } else {
                self.value(queue, board, hold, pos, state)
                    .map(|(_, take, step)| (take, step))
            };
            let Some((take, step)) = next else {
                return steps;
            };
            steps.push(step);
            let after = Board::from_bits(board.bits() | step.cells()).clearshift();
            let (lines, pc) = jade_score::clear(board, after);
            (state, _) = state.apply(step.spin, lines, pc);
            (board, hold, pos) = (
                if pc { Board::empty() } else { after },
                take.hold,
                take.next,
            );
            in_tail |= pc && self.partial;
        }
    }

    /// Best partial score still to come, with the first take and step. Stops when no piece can
    /// be placed. No liveness pruning: a dead state can still score.
    fn tail(
        &mut self,
        queue: Queue,
        board: Board<4>,
        hold: Option<Piece>,
        pos: usize,
        state: State,
    ) -> Tail {
        let key = key(board, hold, pos, state);
        if let Some(&tail) = self.tails.get(&key) {
            return tail;
        }
        let mut best: Tail = (0, None);
        for take in takes(queue, pos, hold).into_iter().flatten() {
            let (start, end) = self.field(board, take.piece);
            for i in start..end {
                let child = self.children[i as usize];
                let (next, event) = state.apply(child.step.spin, child.lines, child.pc);
                let after = if child.pc {
                    Board::empty()
                } else {
                    child.after
                };
                let score = event.score() + self.tail(queue, after, take.hold, take.next, next).0;
                // Ties go to playing on, so `None` means no placement exists.
                if best.1.is_none() || score > best.0 {
                    best = (score, Some((take, child.step)));
                }
            }
        }
        self.tails.insert(key, best);
        best
    }

    /// The live children of `board` for `pieces`: placements whose child is a PC, or from
    /// which some order of the other pieces reaches a PC. Queue order and hold are ignored, so
    /// a live child does not promise a path for a given queue. Edges are grouped by piece; a
    /// node without edges is dead. Cached across calls.
    fn live(&mut self, board: Board<4>, mut pieces: [u8; 7]) -> Live {
        let key = pieces
            .iter()
            .enumerate()
            .fold(board.bits(), |acc, (p, &n)| {
                acc | u64::from(n) << (40 + 3 * p)
            });
        if let Some(&live) = self.live.get(&key) {
            return live;
        }
        // Children first, then copy: the recursion appends other nodes' edges.
        let mut found = Vec::new();
        let mut ends = [0u16; 7];
        for p in 0..7 {
            if pieces[p] != 0 {
                pieces[p] -= 1;
                let (start, end) = self.field(board, Piece::ALL[p]);
                for i in start..end {
                    let child = self.children[i as usize];
                    if child.pc || !self.live(child.after, pieces).is_dead() {
                        found.push(i);
                    }
                }
                pieces[p] += 1;
            }
            ends[p] = u16::try_from(found.len()).expect("fewer than 2^16 live children");
        }
        let live = Live {
            start: u32::try_from(self.edges.len()).expect("fewer than 2^32 edges"),
            ends,
        };
        self.edges.extend(found);
        self.live.insert(key, live);
        live
    }

    /// The range of `children` for `piece` on `board`. Runs movegen on the first request only.
    fn field(&mut self, board: Board<4>, piece: Piece) -> (u32, u32) {
        let slot = &mut self.fields.entry(board.bits()).or_insert([None; 7])[piece as usize];
        if let Some(range) = *slot {
            return range;
        }
        let start = u32::try_from(self.children.len()).expect("fewer than 2^32 children");
        placements(board, piece, |child| self.children.push(child));
        let end = u32::try_from(self.children.len()).expect("fewer than 2^32 children");
        *slot = Some((start, end));
        (start, end)
    }

    fn value(
        &mut self,
        queue: Queue,
        board: Board<4>,
        hold: Option<Piece>,
        pos: usize,
        state: State,
    ) -> Value {
        let key = key(board, hold, pos, state);
        if let Some(&value) = self.memo.get(&key) {
            return value;
        }
        // Walk the live children if the pieces fit a `live` key, else every child.
        let live = match pieces(queue, hold, pos) {
            Some(p) => {
                let live = self.live(board, p);
                if live.is_dead() {
                    self.memo.insert(key, None);
                    return None;
                }
                Some(live)
            }
            None => None,
        };
        let mut best: Value = None;
        for take in takes(queue, pos, hold).into_iter().flatten() {
            let (start, end) = match live {
                Some(live) => live.range(take.piece),
                None => self.field(board, take.piece),
            };
            for j in start..end {
                let i = if live.is_some() {
                    self.edges[j as usize]
                } else {
                    j
                };
                let child = self.children[i as usize];
                let (next, event) = state.apply(child.step.spin, child.lines, child.pc);
                let rest = if child.pc {
                    Some(if self.partial {
                        self.tail(queue, Board::empty(), take.hold, take.next, next)
                            .0
                    } else {
                        let more = self.value(queue, Board::empty(), take.hold, take.next, next);
                        more.map_or(0, |(s, ..)| s)
                    })
                } else {
                    self.value(queue, child.after, take.hold, take.next, next)
                        .map(|(s, ..)| s)
                };
                if let Some(rest) = rest {
                    let score = event.score() + rest;
                    if best.is_none_or(|(b, ..)| score > b) {
                        best = Some((score, take, child.step));
                    }
                }
            }
        }
        self.memo.insert(key, best);
        best
    }
}

pub(crate) fn placements(board: Board<4>, piece: Piece, mut visit: impl FnMut(Child)) {
    let sets = movegen::placements_spin(board, piece, Spins::T);
    for (spin, set) in [Spin::None, Spin::Mini, Spin::Full].into_iter().zip(sets) {
        for (rot, pivots) in set.iter().enumerate() {
            let shift = pivot_shift(piece, rot);
            let mut bits = pivots.bits();
            while bits != 0 {
                let step = Step {
                    piece,
                    rot: u8::try_from(rot).expect("rotation is below 4"),
                    origin: u8::try_from(bits.trailing_zeros() - shift)
                        .expect("origin is below 64"),
                    spin,
                };
                bits &= bits - 1;
                let after = Board::from_bits(board.bits() | step.cells()).clearshift();
                let (lines, pc) = jade_score::clear(board, after);
                visit(Child {
                    step,
                    after,
                    lines,
                    pc,
                });
            }
        }
    }
}

/// [`Solver::best`] with a new, empty cache.
#[must_use]
pub fn best(board: Board<4>, queue: Queue, state: State) -> Option<Best> {
    Solver::default().best(board, queue, state)
}

/// Counts of the hold piece and the queue from `pos`. `None` past 11 pieces or 7 of a kind,
/// where `Solver::live` keys do not fit.
fn pieces(queue: Queue, hold: Option<Piece>, pos: usize) -> Option<[u8; 7]> {
    let mut counts = [0u8; 7];
    let mut total = 0;
    for piece in hold.into_iter().chain((pos..).map_while(|i| queue.get(i))) {
        counts[piece as usize] += 1;
        total += 1;
    }
    (total <= 11 && counts.iter().all(|&n| n <= 7)).then_some(counts)
}

#[cfg(test)]
mod temp_dup_count {
    use std::collections::HashSet;

    use jade_core::board::Board;
    use jade_core::piece::Piece;

    use super::{Child, placements};

    #[test]
    fn count_duplicates() {
        let Ok(path) = std::env::var("JADE_LEAVES") else {
            return;
        };
        let text = std::fs::read_to_string(path).expect("leaf file");
        let mut boards = HashSet::new();
        for line in text.lines() {
            let bits: u64 = line.split(' ').next().unwrap().parse().unwrap();
            boards.insert(bits);
        }
        let mut total = [0usize; 7];
        let mut symmetric = [0usize; 7];
        let mut dominated = [0usize; 7];
        for bits in &boards {
            let board = Board::<4>::from_bits(*bits);
            for p in Piece::ALL {
                let mut children: Vec<Child> = Vec::new();
                placements(board, p, |c| children.push(c));
                let i = p as usize;
                total[i] += children.len();
                let mut sym = HashSet::new();
                let mut dom = HashSet::new();
                for c in &children {
                    let event = (c.after.bits(), format!("{:?}", c.lines), c.pc);
                    sym.insert((event.clone(), format!("{:?}", c.step.spin)));
                    dom.insert(event);
                }
                symmetric[i] += sym.len();
                dominated[i] += dom.len();
            }
        }
        let n = boards.len();
        println!("boards {n}");
        for p in Piece::ALL {
            let i = p as usize;
            println!(
                "{:?}: total {} distinct(after,lines,pc,spin) {} distinct(after,lines,pc) {}",
                p, total[i], symmetric[i], dominated[i]
            );
        }
        let t: usize = total.iter().sum();
        let s: usize = symmetric.iter().sum();
        let d: usize = dominated.iter().sum();
        println!("ALL total {t} spin-kept {s} ({:.2}x) all-kept {d} ({:.2}x)", t as f64 / s as f64, t as f64 / d as f64);
    }
}

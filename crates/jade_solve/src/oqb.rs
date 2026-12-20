//! The OQB tree. A leaf has `TOTAL` pieces between the setup and the queue.
//! See `docs/oqb-tree.md`.

mod graph;

use std::fmt::Write;
use std::iter::once;

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_fumen::Error;
use jade_score::State;
use rayon::prelude::*;

use self::graph::Graph;
use crate::Best;
use crate::Queue;
use crate::Step;
use crate::fumen::path_fumen;
use crate::memo::Child;
use crate::memo::Solver;

/// Pieces from the setup and the queue at a leaf. Matches the `CAP` of `jade_old`.
const TOTAL: usize = 11;

/// The pieces the next reveal can be. Drawing the last piece refills the bag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bag(u8);

impl Bag {
    pub const FULL: Self = Self(0x7f);

    /// Builds a bag from `pieces`. The bag must hold at least one piece.
    #[must_use]
    pub fn new(pieces: &[Piece]) -> Self {
        Self(pieces.iter().fold(0, |bits, &p| bits | 1 << p as u8))
    }

    /// The bag after `piece` is revealed.
    #[must_use]
    pub fn draw(self, piece: Piece) -> Self {
        let rest = Self(self.0 & !(1 << piece as u8));
        if rest.0 == 0 { Self::FULL } else { rest }
    }

    fn pieces(self) -> impl Iterator<Item = Piece> {
        Piece::ALL
            .into_iter()
            .filter(move |&p| self.0 >> p as u8 & 1 == 1)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// The best PC path from the node. `fumen` is the unglued board. Its comment lists the labels.
    Pc { best: Best, fumen: String },
    /// No PC path from the node. Its value is 0.
    Terminal,
    /// The best move for the front queue piece. `fumen` has one page for that move. Each child
    /// is one bag piece, revealed after the move.
    Branch { fumen: String, children: Vec<Node> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The reveal that reached this node. `None` at the root.
    pub piece: Option<Piece>,
    /// Expected total score from the root. A terminal node scores 0.
    pub value: f64,
    pub kind: Kind,
}

/// A node before its queue is read: the board, its filler rows, the score state and the score
/// so far.
#[derive(Debug, Clone, Copy)]
struct Position {
    board: Board<4>,
    filler: u8,
    state: State,
    score: u32,
}

/// Builds the tree for `field`, the known pieces and the first reveal bag. `known` must hold at
/// least one piece.
///
/// # Errors
///
/// Fails if a fumen page cannot hold a path. A solver path never does.
///
/// # Panics
///
/// Panics if `known` is empty and the field has fewer than `TOTAL` pieces. The CLI checks this.
pub fn build(field: Board<4>, known: &[Piece], bag: Bag, strict: bool) -> Result<Node, Error> {
    let start = Position {
        board: field,
        filler: 0,
        state: State::default(),
        score: 0,
    };
    let goal = if strict { TOTAL - 1 } else { TOTAL };
    let placed = field.bits().count_ones() as usize / 4;
    if known.len() + placed >= goal {
        return leaf(&mut Worker::default(), start, known, None).encode();
    }
    let (&front, rest) = known
        .split_first()
        .expect("a node below the total holds a queue piece");
    let moves = Solver::default().moves(field, front).to_vec();
    let depth = goal - placed - known.len();
    // Short queues bound the cost of walking the graph without a score memo.
    let use_graph = (6..=7).contains(&known.len()) && field.bits().count_ones().is_multiple_of(4);
    // Each worker keeps its own solver. Results come back in move order, so ties resolve as before.
    let nodes = moves
        .into_par_iter()
        .map_init(
            || {
                let graph = use_graph.then(|| Graph::new(&known[depth..], placed + depth));
                Worker {
                    solver: Solver::default(),
                    graph,
                }
            },
            |worker, mv| branch(worker, start, mv, rest, bag, None, goal),
        )
        .collect::<Vec<_>>();
    let mut best = None;
    for node in nodes {
        keep(&mut best, node);
    }
    best.unwrap_or_else(|| terminal(None)).encode()
}

#[derive(Default)]
struct Worker {
    solver: Solver,
    graph: Option<Graph>,
}

struct Candidate {
    piece: Option<Piece>,
    value: f64,
    kind: Choice,
}

enum Choice {
    Pc {
        at: Position,
        best: Best,
    },
    Terminal,
    Branch {
        at: Position,
        step: Step,
        children: Vec<Candidate>,
    },
}

impl Candidate {
    fn encode(self) -> Result<Node, Error> {
        let kind = match self.kind {
            Choice::Terminal => Kind::Terminal,
            Choice::Branch { at, step, children } => Kind::Branch {
                fumen: path_fumen(at.board, at.filler, at.state, once(step))?.encode()?,
                children: children
                    .into_iter()
                    .map(Self::encode)
                    .collect::<Result<_, _>>()?,
            },
            Choice::Pc { at, best } => {
                let glued = path_fumen(at.board, at.filler, at.state, best.steps.iter().copied())?;
                let labels: Vec<String> = glued
                    .pages
                    .iter()
                    .filter_map(|p| p.comment.clone())
                    .collect();
                let mut one = glued.unglue()?;
                one.pages[0].comment = Some(labels.join(","));
                Kind::Pc {
                    best,
                    fumen: one.encode()?,
                }
            }
        };
        Ok(Node {
            piece: self.piece,
            value: self.value,
            kind,
        })
    }
}

fn expand(
    worker: &mut Worker,
    at: Position,
    queue: &[Piece],
    bag: Bag,
    piece: Option<Piece>,
    goal: usize,
) -> Candidate {
    let placed = at.board.bits().count_ones() as usize / 4;
    if queue.len() + placed >= goal {
        return leaf(worker, at, queue, piece);
    }
    let (&front, rest) = queue
        .split_first()
        .expect("a node below the total holds a queue piece");
    let moves = worker.solver.moves(at.board, front).to_vec();
    let mut best: Option<Candidate> = None;
    for mv in moves {
        let node = branch(worker, at, mv, rest, bag, piece, goal);
        keep(&mut best, node);
    }
    best.unwrap_or_else(|| terminal(piece))
}

/// Keeps `node` if it beats `best`. A tie keeps the earlier node.
fn keep(best: &mut Option<Candidate>, node: Candidate) {
    if best.as_ref().is_none_or(|b| node.value > b.value) {
        *best = Some(node);
    }
}

fn terminal(piece: Option<Piece>) -> Candidate {
    Candidate {
        piece,
        value: 0.0,
        kind: Choice::Terminal,
    }
}

/// The node after `mv` is the front piece. Its children reveal each bag piece.
fn branch(
    worker: &mut Worker,
    at: Position,
    mv: Child,
    rest: &[Piece],
    bag: Bag,
    piece: Option<Piece>,
    goal: usize,
) -> Candidate {
    let (state, event) = at.state.apply(mv.step.spin, mv.lines, mv.pc);
    let board = if mv.pc { Board::empty() } else { mv.after };
    let next = Position {
        board,
        filler: u8::try_from(board.clearshift_with_count().1).expect("at most 4 filler rows"),
        state,
        score: at.score + event.score(),
    };
    let mut queue = rest.to_vec();
    let mut children = Vec::new();
    for revealed in bag.pieces() {
        queue.push(revealed);
        children.push(expand(
            worker,
            next,
            &queue,
            bag.draw(revealed),
            Some(revealed),
            goal,
        ));
        queue.pop();
    }
    let total: f64 = children.iter().map(|child| child.value).sum();
    let count = f64::from(u8::try_from(children.len()).expect("a bag has at most 7 pieces"));
    Candidate {
        piece,
        value: total / count,
        kind: Choice::Branch {
            at,
            step: mv.step,
            children,
        },
    }
}

fn leaf(worker: &mut Worker, at: Position, queue: &[Piece], piece: Option<Piece>) -> Candidate {
    let queue = Queue::new(queue).expect("a leaf queue holds at most TOTAL pieces");
    let result = match &mut worker.graph {
        Some(graph) if graph.accepts(queue) => graph.best(at.board, queue, at.state),
        _ => worker.solver.best(at.board, queue, at.state),
    };
    let Some(best) = result else {
        return terminal(piece);
    };
    Candidate {
        piece,
        value: f64::from(at.score + best.score),
        kind: Choice::Pc { at, best },
    }
}

/// Writes the tree as JSON. Each node has `piece`, `value` and `kind`. A `pc` node has its
/// `score` and a `fumen` of its path. A `branch` node has its `move` and `children`.
#[must_use]
pub fn json(node: &Node) -> String {
    let mut out = String::new();
    write_node(node, &mut out);
    out
}

fn write_node(node: &Node, out: &mut String) {
    out.push('{');
    match node.piece {
        Some(piece) => write!(out, "\"piece\":\"{piece:?}\"").expect("writing to a String"),
        None => out.push_str("\"piece\":null"),
    }
    write!(out, ",\"value\":{}", node.value).expect("writing to a String");
    match &node.kind {
        Kind::Pc { best, fumen } => write!(
            out,
            ",\"kind\":\"pc\",\"score\":{},\"fumen\":\"{fumen}\"",
            best.score
        )
        .expect("writing to a String"),
        Kind::Terminal => out.push_str(",\"kind\":\"terminal\""),
        Kind::Branch { fumen, children } => {
            write!(
                out,
                ",\"kind\":\"branch\",\"move\":\"{fumen}\",\"children\":["
            )
            .expect("writing to a String");
            for (i, child) in children.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_node(child, out);
            }
            out.push(']');
        }
    }
    out.push('}');
}

/// One leaf of the search: the board, state and queue that `leaf` solves.
pub struct LeafInput {
    pub board: Board<4>,
    pub state: State,
    pub queue: Vec<Piece>,
}

/// Every leaf under `field`, `known` and `bag`, for every move. Used to test and time leaf
/// solvers. It visits the discarded moves too, unlike `build`.
///
/// # Panics
///
/// Panics if `known` is empty and the field has fewer than `TOTAL` pieces.
#[must_use]
pub fn leaf_inputs(field: Board<4>, known: &[Piece], bag: Bag) -> Vec<LeafInput> {
    let start = Position {
        board: field,
        filler: 0,
        state: State::default(),
        score: 0,
    };
    let mut out = Vec::new();
    collect_leaves(&mut Solver::default(), start, known, bag, &mut out);
    out
}

fn collect_leaves(
    solver: &mut Solver,
    at: Position,
    queue: &[Piece],
    bag: Bag,
    out: &mut Vec<LeafInput>,
) {
    let placed = at.board.bits().count_ones() as usize / 4;
    if queue.len() + placed >= TOTAL {
        out.push(LeafInput {
            board: at.board,
            state: at.state,
            queue: queue.to_vec(),
        });
        return;
    }
    let (&front, rest) = queue
        .split_first()
        .expect("a node below the total holds a queue piece");
    for mv in solver.moves(at.board, front).to_vec() {
        let (state, event) = at.state.apply(mv.step.spin, mv.lines, mv.pc);
        let board = if mv.pc { Board::empty() } else { mv.after };
        let next = Position {
            board,
            filler: u8::try_from(board.clearshift_with_count().1).expect("at most 4 filler rows"),
            state,
            score: at.score + event.score(),
        };
        for revealed in bag.pieces() {
            let mut next_queue = rest.to_vec();
            next_queue.push(revealed);
            collect_leaves(solver, next, &next_queue, bag.draw(revealed), out);
        }
    }
}

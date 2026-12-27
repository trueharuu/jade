//! The OQB tree. A leaf has `total` pieces between the setup and the queue.
//! See `docs/oqb-tree.md`.

mod compact;
mod graph;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fmt::Write;
use std::iter::once;
use std::sync::Arc;

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_fumen::Error;
use jade_fumen::Fumen;
use jade_score::Event;
use jade_score::State;
use rayon::prelude::*;

pub use self::compact::Action;
pub use self::compact::Compact;
use self::graph::Graph;
use self::graph::Shared;
use crate::Best;
use crate::Queue;
use crate::Step;
use crate::fumen::path_fumen;
use crate::memo::Child;
use crate::memo::Solver;
use crate::memo::Table;

/// Pieces from the setup and the queue at a leaf, for a board of `H` lines. A board holds
/// `10 * H / 4` pieces, plus one for the piece that ends the search. Matches `jade_old` at H = 4.
const fn total<const H: usize>() -> usize {
    10 * H / 4 + 1
}

/// The longest leaf queue for any board height this module supports.
const MAX_PIECES: usize = total::<6>();

/// Leaf queues of this length or longer use a graph. Shorter queues use the solver.
const GRAPH_MIN: usize = 6;
const GRAPH_MAX: usize = 7;

/// Front pieces that key a graph. Any value up to the queue length is valid. See
/// `docs/oqb-graph-prefix.md`.
const GRAPH_PREFIX: usize = 3;

/// The pieces the next reveal can be. Drawing the last piece refills the bag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bag(pub(crate) u8);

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

    pub(crate) fn pieces(self) -> impl Iterator<Item = Piece> {
        Piece::ALL
            .into_iter()
            .filter(move |&p| self.0 >> p as u8 & 1 == 1)
    }
}

/// A set of bag pieces, one bit each. Equal subtrees merge into one node with their union.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pieces(u8);

impl Pieces {
    pub fn iter(self) -> impl Iterator<Item = Piece> {
        Piece::ALL
            .into_iter()
            .filter(move |&p| self.0 >> p as u8 & 1 == 1)
    }

    fn has(self, piece: Piece) -> bool {
        self.0 >> piece as u8 & 1 == 1
    }

    fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl From<Option<Piece>> for Pieces {
    fn from(piece: Option<Piece>) -> Self {
        Self(piece.map_or(0, |p| 1 << p as u8))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// The best PC path from the node. `glued` has one page for each step. `fumen` is the unglued
    /// board. Its comment lists the labels.
    /// `setup` holds the branch events above the path. `events` holds the labels of the path.
    Pc {
        best: Best,
        glued: Fumen,
        fumen: String,
        setup: Vec<String>,
        events: Vec<String>,
    },
    /// No PC path from the node. Its value is 0.
    Terminal,
    /// The best move for the front queue piece. `fumen` has one page for that move. Each child
    /// is one bag piece, revealed after the move.
    Branch { fumen: String, children: Vec<Node> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The bag reveals that reach this node. Empty at the root.
    pub piece: Pieces,
    /// Expected total score from the root. A terminal node scores 0.
    pub value: f64,
    pub kind: Kind,
}

/// A node before its queue is read: the board, its filler rows, the score state and the score
/// so far.
#[derive(Debug, Clone, Copy)]
struct Position<const H: usize> {
    board: Board<H>,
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
/// Panics if `known` is empty and the field has fewer than `total` pieces. The CLI checks this.
pub fn build<const H: usize>(
    field: Board<H>,
    known: &[Piece],
    bag: Bag,
    strict: bool,
) -> Result<Node, Error> {
    let start = Position {
        board: field,
        filler: 0,
        state: State::default(),
        score: 0,
    };
    let goal = if strict {
        total::<H>() - 1
    } else {
        total::<H>()
    };
    let placed = field.bits().count_ones() as usize / 4;
    let shared = Arc::new(Shared::<H>::new());
    if known.len() + placed >= goal {
        return leaf(
            &mut Worker::new(Arc::clone(&shared)),
            start,
            known,
            None,
            goal,
        )
        .encode(&mut Vec::new());
    }
    let roots = options(&mut Solver::<H>::default(), field, known);
    // Each worker keeps its own solver. Results come back in move order, so ties resolve as before.
    let nodes = roots
        .into_par_iter()
        .map_init(
            || Worker::new(Arc::clone(&shared)),
            |worker, (mv, after)| branch(worker, start, mv, &after, bag, None, goal),
        )
        .collect::<Vec<_>>();
    let mut best = None;
    for node in nodes {
        keep(&mut best, node);
    }
    best.unwrap_or_else(|| terminal(None))
        .encode(&mut Vec::new())
}

struct Worker<const H: usize> {
    solver: Solver<H>,
    graphs: Table<u64, Graph<H>>,
    leaves: HashMap<LeafKey, Option<Best>>,
    shared: Arc<Shared<H>>,
}

impl<const H: usize> Worker<H> {
    fn new(shared: Arc<Shared<H>>) -> Self {
        Self {
            solver: Solver::<H>::default(),
            graphs: Table::default(),
            leaves: HashMap::new(),
            shared,
        }
    }
}

/// The full input of a leaf search. Equal keys give equal results.
#[derive(PartialEq, Eq, Hash)]
struct LeafKey {
    board: u64,
    state: State,
    queue: [u8; MAX_PIECES],
    len: u8,
}

impl LeafKey {
    fn new<const H: usize>(at: Position<H>, pieces: &[Piece]) -> Self {
        let mut queue = [0; MAX_PIECES];
        for (slot, &p) in queue.iter_mut().zip(pieces) {
            *slot = p as u8;
        }
        Self {
            board: at.board.bits(),
            state: at.state,
            queue,
            len: u8::try_from(pieces.len()).expect("a leaf queue holds at most MAX_PIECES pieces"),
        }
    }
}

struct Candidate<const H: usize> {
    piece: Option<Piece>,
    value: f64,
    kind: Choice<H>,
}

enum Choice<const H: usize> {
    Pc {
        at: Position<H>,
        best: Best,
    },
    Terminal,
    Branch {
        at: Position<H>,
        step: Step,
        event: Event,
        children: Vec<Candidate<H>>,
    },
}

impl<const H: usize> Candidate<H> {
    /// `setup` holds the events of the branch nodes above this node, root first.
    fn encode(self, setup: &mut Vec<Event>) -> Result<Node, Error> {
        let kind = match self.kind {
            Choice::Terminal => Kind::Terminal,
            Choice::Branch {
                at,
                step,
                event,
                children,
            } => {
                setup.push(event);
                let nodes = children
                    .into_iter()
                    .map(|child| child.encode(setup))
                    .collect::<Result<Vec<_>, _>>();
                setup.pop();
                let fumen = path_fumen(at.board, at.filler, at.state, once(step))?.encode()?;
                Kind::Branch {
                    fumen,
                    children: merge_equal(nodes?),
                }
            }
            Choice::Pc { at, best } => {
                let glued = path_fumen(at.board, at.filler, at.state, best.steps.iter().copied())?;
                let labels: Vec<String> = glued
                    .pages
                    .iter()
                    .filter_map(|p| p.comment.clone())
                    .collect();
                let setup_events: Vec<String> = setup.iter().map(Event::to_string).collect();
                let prefix = if setup.is_empty() {
                    String::new()
                } else {
                    format!("({}) ", setup_events.join(","))
                };
                let mut one = glued.unglue()?;
                one.pages[0].comment = Some(format!("{prefix}{}", labels.join(",")));
                Kind::Pc {
                    best,
                    glued,
                    fumen: one.encode()?,
                    setup: setup_events,
                    events: labels,
                }
            }
        };
        Ok(Node {
            piece: self.piece.into(),
            value: self.value,
            kind,
        })
    }
}

/// Merges siblings whose subtrees are equal. A merged node holds the union of their pieces.
/// Each sibling is one bag draw, so the parent's average is already counted.
fn merge_equal(nodes: Vec<Node>) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::with_capacity(nodes.len());
    for node in nodes {
        match out.iter_mut().find(|kept| same_subtree(kept, &node)) {
            Some(kept) => kept.piece = kept.piece.union(node.piece),
            None => out.push(node),
        }
    }
    out
}

fn same_subtree(a: &Node, b: &Node) -> bool {
    a.value.to_bits() == b.value.to_bits() && a.kind == b.kind
}

fn expand<const H: usize>(
    worker: &mut Worker<H>,
    at: Position<H>,
    queue: &[Piece],
    bag: Bag,
    piece: Option<Piece>,
    goal: usize,
) -> Candidate<H> {
    let placed = at.board.bits().count_ones() as usize / 4;
    if queue.len() + placed >= goal {
        return leaf(worker, at, queue, piece, goal);
    }
    let mut best: Option<Candidate<H>> = None;
    for (mv, after) in options(&mut worker.solver, at.board, queue) {
        let node = branch(worker, at, mv, &after, bag, piece, goal);
        keep(&mut best, node);
    }
    best.unwrap_or_else(|| terminal(piece))
}

/// Each placement the next step can make, with the queue left after it. The front piece is
/// played, or the second piece is played with the front kept first. Holding the front piece
/// gives the same orders as putting it at the front of the queue.
fn options<const H: usize>(
    solver: &mut Solver<H>,
    board: Board<H>,
    queue: &[Piece],
) -> Vec<(Child<H>, Vec<Piece>)> {
    let Some((&front, rest)) = queue.split_first() else {
        return Vec::new();
    };
    let mut out: Vec<(Child<H>, Vec<Piece>)> = solver
        .moves(board, front)
        .iter()
        .map(|&mv| (mv, rest.to_vec()))
        .collect();
    // Equal pieces give the same orders as the direct play.
    if let Some((&second, after)) = rest.split_first().filter(|&(&p, _)| p != front) {
        let kept: Vec<Piece> = once(front).chain(after.iter().copied()).collect();
        out.extend(
            solver
                .moves(board, second)
                .iter()
                .map(|&mv| (mv, kept.clone())),
        );
    }
    out
}

/// Keeps `node` if it beats `best`. A tie keeps the earlier node.
fn keep<const H: usize>(best: &mut Option<Candidate<H>>, node: Candidate<H>) {
    if best.as_ref().is_none_or(|b| node.value > b.value) {
        *best = Some(node);
    }
}

fn terminal<const H: usize>(piece: Option<Piece>) -> Candidate<H> {
    Candidate {
        piece,
        value: 0.0,
        kind: Choice::Terminal,
    }
}

/// The node after `mv` is the front piece. Its children reveal each bag piece.
fn branch<const H: usize>(
    worker: &mut Worker<H>,
    at: Position<H>,
    mv: Child<H>,
    rest: &[Piece],
    bag: Bag,
    piece: Option<Piece>,
    goal: usize,
) -> Candidate<H> {
    let (state, event) = at.state.apply(mv.step.spin, mv.lines, mv.pc);
    let board = if mv.pc { Board::empty() } else { mv.after };
    let next = Position {
        board,
        filler: u8::try_from(board.clearshift_with_count().1).expect("at most H filler rows"),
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
            event,
            children,
        },
    }
}

fn leaf<const H: usize>(
    worker: &mut Worker<H>,
    at: Position<H>,
    pieces: &[Piece],
    piece: Option<Piece>,
    goal: usize,
) -> Candidate<H> {
    let key = LeafKey::new(at, pieces);
    let result = if let Some(&hit) = worker.leaves.get(&key) {
        hit
    } else {
        let queue = Queue::new(pieces).expect("a leaf queue holds at most MAX_PIECES pieces");
        let result = if (GRAPH_MIN..=GRAPH_MAX).contains(&pieces.len()) {
            // The graph's start is the piece count the leaf reaches. See `docs/oqb-graph-prefix.md`.
            let start = goal - pieces.len();
            let mut graph_key = start as u64;
            for &p in &pieces[..GRAPH_PREFIX] {
                graph_key = graph_key << 3 | p as u64;
            }
            let graph = worker.graphs.entry(graph_key).or_insert_with(|| {
                Graph::sharing(Arc::clone(&worker.shared), &pieces[..GRAPH_PREFIX], start)
            });
            graph.best(at.board, queue, at.state)
        } else {
            worker.solver.best(at.board, queue, at.state)
        };
        worker.leaves.insert(key, result);
        result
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

/// Writes the tree as JSON. Each node has `pieces`, `value` and `kind`. A `pc` node has its
/// `score` and a `fumen` of its path. A `branch` node has its `move` and `children`.
#[must_use]
pub fn json(node: &Node) -> String {
    let mut out = String::new();
    write_node(node, &mut out);
    out
}

fn write_node(node: &Node, out: &mut String) {
    out.push('{');
    out.push_str("\"pieces\":[");
    for (i, piece) in node.piece.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write!(out, "\"{piece:?}\"").expect("writing to a String");
    }
    out.push(']');
    write!(out, ",\"value\":{}", node.value).expect("writing to a String");
    match &node.kind {
        Kind::Pc { best, fumen, .. } => write!(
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

/// A leaf of the tree, with the reveal sets on its path, root first.
pub struct TreeLeaf<'a> {
    pub reveals: Vec<Pieces>,
    pub kind: &'a Kind,
}

/// Every leaf of the tree. A leaf is a `Pc` or `Terminal` node.
#[must_use]
pub fn tree_leaves(node: &Node) -> Vec<TreeLeaf<'_>> {
    let mut out = Vec::new();
    walk_leaves(node, &mut Vec::new(), &mut out);
    out
}

fn walk_leaves<'a>(node: &'a Node, reveals: &mut Vec<Pieces>, out: &mut Vec<TreeLeaf<'a>>) {
    match &node.kind {
        Kind::Branch { children, .. } => {
            for child in children {
                reveals.push(child.piece);
                walk_leaves(child, reveals, out);
                reveals.pop();
            }
        }
        kind => out.push(TreeLeaf {
            reveals: reveals.clone(),
            kind,
        }),
    }
}

/// Leaves that share a scoring event list. One case per event list.
pub struct Case {
    /// The reveal orders of the case, one queue each.
    pub orders: Vec<String>,
    pub score: u32,
    /// The branch events in parentheses, then the path labels. Empty for a leaf without a PC.
    pub events: String,
    /// The path fumen without page comments. Empty for a leaf without a PC.
    pub fumen: String,
}

/// The cases of the tree, highest score first, and the number of reveal orders.
#[must_use]
pub fn cases(node: &Node) -> (usize, Vec<Case>) {
    type Key<'a> = Option<(&'a [String], &'a [String])>;
    let mut groups: BTreeMap<Key, (u32, &str, Vec<String>)> = BTreeMap::new();
    let mut total = 0;
    for leaf in tree_leaves(node) {
        let orders = reveal_orders(&leaf.reveals);
        total += orders.len();
        let (key, score, fumen) = match leaf.kind {
            Kind::Pc {
                best,
                fumen,
                setup,
                events,
                ..
            } => (
                Some((setup.as_slice(), events.as_slice())),
                best.score,
                fumen.as_str(),
            ),
            _ => (None, 0, ""),
        };
        groups
            .entry(key)
            .or_insert((score, fumen, Vec::new()))
            .2
            .extend(orders);
    }
    let mut cases: Vec<Case> = groups
        .into_iter()
        .map(|(key, (score, fumen, orders))| Case {
            orders,
            score,
            events: event_text(key),
            fumen: without_comments(fumen),
        })
        .collect();
    cases.sort_by_key(|case| std::cmp::Reverse(case.score));
    (total, cases)
}

fn event_text(key: Option<(&[String], &[String])>) -> String {
    let Some((setup, events)) = key else {
        return String::new();
    };
    let setup = if setup.is_empty() {
        String::new()
    } else {
        format!("({}) ", setup.join(", "))
    };
    format!("{setup}{}", events.join(", "))
}

fn without_comments(fumen: &str) -> String {
    if fumen.is_empty() {
        return String::new();
    }
    let mut fumen: Fumen = fumen.parse().expect("leaf fumens parse");
    for page in &mut fumen.pages {
        page.comment = None;
    }
    fumen.encode().expect("leaf fumens encode")
}

/// Every reveal sequence through the sets, root first.
fn reveal_orders(reveals: &[Pieces]) -> Vec<String> {
    reveals.iter().fold(vec![String::new()], |prefixes, set| {
        prefixes
            .iter()
            .flat_map(|prefix| set.iter().map(move |piece| format!("{prefix}{piece:?}")))
            .collect()
    })
}

/// One leaf of the search: the board, state and queue that `leaf` solves.
pub struct LeafInput<const H: usize> {
    pub board: Board<H>,
    pub state: State,
    pub queue: Vec<Piece>,
}

/// Every leaf under `field`, `known` and `bag`, for every move. Used to test and time leaf
/// solvers. It visits the discarded moves too, unlike `build`.
///
/// # Panics
///
/// Panics if `known` is empty and the field has fewer than `total` pieces.
#[must_use]
pub fn leaf_inputs<const H: usize>(
    field: Board<H>,
    known: &[Piece],
    bag: Bag,
) -> Vec<LeafInput<H>> {
    let start = Position {
        board: field,
        filler: 0,
        state: State::default(),
        score: 0,
    };
    let mut out = Vec::new();
    collect_leaves(&mut Solver::<H>::default(), start, known, bag, &mut out);
    out
}

fn collect_leaves<const H: usize>(
    solver: &mut Solver<H>,
    at: Position<H>,
    queue: &[Piece],
    bag: Bag,
    out: &mut Vec<LeafInput<H>>,
) {
    let placed = at.board.bits().count_ones() as usize / 4;
    if queue.len() + placed >= total::<H>() {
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
            filler: u8::try_from(board.clearshift_with_count().1).expect("at most H filler rows"),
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

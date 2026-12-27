//! Merges tree nodes that take the same action. See `docs/oqb-compact.md`.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fmt::Write;

use jade_core::piece::Piece;
use jade_fumen::Fumen;
use jade_fumen::Page;

use super::Kind;
use super::Node;
use super::Pieces;

/// A sequence of actions from the root, for every reveal order that takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Compact {
    /// The reveal orders before the first move of the node. All have the same length and chance.
    pub orders: Vec<Vec<Piece>>,
    /// The reveals that choose this node over its siblings. Each row is one way to reach it, with
    /// one slot for each reveal from the root. An empty slot does not affect the choice. No rows
    /// when there is no choice.
    pub rows: Vec<Vec<Pieces>>,
    /// Expected total score from the root.
    pub value: f64,
    pub action: Action,
    /// The moves of the node in order, then the path of a PC leaf. One page each.
    pub pages: Vec<Page>,
    pub children: Vec<Compact>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// One move, or a run of moves with no choice between them.
    Moves,
    Pc,
    Terminal,
}

impl From<&Node> for Compact {
    fn from(root: &Node) -> Self {
        group(vec![(Vec::new(), root)])
    }
}

/// Builds one node from tree nodes with the same past and the same action.
fn group(members: Vec<(Vec<Piece>, &Node)>) -> Compact {
    let mut groups: Vec<Vec<(Vec<Piece>, &Node)>> = Vec::new();
    for (order, node) in &members {
        let Kind::Branch { children, .. } = &node.kind else {
            continue;
        };
        for child in children {
            let at = groups
                .iter()
                .position(|g| same_action(g[0].1, child))
                .unwrap_or_else(|| {
                    groups.push(Vec::new());
                    groups.len() - 1
                });
            groups[at].extend(child.piece.iter().map(|piece| {
                let mut order = order.clone();
                order.push(piece);
                (order, child)
            }));
        }
    }
    let mut children: Vec<Compact> = groups.into_iter().map(group).collect();
    write_rows(&mut children);

    let total: f64 = members.iter().map(|(_, node)| node.value).sum();
    let count = f64::from(u32::try_from(members.len()).expect("a tree has few reveal orders"));
    let (action, pages) = match &members[0].1.kind {
        Kind::Branch { fumen, .. } => {
            let fumen: Fumen = fumen.parse().expect("move fumens parse");
            (Action::Moves, fumen.pages)
        }
        Kind::Pc { glued, .. } => (Action::Pc, glued.pages.clone()),
        Kind::Terminal => (Action::Terminal, Vec::new()),
    };
    fold(Compact {
        orders: members.into_iter().map(|(order, _)| order).collect(),
        rows: Vec::new(),
        value: total / count,
        action,
        pages,
        children,
    })
}

/// The steps of two PC leaves can differ in order. Equal fumens show the same solution.
fn same_action(a: &Node, b: &Node) -> bool {
    match (&a.kind, &b.kind) {
        (Kind::Branch { fumen: a, .. }, Kind::Branch { fumen: b, .. })
        | (Kind::Pc { fumen: a, .. }, Kind::Pc { fumen: b, .. }) => a == b,
        (Kind::Terminal, Kind::Terminal) => true,
        _ => false,
    }
}

/// Joins a node with its only child. The child is folded already.
fn fold(mut node: Compact) -> Compact {
    // The next piece stacks above the cleared rows. A fumen field has no room for a second board.
    if ends_in_pc(&node.pages) {
        return node;
    }
    // A terminal card has no board, so it would hide the moves.
    if let Some(child) = node.children.pop_if(|c| c.action != Action::Terminal) {
        if node.children.is_empty() {
            node.action = child.action;
            node.pages.extend(child.pages);
            node.children = child.children;
        } else {
            node.children.push(child);
        }
    }
    node
}

fn ends_in_pc(pages: &[Page]) -> bool {
    let event = pages.last().and_then(|page| page.comment.as_deref());
    event.is_some_and(|event| event.ends_with(" PC"))
}

fn write_rows(children: &mut [Compact]) {
    if children.len() < 2 {
        return;
    }
    let split = split(children);
    let orders: Vec<Vec<Vec<Piece>>> = children
        .iter()
        .map(|child| projected(&child.orders, &split))
        .collect();
    let all: Vec<&[Piece]> = orders.iter().flatten().map(Vec::as_slice).collect();
    for (child, orders) in children.iter_mut().zip(&orders) {
        child.rows = join(orders)
            .iter()
            .map(|row| {
                let mut slots = vec![Pieces::default(); child.orders[0].len()];
                for (&at, slot) in split.iter().zip(empty_free_slots(row, &all)) {
                    slots[at] = slot;
                }
                slots
            })
            .collect();
    }
}

fn project(order: &[Piece], positions: &[usize]) -> Vec<Piece> {
    positions.iter().map(|&i| order[i]).collect()
}

/// The distinct orders at `positions`.
fn projected(orders: &[Vec<Piece>], positions: &[usize]) -> Vec<Vec<Piece>> {
    let mut out = Vec::new();
    for order in orders {
        let order = project(order, positions);
        if !out.contains(&order) {
            out.push(order);
        }
    }
    out
}

/// The fewest reveal positions that tell the children apart. A tie takes the later positions.
fn split(children: &[Compact]) -> Vec<usize> {
    let len = children[0].orders[0].len();
    let mut masks: Vec<u32> = (0..1 << len).collect();
    masks.sort_by_key(|mask| (mask.count_ones(), Reverse(*mask)));
    masks
        .into_iter()
        .map(|mask| (0..len).filter(|i| mask >> i & 1 == 1).collect())
        .find(|positions: &Vec<usize>| separates(children, positions))
        .expect("each full order reaches one child")
}

fn separates(children: &[Compact], positions: &[usize]) -> bool {
    let mut seen = HashMap::new();
    children.iter().enumerate().all(|(i, child)| {
        child
            .orders
            .iter()
            .all(|order| *seen.entry(project(order, positions)).or_insert(i) == i)
    })
}

/// Rows that hold exactly `orders`. Two rows join when they differ in one slot.
fn join(orders: &[Vec<Piece>]) -> Vec<Vec<Pieces>> {
    let mut rows: Vec<Vec<Pieces>> = Vec::new();
    for order in orders {
        let mut row: Vec<Pieces> = order.iter().map(|&p| Some(p).into()).collect();
        while let Some((at, slot)) = rows
            .iter()
            .enumerate()
            .find_map(|(at, other)| Some((at, only_difference(&row, other)?)))
        {
            row[slot] = row[slot].union(rows.remove(at)[slot]);
        }
        rows.push(row);
    }
    rows
}

fn only_difference(a: &[Pieces], b: &[Pieces]) -> Option<usize> {
    let mut slots = (0..a.len()).filter(|&i| a[i] != b[i]);
    slots.next().filter(|_| slots.next().is_none())
}

/// Empties each slot that holds every piece `all` can have there after the earlier slots.
fn empty_free_slots(row: &[Pieces], all: &[&[Piece]]) -> Vec<Pieces> {
    (0..row.len())
        .map(|i| {
            let mut next: HashMap<&[Piece], Pieces> = HashMap::new();
            for order in all {
                if order[..i].iter().zip(row).all(|(&p, slot)| slot.has(p)) {
                    let pieces = next.entry(&order[..i]).or_default();
                    *pieces = pieces.union(Some(order[i]).into());
                }
            }
            if next.values().all(|&pieces| pieces == row[i]) {
                Pieces::default()
            } else {
                row[i]
            }
        })
        .collect()
}

impl Compact {
    /// Writes the node as JSON. `reveals` holds the rows and `orders` the number of reveal orders.
    /// `move` and `fumen` hold one board with every piece of the node.
    #[must_use]
    pub fn json(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        out.push_str("{\"reveals\":");
        list(out, &self.rows, |out, row| {
            list(out, row, |out, slot| {
                list(out, slot.iter(), |out, piece| {
                    write!(out, "\"{piece:?}\"").expect("writing to a String");
                });
            });
        });
        write!(
            out,
            ",\"orders\":{},\"value\":{}",
            self.orders.len(),
            self.value
        )
        .expect("writing to a String");
        match self.action {
            Action::Moves => {
                write!(
                    out,
                    ",\"kind\":\"branch\",\"move\":\"{}\",\"children\":",
                    self.board()
                )
                .expect("writing to a String");
                list(out, &self.children, |out, child| child.write(out));
            }
            Action::Pc => write!(out, ",\"kind\":\"pc\",\"fumen\":\"{}\"", self.board())
                .expect("writing to a String"),
            Action::Terminal => out.push_str(",\"kind\":\"terminal\""),
        }
        out.push('}');
    }

    /// Every piece of the node on one board. The comment lists the events in order.
    fn board(&self) -> String {
        let glued = Fumen {
            pages: self.pages.clone(),
        };
        let events: Vec<&str> = self
            .pages
            .iter()
            .filter_map(|page| page.comment.as_deref())
            .collect();
        let mut board = glued.unglue().expect("solver paths fit the field");
        board.pages[0].comment = Some(events.join(","));
        board.encode().expect("solver paths fit the field")
    }
}

fn list<T>(
    out: &mut String,
    items: impl IntoIterator<Item = T>,
    mut write: impl FnMut(&mut String, T),
) {
    out.push('[');
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write(out, item);
    }
    out.push(']');
}

#[cfg(test)]
mod tests {
    use jade_core::piece::Piece;
    use jade_fumen::Field;
    use jade_fumen::Fumen;
    use jade_fumen::Mino;

    use super::Action;
    use super::Compact;
    use super::Kind;
    use super::Node;
    use super::Pieces;

    fn set(text: &str) -> Pieces {
        text.chars()
            .map(|c| Piece::try_from(c).expect("piece letter"))
            .fold(Pieces::default(), |all, p| all.union(Some(p).into()))
    }

    fn node(pieces: &str, kind: Kind) -> Node {
        Node {
            piece: set(pieces),
            value: 0.0,
            kind,
        }
    }

    /// A move of an I piece at `row`. The row tells moves apart.
    fn at(row: i8) -> Fumen {
        Fumen::glue(Field::default(), &[i_piece(1, row)]).expect("fits")
    }

    fn i_piece(col: i8, row: i8) -> Mino {
        Mino {
            piece: Piece::I,
            rot: 0,
            col,
            row,
        }
    }

    fn branch(pieces: &str, fumen: &Fumen, children: Vec<Node>) -> Node {
        let fumen = fumen.encode().expect("encodes");
        node(pieces, Kind::Branch { fumen, children })
    }

    /// One branch for each page. Each branch has one child.
    fn chain(glued: &Fumen) -> Node {
        let tree = glued.pages.iter().rev().fold(None, |child, page| {
            let fumen = Fumen {
                pages: vec![page.clone()],
            };
            Some(branch("T", &fumen, child.into_iter().collect()))
        });
        tree.expect("at least one page")
    }

    /// Two reveals from `TJL`. The leaf action depends on both.
    fn two_reveals() -> Node {
        let leaf = |pieces, row| branch(pieces, &at(row), Vec::new());
        branch(
            "",
            &at(0),
            vec![
                branch("T", &at(1), vec![leaf("J", 2), leaf("L", 3)]),
                branch("J", &at(1), vec![leaf("TL", 2)]),
                branch("L", &at(1), vec![leaf("T", 3), leaf("J", 2)]),
            ],
        )
    }

    #[test]
    fn equal_moves_merge_and_split_later() {
        let compact = Compact::from(&two_reveals());
        assert_eq!(compact.pages.len(), 2, "the second move has no choice");
        let rows: Vec<_> = compact.children.iter().map(|c| c.rows.clone()).collect();
        let any = Pieces::default();
        assert_eq!(
            rows,
            [
                vec![vec![set("J"), any], vec![set("TL"), set("J")]],
                vec![vec![set("T"), set("L")], vec![set("L"), set("T")]],
            ]
        );
        assert_eq!(compact.children[0].orders.len(), 4);
        assert_eq!(compact.children[1].orders.len(), 2);
    }

    #[test]
    fn a_reveal_that_changes_nothing_has_an_empty_slot() {
        let leaf = |pieces, row| branch(pieces, &at(row), Vec::new());
        let tree = branch(
            "",
            &at(0),
            vec![
                branch("T", &at(1), vec![leaf("O", 2), leaf("S", 3)]),
                branch("J", &at(1), vec![leaf("O", 2), leaf("S", 3)]),
            ],
        );
        let compact = Compact::from(&tree);
        let any = Pieces::default();
        assert_eq!(compact.children[0].rows, [[any, set("O")]]);
        assert_eq!(compact.children[1].rows, [[any, set("S")]]);
    }

    #[test]
    fn a_terminal_child_does_not_hide_the_move() {
        let tree = branch("", &at(0), vec![node("TJ", Kind::Terminal)]);
        let compact = Compact::from(&tree);
        assert_eq!(compact.action, Action::Moves);
        assert_eq!(compact.children.len(), 1);
        assert_eq!(compact.children[0].rows.len(), 0);
    }

    #[test]
    fn a_run_ends_at_a_pc() {
        let o = |col| Mino {
            piece: Piece::O,
            rot: 0,
            col,
            row: 0,
        };
        let tall = Mino {
            piece: Piece::I,
            rot: 1,
            col: 4,
            row: 4,
        };
        // Five O pieces clear two rows. The I above them does not fit the same picture.
        let minos = [o(0), o(2), o(4), o(6), o(8), tall];
        let mut glued = Fumen::glue(Field::default(), &minos).expect("fits");
        glued.pages[4].comment = Some("2 PC".to_owned());
        assert!(glued.unglue().is_err());
        let compact = Compact::from(&chain(&glued));
        assert_eq!(compact.pages.len(), 5);
        assert_eq!(compact.children.len(), 1);
        assert!(compact.json().contains("\"children\":[{"));
    }

    #[test]
    fn a_folded_board_keeps_pieces_from_a_cleared_row() {
        let o = Mino {
            piece: Piece::O,
            rot: 0,
            col: 8,
            row: 0,
        };
        // The O clears the floor row. The last I lands on the row that falls.
        let minos = [i_piece(1, 0), i_piece(5, 0), o, i_piece(1, 0)];
        let glued = Fumen::glue(Field::default(), &minos).expect("fits");
        let compact = Compact::from(&chain(&glued));
        assert_eq!(compact.children.len(), 0);
        let board: Fumen = compact.board().parse().expect("parses");
        let expected = glued.unglue().expect("fits");
        assert_eq!(board.pages[0].field, expected.pages[0].field);
    }
}

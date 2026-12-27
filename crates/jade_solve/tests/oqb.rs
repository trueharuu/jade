use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_fumen::Fumen;
use jade_fumen::Page;
use jade_solve::oqb::Action;
use jade_solve::oqb::Bag;
use jade_solve::oqb::Compact;
use jade_solve::oqb::Kind;
use jade_solve::oqb::Node;
use jade_solve::oqb::Pieces;
use jade_solve::oqb::build;

fn field(text: &str) -> Board<4> {
    let fumen: Fumen = text.parse().expect("valid fumen");
    fumen.pages[0]
        .field
        .board::<4>()
        .expect("fits a 4-line board")
}

/// Three pieces in the setup, so a leaf has eight pieces.
const SETUP_3: &str = "v115@EhC8HeB8FeD8GeC8JeAgH";

#[test]
fn one_reveal_then_leaves() {
    let known = [
        Piece::I,
        Piece::T,
        Piece::L,
        Piece::O,
        Piece::I,
        Piece::O,
        Piece::S,
    ];
    let tree = build(
        field(SETUP_3),
        &known,
        Bag::new(&[Piece::T, Piece::J, Piece::L, Piece::Z]),
        false,
    )
    .expect("tree builds");
    let Kind::Branch { fumen, children } = &tree.kind else {
        panic!("one reveal should branch");
    };
    let mut covered: Vec<Piece> = children.iter().flat_map(|c| c.piece.iter()).collect();
    covered.sort_by_key(|p| *p as u8);
    assert_eq!(covered, [Piece::T, Piece::J, Piece::L, Piece::Z]);
    assert!(fumen.starts_with("v115@"), "the move is a fumen");
    for child in children {
        assert!(
            !matches!(child.kind, Kind::Branch { .. }),
            "leaves have no children"
        );
    }
    let mean = children
        .iter()
        .map(|c| {
            let n = u8::try_from(c.piece.iter().count()).expect("a bag has at most 7 pieces");
            c.value * f64::from(n)
        })
        .sum::<f64>()
        / 4.0;
    assert!((tree.value - mean).abs() < 1e-9);
}

#[test]
fn full_total_is_a_leaf() {
    let known = [
        Piece::T,
        Piece::I,
        Piece::O,
        Piece::S,
        Piece::Z,
        Piece::T,
        Piece::J,
        Piece::L,
        Piece::O,
    ];
    let tree = build(
        field("v115@BhB8IeB8IeB8GeB8MeAgH"),
        &known,
        Bag::new(&[Piece::L]),
        false,
    )
    .expect("tree builds");
    assert!(!matches!(tree.kind, Kind::Branch { .. }));
}

#[test]
fn drawing_the_last_bag_piece_refills_it() {
    assert_eq!(Bag::new(&[Piece::L]).draw(Piece::L), Bag::FULL);
    assert_ne!(Bag::new(&[Piece::L, Piece::J]).draw(Piece::L), Bag::FULL);
}

/// Every reveal order of a full tree, with the glued pages of its path.
fn full_paths(node: &Node, order: &[Piece], pages: &[Page], out: &mut Vec<(Vec<Piece>, Fumen)>) {
    let mut pages = pages.to_vec();
    match &node.kind {
        Kind::Branch { fumen, children } => {
            let fumen: Fumen = fumen.parse().expect("parses");
            pages.extend(fumen.pages);
            for child in children {
                for piece in child.piece.iter() {
                    let order = [order, &[piece]].concat();
                    full_paths(child, &order, &pages, out);
                }
            }
            return;
        }
        Kind::Pc { glued, .. } => pages.extend(glued.pages.iter().cloned()),
        Kind::Terminal => {}
    }
    out.push((order.to_vec(), Fumen { pages }));
}

/// Whether a row of `node` shows `order`, with slot `i` read as reveal `i`.
fn rows_match(node: &Compact, order: &[Piece]) -> bool {
    node.rows.is_empty()
        || node.rows.iter().any(|row| {
            row.iter()
                .zip(order)
                .all(|(slot, &piece)| *slot == Pieces::default() || slot.iter().any(|p| p == piece))
        })
}

/// The glued pages that a compact tree gives for one reveal order.
fn compact_path(root: &Compact, order: &[Piece]) -> Fumen {
    let mut node = root;
    let mut pages = node.pages.clone();
    while !node.children.is_empty() {
        let siblings = &node.children;
        let mut next = siblings.iter().filter(|child| {
            let len = child.orders[0].len();
            child.orders.iter().any(|o| o == &order[..len])
        });
        node = next.next().expect("a child for each order");
        assert!(
            rows_match(node, order),
            "the rows show the reveals of {order:?}"
        );
        let shown = siblings.iter().filter(|child| rows_match(child, order));
        assert_eq!(shown.count(), 1, "one child shows {order:?}");
        assert!(next.next().is_none(), "one child for each order");
        pages.extend(node.pages.iter().cloned());
    }
    Fumen { pages }
}

fn picture(path: &Fumen) -> (Fumen, Vec<Option<String>>) {
    let events = path.pages.iter().map(|p| p.comment.clone()).collect();
    (path.unglue().expect("fits"), events)
}

fn check_nodes(node: &Compact) -> usize {
    if let [child] = &node.children[..] {
        let event = node.pages.last().and_then(|p| p.comment.as_deref());
        assert!(child.action == Action::Terminal || event.is_some_and(|e| e.ends_with(" PC")));
    }
    if node.children.len() > 1 {
        assert!(node.children.iter().all(|child| !child.rows.is_empty()));
        let orders: usize = node.children.iter().map(|child| child.orders.len()).sum();
        let mean = node
            .children
            .iter()
            .map(|child| child.value * f64::from(u32::try_from(child.orders.len()).expect("few")))
            .sum::<f64>()
            / f64::from(u32::try_from(orders).expect("few"));
        assert!((node.value - mean).abs() < 1e-9);
    }
    1 + node.children.iter().map(check_nodes).sum::<usize>()
}

/// Checks that the compact tree has the policy of the full tree. Returns its node count.
fn check_compact(setup: Option<&str>, known: &str, bag: &str, strict: bool) -> usize {
    let pieces = |text: &str| -> Vec<Piece> {
        text.chars()
            .map(|c| Piece::try_from(c).expect("piece letter"))
            .collect()
    };
    let board = setup.map_or(Board::empty(), field);
    let tree = build(board, &pieces(known), Bag::new(&pieces(bag)), strict).expect("tree builds");
    let compact = Compact::from(&tree);
    assert!((tree.value - compact.value).abs() < 1e-9);
    let mut paths = Vec::new();
    full_paths(&tree, &[], &[], &mut paths);
    for (order, path) in &paths {
        assert_eq!(
            picture(&compact_path(&compact, order)),
            picture(path),
            "{order:?}"
        );
    }
    check_nodes(&compact)
}

#[test]
fn compact_keeps_the_policy_with_a_late_split() {
    let setup = Some("v115@PhA8GeD8GeC8JeAgH");
    assert_eq!(check_compact(setup, "JITLOIO", "STJLZ", false), 15);
}

#[test]
fn compact_keeps_the_policy_of_a_strict_tree() {
    assert_eq!(check_compact(None, "TZSSOIZ", "TJL", true), 7);
}

#[test]
fn compact_folds_four_moves() {
    assert_eq!(check_compact(None, "TSZIOSZ", "TJL", false), 7);
}

use jade_core::piece::Piece;
use jade_fumen::Fumen;
use jade_solve::oqb::Bag;
use jade_solve::oqb::Kind;
use jade_solve::oqb::build;
use jade_solve::oqb::json;

fn field(text: &str) -> jade_core::board::Board<4> {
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

#[test]
fn three_reveals_match_saved_tree() {
    let known = [
        Piece::Z,
        Piece::J,
        Piece::I,
        Piece::T,
        Piece::L,
        Piece::O,
        Piece::I,
    ];
    let bag = Bag::new(&[Piece::O, Piece::S, Piece::T, Piece::J, Piece::L, Piece::Z]);
    let tree = build(field("v115@PhA8IeB8IeA8JeAgH"), &known, bag, false).expect("tree builds");
    assert_eq!(json(&tree), include_str!("../../../tree.json"));
}

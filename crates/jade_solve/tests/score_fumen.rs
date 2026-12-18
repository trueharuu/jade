use jade_core::board::Board;
use jade_fumen::Fumen;
use jade_score::State;
use jade_solve::fixture;
use jade_solve::fumen::score_fumen;
use jade_solve::memo;

#[test]
fn jigsaw_pc_paths_write_one_placement_per_page() {
    let mut solver = memo::Solver::default();
    let mut checked = 0;
    for queue in fixture::t_p4() {
        let Some(best) = solver.best(fixture::JIGSAW, queue, State::default()) else {
            continue;
        };
        let fumen = score_fumen(fixture::JIGSAW, State::default(), &best).expect("fits");
        assert_eq!(fumen.pages.len(), best.steps.len());
        for (page, step) in fumen.pages.iter().zip(&best.steps) {
            let piece = page.piece.expect("every page has a placement");
            let bits = piece.cells().iter().fold(0u64, |bits, &(x, y)| {
                bits | 1
                    << (usize::try_from(x).expect("column is a board cell")
                        + 10 * usize::try_from(y).expect("row is a board cell"))
            });
            assert_eq!(bits, step.cells());
            assert!(page.lock);
        }
        let last = fumen.pages.last().and_then(|page| page.comment.as_deref());
        assert!(last.is_some_and(|label| label.ends_with(" PC")), "{last:?}");
        let text = fumen.encode().expect("fits");
        assert_eq!(text.parse::<Fumen>().expect("valid fumen"), fumen);
        checked += 1;
        if checked == 20 {
            break;
        }
    }
    assert_eq!(checked, 20);
}

#[test]
fn tetris_pc_label() {
    // Rows 0 and 1 have cols 2..=9 filled. An O at cols 0 and 1 makes a double PC.
    let board = Board::<4>::from_bits(0b11_1111_1100 | 0b11_1111_1100 << 10);
    let queue = jade_solve::Queue::new(&[jade_core::piece::Piece::O]).expect("one piece");
    let best = memo::best(board, queue, State::default());
    let fumen = score_fumen(board, State::default(), &best.expect("fits")).expect("fits");
    assert_eq!(fumen.pages[0].comment.as_deref(), Some("2 PC"));
}

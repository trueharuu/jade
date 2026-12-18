//! A path as a fumen, one placement per page. See `docs/score-fumen.md`.

use jade_core::board::Board;
use jade_core::piece::PIVOT;
use jade_fumen::Field;
use jade_fumen::Fumen;
use jade_fumen::Mino;
use jade_score::State;
use jade_score::clear;

use crate::Best;
use crate::Step;

/// Writes a path as a glued fumen. `board` is the field before the first step. Each comment is
/// the score label of its placement.
///
/// # Errors
///
/// Fails if a piece leaves the field. A path from the solver never does.
///
/// # Panics
///
/// Never. A 4-line board has at most four filler rows.
pub fn score_fumen(board: Board<4>, state: State, best: &Best) -> Result<Fumen, jade_fumen::Error> {
    let mut minos = Vec::with_capacity(best.steps.len());
    let mut labels = Vec::with_capacity(best.steps.len());
    let (mut board, mut state) = (board, state);
    let start = board;
    for (i, &step) in best.steps.iter().enumerate() {
        // `clearshift` keeps full rows as filler on the floor. Physical rows sit this many lower.
        // The start field keeps its full rows until the first lock, so step 0 has no offset.
        let filler = if i == 0 {
            0
        } else {
            board.clearshift_with_count().1
        };
        let after = Board::from_bits(board.bits() | step.cells()).clearshift();
        let (lines, pc) = clear(board, after);
        let (next, event) = state.apply(step.spin, lines, pc);
        minos.push(mino(
            step,
            i8::try_from(filler).expect("at most 4 filler rows"),
        ));
        labels.push(event.to_string());
        (board, state) = (if pc { Board::empty() } else { after }, next);
    }
    let mut fumen = Fumen::glue(Field::from_board(start), &minos)?;
    for (page, label) in fumen.pages.iter_mut().zip(labels) {
        page.comment = Some(label);
    }
    Ok(fumen)
}

/// The placement of a step in the physical field, with its pivot in board coordinates.
fn mino(step: Step, cleared: i8) -> Mino {
    let (px, py) = PIVOT[step.piece as usize][usize::from(step.rot)];
    Mino {
        piece: step.piece,
        rot: step.rot,
        col: i8::try_from(step.origin % 10).expect("column is below 10") + px.abs(),
        row: i8::try_from(step.origin / 10).expect("row is below 4") + py.abs() - cleared,
    }
}

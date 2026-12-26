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
pub fn score_fumen<const H: usize>(
    board: Board<H>,
    state: State,
    best: &Best,
) -> Result<Fumen, jade_fumen::Error> {
    path_fumen(board, 0, state, best.steps.iter().copied())
}

/// Writes `steps` as a glued fumen, one page per step. `board` is the logical field before the
/// first step. Its `filler` full rows sit on the floor, and the start field drops them.
///
/// # Errors
///
/// Fails if a piece leaves the field. A path from the solver never does.
///
/// # Panics
///
/// Never. An H-line board has at most H filler rows.
pub fn path_fumen<const H: usize>(
    board: Board<H>,
    filler: u8,
    state: State,
    steps: impl Iterator<Item = Step>,
) -> Result<Fumen, jade_fumen::Error> {
    let start: Board<H> = Board::from_bits(board.bits() >> (10 * u32::from(filler)));
    let mut minos = Vec::new();
    let mut labels = Vec::new();
    let (mut board, mut state, mut offset) = (board, state, filler);
    for step in steps {
        let after = Board::from_bits(board.bits() | step.cells()).clearshift();
        let (lines, pc) = clear(board, after);
        let (next, event) = state.apply(step.spin, lines, pc);
        minos.push(mino(
            step,
            i8::try_from(offset).expect("at most H filler rows"),
        ));
        labels.push(event.to_string());
        (board, state) = (if pc { Board::empty() } else { after }, next);
        // `clearshift` keeps full rows as filler on the floor. Physical rows sit this many lower.
        offset = u8::try_from(board.clearshift_with_count().1).expect("at most H filler rows");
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
        row: i8::try_from(step.origin / 10).expect("row fits in i8") + py.abs() - cleared,
    }
}

//! Every coloured field that a multiset of pieces can build. See `docs/setups.md`.

use std::collections::HashSet;

use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_fumen::Cell;
use jade_fumen::Error;
use jade_fumen::Field;
use jade_fumen::Mino;

use crate::Step;
use crate::memo::placements;

/// A setup and one placement sequence that builds it.
pub type Setup = (Field, Vec<Mino>);

/// Every distinct setup from at most `max` of `pieces`, on the 4-line field `start`.
///
/// # Errors
///
/// Fails if `start` is taller than 4 lines.
///
/// # Panics
///
/// Never. Every placement lies in the field.
pub fn setups(start: Field, pieces: &[Piece], max: usize) -> Result<Vec<Setup>, Error> {
    start.board::<4>()?;
    let mut counts = [0; 7];
    for &p in pieces {
        counts[p as usize] += 1;
    }
    // Sub-multisets are indexed in mixed radix. Adding one `p` adds `stride[p]` to the index.
    let mut stride = [0; 7];
    let mut total = 1;
    for p in Piece::ALL {
        stride[p as usize] = total;
        total *= counts[p as usize] + 1;
    }
    let used = |idx: usize, p: Piece| idx / stride[p as usize] % (counts[p as usize] + 1);

    let mut reach: Vec<Vec<Setup>> = vec![Vec::new(); total];
    let mut seen: Vec<HashSet<Field>> = vec![HashSet::new(); total];
    reach[0].push((start, Vec::new()));
    seen[0].insert(start);

    let mut out = Vec::new();
    let mut out_seen = HashSet::new();
    for idx in 0..total {
        let source = std::mem::take(&mut reach[idx]);
        seen[idx] = HashSet::new();
        let size: usize = Piece::ALL.iter().map(|&p| used(idx, p)).sum();

        if size < max {
            for p in Piece::ALL {
                let target = idx + stride[p as usize];
                if used(idx, p) == counts[p as usize] {
                    continue;
                }
                for (field, seq) in &source {
                    let Ok(board) = field.board::<4>() else {
                        continue;
                    };
                    placements(board, p, |child| {
                        let mino = mino(child.step);
                        let mut next = *field;
                        next.put(mino.cells(), Cell::of(p))
                            .expect("placements lie in the field");
                        next.clear_rows();
                        if seen[target].insert(next) {
                            let mut seq = seq.clone();
                            seq.push(mino);
                            reach[target].push((next, seq));
                        }
                    });
                }
            }
        }

        if (1..=max).contains(&size) {
            for (field, seq) in source {
                if out_seen.insert(field) {
                    out.push((field, seq));
                }
            }
        }
    }
    Ok(out)
}

/// The piece of a movegen step, with its pivot in field coordinates.
fn mino(step: Step) -> Mino {
    let (px, py) = PIVOT[step.piece as usize][usize::from(step.rot)];
    Mino {
        piece: step.piece,
        rot: step.rot,
        col: i8::try_from(step.origin % 10).expect("column is below 10") + px,
        row: i8::try_from(step.origin / 10).expect("row is below 7") + py,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(field: &Field) -> usize {
        (0..10)
            .flat_map(|x| (0..6).map(move |y| (x, y)))
            .filter(|&(x, y)| field.get(x, y) != Cell::Empty)
            .count()
    }

    #[test]
    fn two_pieces_fill_four_or_eight_cells() {
        let found = setups(Field::default(), &[Piece::T, Piece::T], 2).expect("empty field");
        assert!(found.iter().any(|(field, _)| filled(field) == 8));
        assert!(
            found
                .iter()
                .all(|(field, _)| matches!(filled(field), 4 | 8))
        );
    }

    #[test]
    fn max_limits_the_piece_count() {
        let found =
            setups(Field::default(), &[Piece::T, Piece::T, Piece::I], 2).expect("empty field");
        assert!(found.iter().all(|(_, seq)| seq.len() <= 2));
        assert!(
            found
                .iter()
                .all(|(field, _)| matches!(filled(field), 4 | 8))
        );
        assert!(found.iter().any(|(_, seq)| seq.len() == 1));
    }

    #[test]
    fn full_row_is_cleared() {
        let mut start = Field::default();
        start
            .put([(0, 0), (1, 0), (2, 0), (3, 0)], Cell::I)
            .expect("row fits");
        start
            .put([(4, 0), (5, 0), (6, 0), (7, 0)], Cell::I)
            .expect("row fits");
        let found = setups(start, &[Piece::O], 1).expect("start fits");
        let cleared = found.iter().any(|(field, _)| {
            filled(field) == 2 && field.get(8, 0) == Cell::O && field.get(9, 0) == Cell::O
        });
        assert!(cleared);
    }
}

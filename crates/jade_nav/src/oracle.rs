//! Per-cell BFS movegen. It is the reference for faster movegen, not for play.
//!
//! Rows at or above `H` are empty sky. Every orientation starts there, in every column.
//! States and placements use the pivot as the position, so kick offsets apply to the pivot.

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::piece::kick_table;

const SKY_ROWS: usize = 24;

fn free<const H: usize>(board: Board<H>, col: i32, row: i32) -> bool {
    if !(0..10).contains(&col) || row < 0 {
        return false;
    }
    let (col, row) = (col.unsigned_abs() as usize, row.unsigned_abs() as usize);
    row >= H || board.bits() >> (row * 10 + col) & 1 == 0
}

fn fits_free<const H: usize>(board: Board<H>, mask: u64, col: i32, row: i32) -> bool {
    (0..60i32)
        .filter(|&b| mask >> b & 1 == 1)
        .all(|b| free(board, col + b % 10, row + b / 10))
}

/// Whether the piece fits with its pivot at `(col, row)`.
fn fits_pivot<const H: usize>(
    board: Board<H>,
    piece: usize,
    rot: usize,
    col: i32,
    row: i32,
) -> bool {
    let (px, py) = PIVOT[piece][rot];
    fits_free(
        board,
        MASK[piece][rot],
        col - i32::from(px),
        row - i32::from(py),
    )
}

/// Returns the pivot of every placement, one board per rotation.
///
/// A pivot is the cell at `row * 10 + col`, where the piece's base cell `(0, 0)` lies.
///
/// # Panics
///
/// Never, for the heights that `Board` accepts.
#[must_use]
pub fn placements<const H: usize>(board: Board<H>, piece: Piece) -> [Board<H>; 4] {
    let piece_index = piece as usize;
    let h = i32::try_from(H).expect("board height fits in i32");
    let mut seen = [[[false; SKY_ROWS]; 10]; 4];
    let mut queue = Vec::new();
    for rot in 0..4 {
        let py = i32::from(PIVOT[piece_index][rot].1);
        for col in 0..10 {
            if fits_pivot(board, piece_index, rot, col, h + py) {
                seen[rot][col.unsigned_abs() as usize][(h + py).unsigned_abs() as usize] = true;
                queue.push((rot, col, h + py));
            }
        }
    }

    let mut out = [0u64; 4];
    while let Some((rot, col, row)) = queue.pop() {
        let mask = MASK[piece_index][rot];
        let top = i32::try_from(mask.ilog2() / 10).expect("a mask has a cell");
        let origin_row = row - i32::from(PIVOT[piece_index][rot].1);
        if origin_row + top < h && !fits_pivot(board, piece_index, rot, col, row - 1) {
            out[rot] |= 1 << (row * 10 + col);
        }

        let mut next = vec![
            (rot, col - 1, row),
            (rot, col + 1, row),
            (rot, col, row - 1),
        ];
        if let Some(kicks) = kick_table(piece) {
            for to in (0..4).filter(|&to| to != rot) {
                let first = kicks[rot][to].iter().find(|&&(dx, dy)| {
                    let (ncol, nrow) = (col + i32::from(dx), row + i32::from(dy));
                    fits_pivot(board, piece_index, to, ncol, nrow)
                });
                if let Some(&(dx, dy)) = first {
                    next.push((to, col + i32::from(dx), row + i32::from(dy)));
                }
            }
        }

        for (nrot, ncol, nrow) in next {
            if !fits_pivot(board, piece_index, nrot, ncol, nrow) {
                continue;
            }
            let (col_index, row_index) =
                (ncol.unsigned_abs() as usize, nrow.unsigned_abs() as usize);
            if row_index >= SKY_ROWS {
                continue;
            }
            let visited = &mut seen[nrot][col_index][row_index];
            if !*visited {
                *visited = true;
                queue.push((nrot, ncol, nrow));
            }
        }
    }
    out.map(Board::from_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_board_o_rests_on_floor() {
        for (rot, placement) in placements(Board::<4>::empty(), Piece::O).iter().enumerate() {
            let (px, py) = PIVOT[Piece::O as usize][rot];
            let pivot = usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs());
            let expected: u64 = (0..9).map(|col| 1 << (pivot + col)).sum();
            assert_eq!(placement.bits(), expected);
        }
    }
}

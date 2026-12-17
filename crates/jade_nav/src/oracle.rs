//! Per-cell BFS movegen. It is the reference for faster movegen, not for play.
//!
//! Rows at or above `H` are empty sky. Every orientation starts there, in every column.
//! States and placements use the pivot as the position, so kick offsets apply to the pivot.

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::piece::kick_table;
use jade_core::spin::Spin;
use jade_core::spin::Spins;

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

/// Whether the T centre's corner at `(col, row)` counts as filled. Walls and the floor are
/// filled. The sky is empty.
fn corner<const H: usize>(board: Board<H>, col: i32, row: i32) -> bool {
    !(0..10).contains(&col) || row < 0 || !free(board, col, row)
}

/// The spin kind of a rotation that lands at pivot `(col, row)` in `rot`.
///
/// `tst` is true for the 5th kick test with `dy = -2`.
fn label<const H: usize>(
    board: Board<H>,
    piece: Piece,
    spins: Spins,
    (rot, col, row): (usize, i32, i32),
    tst: bool,
) -> Spin {
    let p = piece as usize;
    // Diagonals in the order top-left, top-right, bottom-right, bottom-left. Rotation `r`
    // faces corners `r` and `r + 1`.
    let filled =
        [(-1, 1), (1, 1), (1, -1), (-1, -1)].map(|(dx, dy)| corner(board, col + dx, row + dy));
    let corners = if piece == Piece::T && filled.iter().filter(|&&f| f).count() >= 3 {
        if tst || (filled[rot] && filled[(rot + 1) % 4]) {
            Spin::Full
        } else {
            Spin::Mini
        }
    } else {
        Spin::None
    };
    let immobile = [(-1, 0), (1, 0), (0, 1), (0, -1)]
        .iter()
        .all(|&(dx, dy)| !fits_pivot(board, p, rot, col + dx, row + dy));
    match spins {
        Spins::None => Spin::None,
        Spins::All if immobile && piece == Piece::T => corners.max(Spin::Mini),
        Spins::All if immobile && piece != Piece::O => Spin::Full,
        Spins::T | Spins::All => corners,
    }
}

/// Returns the pivot of every placement, one board per rotation.
///
/// A pivot is the cell at `row * 10 + col`, where the piece's base cell `(0, 0)` lies.
#[must_use]
pub fn placements<const H: usize>(board: Board<H>, piece: Piece) -> [Board<H>; 4] {
    let [none, mini, full] = placements_spin(board, piece, Spins::None);
    std::array::from_fn(|rot| {
        Board::from_bits(none[rot].bits() | mini[rot].bits() | full[rot].bits())
    })
}

/// `placements`, split by spin kind and indexed by `Spin as usize`.
///
/// A placement is in the set of each kind that one of its routes gives, so the sets can
/// overlap. A route that ends with a move gives no spin. Rotations with equal cells share
/// their kinds.
///
/// # Panics
///
/// Never, for the heights that `Board` accepts.
#[must_use]
pub fn placements_spin<const H: usize>(
    board: Board<H>,
    piece: Piece,
    spins: Spins,
) -> [[Board<H>; 4]; 3] {
    const MOVED: u8 = 1 << Spin::None as u8;
    let piece_index = piece as usize;
    let h = i32::try_from(H).expect("board height fits in i32");
    let mut seen = [[[false; SKY_ROWS]; 10]; 4];
    // Per state, one bit per `Spin` that some route into it gives.
    let mut kinds = [[[0u8; SKY_ROWS]; 10]; 4];
    let mut queue = Vec::new();
    for rot in 0..4 {
        let py = i32::from(PIVOT[piece_index][rot].1);
        for col in 0..10 {
            if fits_pivot(board, piece_index, rot, col, h + py) {
                let (c, r) = (
                    col.unsigned_abs() as usize,
                    (h + py).unsigned_abs() as usize,
                );
                seen[rot][c][r] = true;
                kinds[rot][c][r] |= MOVED;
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
            (rot, col - 1, row, MOVED),
            (rot, col + 1, row, MOVED),
            (rot, col, row - 1, MOVED),
        ];
        if let Some(kicks) = kick_table(piece) {
            for to in (0..4).filter(|&to| to != rot) {
                let first = kicks[rot][to].iter().position(|&(dx, dy)| {
                    let (ncol, nrow) = (col + i32::from(dx), row + i32::from(dy));
                    fits_pivot(board, piece_index, to, ncol, nrow)
                });
                if let Some(index) = first {
                    let (dx, dy) = kicks[rot][to][index];
                    let at = (to, col + i32::from(dx), row + i32::from(dy));
                    let spin = label(board, piece, spins, at, index == 4 && dy == -2);
                    next.push((at.0, at.1, at.2, 1 << spin as u8));
                }
            }
        }

        for (nrot, ncol, nrow, kind) in next {
            if !fits_pivot(board, piece_index, nrot, ncol, nrow) {
                continue;
            }
            let (col_index, row_index) =
                (ncol.unsigned_abs() as usize, nrow.unsigned_abs() as usize);
            if row_index >= SKY_ROWS {
                continue;
            }
            kinds[nrot][col_index][row_index] |= kind;
            let visited = &mut seen[nrot][col_index][row_index];
            if !*visited {
                *visited = true;
                queue.push((nrot, ncol, nrow));
            }
        }
    }

    // A kind only counts where the piece rests, and equal cells share their kinds.
    let pivot = |rot: usize| {
        let (px, py) = PIVOT[piece_index][rot];
        i32::from(py) * 10 + i32::from(px)
    };
    let mut sets = [[0u64; 4]; 3];
    for rot in 0..4 {
        let mut bits = out[rot];
        while bits != 0 {
            let at = i32::try_from(bits.trailing_zeros()).expect("bit index fits in i32");
            bits &= bits - 1;
            let origin = at - pivot(rot);
            let found = (0..4)
                .filter(|&r| MASK[piece_index][r] == MASK[piece_index][rot])
                .fold(0, |acc, r| {
                    let p = origin + pivot(r);
                    acc | kinds[r][(p % 10).unsigned_abs() as usize]
                        [(p / 10).unsigned_abs() as usize]
                });
            for (kind, set) in sets.iter_mut().enumerate() {
                if found >> kind & 1 == 1 {
                    set[rot] |= 1 << at;
                }
            }
        }
    }
    sets.map(|set| set.map(Board::from_bits))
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

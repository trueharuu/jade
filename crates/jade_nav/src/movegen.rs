//! Bit-parallel movegen. The oracle is the reference.
//!
//! States are origin bits: the bit of the piece's lowest-left cell. Origins at row `H` or
//! above are sky and are not stored. See `docs/movegen-origin.md`.

use jade_core::board::Board;
use jade_core::piece::{KICKS_I, KICKS_TJLSZ, MASK, PIVOT, Piece};

const COLUMNS: u64 = 0x3ff;

/// Free cells whose column is free from the cell up to the top of the board.
fn open<const H: usize>(board: Board<H>) -> u64 {
    let free = !board.bits();
    let mut above = COLUMNS;
    let mut out = 0;
    for row in (0..H).rev() {
        above &= free >> (10 * row) & COLUMNS;
        out |= above << (10 * row);
    }
    out
}

/// Bit offsets of the cells of a piece, relative to its origin.
fn cells(piece: usize, rot: usize) -> impl Iterator<Item = usize> {
    let mut mask = MASK[piece][rot];
    std::iter::from_fn(move || {
        (mask != 0).then(|| {
            let b = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            b
        })
    })
}

/// Rightmost column and highest row of each mask, computed at compile time.
const EXTENT: [[(usize, usize); 4]; 7] = {
    let mut out = [[(0, 0); 4]; 7];
    let (mut p, mut r) = (0, 0);
    while p < 7 {
        while r < 4 {
            let (mut mask, mut widest, mut top) = (MASK[p][r], 0, 0);
            while mask != 0 {
                let b = mask.trailing_zeros() as usize;
                if b % 10 > widest {
                    widest = b % 10;
                }
                if b / 10 > top {
                    top = b / 10;
                }
                mask &= mask - 1;
            }
            out[p][r] = (widest, top);
            r += 1;
        }
        r = 0;
        p += 1;
    }
    out
};

fn widest(piece: usize, rot: usize) -> usize {
    EXTENT[piece][rot].0
}

fn top(piece: usize, rot: usize) -> usize {
    EXTENT[piece][rot].1
}

/// Bit offset from an origin to its pivot.
fn pivot_shift(piece: usize, rot: usize) -> usize {
    let (px, py) = PIVOT[piece][rot];
    usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs())
}

fn to_pivot(origins: u64, piece: usize, rot: usize) -> u64 {
    origins << pivot_shift(piece, rot)
}

/// Origins where the piece fits. Cells at row `H` and above are sky, so they are free.
fn fit<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
    let free = !board.bits() & Board::<H>::full().bits();
    let origin_cols: u64 = (1 << (10 - widest(piece, rot))) - 1;
    (0..H).fold(0, |acc, row| {
        let fits_row = cells(piece, rot)
            .filter(|&b| row + b / 10 < H)
            .fold(origin_cols << (10 * row), |o, b| o & (free >> b));
        acc | fits_row
    })
}

/// Origins where every cell of the piece lies below row `H`.
fn inside<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
    let rows = H.saturating_sub(top(piece, rot));
    fit(board, piece, rot) & ((1 << (10 * rows)) - 1)
}

/// Bits in columns `lo..=hi` of every row from `row_lo` up to `H`.
fn block<const H: usize>(row_lo: usize, lo: usize, hi: usize) -> u64 {
    (row_lo..H).fold(0, |acc, row| {
        acc | ((1 << (hi - lo + 1)) - 1) << (10 * row + lo)
    })
}

/// Bits in columns `lo..=hi` of every row.
fn band<const H: usize>(lo: usize, hi: usize) -> u64 {
    let rows = ((1 << (10 * H)) - 1) / 0x3ff;
    (((1 << (hi - lo + 1)) - 1) << lo) * rows
}

/// Origins that a rise from the sky reaches, with an empty sky above the board.
fn sky_origins<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
    let mask = MASK[piece][rot];
    let tops = mask & !(mask >> 10);
    let open = open(board);
    let fit = fit(board, piece, rot);
    (0..H).fold(0, |acc, row| {
        let rose = cells(piece, rot)
            .filter(|&b| tops >> b & 1 == 1 && row + b / 10 < H)
            .fold(fit & (COLUMNS << (10 * row)), |o, b| o & (open >> b));
        acc | rose
    })
}

/// Origin shift of a kick: the pivot moves by `(dx, dy)`, and the pivot offset changes.
fn kick_shift(piece: usize, from: usize, to: usize, dx: i8, dy: i8) -> (i8, i8) {
    let (pxf, pyf) = PIVOT[piece][from];
    let (pxt, pyt) = PIVOT[piece][to];
    (dx + pxf - pxt, dy + pyf - pyt)
}

/// Origins that a kick reaches from a piece fully above the board.
///
/// The sky is empty, so every such piece is valid. A target origin at row `r` comes from
/// an origin at row `r - dr`, which must be at least `H`.
fn sky_kicks<const H: usize>(
    piece: usize,
    kicks: &[[&[(i8, i8)]; 4]; 4],
    fit: &[u64; 4],
) -> [u64; 4] {
    let height = i32::try_from(H).expect("height fits in i32");
    let mut seeds = [0u64; 4];
    for (from, targets) in kicks.iter().enumerate() {
        let widest = i32::try_from(widest(piece, from)).expect("column fits in i32");
        for (to, list) in targets.iter().enumerate() {
            for &(dx, dy) in *list {
                let (dc, dr) = kick_shift(piece, from, to, dx, dy);
                let (dc, dr) = (i32::from(dc), i32::from(dr));
                let row_lo = (height + dr).max(0);
                let col_lo = dc.max(0);
                let col_hi = (9 - widest + dc).min(9);
                if row_lo >= height || col_lo > col_hi {
                    continue;
                }
                let rows = usize::try_from(row_lo).expect("row is non-negative");
                let lo = usize::try_from(col_lo).expect("column is non-negative");
                let hi = usize::try_from(col_hi).expect("column is non-negative");
                seeds[to] |= block::<H>(rows, lo, hi) & fit[to];
            }
        }
    }
    seeds
}

/// Shifts origins by `(dx, dy)`. Origins whose column would leave the board are dropped.
fn step<const H: usize>(origins: u64, dx: i8, dy: i8) -> u64 {
    let dx = i32::from(dx);
    let lo = (-dx).max(0).unsigned_abs() as usize;
    let hi = 9 - dx.max(0).unsigned_abs() as usize;
    let kept = origins & band::<H>(lo, hi);
    let delta = i32::from(dy) * 10 + dx;
    if delta >= 0 {
        kept << delta.unsigned_abs()
    } else {
        kept >> delta.unsigned_abs()
    }
}

/// Returns the pivot of every placement, one board per rotation.
#[must_use]
pub fn placements<const H: usize>(board: Board<H>, piece: Piece) -> [Board<H>; 4] {
    let kicks = match piece {
        Piece::I => Some(&KICKS_I),
        Piece::O => None,
        _ => Some(&KICKS_TJLSZ),
    };
    let piece = piece as usize;
    let fit: [u64; 4] = std::array::from_fn(|rot| fit(board, piece, rot));
    let mut reach: [u64; 4] = std::array::from_fn(|rot| sky_origins(board, piece, rot));
    if let Some(kicks) = kicks {
        for (r, seed) in reach.iter_mut().zip(sky_kicks::<H>(piece, kicks, &fit)) {
            *r |= seed;
        }
    }

    loop {
        let before = reach;
        for rot in 0..4 {
            let r = reach[rot];
            let moved = step::<H>(r, -1, 0) | step::<H>(r, 1, 0) | step::<H>(r, 0, -1);
            reach[rot] |= moved & fit[rot];
        }
        if let Some(kicks) = kicks {
            for from in 0..4 {
                for to in 0..4 {
                    for &(dx, dy) in kicks[from][to] {
                        let (dc, dr) = kick_shift(piece, from, to, dx, dy);
                        reach[to] |= step::<H>(reach[from], dc, dr) & fit[to];
                    }
                }
            }
        }
        if reach == before {
            break;
        }
    }

    std::array::from_fn(|rot| {
        let placed = reach[rot] & inside::<H>(board, piece, rot) & !(fit[rot] << 10);
        to_pivot(placed, piece, rot)
    })
    .map(Board::from_bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle;

    /// Cell-by-cell reference for `sky_origins`, as pivot bits.
    fn sky_cells<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
        let mask = MASK[piece][rot];
        let cells: Vec<(usize, usize)> = (0..60)
            .filter(|&b| mask >> b & 1 == 1)
            .map(|b| (b % 10, b / 10))
            .collect();
        let mut out = 0;
        for origin_row in 0..H {
            for origin_col in 0..10 {
                if cells.iter().any(|&(c, _)| origin_col + c >= 10) {
                    continue;
                }
                let fits = cells
                    .iter()
                    .filter(|&&(_, r)| origin_row + r < H)
                    .all(|&(c, r)| !board.get(origin_col + c, origin_row + r));
                let rise = cells
                    .iter()
                    .filter(|&&(c, r)| origin_row + r < H && !cells.contains(&(c, r + 1)))
                    .all(|&(c, r)| {
                        (origin_row + r + 1..H).all(|up| !board.get(origin_col + c, up))
                    });
                if fits && rise {
                    out |= 1 << (origin_row * 10 + origin_col + pivot_shift(piece, rot));
                }
            }
        }
        out
    }

    #[test]
    fn sky_origins_match_cell_check() {
        let board = Board::<4>::from_bits(0b0000_0000_1000_0000_0111_0010_0000_0011);
        for piece in [Piece::T, Piece::I, Piece::J, Piece::S, Piece::O] {
            for rot in 0..4 {
                let p = piece as usize;
                assert_eq!(
                    to_pivot(sky_origins(board, p, rot), p, rot),
                    sky_cells(board, p, rot),
                    "{piece:?} {rot}"
                );
            }
        }
    }

    fn assert_matches_oracle<const H: usize>(bits: u64) {
        let board = Board::<H>::from_bits(bits & Board::<H>::full().bits());
        for piece in [
            Piece::T,
            Piece::I,
            Piece::J,
            Piece::L,
            Piece::O,
            Piece::S,
            Piece::Z,
        ] {
            assert_eq!(
                placements(board, piece).map(Board::bits),
                oracle::placements(board, piece).map(Board::bits),
                "{piece:?} H={H} board {:#x}",
                board.bits()
            );
        }
    }

    #[test]
    fn placements_match_oracle_on_random_boards() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..200 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            assert_matches_oracle::<4>(state);
            assert_matches_oracle::<6>(state);
        }
    }
}

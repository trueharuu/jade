//! Bit-parallel movegen. The oracle is the reference.
//!
//! Positions are pivot bits, as in `oracle`.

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

/// Pivot bits for origin bits. An origin is the bit of the piece's lowest-left cell.
fn to_pivot(origins: u64, piece: usize, rot: usize) -> u64 {
    let (px, py) = PIVOT[piece][rot];
    origins << (usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs()))
}

/// Origins where the piece fits. Origins stay in columns where no cell wraps.
fn fitting_origins<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
    let mask = MASK[piece][rot];
    let cells = || (0..60u32).filter(move |&b| mask >> b & 1 == 1);

    let widest = cells().map(|b| b % 10).max().unwrap_or(0);
    let origin_cols = band::<H>(0, 9 - widest as usize);

    let free = !board.bits() & Board::<H>::full().bits();
    cells().fold(origin_cols, |acc, b| acc & (free >> b))
}

/// Bits in columns `lo..=hi` of every row from `row_lo` up to `H`.
fn block<const H: usize>(row_lo: usize, lo: usize, hi: usize) -> u64 {
    (row_lo..H).fold(0, |acc, row| {
        acc | ((1 << (hi - lo + 1)) - 1) << (10 * row + lo)
    })
}

/// Bits in columns `lo..=hi` of every row.
fn band<const H: usize>(lo: usize, hi: usize) -> u64 {
    block::<H>(0, lo, hi)
}

/// Pivots that a kick reaches from a pose fully above the board.
///
/// The sky is empty, so every such pose is valid. A kick target at row `r` came from
/// origin row `r - dy - py`, which must be at least `H`.
fn sky_kicks<const H: usize>(
    piece: usize,
    kicks: &[[&[(i8, i8)]; 4]; 4],
    legal: &[u64; 4],
) -> [u64; 4] {
    let mut seeds = [0u64; 4];
    for from in 0..4 {
        let (px, py) = PIVOT[piece][from];
        let widest = i32::try_from(
            (0..60u32)
                .filter(|&b| MASK[piece][from] >> b & 1 == 1)
                .map(|b| b % 10)
                .max()
                .unwrap_or(0),
        )
        .expect("column fits in i32");
        for to in 0..4 {
            for &(dx, dy) in kicks[from][to] {
                let height = i32::try_from(H).expect("height fits in i32");
                let row_lo = (height + i32::from(py) + i32::from(dy)).max(0);
                let col_lo = (i32::from(px) + i32::from(dx)).max(0);
                let col_hi = (9 - widest + i32::from(px) + i32::from(dx)).min(9);
                if row_lo >= height || col_lo > col_hi {
                    continue;
                }
                let rows = usize::try_from(row_lo).expect("row is non-negative");
                let lo = usize::try_from(col_lo).expect("column is non-negative");
                let hi = usize::try_from(col_hi).expect("column is non-negative");
                seeds[to] |= block::<H>(rows, lo, hi) & legal[to];
            }
        }
    }
    seeds
}

/// Shifts pivots by `(dx, dy)`. Pivots whose column would leave the board are dropped.
fn step<const H: usize>(pivots: u64, dx: i8, dy: i8) -> u64 {
    let dx = i32::from(dx);
    let lo = (-dx).max(0).unsigned_abs() as usize;
    let hi = 9 - dx.max(0).unsigned_abs() as usize;
    let kept = pivots & band::<H>(lo, hi);
    let delta = i32::from(dy) * 10 + dx;
    if delta >= 0 {
        kept << delta.unsigned_abs()
    } else {
        kept >> delta.unsigned_abs()
    }
}

/// Pivots where `piece` in orientation `rot` enters from the sky, with an empty sky above the board.
#[must_use]
pub fn sky_entries<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
    let mask = MASK[piece][rot];
    let tops = mask & !(mask >> 10);
    let open = open(board);
    let origins = (0..60u32)
        .filter(|&b| tops >> b & 1 == 1)
        .fold(fitting_origins(board, piece, rot), |acc, b| {
            acc & (open >> b)
        });
    to_pivot(origins, piece, rot)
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
    let legal: [u64; 4] =
        std::array::from_fn(|rot| to_pivot(fitting_origins(board, piece, rot), piece, rot));
    let mut reach: [u64; 4] = std::array::from_fn(|rot| sky_entries(board, piece, rot));
    if let Some(kicks) = kicks {
        for (r, seed) in reach.iter_mut().zip(sky_kicks::<H>(piece, kicks, &legal)) {
            *r |= seed;
        }
    }

    loop {
        let before = reach;
        for rot in 0..4 {
            let r = reach[rot];
            let moved = step::<H>(r, -1, 0) | step::<H>(r, 1, 0) | step::<H>(r, 0, -1);
            reach[rot] |= moved & legal[rot];
        }
        if let Some(kicks) = kicks {
            for from in 0..4 {
                for to in 0..4 {
                    for &(dx, dy) in kicks[from][to] {
                        reach[to] |= step::<H>(reach[from], dx, dy) & legal[to];
                    }
                }
            }
        }
        if reach == before {
            break;
        }
    }

    std::array::from_fn(|rot| reach[rot] & !(legal[rot] << 10)).map(Board::from_bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle;

    /// Cell-by-cell reference for `sky_entries`. Origins run over the board, so no index is negative.
    fn entry_cells<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
        let mask = MASK[piece][rot];
        let (px, py) = PIVOT[piece][rot];
        let offset = usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs());
        let cells: Vec<(usize, usize)> = (0..60)
            .filter(|&b| mask >> b & 1 == 1)
            .map(|b| (b % 10, b / 10))
            .collect();
        let mut out = 0;
        for origin_row in 0..H {
            for origin_col in 0..10 {
                let inside = cells.iter().all(|&(c, r)| {
                    origin_col + c < 10
                        && origin_row + r < H
                        && !board.get(origin_col + c, origin_row + r)
                });
                if !inside {
                    continue;
                }
                let sky = cells
                    .iter()
                    .filter(|&&(c, r)| !cells.contains(&(c, r + 1)))
                    .all(|&(c, r)| {
                        (origin_row + r + 1..H).all(|up| !board.get(origin_col + c, up))
                    });
                if sky {
                    out |= 1 << (origin_row * 10 + origin_col + offset);
                }
            }
        }
        out
    }

    #[test]
    fn sky_entries_match_cell_check() {
        let board = Board::<4>::from_bits(0b0000_0000_1000_0000_0111_0010_0000_0011);
        for piece in [Piece::T, Piece::I, Piece::J, Piece::S, Piece::O] {
            for rot in 0..4 {
                assert_eq!(
                    sky_entries(board, piece as usize, rot),
                    entry_cells(board, piece as usize, rot),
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

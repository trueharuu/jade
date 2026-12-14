//! Bit-parallel movegen. The oracle is the reference.
//!
//! States are origin bits: the bit of the piece's lowest-left cell. Origins at row `H` or
//! above are sky and are not stored. See `docs/movegen-origin.md`.

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::piece::kick_table;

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

/// Bit offsets of the four cells of each piece and rotation, relative to its origin.
const CELLS: [[[usize; 4]; 4]; 7] = {
    let mut out = [[[0; 4]; 4]; 7];
    let mut piece = 0;
    while piece < 7 {
        let mut rot = 0;
        while rot < 4 {
            let mut mask = MASK[piece][rot];
            let mut i = 0;
            while mask != 0 {
                out[piece][rot][i] = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                i += 1;
            }
            rot += 1;
        }
        piece += 1;
    }
    out
};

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
    let free = !board.bits();
    let sky = sky_rows::<H>();
    CELLS[piece][rot]
        .iter()
        .fold(band::<H>(0, 9 - widest(piece, rot)), |o, &b| {
            o & ((free >> b) | sky[b / 10])
        })
}

/// Per cell row `r`, the origin bits that are sky for a cell in row `r`.
///
/// A cell in row `r` is sky for origin rows at or above `H - r`. Piece cells use rows `0..4`.
const fn sky_rows<const H: usize>() -> [u64; 4] {
    let mut out = [0; 4];
    let mut r = 0;
    while r < 4 {
        out[r] = !((1 << (10 * (H - r))) - 1);
        r += 1;
    }
    out
}

/// Origins where every cell of the piece lies below row `H`.
fn inside<const H: usize>(board: Board<H>, piece: usize, rot: usize) -> u64 {
    let rows = H.saturating_sub(top(piece, rot));
    fit(board, piece, rot) & ((1 << (10 * rows)) - 1)
}

/// Origins in the board whose kick `(dc, dr)` lands above the board, for target rotation `to`.
/// These origins can only land in the sky, which is always free.
fn sky_landing<const H: usize>(piece: usize, to: usize, dc: i8, dr: i8) -> u64 {
    let drop = i32::from(dr);
    if drop <= 0 {
        return 0;
    }
    let shift = i32::from(dc);
    let lo = (-shift).max(0);
    let hi = (9 - i32::try_from(widest(piece, to)).expect("column fits in i32") - shift).min(9);
    if lo > hi {
        return 0;
    }
    let row_lo = usize::try_from(i32::try_from(H).expect("height fits in i32") - drop)
        .expect("row is non-negative");
    let lo = usize::try_from(lo).expect("column is non-negative");
    let hi = usize::try_from(hi).expect("column is non-negative");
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
        let rose = CELLS[piece][rot]
            .iter()
            .filter(|&&b| tops >> b & 1 == 1 && row + b / 10 < H)
            .fold(fit & (COLUMNS << (10 * row)), |o, &b| o & (open >> b));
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
    // Three sky rows of ten columns each. No kick drops more than three rows.
    const ROWS: u64 = 0x10_0401;
    let height = i32::try_from(H).expect("height fits in i32");
    let mut seeds = [0u64; 4];
    for (from, targets) in kicks.iter().enumerate() {
        let from_cols = (1u64 << (10 - widest(piece, from))) - 1;
        for (to, list) in targets.iter().enumerate() {
            let to_max = 9 - i32::try_from(widest(piece, to)).expect("column fits in i32");
            let mut pending = from_cols * ROWS;
            for &(dx, dy) in *list {
                let (dc, dr) = kick_shift(piece, from, to, dx, dy);
                let (lo, hi) = (i32::from(-dc).max(0), (to_max - i32::from(dc)).min(9));
                if lo > hi {
                    continue;
                }
                let cols = ((1u64 << (hi + 1)) - (1 << lo)) * ROWS;
                let live = pending & cols;
                let below = (1u64 << (10 * -i32::from(dr).min(0))) - 1;
                let shift = 10 * (height + i32::from(dr)) + i32::from(dc);
                let board = live & below;
                let landed = if board == 0 {
                    0
                } else {
                    (board << shift) & fit[to]
                };
                seeds[to] |= landed;
                let back = if landed == 0 { 0 } else { landed >> shift };
                pending &= !((live & !below) | back);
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
    let kicks = kick_table(piece);
    // O has one shape, so its four rotations share one search.
    let rots = if piece == Piece::O { 1 } else { 4 };
    let piece = piece as usize;
    let fit: [u64; 4] = std::array::from_fn(|rot| fit(board, piece, rot.min(rots - 1)));
    let mut reach: [u64; 4] =
        std::array::from_fn(|rot| sky_origins(board, piece, rot.min(rots - 1)));
    if let Some(kicks) = kicks {
        for (r, seed) in reach.iter_mut().zip(sky_kicks::<H>(piece, kicks, &fit)) {
            *r |= seed;
        }
    }

    let want: [u64; 4] = std::array::from_fn(|rot| {
        let src = rot.min(rots - 1);
        inside::<H>(board, piece, src) & !(fit[src] << 10)
    });

    // Only origins reached in the last pass can reach new origins.
    let mut frontier = reach;
    while frontier != [0; 4] && (0..4).any(|rot| reach[rot] & want[rot] != want[rot]) {
        let mut next = [0; 4];
        for rot in 0..rots {
            let r = frontier[rot];
            let moved = step::<H>(r, -1, 0) | step::<H>(r, 1, 0) | step::<H>(r, 0, -1);
            next[rot] = moved & fit[rot];
        }
        if let Some(kicks) = kicks {
            for from in 0..4 {
                if frontier[from] == 0 {
                    continue;
                }
                for to in 0..4 {
                    let mut pending = frontier[from];
                    for &(dx, dy) in kicks[from][to] {
                        if pending == 0 {
                            break;
                        }
                        let (dc, dr) = kick_shift(piece, from, to, dx, dy);
                        let landed = step::<H>(pending, dc, dr) & fit[to];
                        next[to] |= landed;
                        pending &= !step::<H>(landed, -dc, -dr);
                        pending &= !sky_landing::<H>(piece, to, dc, dr);
                    }
                }
            }
        }
        for rot in 0..4 {
            next[rot] &= !reach[rot];
            reach[rot] |= next[rot];
        }
        frontier = next;
    }

    std::array::from_fn(|rot| {
        let src = rot.min(rots - 1);
        let placed = reach[src] & want[src];
        to_pivot(placed, piece, rot)
    })
    .map(Board::from_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

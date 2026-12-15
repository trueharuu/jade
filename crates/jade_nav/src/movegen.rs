//! Bit-parallel movegen. The oracle is the reference.
//!
//! States are origin bits: the bit of the piece's lowest-left cell. Origins at row `H` or
//! above are sky and are not stored. See `docs/movegen-origin.md`.
//!
//! Every helper works on `N` boards at once. Lane `i` holds board `i`. Lanes never
//! interact, so one lane computes the same result as a single board.

use std::simd::Simd;
use std::simd::num::SimdUint;

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::piece::kick_table;

const COLUMNS: u64 = 0x3ff;

/// Free cells whose column is free from the cell up to the top of the board.
fn open<const H: usize, const N: usize>(board: Simd<u64, N>) -> Simd<u64, N> {
    let free = !board;
    let mut above = Simd::splat(COLUMNS);
    let mut out = Simd::splat(0);
    for row in (0..H).rev() {
        above &= (free >> Simd::splat(10 * row as u64)) & Simd::splat(COLUMNS);
        out |= above << Simd::splat(10 * row as u64);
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

fn to_pivot<const N: usize>(origins: Simd<u64, N>, piece: usize, rot: usize) -> Simd<u64, N> {
    origins << Simd::splat(pivot_shift(piece, rot) as u64)
}

/// Origins where the piece fits. Cells at row `H` and above are sky, so they are free.
fn fit<const H: usize, const N: usize>(
    board: Simd<u64, N>,
    piece: usize,
    rot: usize,
) -> Simd<u64, N> {
    let free = !board;
    let sky = sky_rows::<H>();
    CELLS[piece][rot].iter().fold(
        Simd::splat(band::<H>(0, 9 - widest(piece, rot))),
        |o, &b| o & ((free >> Simd::splat(b as u64)) | Simd::splat(sky[b / 10])),
    )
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
fn inside<const H: usize, const N: usize>(
    board: Simd<u64, N>,
    piece: usize,
    rot: usize,
) -> Simd<u64, N> {
    let rows = H.saturating_sub(top(piece, rot));
    fit::<H, N>(board, piece, rot) & Simd::splat((1 << (10 * rows)) - 1)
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
fn sky_origins<const H: usize, const N: usize>(
    open: Simd<u64, N>,
    fit: Simd<u64, N>,
    piece: usize,
    rot: usize,
) -> Simd<u64, N> {
    let mask = MASK[piece][rot];
    let tops = mask & !(mask >> 10);
    let sky = sky_rows::<H>();
    CELLS[piece][rot]
        .iter()
        .filter(|&&b| tops >> b & 1 == 1)
        .fold(fit, |o, &b| {
            o & ((open >> Simd::splat(b as u64)) | Simd::splat(sky[b / 10]))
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
fn sky_kicks<const H: usize, const N: usize, const P: usize>(
    kicks: &[[&[(i8, i8)]; 4]; 4],
    fit: &[Simd<u64, N>; 4],
) -> [Simd<u64, N>; 4] {
    // Three sky rows of ten columns each. No kick drops more than three rows.
    const ROWS: u64 = 0x10_0401;
    let piece = P;
    let height = i32::try_from(H).expect("height fits in i32");
    let mut seeds = [Simd::splat(0); 4];
    for (from, targets) in kicks.iter().enumerate() {
        let from_cols = (1u64 << (10 - widest(piece, from))) - 1;
        for (to, list) in targets.iter().enumerate() {
            let to_max = 9 - i32::try_from(widest(piece, to)).expect("column fits in i32");
            let mut pending = Simd::splat(from_cols * ROWS);
            for &(dx, dy) in *list {
                let (dc, dr) = kick_shift(piece, from, to, dx, dy);
                let (lo, hi) = (i32::from(-dc).max(0), (to_max - i32::from(dc)).min(9));
                if lo > hi {
                    continue;
                }
                let cols = Simd::splat(((1u64 << (hi + 1)) - (1 << lo)) * ROWS);
                let live = pending & cols;
                let below = (1u64 << (10 * -i32::from(dr).min(0))) - 1;
                let shift = Simd::splat(
                    u64::try_from(10 * (height + i32::from(dr)) + i32::from(dc))
                        .expect("shift is non-negative"),
                );
                let landed = ((live & Simd::splat(below)) << shift) & fit[to];
                seeds[to] |= landed;
                let back = landed >> shift;
                pending &= !((live & Simd::splat(!below)) | back);
            }
        }
    }
    seeds
}

/// Shifts origins by `(dx, dy)`. Origins whose column would leave the board are dropped.
fn step<const H: usize, const N: usize>(origins: Simd<u64, N>, dx: i8, dy: i8) -> Simd<u64, N> {
    let dx = i32::from(dx);
    let lo = (-dx).max(0).unsigned_abs() as usize;
    let hi = 9 - dx.max(0).unsigned_abs() as usize;
    let kept = origins & Simd::splat(band::<H>(lo, hi));
    let delta = i32::from(dy) * 10 + dx;
    let amount = Simd::splat(u64::from(delta.unsigned_abs()));
    if delta >= 0 {
        kept << amount
    } else {
        kept >> amount
    }
}

/// Returns the pivot bits of every placement, one lane per board, one array per rotation.
fn placements_lanes<const H: usize, const N: usize>(
    boards: Simd<u64, N>,
    piece: Piece,
) -> [Simd<u64, N>; 4] {
    match piece {
        Piece::T => lanes::<H, N, { Piece::T as usize }>(boards, piece),
        Piece::I => lanes::<H, N, { Piece::I as usize }>(boards, piece),
        Piece::J => lanes::<H, N, { Piece::J as usize }>(boards, piece),
        Piece::L => lanes::<H, N, { Piece::L as usize }>(boards, piece),
        Piece::O => lanes::<H, N, { Piece::O as usize }>(boards, piece),
        Piece::S => lanes::<H, N, { Piece::S as usize }>(boards, piece),
        Piece::Z => lanes::<H, N, { Piece::Z as usize }>(boards, piece),
    }
}

fn lanes<const H: usize, const N: usize, const P: usize>(
    boards: Simd<u64, N>,
    piece: Piece,
) -> [Simd<u64, N>; 4] {
    let kicks = kick_table(piece);
    // O has one shape, so its four rotations share one search.
    let rots = if piece == Piece::O { 1 } else { 4 };
    let piece = P;
    let fit: [Simd<u64, N>; 4] =
        std::array::from_fn(|rot| fit::<H, N>(boards, piece, rot.min(rots - 1)));
    let open = open::<H, N>(boards);
    let mut reach: [Simd<u64, N>; 4] = std::array::from_fn(|rot| {
        let src = rot.min(rots - 1);
        sky_origins::<H, N>(open, fit[src], piece, src)
    });
    if let Some(kicks) = kicks {
        for (r, seed) in reach.iter_mut().zip(sky_kicks::<H, N, P>(kicks, &fit)) {
            *r |= seed;
        }
    }

    let want: [Simd<u64, N>; 4] = std::array::from_fn(|rot| {
        let src = rot.min(rots - 1);
        inside::<H, N>(boards, piece, src) & !(fit[src] << Simd::splat(10))
    });

    // Only origins reached in the last pass can reach new origins.
    let mut frontier = reach;
    while frontier.iter().any(|f| f.reduce_or() != 0)
        && (0..4).any(|rot| ((reach[rot] & want[rot]) ^ want[rot]).reduce_or() != 0)
    {
        let mut next = [Simd::splat(0); 4];
        let mut grown = frontier;
        for rot in 0..rots {
            let mut work = frontier[rot];
            loop {
                let moved = step::<H, N>(work, -1, 0)
                    | step::<H, N>(work, 1, 0)
                    | step::<H, N>(work, 0, -1);
                let fresh = moved & fit[rot] & !reach[rot];
                if fresh.reduce_or() == 0 {
                    break;
                }
                reach[rot] |= fresh;
                grown[rot] |= fresh;
                work = fresh;
            }
        }
        if let Some(kicks) = kicks {
            for from in 0..4 {
                if grown[from].reduce_or() == 0 {
                    continue;
                }
                for to in 0..4 {
                    let mut pending = grown[from];
                    for &(dx, dy) in kicks[from][to] {
                        if pending.reduce_or() == 0 {
                            break;
                        }
                        let (dc, dr) = kick_shift(piece, from, to, dx, dy);
                        let landed = step::<H, N>(pending, dc, dr) & fit[to];
                        next[to] |= landed;
                        pending &= !step::<H, N>(landed, -dc, -dr);
                        pending &= Simd::splat(!sky_landing::<H>(piece, to, dc, dr));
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
        to_pivot(reach[src] & want[src], piece, rot)
    })
}

/// Rotation-lane search for one board. Lane `r` holds rotation `r`. Test-only until measured.
#[cfg(test)]
fn rotations<const H: usize, const P: usize>(board: u64, piece: Piece) -> [u64; 4] {
    let board = Simd::<u64, 1>::splat(board);
    let last = if piece == Piece::O { 0 } else { 3 };
    let src = |rot: usize| rot.min(last);
    let kicks = kick_table(piece);
    let open = open::<H, 1>(board);
    let fit1: [Simd<u64, 1>; 4] = std::array::from_fn(|rot| fit::<H, 1>(board, P, src(rot)));
    let fit = Simd::<u64, 4>::from_array(fit1.map(|f| f[0]));
    let want1: [Simd<u64, 1>; 4] = std::array::from_fn(|rot| {
        inside::<H, 1>(board, P, src(rot)) & !(fit1[src(rot)] << Simd::splat(10))
    });
    let want = Simd::<u64, 4>::from_array(want1.map(|w| w[0]));

    let mut reach = Simd::<u64, 4>::from_array(std::array::from_fn(|rot| {
        sky_origins::<H, 1>(open, fit1[src(rot)], P, src(rot))[0]
    }));
    if let Some(kicks) = kicks {
        reach |= Simd::from_array(sky_kicks::<H, 1, P>(kicks, &fit1).map(|s| s[0]));
    }

    let mut frontier = reach;
    while frontier.reduce_or() != 0 && ((reach & want) ^ want).reduce_or() != 0 {
        let mut grown = frontier;
        let mut work = frontier;
        loop {
            let moved =
                step::<H, 4>(work, -1, 0) | step::<H, 4>(work, 1, 0) | step::<H, 4>(work, 0, -1);
            let fresh = moved & fit & !reach;
            if fresh.reduce_or() == 0 {
                break;
            }
            reach |= fresh;
            grown |= fresh;
            work = fresh;
        }

        let grown = grown.to_array();
        let mut next = [0; 4];
        if let Some(kicks) = kicks {
            for from in 0..4 {
                for to in 0..4 {
                    let mut pending = Simd::<u64, 1>::splat(grown[from]);
                    for &(dx, dy) in kicks[from][to] {
                        if pending[0] == 0 {
                            break;
                        }
                        let (dc, dr) = kick_shift(P, from, to, dx, dy);
                        let landed = step::<H, 1>(pending, dc, dr) & fit1[to];
                        next[to] |= landed[0];
                        pending &= !step::<H, 1>(landed, -dc, -dr);
                        pending &= Simd::splat(!sky_landing::<H>(P, to, dc, dr));
                    }
                }
            }
        }
        let next = Simd::<u64, 4>::from_array(next) & !reach;
        reach |= next;
        frontier = next;
    }

    let reach = reach.to_array();
    let want = want.to_array();
    std::array::from_fn(|rot| {
        let s = src(rot);
        to_pivot(Simd::<u64, 1>::splat(reach[s] & want[s]), P, rot)[0]
    })
}

#[cfg(test)]
mod rotation_lane_tests {
    use super::*;

    fn check<const H: usize, const P: usize>(bits: u64, piece: Piece) {
        let expect = placements(Board::<H>::from_bits(bits), piece).map(Board::bits);
        assert_eq!(
            rotations::<H, P>(bits, piece),
            expect,
            "{piece:?} {bits:#x}"
        );
    }

    #[test]
    fn rotations_match_placements() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        for _ in 0..500 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let bits = seed & (seed >> 2);
            let (b4, b6) = (bits & ((1 << 40) - 1), bits & ((1 << 60) - 1));
            check::<4, { Piece::T as usize }>(b4, Piece::T);
            check::<4, { Piece::I as usize }>(b4, Piece::I);
            check::<4, { Piece::J as usize }>(b4, Piece::J);
            check::<4, { Piece::L as usize }>(b4, Piece::L);
            check::<4, { Piece::O as usize }>(b4, Piece::O);
            check::<4, { Piece::S as usize }>(b4, Piece::S);
            check::<4, { Piece::Z as usize }>(b4, Piece::Z);
            check::<6, { Piece::T as usize }>(b6, Piece::T);
            check::<6, { Piece::I as usize }>(b6, Piece::I);
            check::<6, { Piece::J as usize }>(b6, Piece::J);
            check::<6, { Piece::L as usize }>(b6, Piece::L);
            check::<6, { Piece::O as usize }>(b6, Piece::O);
            check::<6, { Piece::S as usize }>(b6, Piece::S);
            check::<6, { Piece::Z as usize }>(b6, Piece::Z);
        }
    }
}

/// Returns the pivot of every placement, one board per rotation.
#[must_use]
pub fn placements<const H: usize>(board: Board<H>, piece: Piece) -> [Board<H>; 4] {
    placements_lanes::<H, 1>(Simd::splat(board.bits()), piece)
        .map(|rot| Board::from_bits(rot.to_array()[0]))
}

/// `placements` for four boards at once.
#[must_use]
pub fn placements_x4<const H: usize>(boards: [Board<H>; 4], piece: Piece) -> [[Board<H>; 4]; 4] {
    let lanes = placements_lanes::<H, 4>(Simd::from_array(boards.map(Board::bits)), piece)
        .map(Simd::to_array);
    std::array::from_fn(|lane| std::array::from_fn(|rot| Board::from_bits(lanes[rot][lane])))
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
    fn placements_x4_matches_single() {
        let boards = [
            Board::<4>::from_bits(0b0000_0000_1000_0000_0111_0010_0000_0011),
            Board::<4>::empty(),
            Board::<4>::from_bits(0b0000_0000_0000_0000_1111_0111_1111_1110),
            Board::<4>::from_bits(0b0000_0000_0010_0000_0000_0110_0000_0000),
        ];
        for piece in [
            Piece::T,
            Piece::I,
            Piece::J,
            Piece::L,
            Piece::O,
            Piece::S,
            Piece::Z,
        ] {
            let batch = placements_x4(boards, piece);
            for (lane, &board) in boards.iter().enumerate() {
                assert_eq!(
                    batch[lane],
                    placements(board, piece),
                    "{piece:?} lane {lane}"
                );
            }
        }
    }

    #[test]
    fn sky_origins_match_cell_check() {
        let board = Board::<4>::from_bits(0b0000_0000_1000_0000_0111_0010_0000_0011);
        for piece in [Piece::T, Piece::I, Piece::J, Piece::S, Piece::O] {
            for rot in 0..4 {
                let p = piece as usize;
                let bits = Simd::splat(board.bits());
                let lanes =
                    sky_origins::<4, 1>(open::<4, 1>(bits), fit::<4, 1>(bits, p, rot), p, rot);
                assert_eq!(
                    to_pivot(lanes, p, rot).to_array()[0],
                    sky_cells(board, p, rot),
                    "{piece:?} {rot}"
                );
            }
        }
    }
}

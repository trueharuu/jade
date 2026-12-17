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
use jade_core::spin::Spins;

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
fn sky_kicks<const H: usize, const N: usize, const P: usize, const SPIN: bool>(
    kicks: &[[&[(i8, i8)]; 4]; 4],
    fit: &[Simd<u64, N>; 4],
    plain: &mut [Simd<u64, N>; 4],
    tst: &mut [Simd<u64, N>; 4],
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
            for (index, &(dx, dy)) in list.iter().enumerate() {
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
                if SPIN {
                    if P == Piece::T as usize && index == 4 && dy == -2 {
                        tst[to] |= landed;
                    } else {
                        plain[to] |= landed;
                    }
                }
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
    let found = search::<H, N, P, false>(boards, piece);
    let rots = if piece == Piece::O { 1 } else { 4 };
    std::array::from_fn(|rot| {
        let src = rot.min(rots - 1);
        to_pivot(found.reach[src] & found.want[src], P, rot)
    })
}

/// Origin sets of one search, indexed by rotation. O fills index 0 only.
struct Search<const N: usize> {
    reach: [Simd<u64, N>; 4],
    want: [Simd<u64, N>; 4],
    fit: [Simd<u64, N>; 4],
    /// Origins that a move or a drop from the sky reaches. Empty unless `SPIN`.
    stepped: [Simd<u64, N>; 4],
    /// Origins that a kick reaches, except TST kicks. Empty unless `SPIN`.
    plain: [Simd<u64, N>; 4],
    /// Origins that a T lands on by the 5th kick test with `dy = -2`. Empty unless `SPIN`.
    tst: [Simd<u64, N>; 4],
}

fn search<const H: usize, const N: usize, const P: usize, const SPIN: bool>(
    boards: Simd<u64, N>,
    piece: Piece,
) -> Search<N> {
    let kicks = kick_table(piece);
    let mut plain = [Simd::splat(0); 4];
    let mut tst = [Simd::splat(0); 4];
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
    // A drop from the sky ends with a move.
    let mut stepped = if SPIN { reach } else { [Simd::splat(0); 4] };
    if let Some(kicks) = kicks {
        for (rot, seed) in sky_kicks::<H, N, P, SPIN>(kicks, &fit, &mut plain, &mut tst)
            .into_iter()
            .enumerate()
        {
            reach[rot] |= seed;
        }
    }

    let want: [Simd<u64, N>; 4] = std::array::from_fn(|rot| {
        let src = rot.min(rots - 1);
        inside::<H, N>(boards, piece, src) & !(fit[src] << Simd::splat(10))
    });

    // Only origins reached in the last pass can reach new origins. With `SPIN`, a rotation
    // into an origin already reached still counts, so the search runs to the end.
    let mut frontier = reach;
    while frontier.iter().any(|f| f.reduce_or() != 0)
        && (SPIN || (0..4).any(|rot| ((reach[rot] & want[rot]) ^ want[rot]).reduce_or() != 0))
    {
        let mut next = [Simd::splat(0); 4];
        let mut grown = frontier;
        for rot in 0..rots {
            let mut work = frontier[rot];
            loop {
                let moved = step::<H, N>(work, -1, 0)
                    | step::<H, N>(work, 1, 0)
                    | step::<H, N>(work, 0, -1);
                if SPIN {
                    stepped[rot] |= moved & fit[rot];
                }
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
                    for (index, &(dx, dy)) in kicks[from][to].iter().enumerate() {
                        if pending.reduce_or() == 0 {
                            break;
                        }
                        let (dc, dr) = kick_shift(piece, from, to, dx, dy);
                        let landed = step::<H, N>(pending, dc, dr) & fit[to];
                        next[to] |= landed;
                        if SPIN {
                            if P == Piece::T as usize && index == 4 && dy == -2 {
                                tst[to] |= landed;
                            } else {
                                plain[to] |= landed;
                            }
                        }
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

    Search {
        reach,
        want,
        fit,
        stepped,
        plain,
        tst,
    }
}

/// Returns the pivot of every placement, one board per rotation.
#[must_use]
pub fn placements<const H: usize>(board: Board<H>, piece: Piece) -> [Board<H>; 4] {
    placements_lanes::<H, 1>(Simd::splat(board.bits()), piece)
        .map(|rot| Board::from_bits(rot.to_array()[0]))
}

/// Pivot bits whose T corner at `(dx, dy)` is filled. Walls and the floor are filled. The
/// sky is empty.
fn corner<const H: usize>(board: u64, dx: i32, dy: i32) -> u64 {
    let shift = dx + 10 * dy;
    let moved = if shift >= 0 {
        board >> shift
    } else {
        board << -shift
    };
    let wall = match dx {
        -1 => band::<H>(0, 0),
        1 => band::<H>(9, 9),
        _ => 0,
    };
    let floor = if dy < 0 { COLUMNS } else { 0 };
    (moved | wall | floor) & band::<H>(0, 9)
}

/// None, mini and full origins of one rotation, before rotations with equal cells merge.
fn labels<const H: usize>(
    board: u64,
    found: &Search<1>,
    piece: Piece,
    spins: Spins,
    rot: usize,
) -> [u64; 3] {
    let lane = |s: Simd<u64, 1>| s.to_array()[0];
    let p = piece as usize;
    let placed = lane(found.reach[rot] & found.want[rot]);
    let (stepped, plain, tst) = (
        placed & lane(found.stepped[rot]),
        placed & lane(found.plain[rot]),
        placed & lane(found.tst[rot]),
    );
    let up_free = CELLS[p][rot].iter().fold(!0, |o, &b| {
        // Origins whose cell above lies in the sky. A shift alone loses bits past 63.
        let sky = !((1u64 << (10 * (H - (b / 10 + 1)))) - 1);
        o & ((!board >> (b + 10)) | sky)
    });
    let mobile = lane(step::<H, 1>(found.fit[rot], 1, 0) | step::<H, 1>(found.fit[rot], -1, 0));
    let immobile = if spins == Spins::All {
        !mobile & !up_free
    } else {
        0
    };
    let rotated = plain | tst;
    if piece != Piece::T {
        return [stepped | (rotated & !immobile), 0, rotated & immobile];
    }
    // Top-left, top-right, bottom-right, bottom-left. Rotation `r` faces corners `r` and
    // `r + 1`. Corners are in pivot space, so they shift down to origins.
    let shift = pivot_shift(p, rot);
    let c =
        [(-1, 1), (1, 1), (1, -1), (-1, -1)].map(|(dx, dy)| corner::<H>(board, dx, dy) >> shift);
    let three = (c[0] & c[1] & (c[2] | c[3])) | (c[2] & c[3] & (c[0] | c[1]));
    let front = c[rot] & c[(rot + 1) % 4];
    [
        stepped | (rotated & !three & !immobile),
        (plain & three & !front) | (rotated & !three & immobile),
        (plain & three & front) | (tst & three),
    ]
}

fn search_spin<const H: usize>(board: Simd<u64, 1>, piece: Piece) -> Search<1> {
    match piece {
        Piece::T => search::<H, 1, { Piece::T as usize }, true>(board, piece),
        Piece::I => search::<H, 1, { Piece::I as usize }, true>(board, piece),
        Piece::J => search::<H, 1, { Piece::J as usize }, true>(board, piece),
        Piece::L => search::<H, 1, { Piece::L as usize }, true>(board, piece),
        Piece::O => search::<H, 1, { Piece::O as usize }, true>(board, piece),
        Piece::S => search::<H, 1, { Piece::S as usize }, true>(board, piece),
        Piece::Z => search::<H, 1, { Piece::Z as usize }, true>(board, piece),
    }
}

/// `placements`, split by spin kind and indexed by `Spin as usize`. A placement is in the set
/// of each kind that one of its routes gives, so the sets can overlap. Rotations with equal
/// cells share their kinds. See `docs/spins.md`.
#[must_use]
pub fn placements_spin<const H: usize>(
    board: Board<H>,
    piece: Piece,
    spins: Spins,
) -> [[Board<H>; 4]; 3] {
    let empty = [Board::empty(); 4];
    // Only T spins under `Spins::T`, so other pieces skip the slower spin search.
    if spins == Spins::None || piece == Piece::O || (spins == Spins::T && piece != Piece::T) {
        return [placements(board, piece), empty, empty];
    }
    let found = search_spin::<H>(Simd::splat(board.bits()), piece);
    let p = piece as usize;
    let each: [[u64; 3]; 4] =
        std::array::from_fn(|rot| labels::<H>(board.bits(), &found, piece, spins, rot));
    let mut sets = [[Board::empty(); 4]; 3];
    for rot in 0..4 {
        let placed = (found.reach[rot] & found.want[rot]).to_array()[0];
        let shift = pivot_shift(p, rot);
        for (kind, set) in sets.iter_mut().enumerate() {
            let bits = (0..4)
                .filter(|&r| MASK[p][r] == MASK[p][rot])
                .fold(0, |acc, r| acc | each[r][kind]);
            set[rot] = Board::from_bits((placed & bits) << shift);
        }
    }
    sets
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

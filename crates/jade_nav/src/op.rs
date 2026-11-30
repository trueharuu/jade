//! Low-level operators.

use jade_core::board::Board;
use jade_core::data::CELLS;
use jade_core::data::KICKS_I;
use jade_core::data::KICKS_TJLSZ;
use jade_core::header::LINES;
use jade_core::header::MASK;
use jade_core::header::PLAY_LINES;
use jade_core::header::WIDTH;
use jade_core::header::col_mask;
use jade_core::header::dx_mask;
use jade_core::header::rows_below;
use jade_core::piece::Piece;
use jade_core::placement::Move;
use jade_core::rot_idx;
use jade_core::rotation::Rotation;
use jade_core::spin::Spin;

/// Static origin bounds for the three non-origin cells of each rotation.
const VALID: [[u128; Rotation::NB]; Piece::NB] = {
    let mut out = [[0u128; Rotation::NB]; Piece::NB];
    let mut p = 0usize;
    while p < Piece::NB {
        let mut r = 0usize;
        while r < Rotation::NB {
            let mut valid = MASK;
            let mut i = 0usize;
            while i < 3 {
                let cx = CELLS[p][r][i].0 as i32;
                let cy = CELLS[p][r][i].1 as i32;
                valid &= dx_mask(-cx);
                if cy <= 0 {
                    valid &= MASK & !rows_below(-cy);
                }
                i += 1;
            }
            out[p][r] = valid;
            r += 1;
        }
        p += 1;
    }
    out
};

/// Check placement.
#[inline]
#[must_use]
pub const fn check<const P: Piece>(
    usable: &[Board; Rotation::NB],
    x: i32,
    y: i32,
    r: usize,
) -> bool {
    // canonicalize the position and rotation
    let (dx, dy) = P.canonical_offset(rot_idx!(r));
    let r = P.canonical_rotation(rot_idx!(r)) as usize;
    let ox = x - dx;
    let oy = y - dy;
    if ox < 0 || ox >= WIDTH || oy < 0 || oy >= LINES {
        return false;
    }

    usable[r].get(ox, oy)
}

/// Returns origin positions where the `I`-th mino of `(P, R)` can be placed
/// safely.
#[inline]
#[must_use]
pub fn usable_cell<const P: Piece, const R: Rotation, const I: usize>(
    b: &Board,
    nb: &Board,
) -> Board {
    let cx = i32::from(CELLS[P as usize][R as usize][I].0);
    let cy = i32::from(CELLS[P as usize][R as usize][I].1);

    let usable = if cy > 0 {
        (!b.shifted(0, -cy)).shifted(-cx, 0)
    } else {
        nb.shifted(-cx, -cy)
    };

    // The mino cell (cx, cy) must itself be inside the 10x6 board.
    // Shift the board mask into origin-space to obtain the valid origins.
    usable
}

/// Returns origin positions where all four minos of `x(P, R)` are
/// collision-free.
#[inline]
#[must_use]
pub fn usable_rot<const P: Piece, const R: Rotation>(b: &Board, nb: &Board) -> Board {
    *nb & usable_cell::<P, R, 0>(b, nb)
        & usable_cell::<P, R, 1>(b, nb)
        & usable_cell::<P, R, 2>(b, nb)
}

/// Computes one usable map with a static origin mask and three blocker shifts.
#[inline]
fn usable_rot_fast<const P: Piece, const R: Rotation>(b: Board) -> Board {
    let mut blocked = b;
    let mut i = 0usize;
    while i < 3 {
        let cx = i32::from(CELLS[P as usize][R as usize][i].0);
        let cy = i32::from(CELLS[P as usize][R as usize][i].1);
        blocked |= b.shifted(-cx, -cy);
        i += 1;
    }

    Board(VALID[P as usize][R as usize]) & !blocked
}

/// Builds usable-position maps for every canonical rotation of `P`.
/// Usable map.
#[inline]
#[must_use]
pub fn usable_map<const P: Piece>(b: &Board) -> [Board; Rotation::NB] {
    let mut usable = [Board::empty(); Rotation::NB];
    usable[0] = usable_rot_fast::<P, { Rotation::North }>(*b);

    if P.group2() || P.group4() {
        usable[1] = usable_rot_fast::<P, { Rotation::East }>(*b);
    }

    if P.group4() {
        usable[2] = usable_rot_fast::<P, { Rotation::South }>(*b);
        usable[3] = usable_rot_fast::<P, { Rotation::West }>(*b);
    }

    usable
}

/// Origins of `(P, R)` whose four cells all land in the play field.
///
/// The play field is the bottom `PLAY_LINES` rows; intermediate search
/// positions may sit higher.
#[inline]
#[must_use]
pub(crate) fn fit_rot<const P: Piece, const R: Rotation>() -> Board {
    let region = Board::lines(PLAY_LINES);
    let mut fit = region;
    let mut i = 0;
    while i < 3 {
        let cx = i32::from(CELLS[P as usize][R as usize][i].0);
        let cy = i32::from(CELLS[P as usize][R as usize][i].1);
        fit &= region.shifted(-cx, -cy);
        i += 1;
    }
    fit
}

/// Builds the per-rotation origins where every cell of `P` lies in the
/// play field, for the canonical rotations of `P`.
#[inline]
#[must_use]
pub(crate) fn fit_map<const P: Piece>() -> [Board; Rotation::NB] {
    let mut fit = [Board::empty(); Rotation::NB];
    fit[0] = fit_rot::<P, { Rotation::North }>();

    if P.group2() || P.group4() {
        fit[1] = fit_rot::<P, { Rotation::East }>();
    }

    if P.group4() {
        fit[2] = fit_rot::<P, { Rotation::South }>();
        fit[3] = fit_rot::<P, { Rotation::West }>();
    }

    fit
}

/// Converts usable maps into landable maps by requiring support directly below.
/// Landable map.
#[inline]
#[must_use]
pub fn landable_map(u: &[Board; Rotation::NB], cs: usize) -> [Board; Rotation::NB] {
    let mut c = [Board::empty(); Rotation::NB];
    for r in 0..cs {
        c[r] = u[r] & !u[r].shifted(0, 1);
    }
    c
}

/// Attempts to rotate `mv` to `target`, applying the first valid kick; returns
/// the original move when no kick succeeds.
/// Apply rotation.
#[inline]
#[must_use]
pub fn apply_rotation<const P: Piece>(
    usable: &[Board; Rotation::NB],
    mv: &Move,
    target: Rotation,
) -> (Move, usize) {
    if mv.rotation() == target || matches!(P, Piece::O) {
        return (*mv, 4);
    }

    let kt = match mv.piece() {
        Piece::I => KICKS_I,
        Piece::O => unsafe { std::hint::unreachable_unchecked() },
        _ => KICKS_TJLSZ,
    };

    let lane = kt[mv.rotation() as usize][target as usize];
    for (kick_idx, t) in lane.0.iter().enumerate() {
        let dx = i32::from(t.0);
        let dy = i32::from(t.1);
        let new_x = mv.x() + dx;
        let new_y = mv.y() + dy;
        if check::<P>(usable, new_x, new_y, target as usize) {
            return (
                Move::new(mv.piece(), new_x, new_y, target, Spin::None),
                kick_idx,
            );
        }
    }

    (*mv, 4)
}

/// Unroll loop.
#[macro_export]
macro_rules! unroll {
    ($r:ident, $limit:expr, $body:block) => {{
        {
            #[allow(non_upper_case_globals)]
            const $r: usize = 0;
            if $r < $limit $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $r: usize = 1;
            if $r < $limit $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $r: usize = 2;
            if $r < $limit $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $r: usize = 3;
            if $r < $limit $body
        }
    }};
}

// Expands a blocking surface downward by powers of two up to `ceiling`. Runs
/// in O(log(ceiling)) time rather than O(ceiling) time.
#[inline]
#[must_use]
pub fn vertical_ceiling(mut surface: Board, ceiling: i32) -> Board {
    if ceiling >= 1 {
        surface |= surface.shifted(0, -1);
    }

    if ceiling >= 2 {
        surface |= surface.shifted(0, -2);
    }

    if ceiling >= 4 {
        surface |= surface.shifted(0, -4);
    }

    if ceiling >= 8 {
        surface |= surface.shifted(0, -8);
    }

    if ceiling >= 16 {
        surface |= surface.shifted(0, -16);
    }
    surface
}

/// Expands a frontier by one horizontal step left/right within `usable` cells.
#[inline]
#[must_use]
pub fn horizontal_tuck(s: Board, usable: &Board) -> Board {
    const ML: u128 = MASK & !col_mask(9);
    const MR: u128 = MASK & !col_mask(0);
    Board(((s.0 & ML) << 1) | ((s.0 & MR) >> 1)) & *usable
}

// spin detection maps

/// T corners.
#[inline]
#[must_use]
pub fn t_corners(b: &Board) -> (Board, [Board; Rotation::NB]) {
    let col0 = Board(col_mask(0));
    let col9 = Board(col_mask(9));

    let mut floor = Board::empty();
    floor.0 = 0x3ff;

    let c0 = b.shifted(1, -1) | col0;
    let c1 = b.shifted(-1, -1) | col9;
    let c2 = b.shifted(-1, 1) | col9 | floor;
    let c3 = b.shifted(1, 1) | col0 | floor;

    let has3 = !*b & ((c0 & c1 & (c2 | c3)) | ((c2 & c3) & (c0 | c1)));

    (
        has3,
        [!*b & c0 & c1, !*b & c1 & c2, !*b & c2 & c3, !*b & c3 & c0],
    )
}

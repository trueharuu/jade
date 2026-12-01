//! Board constants and masks.

use crate::data::CELLS;
use crate::piece::Piece;
use crate::rotation::Rotation;

/// Board width.
pub const WIDTH: i32 = 10;
/// Board height.
#[cfg(feature = "six-line")]
pub const LINES: i32 = 8;
/// Board height.
#[cfg(not(feature = "six-line"))]
pub const LINES: i32 = 6;
/// Bit count.
#[cfg(feature = "six-line")]
pub const BITS: u32 = 80;
/// Bit count.
#[cfg(not(feature = "six-line"))]
pub const BITS: u32 = 60;
/// Full board mask.
pub const MASK: u128 = (1u128 << BITS) - 1;

/// Rows of the play field. The rows above it are a piece movement margin.
#[cfg(feature = "six-line")]
pub const PLAY_LINES: i32 = 6;
/// Rows of the play field. The rows above it are a piece movement margin.
#[cfg(not(feature = "six-line"))]
pub const PLAY_LINES: i32 = 4;

/// Spawn column.
pub const SPAWN_X: i32 = 4;
/// Spawn row.
pub const SPAWN_Y: i32 = 4;

/// One full row of `WIDTH` bits at `row`.
#[inline]
#[must_use]
pub const fn row_word(row: i32) -> u128 {
    ((1u128 << WIDTH as u32) - 1) << (row * WIDTH) as u32
}

/// All bits in column `x` across all `LINES` rows.
#[inline]
#[must_use]
pub const fn col_mask(x: i32) -> u128 {
    let mut w = 0u128;
    let mut row = 0;
    while row < LINES {
        w |= 1u128 << (row * WIDTH + x) as u32;
        row += 1;
    }
    w
}

/// Mask covering columns `[0, n)`.
#[inline]
#[must_use]
pub const fn cols_below(n: i32) -> u128 {
    let mut w = 0u128;
    let mut c = 0;
    while c < n {
        w |= col_mask(c);
        c += 1;
    }
    w
}

/// Mask covering rows `[0, n)`.
#[inline]
#[must_use]
pub const fn rows_below(n: i32) -> u128 {
    let mut w = 0u128;
    let mut row = 0;
    while row < n {
        w |= row_word(row);
        row += 1;
    }
    w
}

/// Mask that keeps only the bits that stay on-field after a horizontal
/// shift by `dx` columns.
#[inline]
#[must_use]
pub const fn dx_mask(dx: i32) -> u128 {
    if dx > 0 {
        MASK & !cols_below(dx)
    } else if dx < 0 {
        MASK & !(cols_below(-dx) << (WIDTH + dx) as u32)
    } else {
        MASK
    }
}

/// Lowest row of the `(p, r)` frame relative to its origin.
///
/// The placement model in `jade_core` normalizes every canonical frame
/// so that the lowest cell in the frame sits at the frame's bottom row.
/// An origin at row `cy` therefore places its cells at rows
/// `cy + (j - min_y)`.
#[inline]
#[must_use]
pub const fn frame_min_y(p: usize, r: usize) -> i32 {
    let three = CELLS[p][r];
    let mut mn = 0i32;
    let mut i = 0;
    while i < 3 {
        let y = three[i].1 as i32;
        if y < mn {
            mn = y;
        }
        i += 1;
    }
    mn
}

/// Allowed locked-origin rows per `(piece, rotation)`, in the 60-bit
/// plane. A locked origin at row `cy` and column `cx` is valid only
/// when every placed cell sits in rows 0 to 3.
///
/// A cell at raw row offset `y` lands at board row `cy + y`, so the lock
/// rule is `cy + min_y >= 0` and `cy + max_y <= 3`. The columns are
/// bounded by the placement plane itself and are not part of this mask.
pub const LANDED_OK: [[u128; Rotation::NB]; Piece::NB] = const {
    let mut out = [[0u128; Rotation::NB]; Piece::NB];

    let mut p = 0;
    while p < Piece::NB {
        let mut rc = 0;
        while rc < Rotation::NB {
            let three = CELLS[p][rc];
            let cells = [(0i8, 0i8), three[0], three[1], three[2]];

            let mut min_y = 0i32;
            let mut max_y = 0i32;
            let mut i = 0;
            while i < 4 {
                let y = cells[i].1 as i32;
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
                i += 1;
            }

            let bottom = -min_y;
            let top = PLAY_LINES - 1 - max_y;
            let mut row = bottom;
            while row <= top {
                out[p][rc] |= row_word(row);
                row += 1;
            }

            rc += 1;
        }
        p += 1;
    }
    out
};

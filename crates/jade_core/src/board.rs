/// A packed bitboard.
///
/// The least significant bit is to be the bottom-left-most cell, increasing right and then up.
/// Boards are always of width 10, and are const-generic over their height.
///
/// There are only two valid heights: 4, and 6. This is enforced at compile time.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Board<const H: usize>(u64);

impl<const H: usize> Board<H> {
    const VALID: () = assert!(H == 4 || H == 6);

    #[must_use]
    pub const fn empty() -> Self {
        let () = Self::VALID;
        Self(0)
    }

    #[must_use]
    pub const fn full() -> Self {
        let () = Self::VALID;
        Self((1 << (10 * H)) - 1)
    }

    #[must_use]
    pub const fn get(&self, col: usize, row: usize) -> bool {
        let () = Self::VALID;
        debug_assert!(col < 10 && row < H);
        self.0 >> (row * 10 + col) & 1 == 1
    }

    pub const fn set(&mut self, col: usize, row: usize, value: bool) {
        let () = Self::VALID;
        debug_assert!(col < 10 && row < H);
        let bit = 1 << (row * 10 + col);
        if value {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }

    #[must_use]
    pub const fn lines(n: usize) -> Self {
        let () = Self::VALID;
        debug_assert!(n <= H);
        Self((1 << (10 * n)) - 1)
    }

    /// Panics if a bit lies above the board height.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        let () = Self::VALID;
        debug_assert!(bits >> (10 * H) == 0);
        Self(bits)
    }

    #[must_use]
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Whether the board is a perfect clear.
    /// Note: two-line perfect clears are possible and should be accounted for.
    #[must_use]
    pub const fn is_pc(self) -> bool {
        self.0 == 0x000f_ffff || self.0 == 0x00ff_ffff_ffff || self.0 == 0x0fff_ffff_ffff_ffff
    }

    /// Moves all completely-filled lines to the bottom of the board,
    /// propagating all other residue upwards.
    ///
    /// On already `clearshift`ed boards, this should be a no-op.
    #[must_use]
    pub const fn clearshift(self) -> Self {
        let mut rest = 0;
        let mut kept = 0;
        let mut r = 0;
        while r < H {
            let row = (self.0 >> (10 * r)) & 0x3ff;
            if row != 0x3ff {
                rest |= row << (10 * kept);
                kept += 1;
            }
            r += 1;
        }
        Self(Self::lines(H - kept).0 | (rest << (10 * (H - kept))))
    }
}

// Bits of rows `k..6`, for a piece that must stay below row `H - row`.
const ROW_TAIL: [u64; 7] = {
    let mut tail = [0; 7];
    let mut k = 0;
    while k < 7 {
        let mut bit = 10 * k;
        while bit < 60 {
            tail[k] |= 1 << bit;
            bit += 1;
        }
        k += 1;
    }
    tail
};

// Bits of columns `k..10`, for a piece that must stay left of column `10 - col`.
const COLUMN_TAIL: [u64; 11] = {
    let mut tail = [0; 11];
    let mut k = 0;
    while k < 11 {
        let mut bit = 0;
        while bit < 60 {
            if bit % 10 >= k {
                tail[k] |= 1 << bit;
            }
            bit += 1;
        }
        k += 1;
    }
    tail
};

/// Whether `mask`, anchored at `(col, row)`, lies inside the board.
/// The anchor is the lowest-left cell of the mask, and may be off the board.
#[must_use]
pub const fn fits<const H: usize>(mask: Board<H>, col: i8, row: i8) -> bool {
    let () = Board::<H>::VALID;
    if col < 0 || col > 9 || row < 0 || row.unsigned_abs() as usize >= H {
        return false;
    }
    let col = col.unsigned_abs() as usize;
    let row = row.unsigned_abs() as usize;
    if mask.0 & COLUMN_TAIL[10 - col] != 0 || mask.0 & ROW_TAIL[H - row] != 0 {
        return false;
    }
    true
}

#[must_use]
pub const fn legal<const H: usize>(board: Board<H>, mask: Board<H>, col: i8, row: i8) -> bool {
    fits(mask, col, row) && (board.0 & (mask.0 << (row * 10 + col))) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::MASK;

    // Checks each cell of `mask` against the board, one cell at a time.
    fn cells_inside(mask: u64, col: i32, row: i32, height: i32) -> bool {
        (0..60i32)
            .filter(|&b| mask >> b & 1 == 1)
            .all(|b| (0..10).contains(&(col + b % 10)) && (0..height).contains(&(row + b / 10)))
    }

    #[test]
    fn fits_matches_cell_check() {
        for &mask in MASK.iter().flatten() {
            for col in -2..12 {
                for row in -2..8 {
                    assert_eq!(
                        fits(Board::<4>(mask), col, row),
                        cells_inside(mask, col.into(), row.into(), 4)
                    );
                    assert_eq!(
                        fits(Board::<6>(mask), col, row),
                        cells_inside(mask, col.into(), row.into(), 6)
                    );
                }
            }
        }
    }
}

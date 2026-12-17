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

    #[must_use]
    pub const fn lines(n: usize) -> Self {
        let () = Self::VALID;
        debug_assert!(n <= H);
        Self((1 << (10 * n)) - 1)
    }

    /// # Panics
    ///
    /// If a bit lies above the board height.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        let () = Self::VALID;
        assert!(bits >> (10 * H) == 0);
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
        self.clearshift_with_count().0
    }

    /// `clearshift`, and the number of full rows.
    ///
    /// Full rows from earlier clears count too. The rows a placement clears are the count
    /// after it, less the count before it.
    #[must_use]
    pub const fn clearshift_with_count(self) -> (Self, usize) {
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
        (
            Self(Self::lines(H - kept).0 | (rest << (10 * (H - kept)))),
            H - kept,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_rows<const H: usize>(board: Board<H>) -> usize {
        (0..H).filter(|r| (0..10).all(|c| board.get(c, *r))).count()
    }

    fn check<const H: usize>() {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        for i in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            // Force some full rows, so the count is not almost always zero.
            let full = (state >> 58) & ((1 << H) - 1);
            let rows = (0..H).fold(0, |acc, r| acc | ((full >> r & 1) * (0x3ff << (10 * r))));
            let board = Board::<H>::from_bits((state | rows) & ((1 << (10 * H)) - 1));
            let (cleared, count) = board.clearshift_with_count();
            assert_eq!(count, full_rows(board), "board {i}: {board:?}");
            assert_eq!(cleared, board.clearshift());
            assert_eq!(cleared.clearshift_with_count(), (cleared, count));
        }
    }

    #[test]
    fn clearshift_count_matches_row_scan() {
        check::<4>();
        check::<6>();
    }
}

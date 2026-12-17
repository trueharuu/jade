//! Column-profile test: test 3 of `docs/pc-feasibility.md`.
//!
//! Each piece adds a fixed count of cells to each column it covers. A PC of height `h` leaves `h`
//! full rows, so the pieces must add `h` less the filled cells to each column. Line clears do not
//! change these counts.

use jade_core::board::Board;
use jade_core::piece::MASK;

/// Cells per column for each piece and rotation, from the leftmost column. Zero ends it.
const PROFILE: [[[u8; 4]; 4]; 7] = {
    let mut table = [[[0; 4]; 4]; 7];
    let mut piece = 0;
    while piece < 7 {
        let mut rot = 0;
        while rot < 4 {
            // Origin at row 2, column 2 keeps every cell on the board, so `bit % 10` is its column.
            let mut cells = MASK[piece][rot] << 22;
            let mut counts = [0u8; 10];
            while cells != 0 {
                counts[cells.trailing_zeros() as usize % 10] += 1;
                cells &= cells - 1;
            }
            let mut left = 0;
            while counts[left] == 0 {
                left += 1;
            }
            let mut i = 0;
            while i < 4 && left + i < 10 {
                table[piece][rot][i] = counts[left + i];
                i += 1;
            }
            rot += 1;
        }
        piece += 1;
    }
    table
};

/// Cells each column still needs for a PC of height `h`, 3 bits each, column 0 lowest. `None`
/// if a column already holds more than `h` cells.
pub fn missing(board: Board<4>, h: u32) -> Option<u32> {
    const COLUMN: u64 = 1 | 1 << 10 | 1 << 20 | 1 << 30;
    (0..10).try_fold(0, |acc, col| {
        let need = h.checked_sub((board.bits() & COLUMN << col).count_ones())?;
        Some(acc | need << (3 * col))
    })
}

/// Can `counts[p]` pieces of each kind `p` cover the empty `columns` exactly? Order, gravity
/// and overlap are ignored.
pub fn fits(columns: u32, counts: &mut [u8; 7]) -> bool {
    let mut cols = [0u8; 10];
    for (col, c) in cols.iter_mut().enumerate() {
        *c = u8::try_from(columns >> (3 * col) & 7).expect("3 bits");
    }
    cover(&mut cols, counts, 0)
}

/// The leftmost column with cells left must be the left edge of some piece.
fn cover(cols: &mut [u8; 10], counts: &mut [u8; 7], from: usize) -> bool {
    let Some(left) = (from..10).find(|&c| cols[c] != 0) else {
        return counts.iter().all(|&n| n == 0);
    };
    for piece in 0..7 {
        if counts[piece] == 0 {
            continue;
        }
        for rot in 0..4 {
            let profile = PROFILE[piece][rot];
            if PROFILE[piece][..rot].contains(&profile) {
                continue;
            }
            let width = profile.iter().take_while(|&&n| n != 0).count();
            if left + width > 10 || (0..width).any(|i| cols[left + i] < profile[i]) {
                continue;
            }
            (0..width).for_each(|i| cols[left + i] -= profile[i]);
            counts[piece] -= 1;
            let found = cover(cols, counts, left);
            counts[piece] += 1;
            (0..width).for_each(|i| cols[left + i] += profile[i]);
            if found {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use jade_core::piece::Piece;

    #[test]
    fn profiles() {
        let t = PROFILE[Piece::T as usize];
        assert!(t.contains(&[1, 2, 1, 0]));
        assert!(t.contains(&[1, 3, 0, 0]));
        assert!(t.contains(&[3, 1, 0, 0]));
        assert!(PROFILE[Piece::I as usize].contains(&[4, 0, 0, 0]));
        assert!(PROFILE[Piece::I as usize].contains(&[1, 1, 1, 1]));
        assert!(
            PROFILE[Piece::O as usize]
                .iter()
                .all(|p| *p == [2, 2, 0, 0])
        );
    }

    #[test]
    fn wells() {
        assert!(fits(
            missing(Board::empty(), 4).expect("empty board"),
            &mut [0, 10, 0, 0, 0, 0, 0]
        ));
        // Column 9 empty.
        let well = missing(
            Board::from_bits(0x1ff * (1 | 1 << 10 | 1 << 20 | 1 << 30)),
            4,
        )
        .expect("4 rows");
        assert!(fits(well, &mut [0, 1, 0, 0, 0, 0, 0]));
        assert!(!fits(well, &mut [0, 0, 0, 0, 1, 0, 0]));
        assert!(!fits(well, &mut [1, 0, 0, 0, 0, 0, 0]));
        // A 2 by 2 hole in columns 8 and 9.
        let hole = missing(
            Board::from_bits(((1 << 40) - 1) & !(0x300 | 0x300 << 10)),
            4,
        )
        .expect("4 rows");
        assert!(fits(hole, &mut [0, 0, 0, 0, 1, 0, 0]));
        assert!(!fits(hole, &mut [0, 1, 0, 0, 0, 0, 0]));
    }
}

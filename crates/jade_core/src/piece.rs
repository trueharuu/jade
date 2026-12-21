#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Piece {
    T,
    I,
    J,
    L,
    O,
    S,
    Z,
}

impl Piece {
    pub const NB: usize = 7;

    pub const ALL: [Self; Self::NB] = [
        Self::T,
        Self::I,
        Self::J,
        Self::L,
        Self::O,
        Self::S,
        Self::Z,
    ];
}

impl TryFrom<char> for Piece {
    type Error = char;

    /// Upper or lower case. The error is the character.
    fn try_from(c: char) -> Result<Self, char> {
        match c.to_ascii_uppercase() {
            'T' => Ok(Self::T),
            'I' => Ok(Self::I),
            'J' => Ok(Self::J),
            'L' => Ok(Self::L),
            'O' => Ok(Self::O),
            'S' => Ok(Self::S),
            'Z' => Ok(Self::Z),
            _ => Err(c),
        }
    }
}

const BASE_CELLS: [[(i8, i8); 4]; 7] = [
    [(0, 0), (-1, 0), (1, 0), (0, 1)],  // T
    [(0, 0), (-1, 0), (1, 0), (2, 0)],  // I
    [(0, 0), (-1, 0), (1, 0), (-1, 1)], // J
    [(0, 0), (-1, 0), (1, 0), (1, 1)],  // L
    [(0, 0), (1, 0), (0, 1), (1, 1)],   // O
    [(0, 0), (-1, 0), (0, 1), (1, 1)],  // S
    [(0, 0), (1, 0), (0, 1), (-1, 1)],  // Z
];

// Clockwise, with y up.
const fn cw((x, y): (i8, i8)) -> (i8, i8) {
    (y, -x)
}

pub const MASK: [[u64; 4]; 7] = {
    let mut table = [[0; 4]; 7];
    let mut piece = 0;
    while piece < 7 {
        let mut cells = BASE_CELLS[piece];
        let mut rot = 0;
        while rot < 4 {
            let mut min_col = i8::MAX;
            let mut min_row = i8::MAX;
            let mut cell = 0;
            while cell < 4 {
                if cells[cell].0 < min_col {
                    min_col = cells[cell].0;
                }
                if cells[cell].1 < min_row {
                    min_row = cells[cell].1;
                }
                cell += 1;
            }
            let mut mask: u64 = 0;
            let mut cell = 0;
            while cell < 4 {
                let (col, row) = cells[cell];
                mask |= 1 << ((row - min_row) * 10 + (col - min_col));
                cells[cell] = cw(cells[cell]);
                cell += 1;
            }
            table[piece][rot] = mask;
            rot += 1;
        }
        piece += 1;
    }
    table
};

// Indexed [from][to]. Identity transitions are empty. Values are y up.
const KICKS_TJLSZ: [[&[(i8, i8)]; 4]; 4] = [
    [
        &[],
        &[(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)],
        &[(0, 0), (0, -1)],
        &[(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)],
    ],
    [
        &[(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)],
        &[],
        &[(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)],
        &[(0, 0), (-1, 0)],
    ],
    [
        &[(0, 0), (0, 1)],
        &[(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)],
        &[],
        &[(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)],
    ],
    [
        &[(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)],
        &[(0, 0), (1, 0)],
        &[(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)],
        &[],
    ],
];

// Indexed [from][to], solution-finder pivot form (jstris180). Identity transitions are empty.
const KICKS_I: [[&[(i8, i8)]; 4]; 4] = [
    [
        &[],
        &[(1, 0), (-1, 0), (2, 0), (-1, -1), (2, 2)],
        &[(1, -1), (1, 0)],
        &[(0, -1), (-1, -1), (2, -1), (-1, 1), (2, -2)],
    ],
    [
        &[(-1, 0), (1, 0), (-2, 0), (1, 1), (-2, -2)],
        &[],
        &[(0, -1), (-1, -1), (2, -1), (-1, 1), (2, -2)],
        &[(-1, -1), (0, -1)],
    ],
    [
        &[(-1, 1), (-1, 0)],
        &[(0, 1), (1, 1), (-2, 1), (1, -1), (-2, 2)],
        &[],
        &[(-1, 0), (1, 0), (-2, 0), (1, 1), (-2, -2)],
    ],
    [
        &[(0, 1), (1, 1), (-2, 1), (1, -1), (-2, 2)],
        &[(1, 1), (0, 1)],
        &[(1, 0), (-1, 0), (2, 0), (-1, -1), (2, 2)],
        &[],
    ],
];

pub type KickTable = [[&'static [(i8, i8)]; 4]; 4];

/// Kick table of a piece. `None` for O, which never rotates.
#[must_use]
pub const fn kick_table(piece: Piece) -> Option<&'static KickTable> {
    match piece {
        Piece::I => Some(&KICKS_I),
        Piece::O => None,
        _ => Some(&KICKS_TJLSZ),
    }
}

// Offset of the pivot inside each MASK, after the mask is shifted to bit 0.
pub const PIVOT: [[(i8, i8); 4]; 7] = {
    let mut table = [[(0, 0); 4]; 7];
    let mut piece = 0;
    while piece < 7 {
        let mut cells = BASE_CELLS[piece];
        let mut rot = 0;
        while rot < 4 {
            let mut min_col = i8::MAX;
            let mut min_row = i8::MAX;
            let mut cell = 0;
            while cell < 4 {
                if cells[cell].0 < min_col {
                    min_col = cells[cell].0;
                }
                if cells[cell].1 < min_row {
                    min_row = cells[cell].1;
                }
                cells[cell] = cw(cells[cell]);
                cell += 1;
            }
            table[piece][rot] = (-min_col, -min_row);
            rot += 1;
        }
        piece += 1;
    }
    table
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_turns_return_to_start() {
        for cells in BASE_CELLS {
            assert_eq!(cells.map(|c| cw(cw(cw(cw(c))))), cells);
        }
    }

    #[test]
    fn masks_have_four_cells_within_four_columns() {
        for mask in MASK.iter().flatten() {
            assert_eq!(mask.count_ones(), 4);
            assert!((0..60).filter(|b| mask >> b & 1 == 1).all(|b| b % 10 < 4));
        }
    }
}

//! A piece in the field, and the editor's axis for it.

use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;

use crate::Error;
use crate::field::Cell;

/// A piece with its pivot. `col` and `row` are board coordinates, row 0 at the floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mino {
    pub piece: Piece,
    /// Jade's rotation: 0 spawn, 1 right, 2 reverse, 3 left.
    pub rot: u8,
    pub col: i8,
    pub row: i8,
}

impl Mino {
    /// The board cells of the piece, as (column, row) pairs.
    ///
    /// # Panics
    ///
    /// Never. Each mask has exactly four bits.
    #[must_use]
    pub fn cells(self) -> [(i8, i8); 4] {
        let (px, py) = PIVOT[self.piece as usize][usize::from(self.rot)];
        let mut mask = MASK[self.piece as usize][usize::from(self.rot)];
        let mut cells = [(0, 0); 4];
        for cell in &mut cells {
            let bit = i8::try_from(mask.trailing_zeros()).expect("a piece mask has 4 bits");
            *cell = (self.col - px + bit % 10, self.row - py + bit / 10);
            mask &= mask - 1;
        }
        cells
    }

    /// The stored editor location of the piece: the pivot minus the axis offset.
    fn location(self) -> (i8, i8) {
        let (dx, dy) = axis_offset(self.piece, self.rot);
        (self.col - dx, self.row - dy)
    }

    /// The piece at a stored location, as the editor reads it.
    #[must_use]
    pub fn from_location(piece: Piece, rot: u8, x: i8, y: i8) -> Self {
        let (dx, dy) = axis_offset(piece, rot);
        Self {
            piece,
            rot,
            col: x + dx,
            row: y + dy,
        }
    }

    /// The field index of the stored location, which `from_location` reads back.
    ///
    /// # Errors
    ///
    /// Fails if the stored location is outside the 10 by 23 visible field.
    ///
    /// # Panics
    ///
    /// Never. The row and column are checked before the conversion.
    pub fn location_index(self) -> Result<u32, Error> {
        let (x, y) = self.location();
        // Row 22 is the top visible row; index 0 is its first cell.
        let row = 22 - i32::from(y);
        let x = i32::from(x);
        if !(0..10).contains(&x) || !(0..=22).contains(&row) {
            return Err(Error::OutOfField);
        }
        Ok(u32::try_from(row * 10 + x).expect("row and column are in the field"))
    }

    /// The colour the piece places in the field.
    #[must_use]
    pub const fn colour(self) -> Cell {
        Cell::of(self.piece)
    }
}

/// Offset from the stored location to the pivot, as (dx, dy) with row up.
///
/// tetris-fumen moves the editor's axis for these piece and rotation pairs. Every other pair
/// stores the pivot itself.
const fn axis_offset(piece: Piece, rot: u8) -> (i8, i8) {
    match (piece, rot) {
        (Piece::O, 3) => (1, -1),
        (Piece::O | Piece::I, 2) | (Piece::Z, 3) => (1, 0),
        (Piece::O | Piece::S | Piece::Z, 0) | (Piece::I, 3) => (0, -1),
        (Piece::S, 1) => (-1, 0),
        _ => (0, 0),
    }
}

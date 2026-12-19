//! The 240-cell field of a v115 page, and the cell codes the format stores.

use jade_core::board::Board;
use jade_core::piece::Piece;

use crate::Error;
use crate::codec::Reader;
use crate::codec::push;

/// Cells in the stored field: 23 visible rows and one garbage row, 10 cells each.
pub(crate) const CELLS: usize = 240;
/// Index of the first cell of the garbage row, which lies under the floor.
const GARBAGE: usize = 230;
/// Visible rows. Row 22 is the top, row 0 the floor.
const VISIBLE: usize = 23;

/// Cell codes of the format. `as u8` gives the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Cell {
    #[default]
    Empty = 0,
    I = 1,
    L = 2,
    O = 3,
    Z = 4,
    T = 5,
    J = 6,
    S = 7,
    Grey = 8,
}

impl Cell {
    const fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::Empty,
            1 => Self::I,
            2 => Self::L,
            3 => Self::O,
            4 => Self::Z,
            5 => Self::T,
            6 => Self::J,
            7 => Self::S,
            8 => Self::Grey,
            _ => return None,
        })
    }

    /// The colour of a piece.
    #[must_use]
    pub const fn of(piece: Piece) -> Self {
        match piece {
            Piece::I => Self::I,
            Piece::L => Self::L,
            Piece::O => Self::O,
            Piece::Z => Self::Z,
            Piece::T => Self::T,
            Piece::J => Self::J,
            Piece::S => Self::S,
        }
    }

    /// The piece of a colour, or `None` for empty and grey cells.
    #[must_use]
    pub const fn piece(self) -> Option<Piece> {
        Some(match self {
            Self::I => Piece::I,
            Self::L => Piece::L,
            Self::O => Piece::O,
            Self::Z => Piece::Z,
            Self::T => Piece::T,
            Self::J => Piece::J,
            Self::S => Piece::S,
            Self::Empty | Self::Grey => return None,
        })
    }
}

/// The stored field. Index 0 is the top-left cell of the editor, as in the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    cells: [Cell; CELLS],
}

impl Default for Field {
    fn default() -> Self {
        Self {
            cells: [Cell::Empty; CELLS],
        }
    }
}

/// Index of the cell at column `x` and row `y`. Row 0 is the floor, row -1 the garbage row.
const fn index(x: usize, y: usize) -> usize {
    (VISIBLE - 1 - y) * 10 + x
}

impl Field {
    /// The cell at column `x` and row `y`, row 0 at the floor.
    #[must_use]
    pub const fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[index(x, y)]
    }

    /// Reads one field against `prev`, the field of the page before. Returns the field and
    /// whether it changed. An unchanged field is one run over all 240 cells.
    ///
    /// # Errors
    ///
    /// Fails on a truncated fumen or a run that leaves the field.
    ///
    /// # Panics
    ///
    /// Never. Run values are at most 240 cells, so `usize` holds them.
    pub(crate) fn read(reader: &mut Reader, prev: &Self) -> Result<(Self, bool), Error> {
        let mut field = *prev;
        let mut changed = true;
        let mut at = 0;
        while at < CELLS {
            let value = reader.poll(2)? as usize;
            let diff = value / CELLS;
            let count = value % CELLS + 1;
            if diff == 8 && count == CELLS {
                changed = false;
            }
            if at + count > CELLS {
                return Err(Error::OutOfField);
            }
            for i in at..at + count {
                let code = i64::from(prev.cells[i] as u8)
                    + i64::try_from(diff).expect("diff is at most 16")
                    - 8;
                let code = u32::try_from(code).map_err(|_| Error::OutOfField)?;
                field.cells[i] = Cell::from_code(code).ok_or(Error::OutOfField)?;
            }
            at += count;
        }
        Ok((field, changed))
    }

    /// Writes this field against `prev`, one run per change. An unchanged field gets the
    /// repeat count 0 that the reader expects.
    ///
    /// # Panics
    ///
    /// Never. Each run is at most 240 cells, so its value fits in u32.
    pub(crate) fn write(&self, prev: &Self, out: &mut String) {
        let mut at = 0;
        while at < CELLS {
            let diff = self.delta(prev, at);
            let mut end = at + 1;
            while end < CELLS && self.delta(prev, end) == diff {
                end += 1;
            }
            let value =
                u32::try_from(diff * CELLS + (end - at - 1)).expect("a run value fits in u32");
            push(out, value, 2);
            at = end;
        }
        if self == prev {
            out.push('A');
        }
    }

    /// The stored difference of cell `i` from `prev`, in 0..=16.
    fn delta(&self, prev: &Self, i: usize) -> usize {
        usize::from(self.cells[i] as u8) + 8 - usize::from(prev.cells[i] as u8)
    }

    /// Puts a piece of colour `colour` on four cells.
    ///
    /// # Errors
    ///
    /// Fails if a cell is outside the 10 by 23 visible field.
    pub fn put(&mut self, cells: [(i8, i8); 4], colour: Cell) -> Result<(), Error> {
        let mut indices = [0; 4];
        for (slot, &(x, y)) in indices.iter_mut().zip(&cells) {
            let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
                return Err(Error::OutOfField);
            };
            if x >= 10 || y >= VISIBLE {
                return Err(Error::OutOfField);
            }
            *slot = index(x, y);
        }
        for i in indices {
            self.cells[i] = colour;
        }
        Ok(())
    }

    /// Whether row `y` has no empty cell. `y` must be a visible row.
    pub(crate) fn is_row_full(&self, y: usize) -> bool {
        self.cells[index(0, y)..][..10]
            .iter()
            .all(|&c| c != Cell::Empty)
    }

    /// Raises the field one row. The garbage row becomes the floor and is then emptied.
    pub fn rise(&mut self) {
        self.cells.copy_within(10..CELLS, 0);
        self.cells[CELLS - 10..].fill(Cell::Empty);
    }

    /// Removes full rows. Rows above move down, and empty rows enter at the top.
    pub fn clear_rows(&mut self) {
        let mut y = 0;
        while y < VISIBLE {
            let start = index(0, y);
            if self.cells[start..start + 10]
                .iter()
                .all(|&c| c != Cell::Empty)
            {
                // Rows above `y` sit below `start` in the array, so shift them up one row.
                self.cells.copy_within(0..start, 10);
                self.cells[..10].fill(Cell::Empty);
            } else {
                y += 1;
            }
        }
    }

    /// Flips every row left to right, garbage row included.
    pub fn mirror(&mut self) {
        for row in self.cells.as_chunks_mut::<10>().0 {
            row.reverse();
        }
    }

    /// The filled cells as a board.
    ///
    /// # Errors
    ///
    /// Fails if a cell is above `H` rows or in the garbage row.
    pub fn board<const H: usize>(&self) -> Result<Board<H>, Error> {
        const { assert!(H == 4 || H == 6, "boards have 4 or 6 rows") };
        if self.cells[GARBAGE..].iter().any(|&c| c != Cell::Empty) {
            return Err(Error::Garbage);
        }
        let mut bits = 0u64;
        for y in 0..VISIBLE {
            for x in 0..10 {
                if self.get(x, y) == Cell::Empty {
                    continue;
                }
                if y >= H {
                    return Err(Error::TooTall { row: y });
                }
                bits |= 1 << (y * 10 + x);
            }
        }
        Ok(Board::from_bits(bits))
    }

    /// A field with the filled cells of `board`, in grey.
    #[must_use]
    pub fn from_board<const H: usize>(board: Board<H>) -> Self {
        let mut field = Self::default();
        let bits = board.bits();
        for i in 0..H * 10 {
            if bits >> i & 1 == 1 {
                field.cells[index(i % 10, i / 10)] = Cell::Grey;
            }
        }
        field
    }
}

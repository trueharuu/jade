//! The 6-line field of a v115 page, and the cell codes the format stores.

use std::hash::Hash;
use std::hash::Hasher;

use jade_core::board::Board;
use jade_core::piece::Piece;

use crate::Error;
use crate::codec::Reader;
use crate::codec::push;

/// Visible rows of a field. Row 0 is the floor.
const ROWS: usize = 6;
/// Cells in a field: 10 per row.
const CELLS: usize = ROWS * 10;
/// Cells in a format field: 23 visible rows and one garbage row, 10 cells each.
const FORMAT_CELLS: usize = 240;
/// Format index of the first field cell. Cells before it are above row 5.
const FIRST: usize = 170;
/// Format index of the first garbage cell. It lies under the floor.
const GARBAGE: usize = 230;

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

/// The field. Index 0 is the top-left cell, as in the format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    cells: [Cell; CELLS],
}

impl Hash for Field {
    /// Packs three bits per cell, 21 cells to a word. Writes one word per 21 cells, not one
    /// write per cell.
    fn hash<H: Hasher>(&self, state: &mut H) {
        for chunk in self.cells.chunks(21) {
            let word = chunk
                .iter()
                .enumerate()
                .fold(0, |word, (i, &c)| word | (c as u64) << (3 * i));
            state.write_u64(word);
        }
    }
}

impl Default for Field {
    fn default() -> Self {
        Self {
            cells: [Cell::Empty; CELLS],
        }
    }
}

/// Index of the cell at column `x` and row `y`. Row 0 is the floor.
const fn index(x: usize, y: usize) -> usize {
    (ROWS - 1 - y) * 10 + x
}

impl Field {
    /// The cell at column `x` and row `y`, row 0 at the floor. `y` must be below 6.
    #[must_use]
    pub const fn get(&self, x: usize, y: usize) -> Cell {
        self.cells[index(x, y)]
    }

    /// Reads one field against `prev`, the field of the page before. Returns the field and
    /// whether it changed. An unchanged field is one run over all 240 cells.
    ///
    /// # Errors
    ///
    /// Fails on a truncated fumen, a run that leaves the field, or a cell above row 5 or in
    /// the garbage row.
    ///
    /// # Panics
    ///
    /// Never. Run values are at most 240 cells, so `usize` holds them.
    pub(crate) fn read(reader: &mut Reader, prev: &Self) -> Result<(Self, bool), Error> {
        let prev = prev.to_format();
        let mut cells = prev;
        let mut changed = true;
        let mut at = 0;
        while at < FORMAT_CELLS {
            let value = reader.poll(2)? as usize;
            let diff = value / FORMAT_CELLS;
            let count = value % FORMAT_CELLS + 1;
            if diff == 8 && count == FORMAT_CELLS {
                changed = false;
            }
            if at + count > FORMAT_CELLS {
                return Err(Error::OutOfField);
            }
            for i in at..at + count {
                let code =
                    i64::from(prev[i] as u8) + i64::try_from(diff).expect("diff is at most 16") - 8;
                let code = u32::try_from(code).map_err(|_| Error::OutOfField)?;
                cells[i] = Cell::from_code(code).ok_or(Error::OutOfField)?;
            }
            at += count;
        }
        Ok((Self::from_format(&cells)?, changed))
    }

    /// Writes this field against `prev`, one run per change. An unchanged field gets the
    /// repeat count 0 that the reader expects.
    ///
    /// # Panics
    ///
    /// Never. Each run is at most 240 cells, so its value fits in u32.
    pub(crate) fn write(&self, prev: &Self, out: &mut String) {
        let (cells, prev) = (self.to_format(), prev.to_format());
        let mut at = 0;
        while at < FORMAT_CELLS {
            let diff = delta(&cells, &prev, at);
            let mut end = at + 1;
            while end < FORMAT_CELLS && delta(&cells, &prev, end) == diff {
                end += 1;
            }
            let value = u32::try_from(diff * FORMAT_CELLS + (end - at - 1))
                .expect("a run value fits in u32");
            push(out, value, 2);
            at = end;
        }
        if cells == prev {
            out.push('A');
        }
    }

    /// Puts a piece of colour `colour` on four cells.
    ///
    /// # Errors
    ///
    /// Fails if a cell is outside the 10 by 6 field.
    pub fn put(&mut self, cells: [(i8, i8); 4], colour: Cell) -> Result<(), Error> {
        let mut indices = [0; 4];
        for (slot, &(x, y)) in indices.iter_mut().zip(&cells) {
            let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
                return Err(Error::OutOfField);
            };
            if x >= 10 || y >= ROWS {
                return Err(Error::OutOfField);
            }
            *slot = index(x, y);
        }
        for i in indices {
            self.cells[i] = colour;
        }
        Ok(())
    }

    /// Whether row `y` has no empty cell. `y` must be below 6.
    pub(crate) fn is_row_full(&self, y: usize) -> bool {
        self.cells[index(0, y)..][..10]
            .iter()
            .all(|&c| c != Cell::Empty)
    }

    /// Raises the field one row. The top row is lost and the floor row is empty.
    pub fn rise(&mut self) {
        self.cells.copy_within(10..CELLS, 0);
        self.cells[CELLS - 10..].fill(Cell::Empty);
    }

    /// Removes full rows. Rows above move down, and empty rows enter at the top.
    pub fn clear_rows(&mut self) {
        let mut y = 0;
        while y < ROWS {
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

    /// Flips every row left to right.
    pub fn mirror(&mut self) {
        for row in self.cells.as_chunks_mut::<10>().0 {
            row.reverse();
        }
    }

    /// The filled cells as a board.
    ///
    /// # Errors
    ///
    /// Fails if a cell is above `H` rows.
    pub fn board<const H: usize>(&self) -> Result<Board<H>, Error> {
        const { assert!(H == 4 || H == 6, "boards have 4 or 6 rows") };
        let mut bits = 0u64;
        for y in 0..ROWS {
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

    /// The field in the 240-cell layout of the format. Cells above row 5 and the garbage row
    /// stay empty.
    fn to_format(self) -> [Cell; FORMAT_CELLS] {
        let mut cells = [Cell::Empty; FORMAT_CELLS];
        cells[FIRST..GARBAGE].copy_from_slice(&self.cells);
        cells
    }

    /// Reads a field from the 240-cell layout of the format.
    ///
    /// # Errors
    ///
    /// Fails with `TooTall` for a cell above row 5, and with `Garbage` for a cell in the
    /// garbage row.
    fn from_format(cells: &[Cell; FORMAT_CELLS]) -> Result<Self, Error> {
        if let Some(i) = cells[..FIRST].iter().position(|&c| c != Cell::Empty) {
            return Err(Error::TooTall { row: 22 - i / 10 });
        }
        if cells[GARBAGE..].iter().any(|&c| c != Cell::Empty) {
            return Err(Error::Garbage);
        }
        let mut field = Self::default();
        field.cells.copy_from_slice(&cells[FIRST..GARBAGE]);
        Ok(field)
    }
}

/// The stored difference of cell `i` from `prev`, in 0..=16.
fn delta(cells: &[Cell; FORMAT_CELLS], prev: &[Cell; FORMAT_CELLS], i: usize) -> usize {
    usize::from(cells[i] as u8) + 8 - usize::from(prev[i] as u8)
}

//! Fumen v115 reading and writing.
//!
//! Scope: 4- and 6-line fields with an empty garbage row. v110 and non-ASCII comments
//! are errors.

mod codec;
mod comment;
mod field;
mod mino;

use std::fmt;
use std::str::FromStr;

use codec::Reader;
use codec::push;
pub use field::Cell;
pub use field::Field;
use jade_core::piece::Piece;
pub use mino::Mino;

/// Every fumen this crate writes starts with this prefix.
const PREFIX: &str = "v115@";

/// A fumen: a list of pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fumen {
    pub pages: Vec<Page>,
}

/// One page: the field before its piece, the piece, and the flags.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Page {
    pub field: Field,
    pub piece: Option<Mino>,
    /// Whether the piece locks, which changes the field for the next page.
    pub lock: bool,
    /// Whether the field rises one row after the lock.
    pub raise: bool,
    pub mirror: bool,
    /// The comment of this page. Only ASCII text is supported.
    pub comment: Option<String>,
}

/// Errors from reading or writing a fumen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No `v115@` prefix, or no prefix at all.
    Version,
    /// A feature outside the scope of this crate.
    Unsupported(&'static str),
    /// A character that is not a digit of the format.
    Character { at: usize, found: char },
    /// The data ends in the middle of a value.
    Truncated,
    /// A field run or a piece leaves the 240-cell field, or a cell code is unknown.
    OutOfField,
    /// A filled cell above the board height.
    TooTall { row: usize },
    /// A filled cell in the garbage row.
    Garbage,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Version => f.write_str("not a v115 fumen"),
            Self::Unsupported(what) => write!(f, "unsupported: {what}"),
            Self::Character { at, found } => write!(f, "unknown character {found:?} at {at}"),
            Self::Truncated => f.write_str("fumen ends early"),
            Self::OutOfField => f.write_str("a field value or piece leaves the field"),
            Self::TooTall { row } => write!(f, "filled cell in row {row}, above the board"),
            Self::Garbage => f.write_str("filled cell in the garbage row"),
        }
    }
}

impl std::error::Error for Error {}

impl FromStr for Fumen {
    type Err = Error;

    /// Reads a fumen, or a URL that contains one. Text after `&` is ignored.
    fn from_str(text: &str) -> Result<Self, Error> {
        if text.contains("110@") {
            return Err(Error::Unsupported("v110 fields"));
        }
        let start = text.find("115@").ok_or(Error::Version)? + 4;
        let body = text[start..].split('&').next().unwrap_or_default();
        // Editors break long fumens with `?`. Decoders drop it.
        let data: String = body
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '?')
            .collect();
        decode(&data)
    }
}

fn decode(data: &str) -> Result<Fumen, Error> {
    let mut reader = Reader::new(data);
    let mut pages = Vec::new();
    let mut prev = Field::default();
    let mut repeat = 0;
    while !reader.is_empty() {
        let field = if repeat > 0 {
            repeat -= 1;
            prev
        } else {
            let (field, changed) = Field::read(&mut reader, &prev)?;
            if !changed {
                repeat = reader.poll(1)?;
            }
            field
        };

        let value = reader.poll(3)?;
        let page = read_action(&mut reader, value, field)?;
        let mut after = page.field;
        page.apply_lock(&mut after)?;
        prev = after;
        pages.push(page);
    }
    Ok(Fumen { pages })
}

/// Decodes the action value of a page, and its comment when the page has one.
fn read_action(reader: &mut Reader, value: u32, field: Field) -> Result<Page, Error> {
    let piece_code = value % 8;
    let rot_code = value / 8 % 4;
    let location = value / 32 % 240;
    let flags = value / (32 * 240);
    let raise = flags & 1 == 1;
    let mirror = flags >> 1 & 1 == 1;
    let has_comment = flags >> 3 & 1 == 1;
    let lock = flags >> 4 & 1 == 0;

    let piece = match piece_code {
        0 => None,
        1..=7 => {
            let piece = ROTATIONS_PIECES[piece_code as usize - 1];
            let rot = ROT_FROM_CODE[rot_code as usize];
            let (x, y) = (
                i8::try_from(location % 10).expect("column is below 10"),
                i8::try_from(22 - i32::try_from(location / 10).expect("row is small"))
                    .expect("row is at most 22 after the row count check"),
            );
            Some(Mino::from_location(piece, rot, x, y))
        }
        _ => return Err(Error::Unsupported("grey piece")),
    };
    let comment = if has_comment {
        Some(comment::read(reader)?)
    } else {
        None
    };
    Ok(Page {
        field,
        piece,
        lock,
        raise,
        mirror,
        comment,
    })
}

/// Piece codes 1 to 7 of the format, in order.
const ROTATIONS_PIECES: [Piece; 7] = [
    Piece::I,
    Piece::L,
    Piece::O,
    Piece::Z,
    Piece::T,
    Piece::J,
    Piece::S,
];

/// Format rotation code to jade rotation, and back. The map is its own inverse.
const ROT_FROM_CODE: [u8; 4] = [2, 1, 0, 3];

impl Page {
    /// Applies the lock step: place the piece, clear rows, then mirror. Nothing happens if the
    /// page does not lock.
    fn apply_lock(&self, field: &mut Field) -> Result<(), Error> {
        if !self.lock {
            return Ok(());
        }
        if let Some(mino) = self.piece {
            field.put(mino.cells(), mino.colour())?;
        }
        field.clear_rows();
        if self.raise {
            field.rise();
        }
        if self.mirror {
            field.mirror();
        }
        Ok(())
    }
}

impl Fumen {
    /// Writes the fumen.
    ///
    /// # Errors
    ///
    /// Fails if a piece leaves the field.
    pub fn encode(&self) -> Result<String, Error> {
        let mut out = String::from(PREFIX);

        let mut prev = Field::default();
        for page in &self.pages {
            page.field.write(&prev, &mut out);
            write_action(page, &mut out)?;
            let mut after = page.field;
            page.apply_lock(&mut after)?;
            prev = after;
        }
        Ok(out)
    }

    /// Writes placements as a glued fumen. `start` is the field before the first piece. Each
    /// piece is in the field of its own page, so cleared rows are already gone.
    ///
    /// # Errors
    ///
    /// Fails if a piece leaves the field.
    pub fn glue(start: Field, placements: &[Mino]) -> Result<Fumen, Error> {
        let mut field = start;
        let mut pages = Vec::with_capacity(placements.len().max(1));
        for &piece in placements {
            let page = Page {
                field,
                piece: Some(piece),
                lock: true,
                ..Page::default()
            };
            page.apply_lock(&mut field)?;
            pages.push(page);
        }
        if pages.is_empty() {
            pages.push(Page {
                field,
                ..Page::default()
            });
        }
        Ok(Fumen { pages })
    }

    /// Draws every locked piece onto the first page's field, as in `jade_old`. Cleared rows stay
    /// in the picture, and later pieces stack above them. The result is one page with no piece.
    ///
    /// # Errors
    ///
    /// Fails if a locked piece leaves the field.
    pub fn unglue(&self) -> Result<Fumen, Error> {
        let Some(first) = self.pages.first() else {
            return Ok(Fumen::default());
        };
        let mut picture = first.field;
        // Picture rows that completed a line. Piece rows skip them.
        let mut kept: u32 = 0;
        for page in &self.pages {
            let Some(piece) = page.piece.filter(|_| page.lock) else {
                continue;
            };
            let mut cells = [(0, 0); 4];
            for (slot, (x, y)) in cells.iter_mut().zip(piece.cells()) {
                *slot = (x, picture_row(kept, y)?);
            }
            picture.put(cells, piece.colour())?;
            for row in cells.iter().filter_map(|&(_, y)| usize::try_from(y).ok()) {
                if picture.is_row_full(row) {
                    kept |= 1 << row;
                }
            }
            if page.mirror {
                picture.mirror();
            }
        }
        Ok(Fumen {
            pages: vec![Page {
                field: picture,
                ..Page::default()
            }],
        })
    }
}

/// The picture row of glued row `y`. Each kept row at or below the target moves it up one.
fn picture_row(kept: u32, y: i8) -> Result<i8, Error> {
    let mut row = i32::from(y);
    for r in 0..32 {
        if kept >> r & 1 == 1 && r <= row {
            row += 1;
        }
    }
    i8::try_from(row).map_err(|_| Error::OutOfField)
}

/// Writes the action value of a page, then its comment.
fn write_action(page: &Page, out: &mut String) -> Result<(), Error> {
    let (piece, rot, location) = match page.piece {
        None => (0, 0, 0),
        Some(mino) => (
            piece_code(mino.piece),
            ROT_FROM_CODE[usize::from(mino.rot)],
            mino.location_index()?,
        ),
    };
    // Flag bits, low to high: raise, mirror, comment, notlock.
    let comment = page.comment.is_some();
    let flags = (u32::from(!page.lock) << 4)
        | (u32::from(comment) << 3)
        | (u32::from(page.mirror) << 1)
        | u32::from(page.raise);
    let value = ((flags * 240 + location) * 4 + u32::from(rot)) * 8 + piece;
    push(out, value, 3);
    if let Some(text) = &page.comment {
        comment::write(text, out)?;
    }
    Ok(())
}

/// Format code of a piece: 1 to 7 in the order of `ROTATIONS_PIECES`.
const fn piece_code(piece: Piece) -> u32 {
    match piece {
        Piece::I => 1,
        Piece::L => 2,
        Piece::O => 3,
        Piece::Z => 4,
        Piece::T => 5,
        Piece::J => 6,
        Piece::S => 7,
    }
}

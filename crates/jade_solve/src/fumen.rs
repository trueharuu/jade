//! Fumen helpers.

use fumen::CellColor;
use fumen::Fumen;
use jade_core::board::Board;

/// Decodes a one-page fumen into a `Board` of the first four rows.
///
/// Only grey (filled) cells are kept. The page must have exactly one page.
pub fn parse_fumen(s: &str) -> Result<Board, String> {
    let f = Fumen::decode(s).map_err(|x| x.to_string())?;
    if f.pages.len() != 1 {
        return Err(format!(
            "fumen must have exactly one page, got {}",
            f.pages.len()
        ));
    }

    let page = f.pages[0].field;
    let mut board = Board::empty();

    #[cfg(feature = "six-line")]
    let rows = 6;
    #[cfg(not(feature = "six-line"))]
    let rows = 4;

    for (y, row) in page.iter().enumerate().take(rows) {
        for (x, _) in row.iter().enumerate().take(10) {
            if row[x] == CellColor::Empty {
                continue;
            }
            board.set(x as i32, y as i32);
        }
    }

    Ok(board.clearshift())
}

/// Joins several fumens into one. Stub.
#[must_use]
pub fn join(fumens: &[&str]) -> String {
    let mut f = Fumen::default();
    for fumen in fumens {
        let decoded = Fumen::decode(fumen).unwrap();
        for page in decoded.pages {
            f.pages.push(page);
        }
    }

    f.encode()
}

/// Encodes a [`Board`] into a one-page fumen.
/// Only the first four rows are encoded, and only grey (filled) cells are kept.
#[inline]
#[must_use]
pub fn encode_fumen(board: &Board) -> String {
    let mut f = Fumen::default();
    let p = f.add_page();
    #[cfg(feature = "six-line")]
    let rows = 6;
    #[cfg(not(feature = "six-line"))]
    let rows = 4;

    for y in 0..rows {
        for x in 0..10 {
            if board.get(x, y) {
                p.field[y as usize][x as usize] = CellColor::Grey;
            }
        }
    }

    f.encode()
}

/// Encode placements.
#[must_use]
pub fn encode_placements(b: &Board, m: &[Move]) -> String {
    let mut board = *b;
    let mut f = Fumen::default();
    let mut lc = 0i32;
    for (i, &mv) in m.iter().enumerate() {
        let page = f.add_page();
        if i == 0 {
            #[cfg(feature = "six-line")]
            let rows = 6usize;
            #[cfg(not(feature = "six-line"))]
            let rows = 4usize;
            for y in 0..rows {
                for x in 0..10usize {
                    if b.get(x as i32, y as i32) {
                        page.field[y][x] = CellColor::Grey;
                    }
                }
            }
        }
        page.piece = Some(fumen::Piece {
            kind: match mv.piece() {
                Piece::I => fumen::PieceType::I,
                Piece::O => fumen::PieceType::O,
                Piece::T => fumen::PieceType::T,
                Piece::L => fumen::PieceType::L,
                Piece::J => fumen::PieceType::J,
                Piece::S => fumen::PieceType::S,
                Piece::Z => fumen::PieceType::Z,
            },
            rotation: match mv.rotation() {
                Rotation::North => fumen::RotationState::North,
                Rotation::East => fumen::RotationState::East,
                Rotation::South => fumen::RotationState::South,
                Rotation::West => fumen::RotationState::West,
            },
            x: mv.x() as u32,
            y: (mv.y() - lc) as u32,
        });
        board |= mv.mask();
        board = board.clearshift();
        lc = board.line_clears();
    }
    // initial board grey cells on first page? Match congruents: no.
    f.encode()
}

// Rust port of `Marfung37/GluingFumens` unglue method.
//
// A glued fumen holds one piece per page, and its field does not change from
// the first page. Unglue draws every piece onto the field of the first page
// and returns a one-page fumen.
//
// Rows are not removed. Instead, later pieces are moved up past the rows
// that earlier pieces completed. The result is a picture where each piece
// sits where it was played, not a stack.

use fumen::Piece as FumenPiece;
use fumen::PieceType;

use jade_core::data::CELLS;
use jade_core::piece::Piece;
use jade_core::placement::Move;
use jade_core::rotation::Rotation;

const WIDTH: i32 = 10;
const HEIGHT: i32 = 23;

/// Options for [`glue`].
#[derive(Clone, Debug)]
pub struct GlueOptions {
    pub solution_limit: i32,
    pub order: String,
    pub hold: i32,
    pub srs180: bool,
    pub floating_pieces: bool,
}

impl Default for GlueOptions {
    fn default() -> Self {
        Self {
            solution_limit: 1,
            order: String::new(),
            hold: 0,
            srs180: false,
            floating_pieces: false,
        }
    }
}

/// Glues a fumen into one or more glued fumens.
pub fn glue(fumen: &str, options: GlueOptions) -> Result<Vec<String>, String> {
    let decoded = Fumen::decode(fumen).map_err(|e| e.to_string())?;

    // Validate order.
    let mut initial_order: Option<Vec<u8>> = None;
    if !options.order.is_empty() {
        let pieces: Vec<char> = options.order.chars().collect();
        if !pieces.iter().all(|&c| "TILJSZO".contains(c)) {
            return Err(format!(
                "Given order '{}' does not consist of only tetris pieces",
                options.order
            ));
        }
        initial_order = Some(pieces.iter().map(|&c| piece_char_to_mino(c)).collect());
    }

    if options.hold < 0 {
        return Err(format!(
            "Given hold expected to be nonnegative but {} gotten",
            options.hold
        ));
    }

    let solution_limit = options.solution_limit;
    let floating_pieces = options.floating_pieces;
    let srs180 = options.srs180;
    let hold = options.hold;

    let mut out = Vec::new();
    for page in &decoded.pages {
        let field = EncodedFieldXFill::from_page(&page.field);

        // Optimization for srs180 with unlimited solutions.
        let mut sl = solution_limit;
        if srs180 && sl < 1 {
            let sols = glue_search(
                field.clone(),
                sl,
                floating_pieces,
                initial_order.clone(),
                hold,
                false,
            );
            sl = sols.len() as i32;
        }
        let solutions = glue_search(
            field.clone(),
            sl,
            floating_pieces,
            initial_order.clone(),
            hold,
            srs180,
        );

        let mut empty_field = field.clone();
        empty_field.empty_colored();
        let empty_field_cc = empty_field.to_field();

        for solution in &solutions {
            let mut f = Fumen::default();
            if solution.is_empty() {
                let p = f.add_page();
                p.field = empty_field_cc;
            } else {
                let p0 = f.add_page();
                p0.field = empty_field_cc;
                let (piece, rot, x, y) = abs_decode(solution[0]);
                p0.piece = Some(fumen::Piece {
                    kind: mino_to_piece_type(piece),
                    rotation: mino_rot_to_rotation_state(rot),
                    x: x as u32,
                    y: y as u32,
                });
                for op in &solution[1..] {
                    let (piece, rot, x, y) = abs_decode(*op);
                    let p = f.add_page();
                    p.piece = Some(fumen::Piece {
                        kind: mino_to_piece_type(piece),
                        rotation: mino_rot_to_rotation_state(rot),
                        x: x as u32,
                        y: y as u32,
                    });
                }
            }
            out.push(f.encode());
        }
    }

    Ok(out)
}

/// Alias matching the TypeScript export name.
pub fn glue_fumen(fumen: &str, options: GlueOptions) -> Result<Vec<String>, String> {
    glue(fumen, options)
}

/// Unglues a glued fumen.
///
/// Returns the fumen with all pieces drawn onto the field of the first page.
///
/// Errors when the input does not decode or when a piece leaves the field.
pub fn unglue(f: &str) -> Result<String, String> {
    let glued = Fumen::decode(f).map_err(|e| e.to_string())?;

    let page0 = glued
        .pages
        .first()
        .ok_or_else(|| "fumen must have at least one page".to_string())?;

    let mut field = page0.field;

    // Rows modified by the current piece, and rows completed so far.
    let mut rows_modified: u32 = 0;
    let mut rows_cleared: u32 = 0;

    for page in &glued.pages {
        // Pages without a piece place nothing.
        let Some(fumen_piece) = page.piece else {
            continue;
        };

        let (kind, rotation) = piece_of(&fumen_piece);
        let x = fumen_piece.x as i32;
        let y = fumen_piece.y as i32;

        // The four cells of the piece, with the origin cell first.
        let cells = &CELLS[kind as usize][rotation as usize];
        let cells = [(0i8, 0i8), cells[0], cells[1], cells[2]];

        // Every cell must be on the field. The source fails here for any
        // cell outside the field, including above the top.
        if cells.iter().any(|&(cx, cy)| {
            !(0..WIDTH).contains(&(x + i32::from(cx)))
                || !(0..HEIGHT).contains(&(y + i32::from(cy)))
        }) {
            return Err("one of the pieces goes off the field".to_string());
        }

        let color = color_of(kind);
        for (cx, cy) in cells {
            let row = clear_offset(y + i32::from(cy), rows_cleared);
            field[row as usize][(x + i32::from(cx)) as usize] = color;
            rows_modified |= 1 << row;
        }

        rows_cleared |= find_line_clears_board(&field, rows_modified);
        rows_modified = 0;
    }

    let mut out = Fumen::default();
    out.add_page().field = field;

    Ok(out.encode())
}

/// Returns the row that a mino ends up at, undoing the line clears that
/// happened below it.
///
/// A cleared row shifts every mino above it down by one. Unglue does not
/// clear the rows, so the shift must be reversed for each row that a
/// previous piece completed below `y`.

/// Returns the rows of `rows_modified` that are complete.
fn find_line_clears_board(field: &[[CellColor; 10]; 23], rows_modified: u32) -> u32 {
    let mut rows_cleared = 0;
    let mut rows_modified = rows_modified;

    while rows_modified != 0 {
        let row = 31 - rows_modified.leading_zeros() as i32;

        if field[row as usize].iter().all(|c| *c != CellColor::Empty) {
            rows_cleared |= 1 << row;
        }

        rows_modified &= !(1 << row);
    }

    rows_cleared
}

/// Converts a fumen piece to a [`Piece`] and a [`Rotation`].
///
/// The `fumen` crate already moved the piece center to the true rotation
/// center on decode, so the rotation needs no further change.
const fn piece_of(piece: &FumenPiece) -> (Piece, Rotation) {
    let kind = match piece.kind {
        PieceType::T => Piece::T,
        PieceType::I => Piece::I,
        PieceType::L => Piece::L,
        PieceType::O => Piece::O,
        PieceType::Z => Piece::Z,
        PieceType::J => Piece::J,
        PieceType::S => Piece::S,
    };

    let rotation = match piece.rotation {
        fumen::RotationState::North => Rotation::North,
        fumen::RotationState::East => Rotation::East,
        fumen::RotationState::South => Rotation::South,
        fumen::RotationState::West => Rotation::West,
    };

    (kind, rotation)
}

/// Returns the field color of a piece.
const fn color_of(kind: Piece) -> CellColor {
    match kind {
        Piece::T => CellColor::T,
        Piece::I => CellColor::I,
        Piece::L => CellColor::L,
        Piece::O => CellColor::O,
        Piece::Z => CellColor::Z,
        Piece::J => CellColor::J,
        Piece::S => CellColor::S,
    }
}

// ---------------------------------------------------------------------------
// Glue helpers
// ---------------------------------------------------------------------------

use std::collections::VecDeque;

const POS_SHIFT: i64 = 512;

const M_EMPTY: u8 = 0;
const M_T: u8 = 1;
const M_I: u8 = 2;
const M_L: u8 = 3;
const M_J: u8 = 4;
const M_S: u8 = 5;
const M_Z: u8 = 6;
const M_O: u8 = 7;
const M_X: u8 = 8;

// pieceMappings from Marfung GluingFumens (Mino-indexed).
const PM_T: [[(i32, i32); 4]; 4] = [
    [(1, 0), (2, 0), (1, 1), (0, 0)],
    [(0, 1), (0, 2), (1, 1), (0, 0)],
    [(0, 1), (1, 1), (-1, 1), (0, 0)],
    [(0, 1), (0, 2), (-1, 1), (0, 0)],
];
const PM_I: [[(i32, i32); 4]; 2] = [
    [(1, 0), (3, 0), (2, 0), (0, 0)],
    [(0, 2), (0, 3), (0, 1), (0, 0)],
];
const PM_L: [[(i32, i32); 4]; 4] = [
    [(1, 0), (2, 1), (2, 0), (0, 0)],
    [(0, 1), (0, 2), (1, 0), (0, 0)],
    [(1, 1), (2, 1), (0, 1), (0, 0)],
    [(0, 1), (-1, 2), (0, 2), (0, 0)],
];
const PM_J: [[(i32, i32); 4]; 4] = [
    [(1, 0), (2, 0), (0, 1), (0, 0)],
    [(0, 1), (1, 2), (0, 2), (0, 0)],
    [(-1, 1), (0, 1), (-2, 1), (0, 0)],
    [(1, 1), (1, 2), (1, 0), (0, 0)],
];
const PM_S: [[(i32, i32); 4]; 2] = [
    [(1, 0), (1, 1), (2, 1), (0, 0)],
    [(-1, 1), (0, 1), (-1, 2), (0, 0)],
];
const PM_Z: [[(i32, i32); 4]; 2] = [
    [(0, 0), (0, 1), (-1, 1), (1, 0)],
    [(0, 1), (1, 1), (1, 2), (0, 0)],
];
const PM_O: [[(i32, i32); 4]; 1] = [[(0, 0), (0, 1), (1, 1), (1, 0)]];

const fn piece_rotations(piece: u8) -> &'static [[(i32, i32); 4]] {
    match piece {
        M_T => &PM_T,
        M_I => &PM_I,
        M_L => &PM_L,
        M_J => &PM_J,
        M_S => &PM_S,
        M_Z => &PM_Z,
        M_O => &PM_O,
        _ => &PM_T,
    }
}

// ---------------------------------------------------------------------------
// EncodedFieldXFill
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct EncodedFieldXFill {
    field: [[u8; 10]; 23],
    height: usize,
}

impl EncodedFieldXFill {
    fn from_page(page_field: &[[CellColor; 10]; 23]) -> Self {
        let mut field = [[0u8; 10]; 23];
        for y in 0..23usize {
            for x in 0..10usize {
                field[y][x] = cell_to_mino(page_field[y][x]);
            }
        }
        Self { field, height: 23 }
    }

    const fn at(&self, x: usize, y: usize) -> u8 {
        self.field[y][x]
    }

    const fn set(&mut self, x: usize, y: usize, m: u8) {
        self.field[y][x] = m;
        if y + 1 > self.height {
            self.height = y + 1;
        }
    }

    const fn unset(&mut self, x: usize, y: usize) {
        self.field[y][x] = 0;
    }

    const fn get_height(&self) -> usize {
        self.height
    }

    fn is_line_clear(&self, y: usize) -> bool {
        (0..10).all(|x| self.field[y][x] == M_X)
    }

    fn empty_colored(&mut self) {
        for y in 0..23usize {
            for x in 0..10usize {
                if self.field[y][x] != M_X {
                    self.field[y][x] = M_EMPTY;
                }
            }
        }
    }

    fn check_colored(&self) -> bool {
        for y in 0..23usize {
            for x in 0..10usize {
                let v = self.field[y][x];
                if v != M_EMPTY && v != M_X {
                    return true;
                }
            }
        }
        false
    }

    const fn copy(&self) -> Self {
        Self {
            field: self.field,
            height: self.height,
        }
    }

    fn to_field(&self) -> [[CellColor; 10]; 23] {
        let mut out = [[CellColor::Empty; 10]; 23];
        for y in 0..23usize {
            for x in 0..10usize {
                out[y][x] = mino_to_cell(self.field[y][x]);
            }
        }
        out
    }

    fn line_clear(&mut self, y: usize) {
        if y + 1 >= self.height {
            for x in 0..10usize {
                self.field[y][x] = M_EMPTY;
            }
            if self.height > 0 {
                self.height -= 1;
            }
            return;
        }
        for yy in y..self.height - 1 {
            self.field[yy] = self.field[yy + 1];
        }
        self.field[self.height - 1] = [M_EMPTY; 10];
        if self.height > 0 {
            self.height -= 1;
        }
    }
}

const fn cell_to_mino(c: CellColor) -> u8 {
    match c {
        CellColor::Empty => M_EMPTY,
        CellColor::T => M_T,
        CellColor::I => M_I,
        CellColor::L => M_L,
        CellColor::J => M_J,
        CellColor::S => M_S,
        CellColor::Z => M_Z,
        CellColor::O => M_O,
        CellColor::Grey => M_X,
    }
}

const fn mino_to_cell(m: u8) -> CellColor {
    match m {
        M_EMPTY => CellColor::Empty,
        M_T => CellColor::T,
        M_I => CellColor::I,
        M_L => CellColor::L,
        M_J => CellColor::J,
        M_S => CellColor::S,
        M_Z => CellColor::Z,
        M_O => CellColor::O,
        _ => CellColor::Grey,
    }
}

const fn mino_to_piece_type(m: u8) -> PieceType {
    match m {
        M_T => PieceType::T,
        M_I => PieceType::I,
        M_L => PieceType::L,
        M_J => PieceType::J,
        M_S => PieceType::S,
        M_Z => PieceType::Z,
        M_O => PieceType::O,
        _ => PieceType::T,
    }
}

const fn mino_rot_to_rotation_state(rot: u8) -> fumen::RotationState {
    match rot {
        0 => fumen::RotationState::North,
        1 => fumen::RotationState::East,
        2 => fumen::RotationState::South,
        _ => fumen::RotationState::West,
    }
}

const fn piece_char_to_mino(c: char) -> u8 {
    match c {
        'T' => M_T,
        'I' => M_I,
        'L' => M_L,
        'J' => M_J,
        'S' => M_S,
        'Z' => M_Z,
        'O' => M_O,
        _ => M_EMPTY,
    }
}

// ---------------------------------------------------------------------------
// MinosEncoder / OperationEncoder
// ---------------------------------------------------------------------------

fn minos_positions(x: i32, y: i32, piece: u8, rotation: u8) -> i64 {
    let rots = piece_rotations(piece);
    if rots.is_empty() {
        return -1;
    }
    let rot = (rotation as usize) % rots.len();
    let offsets = &rots[rot];
    let center_index = (rotation as usize) / rots.len();
    let (bx, by) = offsets[center_index];
    let mut minos: i64 = 0;
    for (dx, dy) in offsets.iter() {
        let nx = x + dx - bx;
        let ny = y + dy - by;
        if nx < 0 || nx >= 10 || ny < 0 || ny >= 23 {
            return -1;
        }
        let monomino = (nx << 5) | ny;
        minos *= POS_SHIFT;
        minos += monomino as i64;
    }
    minos
}

const fn get_mino(minos: i64) -> (i32, i32) {
    let y = (minos & 0x1f) as i32;
    let x = ((minos >> 5) & 0xf) as i32;
    (x, y)
}

const fn next_mino(minos: i64) -> i64 {
    minos / POS_SHIFT
}

const fn op_encode(piece: u8, rotation: u8, x: i32, y: i32) -> i32 {
    let mut ct = piece as i32;
    ct = (ct << 2) + rotation as i32;
    ct = (ct << 4) + x;
    ct = (ct << 5) + y;
    ct
}

const fn op_decode(ct: i32) -> (u8, u8, i32, i32) {
    let mut v = ct;
    let y = v & 0x1f;
    v >>= 5;
    let x = v & 0xf;
    v >>= 4;
    let rotation = (v & 0x3) as u8;
    v >>= 2;
    let piece = (v & 0x7) as u8;
    (piece, rotation, x, y)
}

const fn op_get_y(ct: i32) -> i32 {
    ct & 0x1f
}

const fn op_get_x(ct: i32) -> i32 {
    (ct >> 5) & 0xf
}

const fn op_get_rotation(ct: i32) -> u8 {
    ((ct >> 9) & 0x3) as u8
}

const fn op_get_piece(ct: i32) -> u8 {
    ((ct >> 11) & 0x7) as u8
}

fn op_positions(ct: i32) -> i64 {
    let x = op_get_x(ct);
    let y = op_get_y(ct);
    let piece = op_get_piece(ct);
    let rot = op_get_rotation(ct);
    minos_positions(x, y, piece, rot)
}

const fn op_set_x(op: i32, x: i32) -> i32 {
    (op & !(0xf << 5)) | (x << 5)
}

const fn op_set_y(op: i32, y: i32) -> i32 {
    (op & !0x1f) | y
}

const fn abs_update(op: i32, abs_y: i32) -> i32 {
    (abs_y << 14) | (op & 0x3fff)
}

const fn abs_get_abs_y(ct: i32) -> i32 {
    (ct >> 14) & 0x1f
}

const fn abs_strip_y(ct: i32) -> i32 {
    ct >> 5
}

const fn abs_decode(ct: i32) -> (u8, u8, i32, i32) {
    op_decode(ct & 0x3fff)
}

const fn bottom_left_to_center_mino(x: i32, y: i32, piece: u8, rotation: u8) -> (i32, i32) {
    let rots = piece_rotations(piece);
    if rots.is_empty() {
        return (x, y);
    }
    let rot = (rotation as usize) % rots.len();
    let offsets = &rots[rot];
    let center_index = (rotation as usize) / rots.len();
    let (bx, by) = offsets[center_index];
    (x + bx, y + by)
}

const fn is_mino_piece(m: u8) -> bool {
    m != M_EMPTY && m != M_X
}

const fn clear_offset(y: i32, rows_cleared: u32) -> i32 {
    let mut y = y;
    let mut cleared = rows_cleared;
    let mut mask = (1u32 << (y + 1)) - 1;
    while cleared & mask != 0 {
        while cleared & mask != 0 {
            cleared &= cleared - 1;
            y += 1;
        }
        mask = (1u32 << (y + 1)) - 1;
    }
    y
}

fn find_line_clears(field: &EncodedFieldXFill, rows_modified: u32) -> u32 {
    let mut rows_cleared = 0u32;
    let mut rm = rows_modified;
    while rm != 0 {
        let row = 31 - rm.leading_zeros() as i32;
        if row >= 0 && (row as usize) < field.get_height() && field.is_line_clear(row as usize) {
            rows_cleared |= 1 << row;
        }
        rm &= !(1 << row);
    }
    rows_cleared
}

fn clear_lines(field: &mut EncodedFieldXFill, rows_to_be_cleared: u32) {
    let mut r = rows_to_be_cleared;
    while r != 0 {
        let row = 31 - r.leading_zeros() as i32;
        field.line_clear(row as usize);
        r &= !(1 << row);
    }
}

const fn field_at(field: &EncodedFieldXFill, x: i32, y: i32) -> u8 {
    if x < 0 || x >= 10 || y < 0 || y >= field.get_height() as i32 {
        0
    } else {
        field.at(x as usize, y as usize)
    }
}

fn check_would_float_piece(field: &EncodedFieldXFill, y: i32, minos: i64) -> bool {
    if y <= 1 {
        return false;
    }
    let mut supported_above = true;
    let mut bottom_positions = Vec::new();
    let mut tmp = minos;
    for _ in 0..4 {
        let pos = get_mino(tmp);
        let below_is_x = if pos.1 > 0 {
            field_at(field, pos.0, pos.1 - 1) == M_X
        } else {
            false
        };
        supported_above = supported_above && (pos.1 != y) && below_is_x;
        if pos.1 == y {
            bottom_positions.push(pos);
        }
        tmp = next_mino(tmp);
    }
    if supported_above {
        return false;
    }
    let mut x_heights: u32 = 0;
    let target: u32 = (1u32 << y as u32) - (1u32 << ((y - 5).max(0) as u32));
    for pos in bottom_positions {
        for new_y in ((y - 5).max(0))..y {
            let val = field_at(field, pos.0, new_y);
            let xint = (val >> 3) & 1;
            if xint == 1 {
                x_heights |= 1u32 << new_y as u32;
            }
        }
        if x_heights == target {
            return false;
        }
    }
    true
}

fn get_new_start(
    field: &EncodedFieldXFill,
    blx: i32,
    bly: i32,
    minos: i64,
    floating_pieces: bool,
) -> (i32, i32) {
    if !floating_pieces && check_would_float_piece(field, bly, minos) {
        return (0, (bly - 4).max(0));
    }
    let mut rm_pos = get_mino(minos);
    let mut tmp = next_mino(minos);
    while tmp > 0 {
        let pos = get_mino(tmp);
        if pos.0 > rm_pos.0 && bly == pos.1 {
            rm_pos = pos;
        }
        tmp = next_mino(tmp);
    }
    let height = field.get_height() as i32;
    if floating_pieces || bly == 0 || bly == height {
        let x = (rm_pos.0 + 1) % 10;
        let y = bly + (rm_pos.0 + 1) / 10;
        return (x, y);
    }
    // J hanging from left
    if blx >= 1 {
        if field_at(field, blx - 1, bly - 1) == M_J && field_at(field, blx, bly + 1) == M_J {
            return (blx - 1, bly - 1);
        }
    }
    // L hanging from right
    if rm_pos.0 < 9 {
        if field_at(field, rm_pos.0 + 1, rm_pos.1 - 1) == M_L
            && field_at(field, rm_pos.0, rm_pos.1 + 1) == M_L
        {
            return (rm_pos.0 + 1, rm_pos.1 - 1);
        }
    }
    // L or S hanging from left
    if blx >= 2 {
        let left = field_at(field, blx - 2, bly);
        let above = field_at(field, blx, bly + 1);
        let mask = (1 << M_L) | (1 << M_S);
        if left == above && (mask & (1 << left)) != 0 {
            return (blx - 2, bly);
        }
    }
    // T, L, J, Z hanging from left
    if blx >= 1 {
        let left = field_at(field, blx - 1, bly);
        let mask = (1 << M_T) | (1 << M_L) | (1 << M_L) | (1 << M_Z);
        if (mask & (1 << left)) != 0 {
            if left == M_J {
                if field_at(field, blx, bly + 1) == M_X && field_at(field, blx, bly + 2) == M_J {
                    return (blx - 1, bly);
                }
            } else if left == field_at(field, blx, bly + 1) {
                return (blx - 1, bly);
            }
        }
    }
    let x = (rm_pos.0 + 1) % 10;
    let y = bly + (rm_pos.0 + 1) / 10;
    (x, y)
}

fn find_colored_mino(
    x0: i32,
    y0: i32,
    field: &EncodedFieldXFill,
    order: &Option<Vec<u8>>,
    hold: i32,
) -> Option<(i32, i32, i32)> {
    let height = field.get_height() as i32;
    let mut x = x0;
    let mut y = y0;
    while y < height {
        while x < 10 {
            let piece = field.at(x as usize, y as usize);
            if !is_mino_piece(piece) {
                x += 1;
                continue;
            }
            if y == height - 1 && piece != M_I {
                x += 1;
                continue;
            }
            let mut order_index = -1;
            if let Some(ord) = order {
                for i in 0..(hold + 1) as usize {
                    if i < ord.len() && ord[i] == piece {
                        order_index = i as i32;
                    }
                }
                if order_index == -1 {
                    x += 1;
                    continue;
                }
            }
            return Some((x, y, order_index));
        }
        y += 1;
        x = 0;
    }
    None
}

fn check_placeable(
    operation: i32,
    field: &EncodedFieldXFill,
    floating_pieces: bool,
    srs180: bool,
) -> i64 {
    let height = field.get_height() as i32;
    let minos = op_positions(operation);
    if minos == -1 {
        return -1;
    }
    let piece = op_get_piece(operation);
    let mut floating = !floating_pieces;
    let mut tmp = minos;
    for _ in 0..4 {
        let pos = get_mino(tmp);
        if pos.1 >= height {
            return -1;
        }
        if field.at(pos.0 as usize, pos.1 as usize) != piece {
            return -1;
        }
        let below_is_x = if pos.1 > 0 {
            field.at(pos.0 as usize, (pos.1 - 1) as usize) == M_X
        } else {
            false
        };
        floating = floating && (pos.1 != 0 && !below_is_x);
        tmp = next_mino(tmp);
    }
    if floating {
        return -1;
    }
    if srs180 && !check_srs180(field, operation) {
        return -1;
    }
    minos
}

const fn get_new_rows_cleared(rows_cleared_no_offset: u32, rows_cleared: u32) -> u32 {
    let mut new_rows_cleared = rows_cleared;
    let mut r = rows_cleared_no_offset;
    while r > 0 {
        let row = 31 - r.leading_zeros() as i32;
        let new_row = clear_offset(row, rows_cleared);
        new_rows_cleared |= 1 << new_row;
        r &= !(1 << row);
    }
    new_rows_cleared
}

fn count_pieces(field: &EncodedFieldXFill) -> i32 {
    let mut freq = [0u8; 8];
    let mut count = 0;
    let height = field.get_height();
    for y in 0..height {
        for x in 0..10 {
            let c = field.at(x, y);
            if is_mino_piece(c) {
                if (c as usize) < freq.len() {
                    freq[c as usize] += 1;
                    count += (freq[c as usize] / 4) as i32;
                    freq[c as usize] %= 4;
                }
            }
        }
    }
    if freq.iter().all(|v| *v == 0) {
        count
    } else {
        -1
    }
}

fn place_piece(field: &mut EncodedFieldXFill, minos: i64) -> u32 {
    let mut rows_modified = 0u32;
    let mut tmp = minos;
    for _ in 0..4 {
        let pos = get_mino(tmp);
        field.unset(pos.0 as usize, pos.1 as usize);
        field.set(pos.0 as usize, pos.1 as usize, M_X);
        rows_modified |= 1 << (pos.1 as u32);
        tmp = next_mino(tmp);
    }
    rows_modified
}

fn duplicate_glue(array: &[i32], arrays: &[Vec<i32>]) -> bool {
    let stripped: Vec<i32> = array.iter().map(|&op| op >> 5).collect();
    let set: std::collections::HashSet<i32> = stripped.iter().cloned().collect();
    for arr in arrays {
        if array.len() != arr.len() {
            return false;
        }
        let abs_arr: Vec<i32> = arr.iter().map(|&op| op >> 5).collect();
        if abs_arr.iter().all(|op| set.contains(op)) {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// glue DFS
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct GlueState {
    x0: i32,
    y0: i32,
    field: EncodedFieldXFill,
    operations: Vec<i32>,
    rows_cleared: u32,
    order: Option<Vec<u8>>,
}

fn glue_search(
    initial_field: EncodedFieldXFill,
    solution_limit: i32,
    floating_pieces: bool,
    initial_order: Option<Vec<u8>>,
    hold: i32,
    srs180: bool,
) -> Vec<Vec<i32>> {
    let num_pieces = count_pieces(&initial_field);
    if num_pieces == -1 {
        return vec![];
    }
    if num_pieces == 0 {
        return vec![vec![]];
    }

    let mut stack: Vec<GlueState> = vec![GlueState {
        x0: 0,
        y0: 0,
        field: initial_field,
        operations: vec![],
        rows_cleared: 0,
        order: initial_order,
    }];
    let mut solutions: Vec<Vec<i32>> = vec![];

    while let Some(state) = stack.pop() {
        let GlueState {
            x0,
            y0,
            field,
            operations,
            rows_cleared,
            order,
        } = state;

        let colored = find_colored_mino(x0, y0, &field, &order, hold);
        if colored.is_none() {
            continue;
        }
        let (x, y, order_index) = colored.unwrap();
        let piece = field.at(x as usize, y as usize);

        // push current state starting at new x, y
        stack.push(GlueState {
            x0: (x + 1) % 10,
            y0: y + (x + 1) / 10,
            field: field.clone(),
            operations: operations.clone(),
            rows_cleared,
            order: order.clone(),
        });

        let num_rotations = piece_rotations(piece).len() as i32;
        for rotation in 0..num_rotations {
            let (cx, cy) = bottom_left_to_center_mino(x, y, piece, rotation as u8);
            let operation = op_encode(piece, rotation as u8, cx, cy);
            let minos = check_placeable(operation, &field, floating_pieces, srs180);
            if minos == -1 {
                continue;
            }

            let mut new_field = field.clone();
            let rows_modified = place_piece(&mut new_field, minos);
            let rows_to_be_cleared = find_line_clears(&new_field, rows_modified);
            clear_lines(&mut new_field, rows_to_be_cleared);

            let abs_y = clear_offset(op_get_y(operation), rows_cleared);
            let operation = abs_update(operation, abs_y);

            if operations.len() + 1 == num_pieces as usize && !new_field.check_colored() {
                let mut new_ops = operations.clone();
                new_ops.push(operation);
                if !duplicate_glue(&new_ops, &solutions) {
                    solutions.push(new_ops);
                }
                if solution_limit > 0 && solutions.len() == solution_limit as usize {
                    return solutions;
                }
                continue;
            }

            let new_rows_cleared = get_new_rows_cleared(rows_to_be_cleared, rows_cleared);

            let mut new_x = 0;
            let mut new_y = 0;
            if rows_to_be_cleared == 0 && order.is_none() && !srs180 {
                let (sx, sy) = get_new_start(&field, x, y, minos, floating_pieces);
                new_x = sx;
                new_y = sy;
            }

            let mut new_order = order.clone();
            if let Some(ref mut o) = new_order {
                if order_index >= 0 && (order_index as usize) < o.len() {
                    o.remove(order_index as usize);
                }
            }

            let mut new_ops = operations.clone();
            new_ops.push(operation);
            stack.push(GlueState {
                x0: new_x,
                y0: new_y,
                field: new_field,
                operations: new_ops,
                rows_cleared: new_rows_cleared,
                order: new_order,
            });
        }
    }

    solutions
}

// ---------------------------------------------------------------------------
// SRS 180
// ---------------------------------------------------------------------------

fn check_collision(field: &EncodedFieldXFill, operation: i32) -> bool {
    let minos = op_positions(operation);
    if minos == -1 {
        return true;
    }
    let mut tmp = minos;
    while tmp > 0 {
        let pos = get_mino(tmp);
        if pos.0 >= 0 && pos.0 < 10 && pos.1 >= 0 && pos.1 < field.get_height() as i32 {
            if field.at(pos.0 as usize, pos.1 as usize) == M_X {
                return true;
            }
        }
        tmp = next_mino(tmp);
    }
    false
}

fn kick(field: &EncodedFieldXFill, operation: i32, init: u8, target: u8) -> i32 {
    let piece = op_get_piece(operation);
    for (dx, dy) in get_kicks(piece, init, target) {
        let new_op = operation + (*dx << 5) + *dy;
        if !check_collision(field, new_op) {
            return new_op;
        }
    }
    -1
}

// kick tables
fn offsets_2x3() -> Vec<Vec<Vec<i32>>> {
    vec![
        vec![vec![0, 0], vec![0, 0], vec![0, 0], vec![0, 0], vec![0, 0]],
        vec![vec![0, 0], vec![1, 0], vec![1, -1], vec![0, 2], vec![1, 2]],
        vec![vec![0, 0], vec![0, 0], vec![0, 0], vec![0, 0], vec![0, 0]],
        vec![
            vec![0, 0],
            vec![-1, 0],
            vec![-1, -1],
            vec![0, 2],
            vec![-1, 2],
        ],
    ]
}
fn offsets_180_2x3() -> Vec<Vec<Vec<i32>>> {
    vec![
        vec![vec![0, 0], vec![0, 1]],
        vec![vec![0, 0], vec![1, 0]],
        vec![vec![0, 0], vec![0, 0]],
        vec![vec![0, 0], vec![0, 0]],
    ]
}
fn offsets_1x4() -> Vec<Vec<Vec<i32>>> {
    vec![
        vec![vec![0, 0], vec![-1, 0], vec![2, 0], vec![-1, 0], vec![2, 0]],
        vec![vec![-1, 0], vec![0, 0], vec![0, 0], vec![0, 1], vec![0, -2]],
        vec![
            vec![-1, 1],
            vec![1, 1],
            vec![-2, 1],
            vec![1, 0],
            vec![-2, 0],
        ],
        vec![vec![0, 1], vec![0, 1], vec![0, 1], vec![0, -1], vec![0, 2]],
    ]
}
fn offsets_180_1x4() -> Vec<Vec<Vec<i32>>> {
    vec![
        vec![vec![1, -1], vec![1, 0]],
        vec![vec![-1, -1], vec![0, -1]],
        vec![vec![0, 0], vec![0, 0]],
        vec![vec![0, 0], vec![0, 0]],
    ]
}
fn offsets_2x2() -> Vec<Vec<Vec<i32>>> {
    vec![
        vec![vec![0, 0]],
        vec![vec![0, -1]],
        vec![vec![-1, -1]],
        vec![vec![-1, 0]],
    ]
}
fn offsets_180_2x2() -> Vec<Vec<Vec<i32>>> {
    vec![
        vec![vec![1, 1]],
        vec![vec![1, -1]],
        vec![vec![0, 0]],
        vec![vec![0, 0]],
    ]
}

fn gen_kick_table(
    offsets: &[Vec<Vec<i32>>],
    offsets_180: &[Vec<Vec<i32>>],
) -> Vec<Vec<Vec<(i32, i32)>>> {
    let mut table = vec![vec![vec![]; 4]; 4];
    for a in 0..4usize {
        table[a][a] = vec![(0, 0)];
        // CW
        let b = (a + 1) & 3;
        table[a][b] = offsets[a]
            .iter()
            .zip(offsets[b].iter())
            .map(|(e, f)| (e[0] - f[0], e[1] - f[1]))
            .collect();
        // CCW
        let b = (a + 3) & 3;
        table[a][b] = offsets[a]
            .iter()
            .zip(offsets[b].iter())
            .map(|(e, f)| (e[0] - f[0], e[1] - f[1]))
            .collect();
        // 180
        let b = (a + 2) & 3;
        table[a][b] = offsets_180[a]
            .iter()
            .zip(offsets_180[b].iter())
            .map(|(e, f)| (e[0] - f[0], e[1] - f[1]))
            .collect();
    }
    table
}

fn kick_tables() -> &'static Vec<Vec<Vec<Vec<(i32, i32)>>>> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Vec<Vec<Vec<Vec<(i32, i32)>>>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let t2x3 = gen_kick_table(&offsets_2x3(), &offsets_180_2x3());
        let t1x4 = gen_kick_table(&offsets_1x4(), &offsets_180_1x4());
        let t2x2 = gen_kick_table(&offsets_2x2(), &offsets_180_2x2());
        vec![
            t2x3.clone(),
            t1x4,
            t2x3.clone(),
            t2x3.clone(),
            t2x3.clone(),
            t2x3.clone(),
            t2x2,
        ]
    })
}

fn get_kicks(piece: u8, init: u8, target: u8) -> &'static [(i32, i32)] {
    let km = kick_tables();
    let table = &km[(piece as usize) - 1];
    &table[init as usize][target as usize]
}

fn check_srs180(field: &EncodedFieldXFill, operation: i32) -> bool {
    let height = field.get_height() as i32;
    let start_op = op_set_y(op_set_x(operation, 4), height);
    if operation == start_op {
        return true;
    }

    let mut global_visited = [0i32; 512];
    let mut get_set_visited = |idx: i32| -> bool {
        let word = (idx >> 5) as usize;
        let bit = idx & 0x1f;
        let mask = 1 << bit;
        let val = (global_visited[word] & mask) != 0;
        global_visited[word] |= mask;
        val
    };

    let mut queue: VecDeque<i32> = VecDeque::new();
    queue.push_back(start_op);
    get_set_visited(start_op);

    while let Some(curr) = queue.pop_front() {
        let mut neighbors = [-1i32; 6];
        // left
        if op_get_x(curr) > 0 {
            neighbors[0] = curr - (1 << 5);
        } else {
            neighbors[0] = -1;
        }
        // right
        if op_get_x(curr) < 9 {
            neighbors[1] = curr + (1 << 5);
        } else {
            neighbors[1] = -1;
        }
        // down
        if op_get_y(curr) > 0 {
            neighbors[2] = curr - 1;
        } else {
            neighbors[2] = -1;
        }
        // rotations
        let curr_rot = op_get_rotation(curr);
        let base = curr & !(0x3 << 9);
        let cw = (curr_rot + 1) & 3;
        let ccw = (curr_rot + 3) & 3;
        let r180 = (curr_rot + 2) & 3;

        let mut n3 = base | ((cw as i32) << 9);
        let mut n4 = base | ((ccw as i32) << 9);
        let mut n5 = base | ((r180 as i32) << 9);

        n3 = kick(field, n3, curr_rot, cw);
        n4 = kick(field, n4, curr_rot, ccw);
        n5 = kick(field, n5, curr_rot, r180);

        neighbors[3] = n3;
        neighbors[4] = n4;
        neighbors[5] = n5;

        for i in 0..6usize {
            let neighbor = neighbors[i];
            if neighbor == -1 {
                continue;
            }
            if neighbor == operation {
                return true;
            }
            if !get_set_visited(neighbor) {
                if i >= 3 || !check_collision(field, neighbor) {
                    queue.push_back(neighbor);
                }
            }
        }
    }

    false
}

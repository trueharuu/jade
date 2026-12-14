//! Terminal rendering, adapted from rue's `bin` crate.

use jade_core::board::Board;
use jade_core::piece::{MASK, PIVOT, Piece};

/// Vertical bar.
pub const BAR: &str = "│";
/// Top-left corner.
pub const TOP_LEFT: &str = "┌";
/// Top-right corner.
pub const TOP_RIGHT: &str = "┐";
/// Bottom-left corner.
pub const BOTTOM_LEFT: &str = "└";
/// Bottom-right corner.
pub const BOTTOM_RIGHT: &str = "┘";
/// A single filled cell.
pub const CELL: &str = "\x1b[48;2;127;127;127m  \x1b[0m";
/// A single empty cell.
pub const EMPTY: &str = "  ";
/// The anchor cell of a placed piece.
pub const CENTER: &str = "<>";

/// Renders the cell for a given [`Piece`] color.
#[must_use]
pub fn cell(piece: Piece, i: &str) -> String {
    match piece {
        Piece::T => format!("\x1b[48;2;255;127;255m{i}\x1b[0m"),
        Piece::I => format!("\x1b[48;2;127;255;255m{i}\x1b[0m"),
        Piece::J => format!("\x1b[48;2;127;127;255m{i}\x1b[0m"),
        Piece::L => format!("\x1b[48;2;255;191;127m{i}\x1b[0m"),
        Piece::O => format!("\x1b[48;2;255;255;127m{i}\x1b[0m"),
        Piece::S => format!("\x1b[48;2;127;255;127m{i}\x1b[0m"),
        Piece::Z => format!("\x1b[48;2;255;127;127m{i}\x1b[0m"),
    }
}

/// Renders a single board.
#[must_use]
pub fn board<const H: usize>(board: Board<H>) -> String {
    render(board, None)
}

/// Renders a board with `piece` drawn on top.
///
/// `pivot` is the bit index of the pivot, as returned by `oracle::placements`.
#[must_use]
pub fn placement<const H: usize>(
    board: Board<H>,
    piece: Piece,
    rot: usize,
    pivot: usize,
) -> String {
    let (px, py) = PIVOT[piece as usize][rot];
    let origin = pivot - (usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs()));
    render(
        board,
        Some((piece, MASK[piece as usize][rot] << origin, 1 << pivot)),
    )
}

fn render<const H: usize>(board: Board<H>, piece: Option<(Piece, u64, u64)>) -> String {
    let mut s = String::new();
    s.push_str(TOP_LEFT);
    s.push_str(&"─".repeat(20));
    s.push_str(TOP_RIGHT);
    s.push('\n');

    for row in (0..H).rev() {
        s.push_str(BAR);
        for col in 0..10 {
            let bit: u64 = 1 << (row * 10 + col);
            let filled = match piece {
                Some((piece, _, center)) if center & bit != 0 => cell(piece, CENTER),
                Some((piece, cells, _)) if cells & bit != 0 => cell(piece, EMPTY),
                _ if board.bits() & bit != 0 => CELL.to_string(),
                _ => EMPTY.to_string(),
            };
            s.push_str(&filled);
        }
        s.push_str(BAR);
        s.push('\n');
    }

    s.push_str(BOTTOM_LEFT);
    s.push_str(&"─".repeat(20));
    s.push_str(BOTTOM_RIGHT);
    s.push('\n');
    s
}

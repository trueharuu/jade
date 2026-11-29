//! Perft model.

use std::fmt;

use clap::ValueEnum;
use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_nav::buffer::Moves;
use jade_nav::fast;

/// The move generator used by a perft run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum Model {
    /// Fast.
    #[default]
    Fast,
}

impl fmt::Display for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "fast")
    }
}

/// Generates all reachable landed placements of `piece` on `board`.
#[inline]
#[must_use]
pub fn moves(_model: Model, piece: Piece, board: Board) -> Moves {
    fast_moves(piece, board)
}

/// Bitboard-accelerated fast move generator.
#[inline]
#[must_use]
fn fast_moves(piece: Piece, board: Board) -> Moves {
    match piece {
        Piece::T => fast::generate::<{ Piece::T }, false>(&board),
        Piece::I => fast::generate::<{ Piece::I }, false>(&board),
        Piece::J => fast::generate::<{ Piece::J }, false>(&board),
        Piece::L => fast::generate::<{ Piece::L }, false>(&board),
        Piece::O => fast::generate::<{ Piece::O }, false>(&board),
        Piece::S => fast::generate::<{ Piece::S }, false>(&board),
        Piece::Z => fast::generate::<{ Piece::Z }, false>(&board),
    }
}
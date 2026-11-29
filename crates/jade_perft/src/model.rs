//! Perft model.

use std::fmt;

use clap::ValueEnum;
use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_nav::buffer::Moves;
use jade_nav::fast;
use jade_nav::oracle;

/// The move generator used by a perft run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum Model {
    #[default]
    /// Oracle.
    Oracle,
    /// Fast.
    Fast,
}

impl fmt::Display for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Oracle => write!(f, "oracle"),
            Self::Fast => write!(f, "fast"),
        }
    }
}

/// Generates all reachable landed placements of `piece` on `board` for the
/// selected model.
#[inline]
#[must_use]
pub fn moves(model: Model, piece: Piece, board: Board) -> Moves {
    match model {
        Model::Oracle => oracle_moves(piece, board),
        Model::Fast => fast_moves(piece, board),
    }
}

/// Scalar BFS oracle, dispatched over the const-generic `Piece` parameter.
#[inline]
#[must_use]
fn oracle_moves(piece: Piece, board: Board) -> Moves {
    match piece {
        Piece::T => oracle::generate::<{ Piece::T }, false>(&board),
        Piece::I => oracle::generate::<{ Piece::I }, false>(&board),
        Piece::J => oracle::generate::<{ Piece::J }, false>(&board),
        Piece::L => oracle::generate::<{ Piece::L }, false>(&board),
        Piece::O => oracle::generate::<{ Piece::O }, false>(&board),
        Piece::S => oracle::generate::<{ Piece::S }, false>(&board),
        Piece::Z => oracle::generate::<{ Piece::Z }, false>(&board),
    }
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

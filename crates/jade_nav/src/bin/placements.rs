//! Prints every placement that the oracle finds for one piece on a fixed board.

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_nav::{oracle, render};

const PIECE: Piece = Piece::T;

fn main() {
    let mut board = Board::<4>::from_bits(0);
    board.set(0, 0, true);
    board.set(1, 0, true);
    board.set(0, 1, true);
    board.set(0, 2, true);
    print!("{}", render::board(board));

    let mut count = 0;
    for (rot, placements) in oracle::placements(board, PIECE).iter().enumerate() {
        for anchor in 0..40 {
            if placements.bits() >> anchor & 1 == 0 {
                continue;
            }

            count += 1;
            println!("{PIECE:?} {rot:?}, pivot {anchor}");
            print!("{}", render::placement(board, PIECE, rot, anchor));
        }
    }
    println!("{count} placements");
}

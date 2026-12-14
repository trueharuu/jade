//! Prints the oracle and fast placements for one piece on a fixed board, and marks where they differ.

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_nav::movegen;
use jade_nav::oracle;
use jade_nav::render;

const PIECE: Piece = Piece::L;

fn main() {
    let board = Board::<4>::from_bits(0x00b9_026e_6076);
    print!("{}", render::board(board));

    let fast = movegen::placements(board, PIECE);
    let oracle = oracle::placements(board, PIECE);
    for (rot, (fast, oracle)) in fast.iter().zip(oracle.iter()).enumerate() {
        for pivot in 0..40 {
            let bit = 1 << pivot;
            let tag = match (fast.bits() & bit != 0, oracle.bits() & bit != 0) {
                (true, false) => "fast only",
                (false, true) => "oracle only",
                _ => continue,
            };
            println!("{tag}: {PIECE:?} rot {rot}, pivot {pivot}");
            print!("{}", render::placement(board, PIECE, rot, pivot));
        }
    }
    println!(
        "fast: {}",
        fast.iter().map(|b| b.bits().count_ones()).sum::<u32>()
    );
    println!(
        "oracle: {}",
        oracle.iter().map(|b| b.bits().count_ones()).sum::<u32>()
    );
}

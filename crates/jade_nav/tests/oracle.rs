use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_nav::movegen;
use jade_nav::oracle;

const PIECES: [Piece; 7] = [
    Piece::T,
    Piece::I,
    Piece::J,
    Piece::L,
    Piece::O,
    Piece::S,
    Piece::Z,
];

fn assert_matches_oracle<const H: usize>(bits: u64) {
    let board = Board::<H>::from_bits(bits & Board::<H>::full().bits());
    for piece in PIECES {
        assert_eq!(
            movegen::placements(board, piece).map(Board::bits),
            oracle::placements(board, piece).map(Board::bits),
            "{piece:?} H={H} board {:#x}",
            board.bits()
        );
    }
}

#[test]
fn placements_match_oracle_on_random_boards() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..200 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        assert_matches_oracle::<4>(state);
        assert_matches_oracle::<6>(state);
    }
}

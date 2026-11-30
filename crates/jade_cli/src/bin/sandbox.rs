//! Sandbox.

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_core::placement::Move;
use jade_core::render;
use jade_core::rotation::Rotation;
use jade_core::spin::Spin;
use jade_nav::fast;
use jade_solve::parse_fumen;

/// Main.
pub fn main() {
    let b = parse_fumen("v115@2gRpEewhBeRpEewhCeR4Bthlwhg0AeT4Btglwhi0R4?CeglJeAgH").unwrap();
    // let mut b = Board::empty();

    // b |= Move::new(Piece::I, 0, 2, Rotation::East, Spin::None).mask();
    // b |= Move::new(Piece::J, 2, 0, Rotation::North, Spin::None).mask();
    // b |= Move::new(Piece::S, 5, 0, Rotation::North, Spin::None).mask();
    // b |= Move::new(Piece::S, 4, 1, Rotation::North, Spin::None).mask();
    // b |= Move::new(Piece::O, 3, 3, Rotation::North, Spin::None).mask();
    // b |= Move::new(Piece::Z, 7, 1, Rotation::North, Spin::None).mask();
    // b |= Move::new(Piece::L, 9, 1, Rotation::West, Spin::None).mask();

    println!("{}", render::board(&b));

    println!("{}", b.0.count_ones());

    for s in &fast::generate::<{ Piece::T }, false>(&b) {
        println!("{}", render::placement(&b, &s));
    }
}

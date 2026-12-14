use iai_callgrind::library_benchmark;
use iai_callgrind::library_benchmark_group;
use iai_callgrind::main;
use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_nav::movegen::placements;
use std::hint::black_box;

mod common;

const PIECES: [Piece; 7] = [
    Piece::T,
    Piece::I,
    Piece::J,
    Piece::L,
    Piece::O,
    Piece::S,
    Piece::Z,
];

#[library_benchmark]
#[bench::random_4(common::boards::<4>())]
fn placements_4(boards: [Board<4>; common::COUNT]) {
    for b in boards {
        for p in PIECES {
            black_box(placements(black_box(b), p));
        }
    }
}

#[library_benchmark]
#[bench::random_6(common::boards::<6>())]
fn placements_6(boards: [Board<6>; common::COUNT]) {
    for b in boards {
        for p in PIECES {
            black_box(placements(black_box(b), p));
        }
    }
}

library_benchmark_group!(
    name = placements;
    benchmarks = placements_4, placements_6
);

main!(library_benchmark_groups = placements);

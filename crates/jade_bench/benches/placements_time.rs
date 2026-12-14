use criterion::BatchSize;
use criterion::Criterion;
use criterion::criterion_group;
use criterion::criterion_main;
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

fn cases<const H: usize>() -> Vec<(Board<H>, Piece)> {
    common::boards::<H>()
        .into_iter()
        .flat_map(|b| PIECES.map(|p| (b, p)))
        .collect()
}

fn placements_time(c: &mut Criterion) {
    let cases4 = cases::<4>();
    let mut next4 = cases4.iter().cycle().copied();
    c.bench_function("placements/4", |b| {
        b.iter_batched(
            || next4.next().expect("cycle over a non-empty array"),
            |(board, piece)| black_box(placements(black_box(board), piece)),
            BatchSize::SmallInput,
        );
    });

    let cases6 = cases::<6>();
    let mut next6 = cases6.iter().cycle().copied();
    c.bench_function("placements/6", |b| {
        b.iter_batched(
            || next6.next().expect("cycle over a non-empty array"),
            |(board, piece)| black_box(placements(black_box(board), piece)),
            BatchSize::SmallInput,
        );
    });
}

criterion_group!(benches, placements_time);
criterion_main!(benches);

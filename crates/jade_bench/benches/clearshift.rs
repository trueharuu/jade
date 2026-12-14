use iai_callgrind::library_benchmark;
use iai_callgrind::library_benchmark_group;
use iai_callgrind::main;
use jade_core::board::Board;
use std::hint::black_box;

mod common;

#[library_benchmark]
#[bench::random_4(common::boards::<4>())]
fn clearshift_4(boards: [Board<4>; common::COUNT]) {
    for b in boards {
        black_box(black_box(b).clearshift());
    }
}

#[library_benchmark]
#[bench::random_6(common::boards::<6>())]
fn clearshift_6(boards: [Board<6>; common::COUNT]) {
    for b in boards {
        black_box(black_box(b).clearshift());
    }
}

library_benchmark_group!(
    name = clearshift;
    benchmarks = clearshift_4, clearshift_6
);

main!(library_benchmark_groups = clearshift);

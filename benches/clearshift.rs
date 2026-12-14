use iai_callgrind::{library_benchmark, library_benchmark_group, main};
use jade_core::board::Board;
use std::hint::black_box;

#[library_benchmark]
fn clearshift_4() -> Board<4> {
    black_box(Board::<4>::from_bits(0x3ff_017ff)).clearshift()
}

#[library_benchmark]
fn clearshift_6() -> Board<6> {
    black_box(Board::<6>::from_bits((0x3ff << 50) | (0x2a5 << 30) | 0x3ff)).clearshift()
}

library_benchmark_group!(
    name = clearshift;
    benchmarks = clearshift_4, clearshift_6
);

main!(library_benchmark_groups = clearshift);

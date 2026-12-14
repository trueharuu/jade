use criterion::BatchSize;
use criterion::Criterion;
use criterion::criterion_group;
use criterion::criterion_main;
use std::hint::black_box;

mod common;

fn clearshift(c: &mut Criterion) {
    let boards4 = common::boards::<4>();
    let mut next4 = boards4.iter().cycle().copied();
    c.bench_function("clearshift/4", |b| {
        b.iter_batched(
            || next4.next().expect("cycle over a non-empty array"),
            |board| black_box(board).clearshift(),
            BatchSize::SmallInput,
        );
    });

    let boards6 = common::boards::<6>();
    let mut next6 = boards6.iter().cycle().copied();
    c.bench_function("clearshift/6", |b| {
        b.iter_batched(
            || next6.next().expect("cycle over a non-empty array"),
            |board| black_box(board).clearshift(),
            BatchSize::SmallInput,
        );
    });
}

criterion_group!(benches, clearshift);
criterion_main!(benches);

//! Mean time per best-score call: `T*p4` on the jigsaw board, and `[JLO]!*p4` on PCO.

use criterion::BatchSize;
use criterion::Criterion;
use criterion::criterion_group;
use criterion::criterion_main;
use jade_score::State;
use jade_solve::fixture;
use jade_solve::memo;
use jade_solve::reference;
use std::hint::black_box;

fn best_score(c: &mut Criterion) {
    let queues = fixture::t_p4();
    let mut next = queues.iter().cycle().copied();
    c.bench_function("best_score/jigsaw/memo", |b| {
        b.iter_batched(
            || next.next().expect("cycle over a non-empty list"),
            |q| black_box(memo::best(fixture::JIGSAW, None, q, State::default())),
            BatchSize::SmallInput,
        );
    });
    c.bench_function("best_score/jigsaw/reference", |b| {
        b.iter_batched(
            || next.next().expect("cycle over a non-empty list"),
            |q| black_box(reference::best(fixture::JIGSAW, None, q, State::default())),
            BatchSize::SmallInput,
        );
    });
}

fn best_score_pco(c: &mut Criterion) {
    let queues = fixture::jlo_p4();
    let mut next = queues.iter().cycle().copied();
    // One solver for all calls: the field cache stays warm, as in an OQB tree.
    let mut solver = memo::Solver::default();
    c.bench_function("best_score/pco/warm", |b| {
        b.iter_batched(
            || next.next().expect("cycle over a non-empty list"),
            |q| black_box(solver.best(fixture::PCO, None, q, State::default())),
            BatchSize::SmallInput,
        );
    });
}

criterion_group!(benches, best_score, best_score_pco);
criterion_main!(benches);

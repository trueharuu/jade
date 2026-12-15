# SIMD batching for movegen

## Objective

Compute `placements` for four boards in one call, with AVX2 `u64x4` lanes.
Perft calls it once per node. Batching gives four nodes per call.

## Current behaviour

`placements::<H>(board, piece)` runs for one board:

- `fit` and `sky_origins` seed `reach` per rotation.
- `sky_kicks` seeds kick landings.
- A fixpoint loop grows `reach` until `reach & want` is full, or the frontier is empty.
- The result is `reach & want`, converted to pivot bits.

The loop count depends on the board. Kick loops have fixed bounds: 4 rotations, 4 targets, at most 5 kicks.

## Proposed behaviour

`placements_x4::<H>(boards: [Board<H>; 4], piece) -> [[Board<H>; 4]; 4]` returns the same result as four calls to `placements`.

The same code runs on `[u64; 4]` lanes. Each operation works on all four lanes.

## Design

- Use nightly `std::simd` with `#![feature(portable_simd)]`. The lane type is `Simd<u64, 4>`. The crate root enables the feature. The default toolchain is already nightly.
- Shifts across lanes use `Simd` shift ops. `step` shifts each lane by the same amount, so it needs no per-lane shift.
- Make `fit`, `sky_origins`, `sky_kicks`, `step`, `sky_landing` generic over the lane type, or add lane twins. Prefer one generic version, if it does not slow the scalar path.
- The fixpoint loop runs until every lane stops. A finished lane has an empty frontier, so its later passes change nothing.
- Lanes do not change the final mask. The output still applies `& want` per lane.
- `kicks` is `None` for O. The branch depends on the piece only, so all lanes take it together.
- Perft batches four sibling boards. The leaf count is unchanged, as the tests check.

## Alternatives

- **Scalar, with `u64` ops in a loop over boards.** Simple. No speed-up, because the work is the same.
- **`core::arch` AVX2 intrinsics.** Needs `unsafe` with safety comments. Use only if `std::simd` does not vectorise well.
- **Batch over rotations instead of boards.** The four rotations already share a loop body, but they have different masks and kick lists. Less regular.
- **GPU.** Larger effort. Do this first only if batching shows the CPU is the bottleneck.

## Risks

- Lanes that finish early still run the loop. The loop can run longer than one board needs.
- Register pressure may spill, which can cancel the gain.
- Lane results must match the scalar result exactly. A mismatch is a movegen bug.
- The loop bound must stay a runtime check. Do not add a fixed iteration count without a proof.

## Tests

- Unit test: `placements_x4` equals four `placements` calls, over the empty board and a set of random boards for each piece and height.
- Soak: compare `placements_x4` with `placements` over many boards, as in the existing 50,000-board soak.
- Perft: H=4 and H=6 counts must not change (`TIJLOSZ` 376,113,263 at H=6; `IOLJSZT` 1,989,861 at H=4).
- Measure: nodes/s on H=6 serial, before and after, on the same machine, several runs each.

## Status

- Step 1 done: `placements_x4` as a scalar loop, with an equality test.
- Step 2 done: every helper takes `Simd<u64, N>`. `placements` is `N = 1`, `placements_x4` is `N = 4`. One algorithm serves both, so there is no second copy.
- Counts unchanged: IOLJSZT H=4 matches the oracle (1,989,861). TIJLOSZ H=4 (1,750,926) and H=6 (376,113,263) match the baseline.
- H=6 serial measured 9.6–9.8M nodes/s, against 7.8–8.8M before. Same machine, separate runs, so treat the gain as approximate.

## Alternative: one vector per board, lanes are rotations

The user proposed one SIMD vector holding all four rotations of one board.

- `fit` and `sky_origins` need a per-lane shift and a per-lane sky row. Both work with a lane table.
- The kick step moves rotation `from` into lane `to`. That is a lane permutation, not a shift. Each `(from, to)` pair needs its own swizzle, and kick shifts differ per pair.
- Perft already has four sibling boards per node only at the top plies. Rotation lanes give four lanes per node at every ply.

Decision: finish board lanes and measure perft first. Rotation lanes need a separate plan.

## Steps

1. Add `#![feature(portable_simd)]` to `jade_nav`. Add `placements_x4` as a scalar loop over `placements`. Add the equality test. Commit nothing.
2. Make the fixpoint code lane-generic. Check the scalar path has no slowdown.
3. Add the batched perft path with four sibling boards. Check counts.
4. Measure nodes/s before and after. Keep the change only if it is faster.
5. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features`, and `cargo test --workspace`.

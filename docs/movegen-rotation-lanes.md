# Rotation lanes for movegen

## Objective

Search all four rotations of one piece in one SIMD vector. The fixpoint loop then runs once per board, not once per rotation.

## Current behaviour

`lanes` in `crates/jade_nav/src/movegen.rs` keeps four `Simd<u64, N>` values for `reach`, `frontier`, `fit` and `want`. One value holds one rotation for `N` boards.

- `step` shifts all lanes by the same amount, then masks by a column band. The band depends on `dx`, not on the rotation.
- The kick loop runs `from` by `to` by kick. Each kick has its own shift and its own `fit[to]` mask.
- For S, Z and I, the rotation count is 4. For O it is 1.

Rotations are separate arrays in code, so the compiler sees four loops over `rots`.

## Proposed behaviour

`lanes` keeps one `Simd<u64, 4>` per board (or `Simd<u64, 16>` for four boards). Lane `r` holds rotation `r`. The same `reach` update runs on every rotation together.

- `step` runs once per direction for all rotations.
- Each rotation has its own column band and its own `fit` mask. Both become per-lane constants.
- Kicks become per-lane shifts. `from` and `to` select lanes, so the kick loop runs over kick indices, not over `from` and `to`.

The output is the same as today. `placements_lanes` returns the same pivot bits for each rotation.

## Design

Layout: lane `r` is rotation `r` for one board. Row-major bits stay as they are: bit `row * 10 + col`, with origins in the same positions as now.

Per-rotation data becomes a constant vector:

- `BAND[piece]`: column band mask per rotation, for the four `dx` values used by `step`. Built at compile time per piece with a `const` table.
- `FIT_MASK[piece][from]`: not a constant. `fit` depends on the board, so `fit` stays a runtime vector.
- `KICK_SHIFT[piece][from][to][k]`: `(shift, back_shift, lane_from, lane_to)` as const data.

Kick step, per kick index `k`:

1. For each target lane `to`, take the source lanes `from` with a valid kick `k` to `to`.
2. Shift the `pending` vector by the kick shift, per lane. Use a per-lane variable shift (`Simd` shift by a `Simd` amount).
3. Mask with `fit`, then OR into `next`.

Lanes with no kick `k` get a zero shift mask and do not change.

The early exits stay. Stop when `pending` is zero in all lanes.

Use only stable and nightly `std::simd` operations already in the crate. Do not add a crate.

## Alternatives

1. **Keep four `Simd<u64, N>`, loop over rotations (current).** Simple. No change.
2. **Rotation lanes in `Simd<u64, 4>` (this plan).** One fixpoint loop per board. Lane-varying shifts and masks cost extra work per operation, so the gain depends on the data. Row-major layout stays, so the GPU layout (u64 per row) stays.
3. **Cobra-style column words.** Each `u64` holds one column, with four rotations in 16-bit lanes. Horizontal moves become word shifts, so they are cheap. Board conversion from the row-major layout costs time on each call. The layout limits height to 13 rows, and it differs from the GPU layout. Reject for now.
4. **Skip rotation 2 for S, Z and I.** Rejected. The oracle shows rotation 2 reaches cell sets that rotation 0 misses (see Risks).

## Risks

- **Lane-varying shifts may cost more than they save.** Measure with `placements_x4` and iai-callgrind before keeping the change.
- **Rotation count differs by piece.** O has one rotation, I and S and Z have four, and T, J and L have four. Lanes 1 to 3 for O are unused. The code must not write results into those lanes.
- **Sky origins.** `sky_origins` and `sky_kicks` already use per-rotation `fit`. Their lane forms must keep the same sky rows.
- **Order.** `reach` is an order-independent set. The result does not depend on the order of the lane updates, so the change can keep the fixpoint structure.
- **Rotation 2 is not a copy of rotation 0.** A test on 20,000 random H=6 boards found that rotation 2 reaches cell sets that rotation 0 does not. So the four lanes must stay separate.

## Tests

- Existing `sky_origins_match_cell_check` and the oracle comparison remain. Each must pass unchanged.
- New test: `placements` with rotation lanes equals the current `placements` for every piece, on the empty board and on random boards at H=4 and H=6.
- Perft counts at H=4 and H=6 must match the registered baselines: TIJLOSZ at H=4 is 1,750,926 with 4,197,364 nodes. At H=6 it is 376,113,263 with 426,527,558 nodes.
- Test determinism: same input gives the same output across runs.

## Findings from step 1

- The column band in `step` depends only on `dx`. It does not depend on the rotation. So the sideways and downward moves run on a `Simd<u64, 4>` with no per-lane data.
- The kick step needs more design. A target rotation can receive origins from several source rotations, each with its own shift. A single lane-wise shift does not cover that. This is why kicks stay per pair in the first version.

## Steps

1. **Rotation lanes, first version (in progress).** Add `rotations::<H, P>(board, piece) -> [u64; 4]`. Lane `r` of a `Simd<u64, 4>` holds rotation `r`. The sideways and downward moves use the vector. The kick step extracts lanes and runs one source and target pair at a time, as the current code does. The function is test-only until step 6. A test compares it with `placements` on random boards.
2. Build the per-piece `const` tables for kick shifts with lane indices. This step needs the kick design first (see Risks).
3. Port the kick loop to lane shifts, one kick index at a time, if step 2 shows that the rule holds.
4. Check the counts after each port: the test, then perft at H=4 and H=6.
5. Run the perft counts at H=4 and H=6 against the registered baselines.
6. Measure with iai-callgrind for `placements_4` and `placements_6`. Keep the change only if instructions drop. Record the numbers in the plan. Move the function out of `cfg(test)` only if it is kept.
7. If the change is kept, remove the old path. If it is not kept, delete the lane path and record the result in this file.

## Status

Step 1 is done, as a test-only function `rotations` in `movegen.rs`. It matches `placements` on 500 random boards for each piece at H=4 and H=6. Perft does not call it yet, so perft counts and speed are unchanged.

Step 3 was tried and reverted. The kick loop used per-lane shifts, with a band, a back band and a sky mask for each kick index. It matched the oracle. It was slower: placements instructions rose from 7,361,842 to 10,074,483 at H=4, and from 8,157,334 to 11,661,402 at H=6. The per-lane setup costs more than the saved loop work.

Step 2 is not needed as a separate table. The kick data in `jade_core` is already `static`. `kick_shift` and `sky_landing` take the piece as a const generic, so the compiler folds them per piece. A second table would repeat that data. Step 3 still needs one decision: how the per-lane shift for each kick is passed to the vector code.

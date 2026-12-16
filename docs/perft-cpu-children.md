# CPU child generation in perft

## Objective

Make the CPU side of perft faster: child generation and leaf counting. This helps serial, `--parallel` and `--gpu`.
Counts must not change.

## Current behaviour

- `distinct_cells` lists every placement as a cell mask, sorts and dedups.
- `successors` ORs each cell set into the parent and calls `clearshift` on every child.
- `clearshift` loops over all H rows, for every child.
- `perft_gpu` allocates new `cells` and `children` vectors on every call.
- `--gpu` does not report how long it waits on the GPU.

## Proposed behaviour

1. `--gpu` prints the time spent waiting on the GPU. Then CPU time is the rest.
2. Children come from origin sets. Rotations that share a mask share one origin set, so their OR has no duplicates. No list, no sort, no dedup. This is the rule in `docs/perft-gpu-leaves.md`, already tested against `distinct_cells`.
3. `perft_gpu` keeps one buffer per ply, as `perft` does with `Ply`.
4. Lock fast path: only rows that the piece touches can become full. If none is full, skip `clearshift`.

## Design

- One function `children(parent, placed, piece, out)` replaces `distinct_cells` in `successors` and `perft_gpu`.
  For each mask group: OR the origin sets, then for each set bit push `lock(parent, MASK << origin)`.
- `lock` checks the rows from the origin row to the origin row plus the mask height. A full row is `0x3ff` after a shift.
- `distinct_cells` stays in tests only, as the reference for the rule.

## Alternatives

- Branch-free full-row test with ten column shifts. More work per child than a check of at most four rows.
- Transposition table across parents: a dead end, 1.01x repeat rate.
- Parallel child building and CPU-GPU overlap: later, after these numbers.

## Risks

- Child order changes. Perft only sums counts, so order does not matter. The counts check this.
- Timing on this laptop varies about 30%. No valgrind on Windows, so no instruction counts here.

## Tests

- Unit test: `children` gives the same set of boards as the old `distinct_cells` path, for 5,000 boards, all pieces, H=4 and H=6.
- Perft counts: H=4 `TIJLOSZ` 1,750,926, H=4 `IOLJSZT` 1,989,861, H=6 `TIJLOSZ` 376,113,263. Serial, `--parallel`, `--gpu`.
- Measure: old and new binaries alternate. Report the best of several runs.

## Steps

1. GPU wait timing.
2. `children` from origin sets. Test, check counts, measure.
3. Per-ply buffers in `perft_gpu`. Measure.
4. `lock` fast path. Measure. Keep only if it wins.

## Status

- Step 1 done. `--gpu` prints `GPU wait`. At H=6 `TIJLOSZ` before step 2: 3.5 s to 3.8 s in total, of which 1.3 s to 1.8 s is GPU wait.
- Step 2 done. `children` builds children from origin sets. `distinct_cells` is now in tests only, as the reference.
- Step 3 done. `perft_gpu` takes one buffer per ply. No measurable change (best 2.30 s before, 2.14 s after). Kept to match `perft`.
- Step 4 rejected. No gain (best 0.88 s against 0.90 s at H=4, 2.57 s against 2.60 s with `--gpu`). It also depends on parents with no full rows, which the random-board test does not give.
- Counts match for serial, `--parallel` and `--gpu`, at H=4 `TIJLOSZ`, H=4 `IOLJSZT` and H=6 `TIJLOSZ`.

Best of alternating runs, H=6 `TIJLOSZ`. The laptop got slower during the session, so compare within a row only:

| Mode | Runs | Before step 2 | After step 2 | Before steps 1 to 4 | After steps 1 to 4 |
|---|---|---|---|---|---|
| serial | 2 | 26.8 s | 23.7 s | 39.9 s | 34.2 s |
| `--gpu` | 4 | 3.72 s | 2.66 s | 4.53 s | 3.02 s |
| `--parallel` | 3, then 5 | 9.05 s | 10.48 s | 8.47 s | 9.15 s |

- `--gpu`: 28% to 33% faster. Clear.
- Serial: 12% to 14% faster at H=6. H=4 serial gave +5% and -29% in two sessions, so no result there.
- `--parallel`: 8% to 16% slower in both sessions. Cause not known. The new binary always ran right after the old one, so heat can bias it. Check with instruction counts under WSL before more parallel work.
- Next: parallel child building, or CPU-GPU overlap. GPU wait is now near half of the `--gpu` time.

## Parallel child building in `--gpu`

`perft_gpu` now builds children on all cores with rayon. Each batch splits into chunks of 4,096 parents. The chunks join in order, so the child order and counts do not change. The last-ply count for O and the O placements also run in parallel.

Four alternating runs at H=6 `TIJLOSZ`, and three at H=4, `--gpu`:

| Height | Before | After | GPU wait |
|---|---|---|---|
| 6 | 2.31 s to 2.62 s | 2.07 s to 2.18 s | 1.59 s to 1.74 s, both |
| 4 | 0.150 s to 0.156 s | 0.116 s to 0.130 s | 0.08 s to 0.09 s, both |

- H=6: best 2.307 s to 2.073 s, 10% faster. That is about 181M nodes/s.
- CPU time outside GPU wait fell from 0.72 s to 0.93 s, to 0.46 s to 0.50 s.
- GPU wait is now about 77% of the run. More CPU work gives little. Next: overlap the CPU and GPU, or cut GPU wait.

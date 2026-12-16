# Two-ply GPU kernel

## Objective

Count the last two plies of perft on the GPU, in one dispatch. Cut GPU wait and CPU work in `perft --gpu`.

## Current behaviour

At the second-to-last ply, `perft_gpu` sends each batch to `Gpu::placements_batch`. The GPU writes 32 bytes per board. The CPU builds the children, then sends them back for `Gpu::leaves`. At H=6 `TIJLOSZ`, GPU wait is about 77% of a 2.1 s run.

## Proposed behaviour

`Gpu::two_ply(boards, first, second)` returns the child count and the leaf count over all boards. One GPU thread takes one board:

1. Find the placements of `first`, as the count kernel does.
2. For each distinct (mask, origin), build the child: OR the cells, then `clearshift`.
3. Count the distinct placements of `second` on the child.

The thread writes two `u32` values: its child count and its leaf sum. `perft_gpu` calls `two_ply` when two pieces are left. The CPU does no work for those plies.

## Design

- The generator emits the search as a body that reads `board` and `free`. The one-ply kernels and a WGSL function `count(board) -> u32` for `second` both use that body.
- Children come from origin sets, as `children` on the CPU does: walk the set bits of each mask union.
- `clearshift` is a WGSL function with the row loop unrolled for `H`. It follows `Board::clearshift`.
- 49 pipelines per height. They compile on first use (`OnceLock`), so tests and the throughput example do not pay for unused pairs.
- O runs on the GPU here. For one ply the CPU was faster for O, but splitting a pair would bring back the readback.

## Alternatives

- Children on the device for every ply, with a prefix sum. Larger change. Keep for later.
- Two-ply on the CPU only for O pairs. Add only if O pairs measure slow.

## Risks

- Thread divergence: boards have different child counts. Measure before tuning.
- Larger kernels: compile time and register pressure. Lazy pipelines limit the compile cost.
- `u32` overflow: a board has at most a few hundred children, each with at most a few hundred leaves. Far below 2^32.

## Tests

- For 1,000 random boards plus the empty board, every pair of pieces, H=4 and H=6: compare `two_ply` with a CPU reference. The reference lists the cells of each placement, deduplicates them, clears rows and lists cells again.
- Perft counts at H=4 `TIJLOSZ`, H=4 `IOLJSZT` and H=6 `TIJLOSZ` stay exact.

## Steps

1. Split the generator into a search body and an output section.
2. Add the WGSL `clearshift` and the two-ply kernel.
3. Add `Gpu::two_ply` with lazy pipelines, and its test.
4. Use it in `perft_gpu`. Check counts.
5. Measure old and new binaries in alternating runs.

## Status

Steps 1 to 5 done. `perft --gpu` uses `Gpu::two_ply` when two pieces are left. Pipelines for the queue's last pair compile before the timer.

- `two_ply` matches the CPU reference for all 49 pairs, at H=4 and H=6. The test takes about 130 s in a debug build. Where that time goes is not measured.
- Counts and node totals match serial perft: H=4 `TIJLOSZ` 1,750,926, H=4 `IOLJSZT` 1,989,861, H=6 `TIJLOSZ` 376,113,263.

Four alternating runs each, `--gpu`, `TIJLOSZ`, same laptop:

| Height | Before | After | GPU wait after |
|---|---|---|---|
| 6 | 1.12 s to 1.72 s | 0.38 s to 0.42 s | 0.32 s to 0.35 s |
| 4 | 0.100 s to 0.106 s | 0.054 s to 0.060 s | 0.041 s to 0.046 s |

- H=6: best 1.120 s to 0.381 s, 2.9 times faster. About 1.1B nodes/s.
- H=4: best 0.100 s to 0.054 s, 1.9 times faster.
- The laptop was faster in this session than in the last one. The 1.12 s baseline is the same code that gave 2.07 s before.
- GPU wait is now about 85% of the run. Next: three-ply kernels or less transfer per batch.

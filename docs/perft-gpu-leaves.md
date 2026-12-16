# Device-side leaf counting

## Objective

Count the last ply of perft on the GPU. Return one number per batch, not 32 bytes per board.
Counts must match the CPU perft exactly.

## Current behaviour

- `jade_perft --gpu` calls `Gpu::placements_batch` at every ply. The GPU returns four pivot boards per input board.
- The CPU then runs `distinct_cells` on each board: it lists every placement, sorts and dedups.
- The last ply holds 376,113,263 of 426,527,558 nodes at H=6 `TIJLOSZ`. So most of the work and transfer is at the last ply.
- H=6: `--gpu` gives 34M to 39M nodes/s. `--parallel` gives 57M. Serial gives 18.7M.

## Proposed behaviour

- New API: `Gpu::leaves(&self, boards: &[Board<H>], piece: Piece) -> u64`. It returns the sum of distinct placements over all boards.
- `perft_gpu` calls it at the last ply. Other plies keep `placements_batch`.
- The CPU `leaves` uses the same counting rule, without the sort.

## Design

### Counting rule

Two placements cover the same cells only if they have the same mask and the same origin.
Different masks give different cell sets. The origin is the lowest-left corner of the mask, so it is fixed by the cells.

So, for each piece, group the rotations by `MASK` value:

- T, J, L: four groups of one.
- S, Z, I: rotations 0 and 2 share a mask. So do 1 and 3. Two groups of two.
- O: one group of four.

The leaf count of a board is the sum, over groups, of `popcount` of the union of the group's origin sets.
The origin set of a rotation is its pivot board shifted right by `pivot_shift`.
This needs no loop over placements and no sort.

The groups are computed from `MASK` in a const, not written by hand. A unit test checks the rule against `distinct_cells` on random boards for all pieces.

### Kernel

- `shader::source` gets a second output mode. The search is the same. Only the end differs.
- Count mode writes one `u32` per board: the count above. WGSL has `countOneBits`.
- A workgroup reduction would cut the output further. Start with one `u32` per board, then measure. That is 4 bytes per board, against 32 today.
- The CPU sums the `u32` values into a `u64`.

### Rust side

- `Gpu<H>` holds a second array of seven pipelines for count mode.
- Buffers are still created per call. Reuse is a separate change, after measurement.

## Alternatives

- **Atomic add into one counter.** Fewer bytes back, but WGSL has no 64-bit atomics. Two `u32` atomics with carry add complexity. Try only if the per-board output shows in a profile.
- **Children on the device.** Lock, clear rows and append children on the GPU. Needs a prefix sum or an atomic append. This removes the transfer at the other plies. Plan it separately, after this change is measured.
- **Keep `distinct_cells` on the CPU.** This is the current state. It is the baseline for measurement.

## Risks

- **Rule is wrong for some piece.** The unit test against `distinct_cells` covers every piece at H=4 and H=6. The perft counts check it again.
- **CPU change moves the reference.** The CPU perft is the reference. Check its counts at H=4 and H=6 against the baselines before any GPU work.
- **No gain.** If the GPU time does not fall, the limit is not transfer. Then measure with timestamp queries before more work.

## Tests

- Unit test: the popcount rule equals `distinct_cells(...).len()` for 5,000 random boards, all pieces, H=4 and H=6.
- GPU test: `Gpu::leaves` equals the sum of the CPU rule, same boards. Skip without an adapter.
- Perft: H=4 `TIJLOSZ` 1,750,926. H=4 `IOLJSZT` 1,989,861. H=6 `TIJLOSZ` 376,113,263. For serial, `--parallel` and `--gpu`.
- Measure: nodes/s for serial, `--parallel` and `--gpu` at H=6, before and after, same machine.

## Steps

1. CPU: add the popcount rule and use it in `leaves`. Test it. Check perft counts. Measure serial and parallel.
2. GPU: add count mode to `shader::source`, and `Gpu::leaves`. Test against the CPU.
3. Use `Gpu::leaves` in `perft_gpu` at the last ply. Check counts. Measure.
4. Record numbers here and in `docs/movegen-gpu.md`. Decide on children on the device.

## Status

- Steps 1 to 3 done.
- `distinct_count` in `jade_perft` uses the popcount rule. A test checks it against `distinct_cells` on 5,000 boards, all pieces, H=4 and H=6.
- `Gpu::leaves` uses a count-mode kernel. A test checks it against a CPU count that lists every cell set.
- `perft_gpu` calls `Gpu::leaves` at the last ply, except for O.
- Perft counts match for serial, `--parallel` and `--gpu`: H=4 `TIJLOSZ` 1,750,926, H=4 `IOLJSZT` 1,989,861, H=6 `TIJLOSZ` 376,113,263.

H=6 `TIJLOSZ`, nodes/s. Same laptop. Old and new binaries alternate, two rounds:

| Mode | Before, round 1 | After, round 1 | Before, round 2 | After, round 2 |
|---|---|---|---|---|
| serial | 11.9M | 17.8M | 7.8M | 9.9M |
| `--parallel` | 45.0M | 41.8M | 38.4M | 49.6M |
| `--gpu` | 26.7M | 123.5M | 25.0M | 107.6M |

- `--gpu` is 4.3 to 4.6 times faster. This is far above the noise.
- Serial is 27% to 49% faster. The laptop slowed between rounds, so the size is not certain. Confirm with instruction counts.
- `--parallel` gives no clear result: -7% and +29%.
- Next: decide on children on the device. First measure transfer against kernel time at the other plies.

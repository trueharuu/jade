# Resume

Start here. Read this file, then the one plan that matches the task.

## Where things stand

- Commit `91eb481` is `HEAD`. The tree is clean.
- Movegen (`crates/jade_nav`) is fast and correct against the oracle. Counts match the baselines.
- Plan for the next big step: `docs/movegen-gpu.md`. Step 1 (backend choice) is done. Step 2 (`crates/jade_gpu` device probe) is done.
- The probe finds no hardware GPU under WSL. Its test skips there.
- On native Windows the probe finds Intel(R) UHD Graphics (integrated, Vulkan, subgroup size 8 to 32).
- GPU steps 3 to 5 are done. `Gpu::placements_batch` matches the CPU for all pieces at H=4 and H=6.
- Step 6 is done. The GPU gives 15 to 21M boards/s at batch 2^20, against 2 to 2.5M for CPU x4. O is the exception: the CPU wins. See the table in `docs/movegen-gpu.md`.

## Numbers to beat

Queue `TIJLOSZ`, empty board, serial. Counts must match exactly.

| Height | Count | Nodes/s (last measured) |
|---|---|---|
| 4 | 1,750,926 | about 5.5M |
| 6 | 376,113,263 | about 9.1M to 13.9M |

Goal: 100M nodes/s single-threaded at H=6. Measure before and after each change, on one machine.

Instruction counts for `placements` at HEAD (iai-callgrind, `cargo bench -q -p jade_bench --bench placements`):
- H=4: 7,361,842
- H=6: 8,157,334

Wall-clock varies about 30%. Use instruction counts for small changes.

## Commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features
cargo test --workspace
cargo run -q --release -p jade_perft -- TIJLOSZ --height 6
```

## Rules (from AGENTS.md and the user)

- Never commit. The maintainer makes all commits. Propose a message in Conventional Commits form.
- No co-author lines.
- Never run `python`. Edit with the edit tool.
- Write `mina` in lowercase.
- Prose follows ASD-STE100. Short sentences, active voice, British spelling.
- Large or risky change: write a plan in `docs/` first.
- Performance claims need same-machine numbers.
- Movegen is the reference. Every backend must match it exactly.

## Dead ends (do not retry without new data)

- Per-lane kick shifts for rotation lanes: +37% to +43% instructions.
- Dropping `reduce_or` early exits in the kick loop: +16%.
- Forced inlining of `step` and `band`: no change.
- Skipping rotation 2 for S, Z, I (canonicalisation): wrong on 16,161 of 60,000 oracle checks.
- Skipping kick steps: not valid. The first-kick rule needs every step.
- From fusion: perft transposition table, reusing the parent reach set, Kogge-Stone sweeps on the CPU.

## Open items

- `jade_perft --gpu` counts the last ply on the GPU: 108M to 124M nodes/s at H=6 `TIJLOSZ`. See `docs/perft-gpu-leaves.md`.
- CPU child generation: see `docs/perft-cpu-children.md`. `--gpu` builds children on all cores and takes about 2.1 s at H=6. GPU wait is about 77% of that. `--parallel` may be 8% to 16% slower: not confirmed, check with instruction counts under WSL.
- Two-ply kernel: `--gpu` counts the last two plies in one dispatch. H=6 `TIJLOSZ` takes about 0.4 s, about 1B nodes/s. See `docs/perft-gpu-two-ply.md`.
- Next: more plies per kernel, or less transfer per batch.
- Spin detection: done on the CPU (`movegen::placements_spin`, `oracle::placements_spin`). See `docs/spins.md`. Open: instruction counts for `Spins::None` under WSL. GPU stays without spins.
- Queue type for perft (jade_old `Queue`): not started.
- Allocation review in perft: per-ply buffers done in `perft_gpu`. `jade_gpu` still creates GPU buffers per call.
- Packed or cobra-style column layout: parked.

## Where to look

- `docs/movegen-gpu.md`: GPU plan and status.
- `docs/memory-summary.md`: user preferences and baselines.
- `docs/movegen-simd-batch.md`: the batched CPU path that the GPU plan builds on.
- `crates/jade_nav/src/movegen.rs`: movegen. `lanes` is the core loop.
- `crates/jade_nav/src/oracle.rs`: the reference.
- `crates/jade_core/src/piece.rs`: masks, pivots, kick tables.

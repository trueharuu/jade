# Resume

Start here. Read this file, then the one plan that matches the task. `docs/scope.md` holds the rules of the game. `docs/jade-old.md` lists what the rewrite must do. The OQB tree generator is the main goal.

## Where things stand

- Movegen (`crates/jade_nav`) is correct against the oracle. Movegen work is closed for now (mina, 2026-12-16).
- `movegen::placements_spin` reports spins under `Spins::None`, `T` and `All`. Every kind per placement is reported. See `docs/spins.md`.
- Perft (`crates/jade_perft`) runs serial, `--parallel` or `--gpu`. `--gpu` counts the last two plies in one kernel. Perft does not model hold (mina).
- The GPU code (`crates/jade_gpu`) runs on the Intel UHD adapter of the dev laptop. It has no spins.

## Numbers to beat

Queue `TIJLOSZ`, empty board. Counts must match exactly.

| Height | Count | Serial | `--gpu` |
|---|---|---|---|
| 4 | 1,750,926 | about 1 s | about 0.06 s |
| 6 | 376,113,263 | 19 s to 35 s | about 0.4 s, about 1B nodes/s |

Measure before and after each change, on one machine.

Instruction counts for `placements` (iai-callgrind under WSL, `cargo bench -q -p jade_bench --bench placements`), before the spin work:
- H=4: 7,361,842
- H=6: 8,157,334

Wall-clock on the dev laptop varies a lot. Use instruction counts for small changes.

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

## Worklist

In order:

1. Scoring: done, `crates/jade_score`. See `docs/scoring.md`.
2. Best PC score search, with hold and a queue type. Plan: `docs/best-score.md`.
3. The OQB tree. See `docs/jade-old.md`. Needs 2.
4. Later: a Jstris Ultra bot, and the Jstris replay decoder (`docs/jstris-replay-format.md`). No code yet. It does not depend on 1 to 3.

Parked:

- `--parallel` may be 8% to 16% slower after `docs/perft-cpu-children.md`. Not confirmed.
- More plies per GPU kernel, or less transfer per batch. See `docs/perft-gpu-two-ply.md`.
- `jade_gpu` creates GPU buffers per call.
- GPU spins.
- The debug test suite takes about 2.5 minutes, mostly the two-ply GPU test.
- Packed or cobra-style column layout.

## Where to look

- `docs/scope.md`: game rules, kicks and scoring.
- `docs/scoring.md`: scoring rules and the `jade_score` crate.
- `docs/jade-old.md`: what jade_old does, and the target for the rewrite.
- `docs/best-score.md`: the best PC score search plan. Step 1 is done: `crates/jade_solve` has the queue, hold and the reference search, with tests.
- `docs/pc-feasibility.md`: PC feasibility tests, parity, and legal boards.
- `docs/spins.md`: spin rules and design.
- `docs/movegen-origin.md`, `docs/movegen-simd-batch.md`: movegen design.
- `docs/movegen-gpu.md`, `docs/perft-*.md`: GPU and perft plans and results.
- `crates/jade_nav/src/movegen.rs`: movegen. `search` is the core loop.
- `crates/jade_nav/src/oracle.rs`: the reference.
- `crates/jade_core/src/piece.rs`: masks, pivots, kick tables.

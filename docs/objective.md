# Jade movegen: objectives for the next session

Repo: `trueharuu/jade`. Local copy: `~/git/jade`.

## Goal

A fast Tetris move generator for 4-line and 6-line boards, with a GPU path for batches. Scope is in `movegen/scope.md`.

## Decisions made

- Board: one `u64`, 10 columns by 6 rows. Bit index is `row * 10 + col`, row 0 at the bottom.
- Height: a const generic `Board<const H: u32>`, with `H` either 4 or 6. Not cargo features.
- Line clears: full rows move to the bottom and stay set. Returns the number of full rows.
- Kicks: SRS 90 degrees and the tetra-tools Jstris 180 table. `(0,0)` tested first.
- Scoring: the `jade_old` model. Attack and finesse are out of scope.
- CPU movegen is the reference. Every other backend must match it exactly.
- GPU backend: wgpu with WGSL, chosen because the target GPU is an RX 580 (AMD). Test in WSL first. Benchmark natively on Windows later, because WSL adds a Vulkan translation layer.
- Batch API: one GPU dispatch handles many (board, piece) pairs, with fixed-size output per entry.

## Repo rules

- `AGENTS.md` at the repo root (committed). Key points:
  - Agents never commit or co-author. Use Conventional Commits in proposed messages only.
  - ASD-STE100 prose. British spelling.
  - Performance first, then conciseness, then clarity.
  - Large changes need a plan in `docs/` first.
  - Never run `python`. Use the edit tool.
- Owner: mina. She writes code; the agent reviews and answers questions. The agent does not write the implementation unless asked.

## Next step

Step 1: `crates/jade_core` board type with `clearshift`, plus a brute-force test on random boards for both `H` values. Mina writes it; the agent reviews. Steps 2 to 4 (pieces and collision maps, CPU movegen, wgpu kernel) follow after review.

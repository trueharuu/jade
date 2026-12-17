# jade_old feature map

jade is a rewrite of `trueharuu/jade_old`. It must give the same results, and be much faster. This file lists what jade_old does, so the rewrite has a target. It does not describe how jade_old does it.

Source: `trueharuu/jade_old` at `278ed9b`, read on 2026-12-17.

## Goal

The OQB tree generator is the main product (mina). Every other feature serves it or shares its parts.

## OQB tree generator (`jade_oqb`, `jade tree`)

Input: a field, a visible queue, the first piece as the held piece, and the bag of hidden pieces that are still to come.

- The tree alternates two kinds of node: a choice of placement (active piece or hold), then one child per piece that the bag can reveal next.
- When the bag is empty, it refills with all seven pieces.
- A placement's cost is the sum of its children's costs. Each node keeps the best placement. So the tree maximises the total score over all reveals, which is the expected score times the queue count.
- A leaf comes when the known pieces are enough to finish the perfect clear, or at the depth cutoff. The leaf cost is the best PC score of the rest of the queue (see `jade_score` below).
- A leaf with no PC is `capped` with cost 0. With `--partial`, it scores the best path that does not PC.
- `--strict` stops when the field, queue and hold have exactly enough pieces. Without it, one extra piece is kept for hold.
- Cutoffs give the queue count under each depth. With the highest possible leaf score, they bound a branch so it can be pruned.
- The root placements run in parallel. Ties go to the first placement in order, so the output is deterministic.
- Output: an indented text tree. Each line has the fumen (unglued and glued), the leaf count and the cost. Revealed pieces label the branches.
- `tools/viewer/index.html` is a browser viewer for that output.

## Parts the tree uses

- **Best PC score** (`jade_score`, `jade scoring`, `jade score`): for one queue, list every PC solution, score each one and keep the best move sequence with its events. It starts from a given hold, B2B and combo. `--partial` also scores queues that cannot PC. `score` runs this over every queue of a pattern.
- **PC solver** (`jade_solve`): decides whether a queue can PC a field. Options: hold on or off, the allowed final held pieces ("saves"), and whether a 2-line PC counts.
- **Queue and hold** (`jade_core::queue`): a fixed-capacity queue. Hold is part of every search.
- **Fumen** (`jade_solve::fumen`): read fields, write placements, and glue and unglue fumens.

## Other features

These are in jade_old. They are not the main goal, but they share the solver.

- `jade solve`: one yes or no for one pattern.
- `jade percent`: the PC rate over all queues of a pattern.
- `jade saves`: the PC rate for each saved piece.
- `jade setup`: all setups of `n` pieces that reach a PC rate, or the best ones. `--build` also lists the congruents.
- `jade congruents`: every move sequence that builds a given field.
- `jade pattern expand` and `count`: the pattern language (`jade_pattern`). It has sequences, bags (`*`, `[..]`), permutations (`p4`), exceptions, choices and filters with conditions.
- `jade render`: draws fields in the terminal.
- `check` binary: compares PC rates with the fixtures in `tests/` (jaws, jigsaw, legs, tsz).
- `weights` binary: a table of 2-line PC rates per residue and held piece, in the format of hydra's `weights.txt`.
- `jig` and `sandbox` binaries: experiments on known setups (jigsaw, pcosaw, altjaw and mirrors).
- `jade_perft`: movegen perft. jade has its own.
- `jade_graph`: empty.

## Order for the rewrite

This is a recommendation, not a decision:

1. Hold and the queue type.
2. The PC solver, then the best PC score search.
3. The OQB tree, checked against jade_old's output on the same input.
4. The other features, as they are needed.

## Best PC score: how jade_old does it

- Mode: 4-line PC only. Spins: T only, 3 corners and kick index, the same as `Spins::T`.
- Depth-first search over (board, hold, queue index). Hold is on by default. After a PC, the search goes on from an empty board while pieces remain.
- Prunes: boards with an isolated cell or an imbalanced split, and queues too short to reach 40 cells.
- A memo keeps the best score so far for each (board, hold, queue index, B2B, combo). A path that reaches a state with no higher score stops.
- There is no upper bound on the score still to come, so the search visits every reachable state.
- Candidates are tried in order of their own score. Ties keep the first solution found.

## Baseline times

`jade_cli scoring -p <queue>`, release build, dev laptop, one run each, 2026-12-17.

| Field | Queue | Time |
|---|---|---|
| empty | `TIJLOSZTIJL` | 8.0 s |
| empty | `IJLOSZTTIJL` | 3.4 s |
| empty | `OSZTIJLTIJL` | 2.9 s |
| empty | `TTIJLOSZIJL` | 6.0 s |
| jaws (`v115@9gC8FeC8GeE8EeD8FeA8JeAgH`) | `TIJLOSZIJLT` | 0.47 s |

# PC feasibility

Status: research notes. No code.

## Objective

Decide fast whether a 4-line board, a hold piece and a queue can still reach a PC. The best-score search (`docs/best-score.md`, algorithm C) and the OQB tree use it to cut dead branches before movegen runs.

Every test here must have no false negatives: if it says "no PC", there is no PC. Tests may say "maybe" when there is none.

## Sources

- `docs/Four-colour Parity Theory.md`: parity and k-remainder rules. Its section 4.2 states the limit: the rules ignore piece shapes and the field shape.
- Clearra (`daejunnom/Clearra`): a large PC toolkit. Useful parts are its notes on area checks, exact cover, and wirelyre's legal-board set. Most of the repository is release process.
- wirelyre `tetra-tools`, `legal-boards`: the set of all 4-line boards that are reachable from an empty board and can still reach a PC. GPL-3.0, so jade must not copy its code. The idea and the counts are fine to use.

## What the parity rules reduce to

Every rule in the parity document comes from one method. Give each cell a number. Sum the numbers under each piece. The sums of all pieces must equal the sum over the full field, modulo k.

- Columnar rules give a number to each column only. A line clear does not change them, because jade keeps full rows at the bottom of the board.
- Row and checkerboard rules change with line clears. Each needs a "clearshift" term that depends on the board. They are harder to use.

All columnar rules are linear functions of one thing: how many cells each piece adds to each column (its column profile, groups A to H in section 4.3). So one exact test on column profiles is at least as strong as every columnar rule together, for every modulus.

## Tests, cheapest first

### 1. Count

The empty cells, divided by 4, must not exceed the pieces left. `(40 - cells) / 4` pieces are needed.

With hold, the pieces placed are the held piece and the first queue pieces, less at most one. The one left over can be any of them, because hold can keep any one piece to the end. So there are at most `n + 1` candidate multisets of pieces, where `n` is the count needed.

### 2. Regions

Split the empty cells into connected regions that no piece can cross. Each region's size must be a multiple of 4. A cell that no piece can fill ends the PC. jade_old and wirelyre have this as the isolated-cell and imbalanced-split tests. It depends on the board only.

### 3. Column profile

For each column, count the empty cells. The pieces still to place must add exactly that many cells to each column. Each piece and rotation has a fixed column profile, for example `1-2-1` for a flat T. So the test is: can the candidate multiset be placed, ignoring gravity, order and overlap, so that the column counts match?

- It is strictly stronger than every columnar parity and k-remainder rule. A failure of any of those rules is also a failure here.
- It is not changed by line clears.
- It depends on the column counts and the piece multiset only. Both fit in a small key (30 bits and 21 bits), so the answers can be memoised.

### 4. Row and checkerboard rules

These need the clearshift term. In jade's board, a piece placed after a line clear can cover rows that are not next to each other in the final frame. Leave these out until tests 1 to 3 and 5 are measured.

### 5. Legal boards (exact, queue-free)

Let `L` be the set of boards that are reachable from an empty board and can still reach a PC with some queue. If a board was reached from an empty board and is not in `L`, no queue can PC from it.

wirelyre's set, decoded in Clearra's notes, has these counts per pieces placed:

| Pieces | Boards |
|---:|---:|
| 0 | 1 |
| 1 | 162 |
| 2 | 10,191 |
| 3 | 273,496 |
| 4 | 2,557,939 |
| 5 | 6,834,451 |
| 6 | 4,803,362 |
| 7 | 756,596 |
| 8 | 19,427 |
| 9 | 100 |
| 10 | 1 |
| total | 15,255,726 |

Their file is 23.6 MB: sorted boards, stored as differences in LEB128. As a sorted `u64` array it is about 122 MB.

wirelyre's set uses the union of Jstris and TETR.IO placements. jade must build its own set with its own movegen, so the counts will differ.

Build: search forwards from the empty board over 10 layers, with tests 1 and 2. Keep the predecessors. Then walk back from the full board and keep only boards that reach it. Clearra's notes show that a backward-only build is about 11 times larger at layer 6, so the forward pass matters.

Limits:

- A board that is not reachable from an empty board, for example a hand-made OQB field, is not covered. The search must then use its own checks.
- The board must use the same full-row convention as jade.

### 6. Queue-dependent and exact

Can (board, hold, queue position) reach a PC? This is algorithm C in `docs/best-score.md`. With `L`, that search never enters a board outside `L`, so it visits far fewer states.

## Not taken

- Tiling first, then build order (solution-finder, and Clearra's exact cover with DLX). It finds the cell sets of a PC and then checks orders with hold. The score depends on the order and the spins, so the best-score search would still have to walk the orders. It may be useful for the PC percent features later.
- Clearra's evidence ledger for each prune. jade tests each check against the reference search instead.

## Proposed experiments

1. Build `L` with jade's movegen. Record the size per layer, the build time and the file size. Compare with wirelyre's counts.
2. Run the reference search (algorithm A) on many random starts, and record the states it visits that cannot reach a PC. For each test, measure the share of those states that it removes, and its cost.
3. Keep a test only if it saves more time than it costs in the best-score benchmark.

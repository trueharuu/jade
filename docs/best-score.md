# Best PC score search

Status: step 1 done. See "Step 1 results".

## Objective

For one board, one queue and one hold piece, find the placement path with the highest score that ends in a perfect clear. Return the score and the path.

The OQB tree calls this at every leaf, so it is the most called function. The target is "nearly instant": well under 1 ms per call on the dev laptop, and less when the OQB tree reuses work between calls.

jade_old is not the reference. Its result times are in `docs/jade-old.md`, for scale only.

## Fixed for now (mina, 2026-12-17)

- Mode: 4-line. Board type `Board<4>`.
- Spins: `Spins::T`.
- Score: `jade_score`.
- Result: the best score. Any path with that score is correct. Ties are broken by a fixed rule of ours, so the output is deterministic.
- A path may hold several PCs. After a PC the board is empty and the search goes on while pieces remain.
- Hold is on. Perft does not model hold.

Out of scope for now: 6-line, `Spins::All`, saves, partial scores for paths with no PC.

## Current behaviour

- `movegen::placements_spin::<4>` gives every placement with its spin kinds.
- `Board::clearshift_with_count` and `jade_score::clear` give lines and the PC flag.
- `jade_score::State` and `Event` give the score of each placement.
- There is no hold, no queue type and no search.

## Rules of the search

State: board, hold, queue position, B2B, combo.

- Hold, as jade_old's rules give: place the front piece, or place the held piece and hold the front piece. With an empty hold, hold the front piece and place the next one.
- A placement scores `Event::score` with the state before it.
- A placement that leaves a PC resets the board to empty. Old full rows stay in the board until then, as `clear` expects.
- A path ends at a PC. Its score is the sum of its events. The best path is the maximum over all paths that end at a PC.
- When there is no such path, the result is `None`.

Two facts make the search smaller:

1. The score still to come from a state depends only on the state, not on the path to it.
2. For one child board, a spin label is never worse than a lower one. Full scores at least as much as mini, and mini at least as much as none. A spin clear keeps B2B where a plain clear can end it, and B2B never lowers a later score. So the search keeps only the best label for each child board.

## Algorithms to compare

Each one is a separate step with its own benchmark. Keep a step only if it is faster.

### A. Reference search

Plain depth-first search over every path, with no memo and no pruning. Slow but simple. It is the test reference, like the oracle for movegen. It runs only on short queues.

### B. Value memo

Depth-first search that stores the best score still to come for each state. Each state is solved once. jade_old stores the best score so far instead, so it solves a state again when a better path reaches it.

Key: board (40 bits), hold, queue position, B2B, combo. Combo only matters while lines clear in a row, so most keys have combo `None`.

### C. Reachability layer

A cheaper memo: can (board, hold, queue position) reach a PC at all? It has no B2B and no combo, so it has fewer keys, and the search can stop at the first PC it finds. The value search (B) only enters children that can reach a PC. This removes dead branches without guesses.

Before the layer, cheap tests remove dead boards. See `docs/pc-feasibility.md`.

### D. Field graph cache

Movegen depends only on (board, piece), not on the queue. Store the children of each (board, piece) pair the first time: child board, lines, best spin. Later calls read them from the table.

- In one call, a board is often reached by different paths.
- Across the OQB tree, the same boards come back for many queues.

The cache grows as calls need it. It is not built ahead of time, because its full size is not known. Step 1 measures it.

### E. Upper bound

Stop a branch when the score so far plus a bound on the score still to come cannot beat the best path found. The bound depends on lines left, pieces left and B2B: at most a B2B T-spin single per line, a zero-line T-spin per other piece, the combo and one PC bonus. Try children with a high score first.

A bound makes the memo values in B inexact, so the memo must store lower and upper limits, as an alpha-beta table does. Try E only after B, C and D, and only if it gains time.

### F. Many queues at once (for the OQB tree)

The OQB tree asks for many queues that share a board and a queue prefix. Put the queues in a trie, and search the board, the trie node and the hold together. Each shared prefix is then solved once. This changes the API, so it comes after the single-queue search is fast.

### Rejected

- jade_old's best-score-so-far memo: replaced by B.
- A search backwards from the full board: the score depends on B2B and combo, which run forwards. It does not fit.
- A full table of every 4-line field, built ahead of time: see `docs/pc-feasibility.md`. wirelyre's set of legal 4-line boards has 15.3M boards, so a board-only table is practical. It is a candidate for C.

## Design

New crate `crates/jade_solve`. It depends on `jade_core`, `jade_nav` and `jade_score`.

- `Queue`: fixed capacity, no allocation. Pieces packed 3 bits each.
- `Hold` choice: a function that gives the (piece, hold after, queue position after) options. At most two.
- `Step`: piece, rotation, origin bit, spin. Enough to rebuild the path and its fumen.
- `best(board: Board<4>, hold: Option<Piece>, queue: &Queue, state: State) -> Option<Best>`, where `Best` holds the score and the steps in a fixed-size list.
- Memo tables use a fast non-crypto hash. The cache from D lives in a struct that the caller keeps between calls. One call with a new struct is a cold call.

## Benchmark

A fixed set of starts, checked in under `crates/jade_bench`:

- Empty board with 11-piece queues: a 7-bag plus 4, and some with repeats.
- Some mid-PC boards: jaws, and boards after 3 to 6 placements from an empty board.
- Each start runs cold, then warm (the cache from D kept).

Report the mean and the worst time for each group. Report the instruction count where valgrind runs. Wall-clock time on the laptop varies by about 30%.

## Tests

- mina adds hand-checked cases: a board, a queue, the best score.
- Small cases written here, checked by hand: one piece from a PC, a TSD slot, a hold-only path, a chained PC.
- Each algorithm gives the same best score as A, on random starts with short queues.
- The path that each search returns gives the score that it reports, when played again with `jade_score`.
- Every path ends at a PC, and each step is a real placement from movegen.

## Risks

- The state count with B2B and combo may be large. Step 1 measures it.
- The cache from D may grow too large over a whole OQB tree. A size limit and a simple clear rule may be needed.
- The spin dominance fact holds for the jade_old score model only. A new score rule must check it again.

## Steps

1. Queue and hold. Then search A and the small hand-checked tests.
2. Measure: states per call, distinct boards per call, and the time of A on short queues.
3. B, checked against A. Benchmark.
4. C. Benchmark.
5. D. Benchmark cold and warm.
6. E, only if 3 to 5 leave a clear cost in branches that cannot win.
7. A plan for F, with the OQB tree.

## Step 1 results

`crates/jade_solve` has `Queue`, `takes` (the hold rules), `Step`, `Best` and `reference::best` (search A).

- Each test plays the returned path again: each step must be a movegen placement with its spin, follow the hold rules and end in a PC. The replayed score must equal the reported score.
- Hand-checked cases: a tetris PC (3800), a PC through hold, no PC, a mini single then a J double PC (3550), and a chained PC (7100).
- mina's jigsaw board with every `T*p4` queue: 587 of 840 queues PC. This matches jade_old's fixture `tests/jigsaw`.
- No single-T PC can be a spin. On a board one piece from a PC, every other cell is full, so the T can only drop in from above.
- `jade_solve` builds with `opt-level = 3` in the dev profile. Movegen is generic, so it is compiled in `jade_solve`. Without this, the debug tests take 163 s; with it, 6.5 s.

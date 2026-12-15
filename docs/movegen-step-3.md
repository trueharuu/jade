# Step 3: CPU movegen

Local plan. Not committed, because `docs/` is in `.gitignore`.

## Objective

Give one board and one piece. Return every reachable placement of that piece. Use whole-board `u64` operations. This CPU movegen is the reference. Every other backend must match it.

Out of scope: finesse, hold, garbage, attack, and scoring.

## Current behaviour

- `board.rs` has `Board<const H: usize>(u64)`, `fits` and `legal`.
- `piece.rs` has `Piece`, `Rotation`, `MASK`, `PIVOT`, `KICKS_TJLSZ` and `KICKS_I`.
- `MASK[piece][rot]` is a shape with its lowest-left cell at bit 0.
- `legal(board, mask, col, row)` tests one anchor. It loops over no cells.
- No function returns the placements of a piece.

## Proposed behaviour

`pub fn placements<const H: usize>(board: Board<H>, piece: Piece) -> [Board<H>; 4]`

- Entry `r` holds the placements in rotation `r`.
- Bit `row * 10 + col` of entry `r` is set when a piece in orientation `r` can lock with its anchor at `(col, row)`.
- The anchor is the lowest-left cell of the shape, as in `MASK`.
- Every cell of a stored position lies inside the board, below row `H`.
- Output is fixed size. No allocation.

A placement is reachable and cannot move down one row.

## Design

Model the sky as in tetra-tools: rows above the board are always empty. A piece that starts in the sky can move anywhere in the sky. So a piece enters the board only by falling straight down a column. The board stores no sky bits, which keeps the `u64` limit.

### Step A: legal anchors

For a mask with cell offsets `o_i`, the legal anchors are the AND of shifted copies of the free-cell board:

```
free = !board & Board::<H>::full().0
legal = AND over i of (free >> o_i)
```

Mask the result with `COLUMN_TAIL` and `ROW_TAIL`, as `fits` does, so no anchor wraps or sits above the board. This matches `legal` for every anchor. Check it in a test.

### Step B: sky entries

A piece enters the board only by falling straight down one column. An anchor is a sky entry when every column of the piece is open above its topmost cell, up to row `H - 1`. Open means free all the way up to the top of the board.

```
open = free cells whose column is free from the cell up to row H-1
entry = legal AND (for each piece column, its topmost cell lies on an open cell)
```

Build `open` by a suffix scan over the rows, top to bottom. Keep this helper private.

Sky entries are per orientation. A piece may also be rotated in the sky, so every orientation seeds its own set. This is option 1 from the review.

### Step C: flood fill

The reachable set for each orientation starts at the sky entries. It grows by three moves:
- Down: shift the set down one row, AND with `legal`.
- Left and right: shift by one column, with the `COLUMN_TAIL` mask, AND with `legal`.
- Kicks: for each transition, shift the set by each kick offset, AND with `legal` of the target orientation.

Repeat until no orientation changes. Use the tetra-tools form (`flood_fill` and the per-transition kick step) as the model. Each kick is one entry in `KICKS_TJLSZ` or `KICKS_I`. Apply each transition's kick list in order.

### Step D: placements

```
placements[r] = reachable[r] AND NOT (reachable[r] shifted down one row, AND legal)
```

A reachable anchor is a placement when the piece cannot move down from it. This is the same test as `landable_positions` in fast-reachability.

### Alternatives

- **Per-anchor search.** A queue of anchors with kicks. Simple, but it visits one cell at a time. `AGENTS.md` forbids that on the hot path. Use it only as a test reference, in `#[cfg(test)]`.
- **Seed at the top rows.** tetra-tools seeds rows 4 and 5 of its 6-row board. Our `Board<4>` has no such rows, so this fails at `H = 4`.
- **fast-reachability start point.** It starts from one coordinate. That is the single-spawn model, which this plan does not use.

## Risks

- **Sky rule.** Step B assumes the sky is empty, as `scope.md` says. If a real game blocks entry from the sky, step B is wrong. Check against one known Jstris case.
- **Shift overflow.** A shift up can push bits above bit 63 when `H = 6`. Mask bits above `10 * H` first.
- **Column wrap.** A shift by one column can wrap from column 9 to column 0. Mask with `COLUMN_TAIL` before the AND.
- **Kick sign.** `scope.md` lists the JLSTZ half-turn N→S test as `(0,-1)`. `KICKS_TJLSZ` has `(0,1)` for N→S. See the open questions. Do not write step C until this is settled.

## Tests

Invariants only, plus the oracle.

- Every bit of `placements` satisfies `legal`.
- Every bit of `placements` cannot move down: `legal` at `row - 1` is false, or `row == 0`.
- Step A agrees with a cell-by-cell check, as `fits_matches_cell_check` does.
- Step B agrees with a cell-by-cell check of the sky rule, on a board with a hole under an overhang.
- Step C reaches the same placements as the oracle, for every piece, on fixed-seed random boards at each height.

## Oracle

`jade_nav::oracle`, a public module of the `jade_nav` crate. A per-cell BFS, used by the `placements` binary and tests. It is the reference that `placements` must match.

- Rows at or above `H` are empty sky. Every orientation starts at row `H`, at every column.
- Moves: left, right, down, and every kick from `KICKS_TJLSZ` or `KICKS_I`. O has no kicks.
- A placement is a reached state with all cells below `H` that cannot move down.

Use a fixed seed for random boards. Do not add bulk tests.

## Steps

1. Add the private helper for step A, using `COLUMN_TAIL` and `ROW_TAIL`.
2. Add step B, the sky entries.
3. Add step C, the flood fill with the kicks, after the kick sign is settled.
4. Add step D and `placements`.
5. add the oracle in `jade_nav`, and the invariant tests.
6. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features` and `cargo test --workspace`.
7. Measure `placements` with iai-callgrind and criterion, on the same random boards as `clearshift`. Record the numbers in this file.
8. Send the diff for review.

## Open questions

None. The half-turn kick signs in `KICKS_TJLSZ` now match tetra-tools and `scope.md`.

# Rotation canonicalisation

## Objective

Search fewer rotations for I, S and Z. Keep the output identical to the oracle.

## Current behaviour

`placements` searches all four rotations of every piece except O. For I, S and Z,
rotations 0 and 2 have the same normalised mask (`MASK`). Their searches run
separately, so each reachable cell set is computed twice.

The output is one pivot-relative board per rotation (`to_pivot`). Equal cells
in rotations 0 and 2 do not give equal output boards, because the pivot offset
differs by rotation.

## Proposed behaviour

For a piece whose rotation 2 has the same cells as rotation 0, the search
handles only rotation 0 and rotation 2 is derived from it. The output array is
unchanged in shape and content.

## Design

1. Prove the symmetry first. Rotation 2 is a 180-degree turn of rotation 0.
   The search for rotation 2 is equal to the search for rotation 0 only if the
   board is also 180-symmetric. A real board is not, so this proof fails.

   Checked from `piece.rs`: the kick tables are not symmetric for S and Z.
   `KICKS_TJLSZ[0][1]` is `(0,0),(1,0),(1,-1),(0,2),(1,2)`, and the negated
   `KICKS_TJLSZ[2][3]` is `(0,0),(-1,0),(-1,-1),(0,2),(-1,2)`. Only `I` passes
   the negation test for the pairs checked, and order matters for first-kick.

   Conclusion: rotation 0 and rotation 2 need separate searches on the same
   board. The redundancy is not in the search. See Alternatives.
2. Check cell equality with the oracle. Compare the placed cells of rotation 0
   and rotation 2, converted to absolute cells, not pivot boards. Run on random
   boards for I, S and Z at H=4 and H=6.
3. If both checks pass, map the rotation-0 result to rotation 2 with a fixed
   pivot offset. Run only one origin search per symmetric pair.
4. Only after the above, consider the frontier and kick tables for the
   reduced search.

## Alternatives

- Dedupe the output boards after the search. This saves no search time, so it
  is rejected.
- Keep four searches. This is the current state, and the plan's conclusion.
- Share the search for rotations with the same cells on the same board. Two
  rotations of one origin can cover the same cells, but the search tracks
  origins, not cells. A shared search would need a cell-level state, which
  changes the representation. Not proposed.

## Risks

- The board is not 180-symmetric. A piece-symmetry shortcut is wrong on any
  board where rotations 0 and 2 differ.
- The kick tables are not symmetric for S and Z. Only I passes the check.
- The O piece has one shape and already uses one search. No change for O.
- A 180 mapping for origins must respect H. The top ceiling must not move
  under the mapping.

## Tests

- New: for I, S and Z, the placed cells of rotations 0 and 2 match the oracle
  on random boards at H=4 and H=6.
- Existing: `placements_match_oracle_on_random_boards` must still pass.
- Soak: 50,000 random boards against the oracle, release mode, 0 mismatches.
- Benchmark: `cargo bench -p jade_bench --bench placements`, against
  `6c2d418` (8,942,085 at H=4, 9,653,251 at H=6).

## Status

Rejected at step 1. The board breaks the 180 symmetry, and the S and Z kick
tables break it too. No code change is planned.

## Steps

1. Done. Kick-table check: negated `KICKS[a+2][b+2]` does not match
   `KICKS[a][b]` for S and Z. Only I passed the pairs checked.
2. Not run. The empirical rotation 0 versus rotation 2 comparison was not
   valid, because output boards are pivot-relative.
3. Stop. Report to the user and keep the four-search design.

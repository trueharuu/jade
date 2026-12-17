# Movegen scope and board intrinsics

As of 2026-12-14. Requested by mina. Revised after mina's answers.

The base is a 10x6 `u64` board, whole-board bit operations, SRS 90 degree kicks, the tetra-tools Jstris 180 table, and the jade_old scoring model.

## Scope

- Pieces: I, O, T, L, J, S, Z.
- Rotation: SRS 90 degrees, Jstris 180 degrees (two tests per half turn).
- Spins: T-spin, full and mini, with the 3-corner rule.
- Scoring: the literal in-game score, per the `jade_old` scoring model (below).
- Attack: out of scope. The main goal is the OQB tree generator (`docs/jade-old.md`). A Jstris Ultra bot comes later.
- Height: compile-time `H`, either 4 or 6 lines.
- Line clears: full rows move to the bottom and are not removed.
- No cell ever sits above the playfield. In 4-line mode, no cell goes above row 3, and a line shift never turns a valid state invalid. I assume the same for 6-line mode with row 5.
- Out of scope: finesse. This is a research tool, so only placements matter. Movegen does not model how a piece reaches a placement.
- Hold is in scope. Garbage is out of scope: Jstris Ultra has no opponent and no garbage.
- No spawn concept. Movegen takes one board and one piece and outputs all reachable placements, as tetra-tools `srs-4l` does.

## Board layout

- Bit index is `row * 10 + col`. Row 0 is the bottom, column 0 is the left.
- Rows 0 to 5 use bits 0 to 59. Bits 60 to 63 stay zero.
- A kick is a shift by `col + row * 10`. Column masks stop wrap across rows.
- tetra-tools `srs-4l` uses the same 10x6 layout.

## Line-shift semantics

- Full rows move to the bottom in their original order. Non-full rows stay above them in their original order.
- Checked against a brute-force reference on 200,000 random boards. It matched. The check script is local and not committed.
- tetra-tools `Board::place` does the same reordering.
- Full rows stay in the bitboard as ones. `jade_old` `clearshift` (`crates/jade_core/src/board.rs`) does this. `clearshift_with_count` also returns the number of full rows.

## Kicks

Offsets are `(x,y)` in the tetra-tools frame (y up, as in its `col + row * 10` shifts). The first offset is tested first.

### SRS 90 degrees, JLSTZ

Source: solution-finder `kicks/srs.properties`, matching cobra-movegen `src/gen.hpp`.

| Transition | Offsets |
| --- | --- |
| N→E | (0,0)(-1,0)(-1,+1)(0,-2)(-1,-2) |
| E→N | (0,0)(+1,0)(+1,-1)(0,+2)(+1,+2) |
| E→S | (0,0)(+1,0)(+1,-1)(0,+2)(+1,+2) |
| S→E | (0,0)(-1,0)(-1,+1)(0,-2)(-1,-2) |
| S→W | (0,0)(+1,0)(+1,+1)(0,-2)(+1,-2) |
| W→S | (0,0)(-1,0)(-1,-1)(0,+2)(-1,+2) |
| W→N | (0,0)(-1,0)(-1,-1)(0,+2)(-1,+2) |
| N→W | (0,0)(+1,0)(+1,+1)(0,-2)(+1,-2) |

### SRS 90 degrees, I

Source: solution-finder `kicks/srs.properties`, matching cobra-movegen's I table.

| Transition | Offsets |
| --- | --- |
| N→E | (+1,0)(-1,0)(+2,0)(-1,-1)(+2,+2) |
| E→S | (0,-1)(-1,-1)(+2,-1)(-1,+1)(+2,-2) |
| S→W | (-1,0)(+1,0)(-2,0)(+1,+1)(-2,-2) |
| W→N | (0,+1)(+1,+1)(-2,+1)(+1,-1)(-2,+2) |
| N→W | (0,-1)(-1,-1)(+2,-1)(-1,+1)(+2,-2) |
| W→S | (+1,0)(-1,0)(+2,0)(-1,-1)(+2,+2) |
| S→E | (0,+1)(+1,+1)(-2,+1)(+1,-1)(-2,+2) |
| E→N | (-1,0)(+1,0)(-2,0)(+1,+1)(-2,-2) |

The source I table has no (0,0) entry. Per mina, (0,0) is added first for I as well, since kicks only run after the origin fails.

### Jstris 180 degrees, JLSTZ and I (tetra-tools, assumed correct)

Source: tetra-tools `JSTRIS_JLSTZ` and `JSTRIS_I` half-turn tables, which are identical. Mina confirmed that tetra-tools' Jstris 180 is correct. Its order is `(0,0)` second, but mina asked for `(0,0)` first, so the tests below put `(0,0)` first.

| Transition | Tests in order |
| --- | --- |
| N→S | (0,0)(0,-1) |
| E→W | (0,0)(-1,0) |
| S→N | (0,0)(0,+1) |
| W→E | (0,0)(+1,0) |

Note: solution-finder and Clearra list the vertical signs the other way round. The tetra-tools table is used here because mina said to assume it.

## T-spin

- A T is a spin when its last action was a rotation and at least 3 of its 4 diagonal corners are filled.
- Full T-spin: both front corners filled. Mini: one front corner filled.
- Front corners are the two corners on the side the T points to.
- A placement reached by the 5th SRS test is full. This rule is kept (mina, confirmed).
- The spin rule is a runtime value: `Spins::None`, `Spins::T` or `Spins::All`. See `docs/spins.md`.

## Scoring (jade_old model, source of truth)

Source: `crates/jade_score/src/event.rs` in `trueharuu/jade_old`. Checked against the johnbeak chart below. Every row agrees except the perfect clear rows.

- Plain line clear: 100, 300, 500, 800 for 1, 2, 3, 4 lines.
- Mini T-spin: plain line score + 100.
- Full T-spin: 400 × (lines + 1). This gives 400, 800, 1200, 1600 for 0 to 3 lines.
- Back-to-back: ×1.5 on base score for a tetris or any T-spin clear, when the previous clear was also one of those.
- Combo: +50 × combo. The first clear in a chain adds 0, the second adds 50, and so on.
- Perfect clear: +3000 on any clear with at least one line. This covers double and tetris PCs too, which the johnbeak chart leaves blank.
- Zero-line events add no B2B, combo, or PC term.

## Scope note on attack

Attack is out of scope, so the johnbeak chart's attack column is not carried into this design. Its score column agrees with the jade_old model above, and the points for each clear are listed there.

- Drop score is not modelled. jade_old does not score drops.

## Perfect clear

A perfect clear is a board that holds only full rows. Its cells are all ones, so `clearshift` returns the same board. As in `jade_old` `crates/jade_score/src/search.rs`, the search treats such a board as recognised and resets it to empty for the next piece.

## Movegen approach

- Recommended: tetra-tools style. Whole-board `u64` shifts, masked by per-orientation collision maps, with reachable sets grown to a fixed point. No per-cell loops, and it already targets 10x6 `u64`.
- cobra-movegen's BFS with kick dominance is the reference for T-spin reach and 180 handling.
- Flood fill loses the path. That is acceptable, since finesse is out of scope.
- hydra's PC graph is for later search, not this movegen.

## Open questions

None. All open questions are closed.

## Sources

- tetra-tools srs-4l: https://github.com/wirelyre/tetra-tools (`srs-4l/src/vector.rs`, `gameplay.rs`)
- cobra-movegen: https://github.com/Kixenon/cobra-movegen (`src/gen.hpp`, `src/col/movegen.hpp`)
- solution-finder kicks: https://github.com/knewjade/solution-finder (`kicks/srs.properties`, `kicks/jstris180.properties`)
- Clearra rules: https://github.com/daejunnom/Clearra (`docs/rules-and-kicks.md`)
- johnbeak score chart: https://tetris.johnbeak.cz/theory/score_chart.php
- hydra: https://github.com/randomidiot13/hydra
- bitris: https://github.com/knewjade/bitris

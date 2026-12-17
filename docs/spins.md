# Spin detection

As of 2026-12-16. The `Spins` and `Spin` types are from mina.

## Objective

Movegen tells, for each placement, whether it is a spin, and which kind. The spin rule is a runtime value. `Spins::None` keeps today's output and speed.

## Current behaviour

- `placements(board, piece)` returns four pivot boards, one per rotation. Each set bit is a placement.
- The search keeps no path. It does not know whether the last action was a rotation, or which kick it used.
- `oracle::placements` is a BFS over states. It is the reference, and it also keeps no spin data.
- `clearshift` returns the board only. There is no line count.

## Proposed behaviour

```rust
/// The spin rule.
pub enum Spins {
    /// No spins.
    None,
    /// T only: 3-corner rule, with the 5th-kick upgrade from mini to full.
    T,
    /// `T`, plus immobility spins for every piece but O (rue's `AllPlus`).
    All,
}

/// The spin kind of one placement.
pub enum Spin {
    None,
    Mini,
    Full,
}
```

- `placements_spin(board, piece, spins)` returns three sets of four pivot boards: no spin, mini and full. A placement is in every set that one of its routes gives. So the sets can overlap.
- `placements` stays as it is. It equals the union of the three sets.
- Example (mina): a T at the right wall, over a row with one gap. Soft drop, move right, rotate left, hard drop gives a mini. Rotate left, move right, hard drop gives no spin. The placement is in both the none and the mini sets.
- A route ends with a move (left, right, down, or a drop from above the board) or with a rotation. A move gives no spin. A rotation gives the kind that the rules below give.

## Rules

These follow `Spins::AllPlus` in rue (`crates/rue_nav/src/oracle.rs`, `label`, and `crates/rue_nav/src/spin.rs`).

- A rotation gives a placement its spin kind when the rotation lands the piece on a resting position. Any later move left, right or down removes the spin. A rotation that lands on a position with no support gives no spin.
- **T corner test, in `T` and `All`:** look at the four diagonal corners of the T centre. A wall or the floor counts as filled. The space above the board counts as empty. With 3 or more filled corners, it is a spin. Both front corners filled gives full; otherwise mini.
- **TST kick, in `T` and `All`:** a T that lands by the 5th test with `dy = -2` is full, if the corner test passes. This is rue's `is_tst_kick`. The Jstris 180 table has no 5th test.
- **Immobility, in `All`:** the piece cannot move left, right, up or down. The space above the board is free, so a piece that touches the top row can move up, unless a cell blocks it.
  - I, J, L, S and Z: an immobile placement is a full spin.
  - T: an immobile placement is a mini.
  - One rotation gives the best of the corner test and the immobility test. So an immobile T with 3 corners and both front corners is still full.
- O never spins.

The corner and immobility tests depend only on the board and the final position. Only the "last action was a rotation" fact and the TST fact depend on the path.

Differences from rue:

- rue keeps one placement for each (position, spin kind) pair. Jade gives the same pairs, as three sets.
- rue has more rules: `TPlus`, `All` with full T, `AllMiniPlus`, `MiniOnly`, `Handheld` and `Stupid`. `Spins::AllMini` (rue's `AllMiniPlus`) is cheap to add later. It is not needed now.

## Design

- `search` takes `const SPIN: bool`. With `SPIN`, it keeps three more sets per rotation. None of them use the `!reach` mask, because a route into a position already reached still counts.
  - `stepped[rot]`: origins that a move reaches, and origins that a drop from above the board reaches.
  - `plain[to]`: origins that a kick reaches, except TST kicks.
  - `tst[to]`: origins that a TST kick reaches (5th test, `dy = -2`). T only.
  - `sky_kicks` adds to `plain` and `tst` too.
- With `SPIN`, the fixpoint runs until the frontier is empty. Without it, the search stops when every resting position is reached, as before.
- After the search, per rotation, on resting origins only:
  - none: `moved`, and rotation arrivals whose kind is none.
  - mini and full: from `plain` and `tst`, with the corner and immobility masks. These are whole-board masks, as `fit` is. No per-cell loop.
  - Rotations with equal cells OR their sets together.
- `spins` is a runtime value. `placements_spin` matches on it once and calls a monomorphised `search`, so the hot path does not branch on it. `Spins::None` returns `placements` as the none set.
- `Board::clearshift_with_count` returns the board and the number of full rows. Scoring needs it, and the scope already names it.
- The GPU path stays `Spins::None` for now. GPU spins come in a later plan, and must match the CPU.

## Alternatives

- Keep only the best kind per placement. This was the first design. mina asked for every kind, because a search can want the plain placement.
- A trait or a const generic for `Spins`. An enum const generic needs nightly. The one `match` at entry gives the same code.

## Risks

- More sets in `lanes` cost registers and instructions. `Spins::None` must not get slower. Measure with instruction counts.
- The TST rule depends on kick order. The kick tables put `(0,0)` first, so for T the 5th test is index 4. rue uses the same index. Check this in a test.

## Tests

- Extend the oracle: track whether the last action was a rotation, and the kick index. The oracle keeps every kind per placement.
- Compare `placements_spin` with the oracle on random boards, for every piece, every `Spins` value, at H=4 and H=6.
- The union of the three sets equals `placements`.
- Known cases: a TSD slot, a TST slot, a mini at a wall, and a 5th-test upgrade (the "fin" or "neo" T-spin triple setups).
- `clearshift_with_count` against a brute-force row count on random boards.
- Perft counts under `Spins::None` stay the same.

## Steps

1. Open questions: answered (see below).
2. `clearshift_with_count` and its test.
3. Oracle spin tracking, and the known-case tests.
4. `rotated` and `tst` sets in `lanes`, with `Spins::T`.
5. Immobility for `Spins::All`.
6. Measure `Spins::None` instruction counts before and after.


## Status

Steps 1 to 6 done. On step 6, mina measured `Spins::None` and found it about as fast as before (2026-12-16).

- `Board::clearshift_with_count` returns the board and the number of full rows. `clearshift` calls it.
- `Spins` and `Spin` are in `jade_core::spin`.
- `oracle::placements_spin` keeps one bit per kind for each state. A move adds none; a rotation adds the kind from rue's `label` rules. `oracle::placements` is the union of the three sets.
- `movegen::placements_spin` runs `search` with `SPIN = true`. That records `stepped`, `plain` and `tst`, and runs the fixpoint to the end. With `SPIN = false`, `search` is the old `lanes` loop.
- Every kind is reported (mina, 2026-12-16). The sets can overlap. Before, each placement had only its best kind.
- An "up" test must treat cells above the board as free. A plain shift loses bits past 63, so the sky rows are added. The random-board test found this.
- Tests (`crates/jade_nav/tests/spins.rs`):
  - mina's board with every T-spin case, under `T` and `All`: exact labels. The T pointing right at (4, 1) is both mini (4th kick) and full (TST kick).
  - mina's wall example: one placement is both none and mini.
  - A TSD slot, an immobile S and an immobile I.
  - Random boards: the union of the three sets is `placements`, a later rule only keeps or adds kinds, and movegen equals the oracle. 3,000 boards per height passed once in release. The committed test runs 100.
- Step 6 is not settled. Valgrind does not run on Windows, so there are no instruction counts. Wall-clock on this laptop was too noisy:
  - Serial perft H=4, 5 alternating runs: best 0.950 s before, 0.935 s after. No change seen.
  - Serial perft H=6: one binary gave 19 s to 35 s across runs. No result.
  - Throughput example, CPU columns: the same old binary gave 2.28M and 0.79M T boards/s in two rounds. No result.
  - Check `Spins::None` with `cargo bench -q -p jade_bench --bench placements` under WSL before more movegen work.

## Answered questions

mina answered these on 2026-12-16.

1. An immobile J, L, S or Z spin is full. A `Spins::AllMini` rule can come later.
2. Follow rue's `AllPlus`: an immobile T is a mini, unless the corner test gives full.
3. Immobility tests up as well.
4. I is in `All`. Only O never spins.
5. Source: rue, `Spins::AllPlus` (https://github.com/trueharuu/rue).

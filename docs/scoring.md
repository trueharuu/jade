# Scoring

As of 2026-12-16. The model is jade_old's (`trueharuu/jade_old`, `crates/jade_score/src/event.rs` and `score.rs`), as `docs/scope.md` says.

## Objective

Give the in-game score of each placement, with the B2B and combo state that carries between placements. The search for the Jstris Ultra bot uses it.

## Current behaviour

- Movegen gives placements and their spin kinds (`movegen::placements_spin`).
- `Board::clearshift_with_count` gives the board after a clear and the number of full rows.
- Before this plan, nothing computed a score.

## Proposed behaviour

A new crate, `crates/jade_score`, that depends on `jade_core` only.

```rust
/// B2B and combo state between placements.
#[derive(Clone, Copy, Default)]
pub struct State {
    pub b2b: bool,
    /// `None` when the last placement cleared no lines.
    pub combo: Option<u32>,
}

/// One placement, as the score sees it.
#[derive(Clone, Copy)]
pub struct Event {
    pub b2b: bool,
    pub combo: Option<u32>,
    pub spin: Spin,
    pub lines: u32,
    pub pc: bool,
}

impl State {
    /// The state after a placement, and its event.
    pub fn apply(self, spin: Spin, lines: u32, pc: bool) -> (State, Event);
}

impl Event {
    pub const fn score(&self) -> u32;
}

/// Lines that one placement clears, and whether it is a perfect clear.
pub fn clear<const H: usize>(before: Board<H>, after: Board<H>) -> (u32, bool);
```

## Rules

From jade_old. Values are points.

| Lines | None | Mini | Full |
|---|---|---|---|
| 0 | 0 | 100 | 400 |
| 1 | 100 | 200 | 800 |
| 2 | 300 | 400 | 1200 |
| 3 | 500 | 600 | 1600 |
| 4 | 800 | 900 | 2000 |

- A clear is difficult when it has a spin (mini or full) or clears 4 lines.
- B2B: a difficult clear after a difficult clear scores `base + base / 2`. Every base is a multiple of 100, so this is exact.
- Combo: the first clear of a chain has combo 0. Each next clear adds 1. A clear adds `50 × combo`.
- Perfect clear: +3000 on a clear of at least 1 line.
- A placement with no clear scores its base only. It resets the combo and keeps B2B.
- After a clear, B2B is true when the clear was difficult.
- Drops do not score.

`clear` gives the lines as the full rows after the placement less the full rows before it. Full rows stay in the board as ones, so the "before" count is not always 0. A perfect clear is a board that holds only full rows, at least one. This works for any row count; `Board::is_pc` checks 2, 4 and 6 rows only.

## Design

- Port `Event::score` and `ScoreState::apply` from jade_old with no change in behaviour. They are small and already tested against the johnbeak chart.
- `State` is `Copy` and two words, so a search can keep it per node.
- `Spin` comes from `jade_core::spin`. The search picks one kind from the sets that `placements_spin` gives.
- No hold logic here. Hold does not change the score.
- No search here. The PC reset to an empty board belongs to the search, as in jade_old's `search.rs`.

## Alternatives

- Put scoring in `jade_core`. It is small, but it is a separate topic from the board and pieces. A crate keeps `jade_core` free of game rules.
- A `u8` bit set for B2B and combo. Smaller, but harder to read. Not needed until a search shows that memory matters.

## Risks

- Non-T spins under `Spins::All` score as the table says, like T-spins (mina). jade_old only had T-spins, so this is new.
- `u32` overflow: a placement scores at most 2000 × 1.5 + 50 × combo + 3000. The combo would need to be over 80 million.

## Tests

- Every row of the table above, with and without B2B, against the values in the johnbeak chart.
- Combo: a chain of 4 clears adds 0, 50, 100 and 150.
- A zero-line T-spin keeps B2B and resets the combo.
- A non-difficult clear ends B2B.
- `clear` against a brute-force row count, with full rows already in the board.
- A perfect clear of 2 rows, and of 4 rows at H=6 over 2 full rows.

## Steps

1. Done: open questions answered (see below).
2. Done: `crates/jade_score` with `State`, `Event` and `clear`, and 8 tests.
3. Done: `docs/resume.md` links this plan.

## Status

Done. `crates/jade_score` ports `Event::score` and `ScoreState::apply` from jade_old, as `State::apply`. `clear` gives the lines and the perfect clear flag. A placement that leaves only full rows but clears no line is not a perfect clear.

## Answered questions

mina answered on 2026-12-16.

1. Under `Spins::All`, a non-T spin scores like a T-spin of the same kind. An immobile S double scores 1200.
2. So `Event` does not carry the piece.

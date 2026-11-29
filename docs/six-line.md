# Plan: Six-Line PC Support Behind a Feature Flag

## Objective

Add support for a six-row playfield perfect clear (`PC_6`, 60 cells) to Jade, gated behind a Cargo feature named `six-line`. The default build keeps the current four-row playfield and all existing behavior.

## Current Behavior

- `jade_core::header::PLAY_LINES` is 4. `LINES` is 6, leaving two margin rows.
- `PC_4` (40 cells) is the full goal. `PC_2` (20 cells) is the two-line goal.
- `Node` in `jade_solve` packs a 40-bit board, a 4-bit hold, and a 4-bit depth into one `u64`.
- Move generation, scoring, OQB, and navigation all assume a 4-row playfield.
- `oracle` move generation has been removed. Only `fast` remains.

## Proposed Behavior

- With `--features six-line`, `PLAY_LINES` becomes 6. All six rows are the playfield.
- The full goal becomes `PC_6` (60 cells, the entire board).
- `two_l` is removed. `PC_2` remains a recognized PC state, not a selectable mode.
- The `fast` move generator adapts through constants.
- The default build is unchanged.

## PC states and terminating goals

- **Recognized PC states**: `PC_2`, and `PC_4` in six-line mode. Reaching one sets `pc = true` and awards the PC bonus.
- **Terminating goals**: `PC_4` in the default build, `PC_6` in the six-line build.
- `solve::reachable` stops only at a terminating goal.
- `score::search` records a candidate on any recognized PC state, clears the board, and continues if pieces remain. This allows 2L+4L or 4L+2L chains.
- `Event::pc` uses the recognized-state predicate, not the terminating-goal predicate.

## Design

### Feature definition

Add `six-line = []` to:

- `crates/jade_core/Cargo.toml`
- `crates/jade_solve/Cargo.toml`
- `crates/jade_score/Cargo.toml`
- `crates/jade_oqb/Cargo.toml`
- `crates/jade_nav/Cargo.toml`
- `crates/jade_perft/Cargo.toml`
- `crates/jade_cli/Cargo.toml`

Gate six-line-specific code with `#[cfg(feature = "six-line")]`.

### Core changes (`jade_core`)

- `header.rs`:
  - `PLAY_LINES`: 4 normally, 6 under the feature.
  - Add `PC_FULL_CELLS`: 40 normally, 60 under the feature.
  - `LANDED_OK`: top row becomes `PLAY_LINES - 1 - max_y`.
  - `SPAWN_Y` stays 4. `h_spawn` in `piece.rs` becomes 5 under the feature.
- `board.rs`: `has_isolated_cell` and `has_imbalanced_split` already use `PLAY_LINES`. No other change needed.
- `piece.rs`: gate `h_spawn`.

### Solver changes (`jade_solve`)

- `rules.rs`:
  - Add `PC_FULL: Board = Board::lines(PLAY_LINES)`.
  - Add `is_pc_state` and `is_terminal_goal`.
  - `pieces_to_goal` targets the terminating goal only.
  - `completes_goal` takes the goal board as a parameter.
- `solve.rs`:
  - `Node` must change. A 60-bit board no longer fits in 48 bits. Use a struct `{ board: Board, hold: Option<Piece>, depth: u8 }` under the feature, or pack into `u128`. Keep the packed `u64` form in the default build for performance.
  - Replace hardcoded `40` and `cells == 40` with `PC_FULL_CELLS`.
- `percent.rs`: same replacements.

### Score changes (`jade_score`)

- `score.rs`: `PC_CELLS` becomes the terminating-goal cell count.
- `search.rs`: replace `is_goal_board` with `is_pc_state` and `is_terminal_goal`.
  - `is_pc_state`: `PC_2`, and `PC_4` in six-line mode.
  - `is_terminal_goal`: `PC_4` (default) or `PC_6` (six-line).
- On a recognized PC state, record the candidate, apply `clearshift`, and continue if pieces remain.
- Replace hardcoded `40` with the terminating-goal cell count.

### OQB and navigation

- `jade_oqb`: `max_leaf_score` and count bounds use `pieces_to_goal`, which adapts.
- `jade_nav`: `fit_rot` uses `Board::lines(PLAY_LINES)`, which adapts. `check` uses `LINES`, unchanged.

### CLI

- Remove `--2l` from all commands.
- Document `cargo build --features six-line`.
- Optionally add a `--6l` flag in six-line builds only.

### Risks

- `Node` layout change affects the cache hash and the 48-bit word format. Add unit tests for `Node::board`, `hold`, and `depth` under both features.
- `two_l` and the six-line goal interact. Document that `two_l` still means the 20-cell goal.
- Test fixtures are four-line only. Add six-line fixtures or gate them.

### Compatibility

- Default build: no behavior change.
- Six-line build: playfield and goal change. Existing fumen files that assume a 4-row playfield may not apply.

### Testing

1. `cargo build --workspace`
2. `cargo build --workspace --features six-line`
3. `cargo test --workspace`
4. `cargo test --workspace --features six-line`
5. `tests/check-solve.sh` on both builds
6. Boundary tests for `pieces_to_goal` at 0, 20, 40, and 60 cells

### Implementation Steps

1. Add the feature to all crates.
2. Update `jade_core` constants and `h_spawn`.
3. Update `jade_solve/rules.rs`.
4. Refactor `Node` behind the feature.
5. Update `solve.rs` and `percent.rs`.
6. Update `jade_score`.
7. Update CLI help and docs.
8. Run tests on both configurations.

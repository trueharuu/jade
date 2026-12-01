# Legal board graph plan

The artifact is a set of boards, not a move graph. “Graph” is the crate name because the generator builds predecessor stages to compute the set.

## Objective

Add an immutable legal-board set that prunes perfect-clear search.

Generate the set in a new `jade_graph` crate. Pass the loaded set explicitly to every search. Reject boards outside the set. Do not keep a partial-scoring escape hatch.

## Current behavior

`Board` is a row-major `u128` bitboard in `jade_core`.

- Default build uses 4 play rows and 2 movement rows. Keys live in the lower 40 bits.
- `six-line` build uses 6 play rows and 2 movement rows. Keys live in the lower 60 bits.

`jade_nav::fast::generate` generates physical moves. It handles collision, landing, kicks, playfield bounds, and symmetry. It does not know the search goal.

Search code calls `jade_solve::moves`, applies `Move::mask`, runs `clearshift`, then checks `outside_playfield` and `rules::pruned`. Main expansion points:

- `jade_solve/src/solve.rs`
- `jade_solve/src/percent.rs`
- `jade_solve/src/setup.rs`
- `jade_solve/src/congruents.rs`
- `jade_solve/src/evaluate.rs`
- `jade_score/src/search.rs`
- `jade_oqb/src/search.rs`

`jade_solve/src/fumen.rs` uses its own field and operation encoding. It is separate from `jade_nav`.

`jade_perft` measures raw move generation. It is not a goal search.

The reference `legal-boards` tool computes a 4-line set. It walks forward from the empty board, stores predecessors by successor board, then walks backward from the full board. Its solver checks successor-board membership after each placement. The shipped set has about 15.3 million boards. The compressed file is about 23.5 MB.

## Proposed behavior

The set is:

```text
reachable_from_empty ∩ co_reachable_to_full
```

A board in the set has some piece sequence from empty that reaches it, and some piece sequence from it that reaches the full goal.

A board outside the set is not useful. Searches return no result for it. This includes partial scoring.

The set is existential over piece sequences. It is not a claim about every queue.

Generate separate sets for:

- 4-line goal, at most 10 pieces.
- 6-line goal, at most 15 pieces.

Generation uses Jade move generation and Jade `clearshift`. The reference project unions Jstris and TETRIO moves because it supports several physics modes. Jade only needs its own rules.

## Design

### Crate

Add `crates/jade_graph`.

Modules:

- `spec.rs`: graph spec and rule hash.
- `format.rs`: artifact encode and decode.
- `generate.rs`: forward stages, predecessor maps, backward collection.
- `set.rs`: sorted key storage and lookup.
- `filter.rs`: successor iteration with legal-set filtering.
- `bin/generate.rs`: generator command.

Dependencies:

```text
jade_graph -> jade_core
jade_graph -> jade_nav
```

`jade_graph` must not depend on `jade_solve`.

`jade_solve`, `jade_score`, `jade_oqb`, and `jade_cli` depend on `jade_graph`.

Add `six-line` to `jade_graph` and propagate it from the workspace crates.

### Board keys

Put key conversion in one place:

```rust
board.0 & ((1u128 << (play_lines * 10)) - 1)
```

Margin rows are excluded.

Keys are `u64`. Full playfields are:

- 4-line: `Board::lines(4).0`
- 6-line: `Board::lines(6).0`

### Generator

Forward pass:

1. Put the empty board in stage 0.
2. For each stage up to the piece limit:
   - Generate moves for every shape on every board.
   - Apply the move mask.
   - Run `clearshift`.
   - Reject `outside_playfield`.
   - Reject `has_isolated_cell` and `has_imbalanced_split`.
   - Insert the successor into the next stage.
   - Record the predecessor edge.

Backward pass:

1. Start with the full goal board.
2. Walk stages in reverse.
3. Replace each board set with the union of its predecessors.
4. Keep all collected boards.
5. Deduplicate and sort keys.

Use Jade move generation from `jade_nav`, not raw static masks. Symmetric moves can repeat. Dedupe by successor board.

The predecessor maps are large. Stage generation can be parallel, but do not add rayon until single-threaded generation is correct and measured.

Stop 6-line generation behind a memory and time gate. The 6-line set may be too large. If it does not fit, keep 4-line integration and report the limit. Do not silently ship a partial set.

### Artifact

Header fields:

```text
magic:       8 bytes, "JADEGRPH"
version:     u16
play_lines:  u8
max_pieces:  u8
rules_hash:  u64
key_count:   u64
payload:     sorted delta-LEB128 u64 keys
checksum:    u64
```

The rule hash covers board geometry, piece cells, kick tables, play-line count, and line-clear behavior. A hash mismatch is a hard load error.

### Runtime set

Decode keys into a sorted `Vec<u64>`. Build a block index over the top 16 key bits. Each block stores the range of keys inside the vector.

Lookup:

1. Select the block.
2. Binary search inside that block.

Do not use a plain `HashSet` unless measurements justify the memory cost.

### Search interface

`LegalBoards` exposes one lookup:

```rust
impl LegalBoards {
    pub fn contains(&self, board: Board) -> bool;
}
```

Every public search entry point takes `&LegalBoards`. It checks the start board first:

```rust
if !legal.contains(start) {
    return empty_result();
}
```

No recursive search state needs an optional filter. Once a search starts, every successor must be in the set.

Add one shared successor iterator in `jade_solve`:

```rust
pub struct Successors<'a> {
    moves: MovesIter,
    board: Board,
    legal: &'a LegalBoards,
}

impl Iterator for Successors<'_> {
    type Item = (Move, Board);
}
```

Each item applies the move, runs `clearshift`, checks existing rules, and checks `legal.contains(next)`. `Move` is still returned, so spin scoring keeps working.

Use the iterator for last-move goal checks as well. Duplicated checks are a source of bugs.

### Search migration

Migrate in this order:

1. `solve::reachable`
2. `percent::percent`
3. `evaluate`
4. `setup::setups`
5. `congruents::congruents`
6. `score::Options::best`
7. `oqb::oqb`

`jade_perft` stays unchanged. It measures raw move generation.

Fumen glue stays unchanged in this change. It solves a different problem.

### CLI

Add:

```text
--legal-graph <FILE>
```

The search commands load the set once. Parallel commands share `&LegalBoards`. Use `Arc` only if a spawned thread needs ownership.

If the start board is outside the set, print:

```text
start board is outside the legal graph
```

Do not report this as score zero or an empty successful search.

`--partial` does not bypass the set.

## Alternatives

### Complete co-reachable set

This would include every stable board that can reach the goal, including arbitrary garbage not reachable from empty. Absence would then prove no solution exists.

Rejected. It needs reverse expansion over all stable boards and is likely much larger. The chosen definition treats those boards as not useful.

### Reference-style guard

The reference solver disables pruning when the start board is absent.

Rejected. Jade rejects the start board instead.

### Full successor move list

Rejected. Too large. It also duplicates `jade_nav` and ties the artifact to one move implementation.

### Filter inside `jade_nav::generate`

Rejected. Move generation is goal-independent. The legal set works on boards after line clears.

### Global singleton

Rejected. Hidden state, worse tests, and worse parallel use.

### Import the reference artifact

Rejected. Its move model is not Jade’s move model. Its license is GPL-3.0. Regenerate from Jade rules.

## Risks

The 6-line set may not fit in memory or generate in reasonable time. Keep the feasibility gate. Do not ship a partial artifact as if it were complete.

The chosen definition rejects solvable garbage boards that are not reachable from empty. This is intentional. It also rejects those boards under `--partial`.

A wrong key can drop valid moves. Keep key conversion in one function and test it for both play-line counts.

A stale artifact can become unsound after geometry or rule changes. The rule hash prevents loading it.

The runtime set can use a lot of memory. Measure peak memory before settling on the block index.

## Compatibility

Without `--legal-graph`, existing behavior stays unchanged during migration. Once the option is supplied, all searches use the set.

With the set supplied:

- Out-of-set boards return no result.
- Partial scoring does not override this.
- CLI reports the reason.
- Move encodings, fumen output, and decision encodings do not change.

This is a behavior change for arbitrary garbage boards and partial scoring. That change is intended.

## Testing

Generator tests:

- Empty key is present.
- Full key is present.
- Keys are sorted and unique.
- Every key passes the impossible-board checks.
- Encode and decode round trip.
- Header rejects wrong specs and rule hashes.

Search tests:

- For in-set boards, filtered and unfiltered results match:
  - reachability
  - percent
  - best score
  - OQB decisions
- For out-of-set boards, every search returns no result.
- For out-of-set boards with `--partial`, every search still returns no result.
- CLI prints the out-of-set message.

Run differential tests on all fixtures:

- `tests/jaws`
- `tests/jigsaw`
- `tests/legs`
- `tests/tsz`

Add small random-board tests for line clears and key conversion.

Benchmarks:

- `jade_perft` confirms raw move generation did not regress.
- `jade_cli percent` and `jade_cli score` measure search speed and peak memory.

Verification:

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets --all-features
cargo test --workspace
```

If a command cannot run, say why. Do not claim verification that did not happen.

## Implementation steps

1. Add `jade_graph` with `spec`, `format`, and `set`.
2. Implement key conversion and rule hash.
3. Implement encode and decode with round-trip tests.
4. Implement the 4-line generator.
5. Generate a 4-line artifact and inspect its size.
6. Add `&LegalBoards` parameters to `solve::reachable` and reject out-of-set starts.
7. Add `Successors` and migrate `solve::place`.
8. Run reachability differential tests.
9. Migrate `percent`.
10. Migrate `evaluate`.
11. Migrate `setup` and `congruents`.
12. Migrate `score`.
13. Migrate `oqb`.
14. Add the CLI option and out-of-set message.
15. Run all differential and no-result tests.
16. Run benchmarks and record memory.
17. Run the 6-line generation feasibility gate.
18. If it fits, generate and integrate the 6-line artifact.
19. If it does not fit, report the blocker. Do not approximate the set.

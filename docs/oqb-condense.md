# Plan: Condensed OQB Trees

## Objective

Allow one OQB branch node to cover several reveal pieces when all covered children are identical for the whole subtree. Reduce repeated output without changing search results, scores, or leaf counts.

## Current Behavior

- `jade_oqb::oqb` builds a `Decision` tree.
- `DecisionKind::Branch` stores `children: [Option<Box<Decision>>; Piece::NB]`.
- Each child slot has exactly one reveal piece. `serde.rs` prints one piece-letter line before each child.
- A reveal piece is a future bag piece. It is not the piece placed by the child node. The child node places the next visible queue piece. Two different reveal pieces can therefore lead to the same child subtree.
- `tree` is an extreme example. Under each middle branch, all seven reveal pieces lead to the same leaf. The file prints the same leaf seven times.
- The two root children in `tree` use reveal pieces `I` and `L`. They share one branch node, but their descendants differ. They must stay separate.
- Search picks one best node per choice. It has no subtree equality or grouping step.
- `tree` output always uses one-letter reveal lines. The viewer parser accepts only one letter: `tools/viewer/index.html:442`.
- `List<T, N>` has no `PartialEq` implementation. `Board`, `Move`, `Piece`, `Queue`, `Event`, and `Spin` already implement `PartialEq`.

## Proposed Behavior

- A branch child stores a reveal mask and one decision. The mask can contain up to seven pieces.
- Add a post-search `condense` pass. It merges sibling children with identical whole subtrees and ORs their reveal masks.
- Add a `--condense` flag to the `tree` command. Default output stays unchanged.
- Serialize a reveal mask as one label line, for example `TIJLOSZ`.
- Update the viewer to parse and render multi-letter reveal labels.
- Keep cost, cap, and leaves unchanged. Condensation changes presentation, not scoring.

## Design

### Components Affected

- `crates/jade_core/src/list.rs`
- `crates/jade_oqb/src/decision.rs`
- `crates/jade_oqb/src/serde.rs`
- `crates/jade_cli/src/main.rs`
- `tools/viewer/index.html`
- `docs/viewer.md`

`crates/jade_oqb/src/search.rs` needs no behavior change. `Decision::set_child` keeps its current signature, so search call sites stay the same.

### Data Flow

1. `tree` calls `jade_oqb::oqb` and receives a `Decision`.
2. With `--condense`, `tree` calls `Decision::condense`.
3. `condense` walks the tree bottom-up.
4. At each branch, it condenses every child subtree.
5. It compares child subtrees with exact equality.
6. Equal siblings are merged into one `BranchChild`. Their reveal masks are ORed.
7. `to_indented_string` writes each `BranchChild` with a multi-letter reveal label.
8. The viewer parses the label and renders one mini piece per letter.

### Control Flow

`Decision::condense` is a recursive post-order pass:

1. If the node is a branch, condense each child decision first.
2. Take all child slots out of the array.
3. For each taken child, find an already kept child with an equal `decision`.
4. If one exists, OR the reveal masks and discard the duplicate slot.
5. If none exists, keep the slot.
6. Put kept slots back into the first available array positions. Set remaining positions to `None`.

Comparison must happen after children are condensed. Otherwise two equal subtrees can fail to compare equal because their descendants still use separate reveal slots.

### Interfaces

#### `BranchChild`

Add to `crates/jade_oqb/src/decision.rs`:

```rust
pub struct BranchChild {
    pub reveals: u8,
    pub decision: Box<Decision>,
}
```

`reveals` uses one bit per `Piece`. Seven pieces fit in `u8`.

#### `DecisionKind::Branch`

Change the child array:

```rust
Branch {
    field: Board,
    piece: Piece,
    mv: Move,
    children: [Option<BranchChild>; Piece::NB],
}
```

The array index is only a storage slot. Reveal membership comes from `BranchChild::reveals`.

#### `Decision::set_child`

Keep the current signature:

```rust
pub fn set_child(&mut self, piece: Piece, child: Decision)
```

Set slot `piece as usize` to:

```rust
BranchChild {
    reveals: 1 << piece as u8,
    decision: Box::new(child),
}
```

#### `Decision::condense`

Add:

```rust
pub fn condense(&mut self)
```

The method is idempotent. Running it twice gives the same tree.

#### `List<T, N>`

Add `PartialEq` in `crates/jade_core/src/list.rs`:

```rust
impl<T: PartialEq, const N: usize> PartialEq for List<T, N> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().zip(other.iter()).all(|(a, b)| a == b)
    }
}
```

The comparison uses `len`, so unused capacity is ignored.

#### `Decision` equality

Implement `PartialEq` for `Decision` and `DecisionKind`.

For `Solve` and `Partial`, compare:

- `cost`
- `cap`
- `leaves`
- `field`
- `queue`
- `hold`
- `b2b`
- `combo`
- `steps`
- `events`

For `Branch`, compare:

- `field`
- `piece`
- `mv`
- every child reveal mask and child decision

For `Capped`, compare all three numeric fields.

#### Serialization

Current reveal lines contain one piece letter. New reveal lines contain one to seven piece letters in `Piece::ALL` order:

```text
TIJLOSZ
```

Node lines do not change.

#### CLI

Add to `Command::Tree` in `crates/jade_cli/src/main.rs`:

```rust
/// Merge identical children into one node with several reveal pieces.
#[arg(long)]
condense: bool,
```

Use:

```rust
let mut tree = jade_oqb::oqb(field, queue, bag, hold, strict, partial);
if condense {
    tree.condense();
}
println!("{}", tree.to_indented_string(field));
```

#### Viewer

Parser changes in `tools/viewer/index.html`:

- Split the line into tab fields before checking for a reveal label.
- Treat a one-field line as a reveal label when it matches `/^[TIJLOSZ]+$/`.
- Store the whole string in `n.r`.

Renderer changes:

- Replace `pieceHTML(n.r)` with one `pieceHTML` call per letter in `n.r`.
- Keep the `.rv` flex container. Add a small gap only if needed.

Update the format description in `docs/viewer.md` to say that a reveal label can contain one or more piece letters.

### Important Design Decisions

- Condense after search, not during search. This keeps search results and pruning unchanged.
- Use exact subtree equality, not a hash. A branch has at most seven siblings, so pairwise comparison is cheap and avoids collision handling.
- Keep parent `cost` and `leaves` from search. A grouped child represents several reveal outcomes, but its printed values still describe one outcome. Multiplying the child values would change the displayed meaning.
- Keep single-letter labels valid. Old tree files must still load in the viewer.
- Use `Piece::ALL` order for deterministic labels.

## Alternatives

### Group only in `serde.rs`

The serializer could group equal children without changing `Decision`. This is smaller, but the Rust structure would still say that each node has one reveal key. Later tie-aware work would need a second representation change. Keeping the mask in `Decision` matches the output model.

### Print duplicate reveal lines that point to one child

The text format has no node references. This would require a new reference syntax and a larger viewer change. It does not reduce parser work much.

### Use 64-bit subtree fingerprints

Fingerprints are faster for large sibling sets. This case has at most seven siblings. Exact equality is simpler and cannot merge unequal trees.

### Change search to emit grouped children directly

This would let the search prefer trees with more repeated subtrees. It also changes candidate pruning and makes scores depend on the new tie-break. That is a separate, larger change.

### Share subtrees with `Rc` or `Arc`

Shared ownership would reduce memory use inside the tree. The text output still needs one node with several reveal keys. Shared ownership is not needed for this step.

## Risks

- An equality rule that ignores leaf state can merge unequal decisions. Include all printed and state fields.
- Recomputing parent cost or leaves after grouping can change totals. Keep the values produced by search.
- The viewer can confuse a multi-letter reveal line with a node line. Use a strict piece-letter check after field splitting.
- A grouped reveal label can contain duplicate letters if condensation runs on malformed input. Generated trees cannot produce this. The parser can ignore duplicates if needed.
- Consumers other than the viewer may assume one letter per reveal line. This change alters the text format only when `--condense` is used.
- `List` equality must ignore unused capacity. The implementation uses `len`.

## Compatibility

- Default `tree` output is unchanged.
- Search behavior, scores, costs, caps, and leaves are unchanged.
- Existing one-letter reveal files still parse in the viewer.
- Condensed files use multi-letter reveal labels. Older viewers will not parse them.
- `Solve`, `Partial`, and `Capped` node lines keep their current formats.
- The viewer only gains support for longer reveal labels. It does not change board or event rendering.

## Testing

### Rust tests

1. `List` equality compares length and items. A shorter list is not equal to a longer list with the same prefix. Unused capacity is ignored.
2. `set_child` writes the bit for its piece into `BranchChild::reveals`.
3. Two identical leaf children condense into one child with both reveal bits set.
4. Two leaves with different events, costs, or fields do not merge.
5. A branch with seven identical leaf children condenses to one child with mask `TIJLOSZ`.
6. Parent cost and leaves are unchanged after condensation.
7. Running `condense` twice gives the same reveal masks and node count.
8. Serialization of a grouped child writes one `TIJLOSZ` label line.
9. `Solve`, `Partial`, and `Capped` lines serialize as before.

### Golden output

Run `tree --condense` with the inputs that produced `tree`.

Expected structure:

- Root still has two children with labels `I` and `L`. Their descendants differ, so they do not merge.
- Each root child has one middle child with label `I`.
- Each middle branch has one grouped leaf label `TIJLOSZ`.
- The output has one leaf line per middle branch, not seven.

Confirm that the root line still prints `14` leaves and `100800` cost.

### Viewer tests

1. Load the existing `tree` file. Confirm single-letter labels still render.
2. Load the condensed tree. Confirm one mini piece renders for each letter in `TIJLOSZ`.
3. Confirm collapse and expand still work for grouped children.
4. Confirm partial and solve rendering is unchanged.

### Workspace tests

- `cargo build -p jade_oqb -p jade_cli`
- `cargo test --workspace`

## Implementation Steps

1. Add `PartialEq` for `List<T, N>` in `crates/jade_core/src/list.rs`.
2. Add `BranchChild` and change `DecisionKind::Branch` in `crates/jade_oqb/src/decision.rs`.
3. Update `Decision::set_child` to write a one-bit reveal mask.
4. Implement `PartialEq` for `Decision` and `DecisionKind`.
5. Implement `Decision::condense` as a bottom-up pass.
6. Update `serde.rs` to write one reveal label from `BranchChild::reveals`.
7. Add `--condense` to `Command::Tree` and call `condense` before printing.
8. Update the viewer parser to accept one to seven piece letters as a reveal label.
9. Update the viewer reveal renderer to draw one mini piece per letter.
10. Update `docs/viewer.md` for the multi-letter reveal format.
11. Add Rust unit tests and the condensed golden output.
12. Build, test, and check both tree files in the viewer.

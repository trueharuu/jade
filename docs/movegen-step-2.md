# Step 2: pieces and collision maps

Local plan. Not committed, because `docs/` is in `.gitignore`.

## Objective

Add the seven pieces, their four orientations, and the kick tables to `jade_core`. Provide the collision maps that the CPU movegen (step 3) needs. Hold and garbage are out of scope. Movegen takes one board and one piece.

## Current behaviour

- `crates/jade_core/src/board.rs` has `Board<const H: usize>(u64)` with `empty`, `full`, `lines`, `from_bits`, `is_pc` and `clearshift`.
- `crates/jade_core/src/lib.rs` contains only `pub mod board;`.
- No piece type exists. No kick data exists.

## Proposed behaviour

- A `Piece` enum with variants `I, O, T, L, J, S, Z`.
- A `Rotation` enum with variants `N, E, S, W`.
- For each (piece, rotation), a fixed set of cell offsets from a pivot, stored as one `u64` per orientation. The bit layout matches `Board`.
- Collision data: for a board and an orientation, a whole-board `u64` of anchor positions that are legal. Step 3 uses it.
- Kick tables: for each transition (for example N→E), the ordered list of `(x, y)` offsets from `docs/scope.md`.

## Design

### Files

- `crates/jade_core/src/piece.rs`: `Piece`, `Rotation`, orientation masks, kick tables.
- `crates/jade_core/src/lib.rs`: add `pub mod piece;`.

### Conventions

Use the same piece shapes, pivot points and kick tables as tetra-tools (`srs-4l`) and `jade_old`.

### Verified source data

Sources, read on this session. Paths are in the scratchpad clones: `tetra-tools/srs-4l/src/gameplay.rs` and `jade_old/crates/jade_core/src/{data.rs,piece.rs}`.

**Piece shapes.** Both sources agree on the four cells of each piece.
- tetra-tools `PIECE_SHAPES` stores one bitmask per orientation, in a 10-wide layout. Bit `row * 10 + col`. This matches `Board`.
- jade_old `Piece::base_cells` stores three cells per piece, relative to a pivot at `(0, 0)`, with `y` up. Example: T north is `(-1,0), (1,0), (0,1)` plus the pivot.
- tetra-tools `PIECE_SHAPES` for T, north: `0b100000000111` (cols 0–2 in row 0, col 1 in row 1). Matches jade_old.

**Kick tables.** Both sources use the same SRS data, with one fixed offset between them.
- tetra-tools stores clockwise and half-turn kicks only. Its first kick is shifted by `(1, -1)` for JLSTZ and `(1, -2)` for I, so the rotation offset is folded in. Counter-clockwise is the mirror.
- jade_old stores all 8 quarter-turn and 4 half-turn kicks in `KICKS_TJLSZ` and `KICKS_I`, with `(0, 0)` first.
- Checked against the SRS wiki (`harddrop.com/wiki/SRS`, `y` up, `(0,0)` first): the JLSTZ quarter-turn table in jade_old matches exactly, for all eight transitions.
- The I quarter-turn table in jade_old does **not** match the wiki. jade_old's N→E entry `(1,0),(-1,0),(2,0),(-1,-1),(2,2)` is the wiki's `(0,0),(-2,0),(1,0),(-2,-1),(1,2)` with `(1,0)` added to each entry. It has no `(0,0)` first. The I table must use the wiki values.
- tetra-tools' I and JLSTZ tables use the same shifted form, so they are not exact either.
- Second source: knewjade/solution-finder, `kicks/jstris180.properties` and `kicks/srs.properties` (cloned to the scratchpad, read this session).
  - JLSTZ and O quarter-turn and half-turn entries in `jstris180.properties` match the wiki's JLSTZ table, with `(0,0)` first. Half turns are `(0,0)(0,+1)` for N→S, and `(0,0)(+1,0)` for E→W, for example.
  - The I entries in `jstris180.properties` and `srs.properties` are the shifted form (`I.NE=(+1,0)(-1,0)(+2,0)(-1,-1)(+2,+2)`). They match jade_old's I table exactly. They do not match the wiki's I table.
  - I half turn, `I.NS=(+1,-1)(+1,0)`, has no `(0,0)` first.
  - The shifted I form and the O offsets (`O.NE=(0,+1)`) only make sense with a different piece pivot. The O entries are not `(0,0)`, and the wiki says O never kicks.
- Not yet checked: tetra-tools `srs-4l/src` (not read).

**Symmetry.** jade_old maps I, S and Z south to north, and I, S and Z west to east, through `canonical_rotation`. O maps to north. Use this for the collision maps: compute one orientation per symmetry class.

**Decided:** use the solution-finder and tetra-tools piece pivots, with `y` up to match `Board` row 0 at the bottom. Kick tables are the solution-finder files `srs.properties` for quarter turns and `jstris180.properties` for half turns.

With these pivots the plain rotation is the first kick in each table, for I.NE and I.NS. Check every I entry before coding. The `(0,0)`-first rule in the request is met in this form, not by a literal `(0,0)` in the I table.

**Shape pivots (checked):** solution-finder `core/mino/Piece.java` gives cells relative to a pivot. tetra-tools `PIECE_SHAPES` gives the same cells, moved so the leftmost column is 0. The two agree for T, I, S, and O, after that move.

**Jstris client check (oxzxy/jstris `js/replayer.js`, table `_0xb29858`):** decoded and compared. The JLSTZ table matches `jstris180.properties` for every entry, with `(0,0)` first. The table has four starting rotations, and each has clockwise, half-turn and counter-clockwise entries. The key-to-direction mapping is inferred from the values, not from the code.

**Jstris I and O (`_0x39df76` and `_0x2b6bdb` in the same file):**
- Jstris I quarter turns use the wiki pivot, with `(0,0)` first. Example N→E: `(0,0)(-2,0)(1,0)(-2,-1)(1,2)`. All eight quarter turns checked. Each `jstris180.properties` I entry equals the Jstris entry plus one constant shift per transition. Shifts: N→E `(1,0)`, E→N `(-1,0)`, E→S `(0,-1)`, S→E `(0,1)`, S→W `(-1,0)`, W→S `(1,0)`, W→N `(0,1)`, N→W `(0,-1)`.
- All four half turns checked. Shifts: N→S `(1,-1)`, E→W `(-1,-1)`, S→N `(-1,1)`, W→E `(1,1)`.
- Jstris O: `(0,0)` only, for every transition. It never kicks. `jstris180.properties` O entries are not `(0,0)`. They are pivot shifts, not kicks. Decided: movegen never rotates O, so no O kick data is stored or used.

**Decided:** use `kicks/jstris180.properties` for every kick, quarter turn and half turn. Its header credits a PC Gang post, not the Jstris client. Its JLSTZ entries match the wiki. Its I and O entries use the shifted pivot form. The O entries do not start with `(0,0)`.

**Conflict, resolved by the decision above:** solution-finder has a second kick table, `src/main/java/core/srs/OffsetDefine.java`. It differs from `kicks/srs.properties`. Its I entries start with `(0,0)` for N→E, and its O entries are `(0,-1)`, `(-1,-1)`, and `(-1,0)`, not `(0,0)`. Which table is the Jstris rule is not yet known.
- `OffsetDefine` is used by `entry/common/kicks/factory/SRSMinoRotationFactory.java`, which the solution-finder tests and movegen code use.
- The Java sources have no reference to Jstris. `kicks/jstris180.properties` is a data file that the `verify kicks` command reads. Its use in the code is not confirmed.

### Layout

- Bit index is `row * 10 + col`, row 0 at the bottom, as in `Board`.
- A piece orientation is a `u64` mask. Its origin cell is the pivot. A kick shifts the mask by `x + 10 * y`. Column masks stop wrap across rows.

### Types

- `Piece` and `Rotation` are `Copy` enums with `#[repr(u8)]`. Use them as array indices.
- Tables are `const` arrays indexed by `piece as usize * 4 + rotation as usize`.
- No trait. No generic over piece.

### Collision maps

- **Decided: shift, then mask.** Each (piece, rotation) has one `u64` mask. For a placement, shift the mask to the anchor, then test it against the board.
- **Height is a hard ceiling.** A placement is legal only if every cell lies in columns 0–9 and rows 0 to H−1. The check is `shifted & !Board::<H>::full() == 0`, where `full()` covers exactly 10·H bits.
- **No wrap across rows.** A piece that would wrap past column 0 or column 9 is rejected. Use a per-anchor column mask, or reject by column range, so no cell lands on the next row.
- **No cell above H, even transiently.** The check runs on the final cells, not on the kick path. A kick that moves any cell above H is rejected, even if the start position was legal.
- Keep the hot path free of data-dependent branches. Use the shift and mask as straight-line code.

## Alternatives

- **Compute shapes at run time from a pivot.** Smaller tables, but more work per call. Rejected for the hot path.
- **One struct per piece.** More code, and it adds traits or matches. Rejected.
- **Put kicks in the movegen crate.** Kicks belong with rotation data, so they stay in `jade_core`.

## Risks

- A wrong shape or pivot passes compile and tests silently. Guard with the tests below and with a check against tetra-tools output.
- Kick offsets outside a board may wrap across rows. Column masks must stop this.
- The `H` height changes the valid rows. A piece that fits in 6-line mode can sit above the playfield in 4-line mode. Masks must respect `H`.

## Tests

Test invariants only. No bulk tests.

- Each piece has four orientations, each with four cells.
- Rotating four times returns the starting orientation.
- `fits` agrees with a cell-by-cell check, for every orientation, anchor and height `H`.
- Each orientation mask matches the tetra-tools shape, checked once by hand against the source.
- No spawn position is defined. A spawn needs a margin above the board, which `u64` cannot hold. Kick bounds are not tested this way.

## Steps

1. Check the shapes, pivots and kick tables against tetra-tools and `jade_old`. Write the results in this file, with the source for each value.
2. Add `piece.rs` with `Piece`, `Rotation`, orientation masks and kick tables.
3. Add the collision map for a board and an orientation.
4. Add the invariant tests.
5. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features` and `cargo test --workspace`.
6. Send the diff to the owner for review.

## Open questions

- Resolved: the collision map is shift-and-mask, as in the Collision maps section. The `legal` function implements it.

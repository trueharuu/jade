# Implement `glue` into `crates/jade_solve/src/fumen.rs`

## Objective

Add a `glue` function (and supporting helpers) to `crates/jade_solve/src/fumen.rs` that converts a fumen with drawn pieces on each page into one or more glued fumens (one piece per page), mirroring `Marfung37/GluingFumens/src/lib/glueFumen.ts`.

## Current Behavior

- `unglue` exists and reverses glued fumens.
- `glue` is not implemented.
- Fumen types, board encoding, piece/cell helpers exist.

## Proposed Behavior

- `pub fn glue(fumen: &str, options) -> Result<Vec<String>, String>` returns glued fumens.
- Each page processed independently.
- Colored (non-grey, non-empty) minos on a page represent placed pieces; glue finds an ordering/placement sequence producing one piece per page.
- Options: solution_limit, order, hold, srs180, floating_pieces.

## Design

Port TypeScript algorithm to Rust:
- EncodedFieldXFill representation (23x10 cells, X mino high bit).
- placePiece, countPieces, findColoredMino, checkPlaceable, getNewStart, etc.
- DFS/backtracking over colored minos, trying rotations.
- duplicate detection via stripped absolute operations.
- Output pages with empty field (colored removed) + operation per page.

## Alternatives

- Reuse existing Board: insufficient; needs per-cell color + 23 rows + operations.
- Wrapper around JS: not acceptable; must be Rust.

## Risks

- Large port; many helpers. Performance of search may be high.
- Need correct mapping of Fumen piece coords to Rust CELL definitions.
- Must match unglue conventions (rows 23, HEIGHT).

## Compatibility

- New public function; no breaking changes.
- Feature flags six-line affect parse/encode but glue uses 23 rows internally (matches TS).

## Testing

- Round-trip: glue(unglue(x)) reproduces glued form up to reordering.
- Unit tests on simple single-piece pages.
- Compare outputs against TS reference on sample fumens.

## Implementation Steps

1. Add EncodedFieldXFill and cell encoding helpers.
2. Implement place/count/find/check helpers.
3. Implement glue DFS.
4. Implement glueFumen wrapper + options struct.
5. Add tests.
6. Document.
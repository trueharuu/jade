# Movegen by origin

## Objective

Make the fast movegen match the oracle on every board, including states that straddle row `H`.
Keep every board word in `u64`, so the GPU version can use the same layout.

## Current behaviour

`jade_nav::movegen` stores states as pivot bits. A state is fully inside the board.
Seeds come from sky entries (straight rise) and from kicks out of poses fully above row `H`.
The random comparison with the oracle fails. The oracle reaches some placements through kicks
out of poses that straddle row `H`, for example L on `0xb9026e6076`, pivot 27.

## Proposed behaviour

States are stored as origin bits. The origin is the bit of the piece's lowest-left cell.

- A state is valid when every cell below row `H` is free. Cells at row `H` and above are sky, so they are free.
- A state with origin row `H` or above is a pose fully in the sky. It is not stored.
- A placement is a valid state with every cell below row `H`, that cannot move down.

Every stored origin has row `< H`, so it fits in the board word.

## Design

Notation: `PIVOT[p][r] = (px, py)`, `shift(p, r) = py * 10 + px`, and `widest(p, r)` is the largest
column of a cell in `MASK[p][r]`. Pivot bit = origin bit + `shift`.

1. **Fit.** For each origin row `o < H`, use the cells with `row < H - o`, and the origin columns
   `0..=9 - widest`. Test each cell with `free >> cell_offset`. This gives `fit[rot]`.
2. **Inside.** The same test with all cells, and no sky rows. This gives `inside[rot]`. Use it only for placements.
3. **Sky entries.** For each origin row `o`, start from `fit[rot]` in row `o`. For each top cell with
   `row < H - o`, AND with `open >> cell_offset`. Top cells above `H` need no test.
4. **Moves.** Left, right and down shift the origins. Each result is ANDed with `fit[rot]`.
5. **Kicks.** A kick from `from` to `to` with offset `(dx, dy)` moves the origin by
   `D = (dx + px_from - px_to, dy + py_from - py_to)`. Each result is ANDed with `fit[to]`.
6. **Sky kicks.** A source fully in the sky has origin row `>= H`. A target origin `t` from such a
   source has `t_row >= H + D_row`, and `t_col` in `[D_col, 9 - widest + D_col]`. Seed each target with
   `fit[to]` on those rows and columns, before the fill starts.
7. **Fill.** Repeat steps 4 and 5 until no change. Use the `step` helper, which drops bits that leave the board.
8. **Placements.** `reach[rot] & inside[rot] & !(fit[rot] << 10)`. Convert to pivot bits with `shift`.

The shifts stay inside 64 bits. A bit that moves past row `H` leaves the word, and that bit
is never a placement. The `fit << 10` drop is the same.

## Alternatives

- **Pivot bits in a wider word.** Pivots above row `H` need more than 64 bits for `H = 6`. Rejected.
- **Separate sky word.** Adds a second word and a second shift path. Rejected for the GPU layout.
- **Filter states after the fill.** The oracle would still need straddling sources to reach kicks. Rejected.

## Risks

- Sky-kick seeds use `D`, which is not the same as the pivot-space offset. The random comparison
  against the oracle checks it on both heights.
- The sky-entries test changes meaning. The cell reference must count straddling poses too.
- Per-row fit costs `H` passes per rotation. Measure before any optimisation.

## Tests

- `oracle` and `movegen` agree on random boards at `H = 4` and `H = 6`, for all seven pieces.
- `sky_origins_match_cell_check`: a cell-by-cell reference for the rise test, which includes straddling poses.
- `fast_placements` and `oracle` agree on the L board `0xb9026e6076` at `H = 4`. Its two oracle-only
  placements, at pivot 27 in rotations 0 and 2, must appear.

## Steps

1. Replace `fitting_origins` with the per-row `fit` and keep the full-cell `inside`.
2. Replace `sky_entries` with origin-based sky origins. Update the cell reference to the same rule.
3. Change `sky_kicks` to use `D` and the `H + D_row` row bound.
4. Change `placements` to the origin fill, with the placement filter in step 8.
5. Run `cargo test -p jade_nav`, then the clippy and fmt checks.

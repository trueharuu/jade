//! Fast move generation.

use jade_core::board::Board;
use jade_core::data::KICKS_I;
use jade_core::data::KICKS_TJLSZ;
use jade_core::header::LANDED_OK;
use jade_core::piece::Piece;
use jade_core::rot_idx;
use jade_core::rotation::Rotation;

use crate::buffer::Moves;
use crate::op::landable_map;
use crate::op::t_corners;
use crate::op::usable_map;
use crate::unroll;

/// Generate moves.
#[inline]
#[must_use]
pub fn generate<const P: Piece, const SPINS: bool>(board: &Board) -> Moves {
    let usable = usable_map::<P>(board);
    let cs = P.groups();
    let ss = P.search_size();
    let landed = landable_map(&usable, cs);

    let mut fit = [Board::empty(); Rotation::NB];

    unroll!(r, Rotation::NB, {
        let (ox, oy) = P.canonical_offset(rot_idx!(r));
        let rc: usize = P.canonical_rotation(rot_idx!(r)) as usize;
        fit[r] = usable[rc].shifted(ox, oy);
    });

    let sx = 4;
    let sy = P.h_spawn();

    if !usable[0].get(sx, sy) {
        return Moves::empty(P);
    }

    // Spin tracking: cells reachable with each spin stratum. Movement resets
    // spin to `None`, so shifted cells are recorded in `none_spin`; rotation
    // arrivals are recorded according to `label` (corner + kick index).
    let mut none_spin = [Board::empty(); Rotation::NB];
    let mut mini_spin = [Board::empty(); Rotation::NB];
    let mut full_spin = [Board::empty(); Rotation::NB];

    let is_t = matches!(P, Piece::T);
    let tc = if is_t && SPINS {
        Some(t_corners(board))
    } else {
        None
    };

    // Single-pass BFS in the shape of Cobra's movegen.
    let mut search = [Board::empty(); Rotation::NB];
    let mut unsearched = [Board::empty(); Rotation::NB];

    unroll!(r, ss, {
        unsearched[r] = fit[r];
    });

    search[0].set(sx, sy);
    unsearched[0].0 &= !(1u64 << (sy * 10 + sx));
    none_spin[0].set(sx, sy);

    let mut pending = 1u32;

    while pending != 0 {
        unroll!(r, ss, {
            if pending & (1 << r) != 0 {
                pending &= !(1 << r);

                // Shifts reset spin: newly reached cells are `None`.
                shifts(&mut search, &mut unsearched, r, &fit, &mut none_spin);

                if !matches!(P, Piece::O) {
                    kick_seq::<P, { r }, SPINS>(
                        &mut search,
                        &mut unsearched,
                        &fit,
                        &mut pending,
                        tc.as_ref(),
                        &mut none_spin,
                        &mut mini_spin,
                        &mut full_spin,
                    );
                }

                search[r] = Board::empty();
            }
        });
    }

    let mut moves = Moves::empty(P);
    unroll!(r, cs, {
        let reached = !unsearched[r] & fit[r];
        let landed_mask = landed[r] & Board(LANDED_OK[P as usize][r]);
        let landed_cells = reached & landed_mask;
        // Spin is kept only when the placement is already on support. A piece
        // that has to fall to land loses its spin and counts as `None`.
        let floating = reached & !landed[r];
        let dropped_none = project_down(floating, landed[r]) & Board(LANDED_OK[P as usize][r]);

        moves.none[r] = (landed_cells & none_spin[r]) | dropped_none;
        if is_t && SPINS {
            moves.mini[r] = landed_cells & mini_spin[r];
            moves.full[r] = landed_cells & full_spin[r];
        }
    });

    moves
}

#[inline]
fn shifts(
    search: &mut [Board; Rotation::NB],
    unsearched: &mut [Board; Rotation::NB],
    r: usize,
    fit: &[Board; Rotation::NB],
    none_spin: &mut [Board; Rotation::NB],
) {
    loop {
        let g = search[r];
        let all = g.shr() | g.shl() | g.shd();
        none_spin[r] |= all & fit[r];
        let temp = all & unsearched[r];

        if !temp.any() {
            break;
        }

        search[r] |= temp;
        unsearched[r] &= !temp;
    }
}

/// Precomputed projection for one column: for each source row mask and
/// landable row mask, the set of landable rows that a source bit drops to.
const PROJECT_DOWN_TABLE: [[u8; 64]; 64] = {
    let mut table = [[0u8; 64]; 64];
    let mut src = 0usize;
    while src < 64 {
        let mut land = 0usize;
        while land < 64 {
            let mut result = 0u8;
            let mut yy = 0usize;
            while yy < 6 {
                if src & (1usize << yy) != 0 {
                    let mut t = yy as i32;
                    while t >= 0 {
                        if land & (1usize << t) != 0 {
                            result |= 1u8 << t;
                            break;
                        }
                        t -= 1;
                    }
                }
                yy += 1;
            }
            table[src][land] = result;
            land += 1;
        }
        src += 1;
    }
    table
};

/// Maps a 10-bit row into column-major form for row 0: bit `c` of the row
/// becomes bit `6 * c`.
const TRANSPOSE0: [u64; 1024] = {
    let mut table = [0u64; 1024];
    let mut row = 0usize;
    while row < 1024 {
        let mut c = 0usize;
        while c < 10 {
            if row & (1 << c) != 0 {
                table[row] |= 1u64 << (6 * c);
            }
            c += 1;
        }
        row += 1;
    }
    table
};

/// Scatters a 6-bit column mask back into the row-major board: bit `r` of the
/// value becomes bit `r * 10 + c`.
const SCATTER: [[u64; 64]; 10] = {
    let mut table = [[0u64; 64]; 10];
    let mut c = 0usize;
    while c < 10 {
        let mut v = 0usize;
        while v < 64 {
            let mut r = 0usize;
            while r < 6 {
                if v & (1 << r) != 0 {
                    table[c][v] |= 1u64 << (r * 10 + c);
                }
                r += 1;
            }
            v += 1;
        }
        c += 1;
    }
    table
};

#[inline]
const fn project_down(sources: Board, landable: Board) -> Board {
    // Transpose both boards into column-major form: column `c` occupies bits
    // `6 * c .. 6 * c + 6`.
    let mut src_cm = 0u64;
    let mut land_cm = 0u64;
    let mut r = 0usize;
    while r < 6 {
        let src_row = ((sources.0 >> (r * 10)) & 0x3FF) as usize;
        let land_row = ((landable.0 >> (r * 10)) & 0x3FF) as usize;
        src_cm |= TRANSPOSE0[src_row] << r;
        land_cm |= TRANSPOSE0[land_row] << r;
        r += 1;
    }

    let mut result = 0u64;
    let mut c = 0usize;
    while c < 10 {
        let src_col = ((src_cm >> (6 * c)) & 0x3F) as usize;
        let land_col = ((land_cm >> (6 * c)) & 0x3F) as usize;
        let target = PROJECT_DOWN_TABLE[src_col][land_col] as usize;
        result |= SCATTER[c][target];
        c += 1;
    }
    Board(result)
}

#[inline]
fn kick_seq<const P: Piece, const R: usize, const SPINS: bool>(
    search: &mut [Board; Rotation::NB],
    unsearched: &mut [Board; Rotation::NB],
    fit: &[Board; Rotation::NB],
    pending: &mut u32,
    tc: Option<&(Board, [Board; Rotation::NB])>,
    none_spin: &mut [Board; Rotation::NB],
    mini_spin: &mut [Board; Rotation::NB],
    full_spin: &mut [Board; Rotation::NB],
) {
    let kt = match P {
        Piece::I => &KICKS_I,
        _ => &KICKS_TJLSZ,
    };

    let is_t = matches!(P, Piece::T);

    unroll!(t, P.search_size(), {
        let lane = kt[R][t];
        let mut temp = search[R];
        let mut result = Board::empty();

        let mut n = 0usize;
        while n < lane.1 {
            let kx = i32::from(lane.0[n].0);
            let ky = i32::from(lane.0[n].1);

            let arrivals = temp.shifted(kx, ky) & fit[t];

            // Label spin arrivals (T only), for all first-valid arrivals,
            // regardless of whether the cell is new to `unsearched`.
            if is_t && SPINS {
                if let Some((c3, cf)) = tc {
                    let spins = arrivals & *c3;
                    if n >= 4 {
                        full_spin[t] |= spins;
                    } else {
                        let front = spins & cf[t];
                        let back = spins & !cf[t];
                        full_spin[t] |= front;
                        mini_spin[t] |= back;
                    }
                    // Rotations that do not satisfy 3 corners carry no spin.
                    let no_spin_arrivals = arrivals & !*c3;
                    none_spin[t] |= no_spin_arrivals;
                }
            } else {
                none_spin[t] |= arrivals;
            }

            result |= arrivals;
            temp &= !fit[t].shifted(-kx, -ky);

            n += 1;
        }

        let result = result & unsearched[t];

        if result.any() {
            search[t] |= result;
            unsearched[t] &= !result;
            *pending |= 1 << t;
        }
    });
}

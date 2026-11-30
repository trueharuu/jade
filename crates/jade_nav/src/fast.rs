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

macro_rules! unroll_kick {
    ($n:ident, $body:block) => {{
        {
            #[allow(non_upper_case_globals)]
            const $n: usize = 0;
            if $n < 6 $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $n: usize = 1;
            if $n < 6 $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $n: usize = 2;
            if $n < 6 $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $n: usize = 3;
            if $n < 6 $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $n: usize = 4;
            if $n < 6 $body
        }
        {
            #[allow(non_upper_case_globals)]
            const $n: usize = 5;
            if $n < 6 $body
        }
    }};
}

/// Generate moves.
#[inline]
#[must_use]
pub fn generate<const P: Piece, const SPINS: bool>(board: &Board) -> Moves {
    let usable = usable_map::<P>(board);
    let cs = P.groups();
    let ss = P.search_size();
    let landed = landable_map(&usable, cs);

    // Only landed cells in canonical rotations can be emitted. When every
    // candidate is reached, further search cannot add a move.
    let mut candidate = [Board::empty(); Rotation::NB];
    unroll!(r, cs, {
        candidate[r] = landed[r] & Board(LANDED_OK[P as usize][r]);
    });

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
    let track_spins = is_t && SPINS;
    let tc = if track_spins {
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
    unsearched[0].0 &= !(1u128 << (sy * 10 + sx));
    none_spin[0].set(sx, sy);

    if !SPINS {
        let mut left = Board::empty();
        unroll!(r, cs, {
            left.0 |= candidate[r].0 & unsearched[r].0;
        });
        if left.0 == 0 {
            return Moves::empty(P);
        }
    }

    let mut pending = 1u32;

    while pending != 0 {
        unroll!(r, ss, {
            if pending & (1 << r) != 0 {
                pending &= !(1 << r);

                // Shifts reset spin. Only T moves with spin detection need
                // the extra `none` label map.
                shifts::<P, SPINS>(&mut search, &mut unsearched, r, &fit, &mut none_spin);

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

        if !SPINS {
            let mut left = Board::empty();
            unroll!(r, cs, {
                left.0 |= candidate[r].0 & unsearched[r].0;
            });
            if left.0 == 0 {
                break;
            }
        }
    }

    let mut moves = Moves::empty(P);
    unroll!(r, cs, {
        let reached = !unsearched[r] & fit[r];
        let landed_cells = reached & landed[r] & Board(LANDED_OK[P as usize][r]);

        moves.none[r] = landed_cells & if track_spins { none_spin[r] } else { reached };
        if is_t && SPINS {
            moves.mini[r] = landed_cells & mini_spin[r];
            moves.full[r] = landed_cells & full_spin[r];
        }
    });

    moves
}

#[inline]
fn shifts<const P: Piece, const SPINS: bool>(
    search: &mut [Board; Rotation::NB],
    unsearched: &mut [Board; Rotation::NB],
    r: usize,
    fit: &[Board; Rotation::NB],
    none_spin: &mut [Board; Rotation::NB],
) {
    loop {
        let g = search[r];
        let all = g.shr() | g.shl() | g.shd();
        if matches!(P, Piece::T) && SPINS {
            none_spin[r] |= all & fit[r];
        }
        let temp = all & unsearched[r];

        if !temp.any() {
            break;
        }

        search[r] |= temp;
        unsearched[r] ^= temp;
    }
}

/// Returns the number of kicks in one lane.
const fn kick_count<const P: Piece, const R: usize, const T: usize>() -> usize {
    match P {
        Piece::I => KICKS_I[R][T].1,
        _ => KICKS_TJLSZ[R][T].1,
    }
}

/// Returns one kick offset as `(dx, dy)`.
const fn kick_offset<const P: Piece, const R: usize, const T: usize, const N: usize>() -> (i32, i32)
{
    let lane = match P {
        Piece::I => KICKS_I[R][T],
        _ => KICKS_TJLSZ[R][T],
    };
    (lane.0[N].0 as i32, lane.0[N].1 as i32)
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
    let track_spins = matches!(P, Piece::T) && SPINS;

    unroll!(t, P.search_size(), {
        let mut temp = search[R];
        let mut result = Board::empty();

        unroll_kick!(n, {
            if n < kick_count::<P, R, t>() {
                let (kx, ky) = kick_offset::<P, R, t, n>();

                let arrivals = temp.shifted(kx, ky) & fit[t];

                // Label spin arrivals (T only), for all first-valid arrivals,
                // regardless of whether the cell is new to `unsearched`.
                if let (true, Some((c3, cf))) = (track_spins, tc) {
                    let spins = arrivals & *c3;
                    if matches!(n, 4 | 5) {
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

                result |= arrivals;
                temp &= !fit[t].shifted(-kx, -ky);
            }
        });

        let result = result & unsearched[t];

        if result.any() {
            search[t] |= result;
            unsearched[t] ^= result;
            *pending |= 1 << t;
        }
    });
}

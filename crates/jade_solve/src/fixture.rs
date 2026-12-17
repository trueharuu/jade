//! Shared cases for tests and benchmarks.

use jade_core::board::Board;
use jade_core::piece::Piece;

use crate::Queue;

/// mina's jigsaw board, top row first:
///
/// ```text
/// ###______#
/// ##_______#
/// ###_##__##
/// ##########
/// ```
pub const JIGSAW: Board<4> = Board::from_bits(0x3ff | 0x337 << 10 | 0x203 << 20 | 0x207 << 30);

/// PCO with I, S, Z and T placed, top row first. mina's rows were 11 cells wide, with one more
/// empty cell in each row; this is the 10-wide form with the same filled cells.
///
/// ```text
/// #_______##
/// #______###
/// #_____####
/// #______###
/// ```
pub const PCO: Board<4> = Board::from_bits(0x381 | 0x3c1 << 10 | 0x381 << 20 | 0x301 << 30);

/// Every order of 4 distinct pieces of 7: the pattern `*p4`.
fn p4() -> Vec<[Piece; 4]> {
    let mut out = Vec::with_capacity(840);
    for a in Piece::ALL {
        for b in Piece::ALL {
            for c in Piece::ALL {
                for d in Piece::ALL {
                    let four = [a, b, c, d];
                    if (1..4).all(|i| !four[..i].contains(&four[i])) {
                        out.push(four);
                    }
                }
            }
        }
    }
    out
}

/// The 840 queues of `T*p4`: T, then 4 distinct pieces of 7. `jade_old`'s fixture `tests/jigsaw` uses them.
#[must_use]
pub fn t_p4() -> Vec<Queue> {
    p4().iter()
        .filter_map(|four| Queue::new(&[&[Piece::T][..], four].concat()))
        .collect()
}

/// The 5,040 queues of `[JLO]!*p4`: J, L and O in any order, then 4 distinct pieces of 7.
#[must_use]
pub fn jlo_p4() -> Vec<Queue> {
    use Piece::J;
    use Piece::L;
    use Piece::O;
    let orders = [
        [J, L, O],
        [J, O, L],
        [L, J, O],
        [L, O, J],
        [O, J, L],
        [O, L, J],
    ];
    orders
        .iter()
        .flat_map(|three| {
            p4().into_iter()
                .filter_map(move |four| Queue::new(&[&three[..], &four[..]].concat()))
        })
        .collect()
}

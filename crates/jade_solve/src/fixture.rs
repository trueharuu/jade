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

/// The 840 queues of `T*p4`: T, then 4 distinct pieces of 7. `jade_old`'s fixture `tests/jigsaw` uses them.
#[must_use]
pub fn t_p4() -> Vec<Queue> {
    let mut out = Vec::with_capacity(840);
    for a in Piece::ALL {
        for b in Piece::ALL {
            for c in Piece::ALL {
                for d in Piece::ALL {
                    let four = [a, b, c, d];
                    if (1..4).any(|i| four[..i].contains(&four[i])) {
                        continue;
                    }
                    out.extend(Queue::new(&[Piece::T, a, b, c, d]));
                }
            }
        }
    }
    out
}

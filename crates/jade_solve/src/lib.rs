//! Best PC score search. See `docs/best-score.md`.

mod columns;
pub mod fixture;
pub mod memo;
pub mod reference;
pub mod tiling;

use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::spin::Spin;

/// Up to `Queue::CAP` pieces, 3 bits each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Queue {
    bits: u64,
    len: u8,
}

impl Queue {
    pub const CAP: usize = 21;

    /// `None` if there are more than `CAP` pieces.
    #[must_use]
    pub fn new(pieces: &[Piece]) -> Option<Self> {
        let len = u8::try_from(pieces.len())
            .ok()
            .filter(|&n| usize::from(n) <= Self::CAP)?;
        let bits = pieces.iter().rev().fold(0, |acc, &p| acc << 3 | p as u64);
        Some(Self { bits, len })
    }

    #[must_use]
    pub const fn len(self) -> usize {
        self.len as usize
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn get(self, i: usize) -> Option<Piece> {
        if i >= self.len() {
            return None;
        }
        let code: usize = (self.bits >> (3 * i) & 7).try_into().ok()?;
        Piece::ALL.get(code).copied()
    }
}
/// One way to take the next piece: from the queue or from hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Take {
    pub piece: Piece,
    pub hold: Option<Piece>,
    /// Queue position after the take.
    pub next: usize,
}

/// The ways to take a piece at queue position `pos`. Hold is always on.
#[must_use]
pub fn takes(queue: Queue, pos: usize, hold: Option<Piece>) -> [Option<Take>; 2] {
    let Some(front) = queue.get(pos) else {
        return [
            hold.map(|piece| Take {
                piece,
                hold: None,
                next: pos,
            }),
            None,
        ];
    };
    let direct = Take {
        piece: front,
        hold,
        next: pos + 1,
    };
    let swap = match hold {
        // Equal pieces give the same placements as the direct take.
        Some(kept) if kept != front => Some(Take {
            piece: kept,
            hold: Some(front),
            next: pos + 1,
        }),
        Some(_) => None,
        None => queue.get(pos + 1).map(|piece| Take {
            piece,
            hold: Some(front),
            next: pos + 2,
        }),
    };
    [Some(direct), swap]
}

/// One placement of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub piece: Piece,
    pub rot: u8,
    /// Bit of the lowest, leftmost cell of `MASK[piece][rot]`.
    pub origin: u8,
    pub spin: Spin,
}

impl Step {
    /// Bit of the pivot, as `jade_nav::render::placement` takes it.
    #[must_use]
    pub const fn pivot(self) -> u32 {
        self.origin as u32 + pivot_shift(self.piece, self.rot as usize)
    }

    #[must_use]
    pub const fn cells(self) -> u64 {
        MASK[self.piece as usize][self.rot as usize] << self.origin
    }
}

/// Bit offset from an origin to its pivot.
const fn pivot_shift(piece: Piece, rot: usize) -> u32 {
    let (px, py) = PIVOT[piece as usize][rot];
    py.unsigned_abs() as u32 * 10 + px.unsigned_abs() as u32
}

/// The best path and its score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Best {
    pub score: u32,
    pub steps: Vec<Step>,
}

//! Tilings of a board to a PC, ignoring order. See `docs/tilings-first.md`.

use jade_core::board::Board;
use jade_core::piece::MASK;
use jade_core::piece::Piece;

/// One placement of a tiling, in the start frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub piece: Piece,
    pub rot: u8,
    /// Cells in the rows of the start board.
    pub cells: u64,
    /// Start rows inside the piece's row span that it does not cover. They must be full first.
    pub skip: u8,
}

/// Placements that fill the board to a PC of height `h`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tiling {
    pub h: u32,
    pub placements: Vec<Placement>,
}

/// A rotation's cells as (row, column) from its lowest row and leftmost column.
struct Shape {
    piece: Piece,
    rot: u8,
    cells: [(u8, u8); 4],
    rows: u8,
}

fn shapes() -> Vec<Shape> {
    let mut out = Vec::new();
    for piece in Piece::ALL {
        let p = piece as usize;
        for rot in 0..4 {
            // Rotations with equal cells give equal placements.
            if MASK[p][..rot].contains(&MASK[p][rot]) {
                continue;
            }
            // Origin at row 2, column 2 keeps every cell on the board.
            let bits = MASK[p][rot] << 22;
            let mut cells = [(0u8, 0u8); 4];
            let mut b = bits;
            for cell in &mut cells {
                let i = u8::try_from(b.trailing_zeros()).expect("below 64");
                *cell = (i / 10, i % 10);
                b &= b - 1;
            }
            let low = cells.iter().map(|c| c.0).min().expect("4 cells");
            let col0 = cells.iter().map(|c| c.1).min().expect("4 cells");
            let cells = cells.map(|(r, c)| (r - low, c - col0));
            let rows = cells.iter().map(|c| c.0).max().expect("4 cells") + 1;
            out.push(Shape {
                piece,
                rot: u8::try_from(rot).expect("below 4"),
                cells,
                rows,
            });
        }
    }
    out
}

/// Every tiling that uses `n` pieces from `counts`, where `n` is the target size over 4. Each
/// tiling appears once.
#[must_use]
pub fn tilings<const H: usize>(board: Board<H>, counts: [u8; 7]) -> Vec<Tiling> {
    let shapes = shapes();
    let mut out = Vec::new();
    for h in 1..=H as u32 {
        let below = (1u64 << (10 * h)) - 1;
        if board.bits() & !below != 0 {
            continue;
        }
        let target = below & !board.bits();
        if target == 0 || target.count_ones() % 4 != 0 {
            continue;
        }
        // Rows below `h` that hold target cells, lowest first.
        let rows: Vec<u8> = (0..H as u8)
            .filter(|&r| u32::from(r) < h && target >> (10 * r) & 0x3ff != 0)
            .collect();
        let mut search = Search {
            shapes: &shapes,
            rows: &rows,
            counts,
            stack: Vec::new(),
            h,
            out: &mut out,
        };
        search.cover(target);
    }
    out
}

struct Search<'a> {
    shapes: &'a [Shape],
    rows: &'a [u8],
    counts: [u8; 7],
    stack: Vec<Placement>,
    h: u32,
    out: &'a mut Vec<Tiling>,
}

impl Search<'_> {
    fn cover(&mut self, left: u64) {
        if left == 0 {
            self.out.push(Tiling {
                h: self.h,
                placements: self.stack.clone(),
            });
            return;
        }
        let x = u8::try_from(left.trailing_zeros()).expect("below 64");
        let (x_row, x_col) = (x / 10, x % 10);
        // `x` is the lowest row's leftmost cell left, so it is in the piece's lowest row. The
        // rows below it are full or covered.
        let Some(first) = self.rows.iter().position(|&r| r == x_row) else {
            return;
        };
        for shape in self.shapes {
            let p = shape.piece as usize;
            if self.counts[p] == 0 {
                continue;
            }
            for &(dr, dc) in &shape.cells {
                if dr != 0 || dc > x_col {
                    continue;
                }
                let col0 = x_col - dc;
                // Map shape rows 0..rows onto increasing start rows, from `x_row` up.
                let mut map = [0u8; 4];
                map[0] = x_row;
                self.rows_from(shape, col0, first, 1, &mut map, left);
            }
        }
    }

    /// Chooses the start row for shape row `k`, then places the piece.
    fn rows_from(
        &mut self,
        shape: &Shape,
        col0: u8,
        last: usize,
        k: u8,
        map: &mut [u8; 4],
        left: u64,
    ) {
        if k == shape.rows {
            self.place(shape, col0, *map, left);
            return;
        }
        for next in last + 1..self.rows.len() {
            map[usize::from(k)] = self.rows[next];
            self.rows_from(shape, col0, next, k + 1, map, left);
        }
    }

    fn place(&mut self, shape: &Shape, col0: u8, map: [u8; 4], left: u64) {
        let mut cells = 0u64;
        for &(dr, dc) in &shape.cells {
            let col = col0 + dc;
            if col >= 10 {
                return;
            }
            cells |= 1 << (map[usize::from(dr)] * 10 + col);
        }
        if cells & left != cells {
            return;
        }
        let top = map[usize::from(shape.rows - 1)];
        let used = map[..usize::from(shape.rows)]
            .iter()
            .fold(0u8, |acc, &r| acc | 1 << r);
        let span = (map[0]..=top).fold(0u8, |acc, r| acc | 1 << r);
        let p = shape.piece as usize;
        self.counts[p] -= 1;
        self.stack.push(Placement {
            piece: shape.piece,
            rot: shape.rot,
            cells,
            skip: span & !used,
        });
        self.cover(left & !cells);
        self.stack.pop();
        self.counts[p] += 1;
    }
}

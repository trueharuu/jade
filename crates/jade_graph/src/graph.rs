use jade_core::board::Board;
use jade_core::header::MASK;
use jade_core::piece::Piece;
use jade_core::placement::Move;
use jade_core::rotation::Rotation;
use jade_core::spin::Spin;

#[cfg(feature = "six-line")]
pub const MAX_PIECES: usize = 15;
#[cfg(not(feature = "six-line"))]
pub const MAX_PIECES: usize = 10;

pub const SHARDS: usize = 1 << 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Node(pub u64);

impl Node {
    #[must_use]
    pub const fn new(board: Board) -> Self {
        Self((board.0 & MASK) as u64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Edge(pub u32);

impl Edge {
    #[inline]
    #[must_use]
    pub const fn new(mv: Move, next: u32) -> Self {
        let packed = next
            | ((mv.spin() as u32) << 21)
            | ((mv.rotation() as u32) << 23)
            | ((mv.y() as u32) << 25)
            | ((mv.x() as u32) << 29);
        Self(packed)
    }

    #[inline]
    #[must_use]
    pub const fn next(self) -> u32 {
        self.0 & 0x001F_FFFF
    }

    #[inline]
    #[must_use]
    pub const fn mv(self, piece: Piece) -> Move {
        let spin = Spin::from_u8(((self.0 >> 21) & 0x3) as u8);
        let rot = Rotation::from_u8(((self.0 >> 23) & 0x3) as u8);
        let y = ((self.0 >> 25) & 0x7) as i32;
        let x = ((self.0 >> 29) & 0xF) as i32;
        Move::new(piece, x, y, rot, spin)
    }

    #[inline]
    #[must_use]
    pub const fn raw(self) -> u32 {
        self.0
    }

    #[inline]
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
}

pub struct Graph {
    nodes: Box<[Node]>,
    edges: Box<[Edge]>,
    offset: Box<[u32]>,
}

impl Graph {
    #[must_use]
    pub const fn from_parts(nodes: Box<[Node]>, edges: Box<[Edge]>, offset: Box<[u32]>) -> Self {
        Self {
            nodes,
            edges,
            offset,
        }
    }

    #[inline(always)]
    #[must_use]
    pub fn node(&self, board: Board) -> Option<u32> {
        self.nodes
            .binary_search(&Node::new(board))
            .ok()
            .map(|i| i as u32)
    }

    #[inline(always)]
    #[must_use]
    pub fn edges(&self, node: u32, piece: Piece) -> &[Edge] {
        let base = node as usize * Piece::NB + piece as usize;
        let start = self.offset[base] as usize;
        let end = self.offset[base + 1] as usize;
        &self.edges[start..end]
    }

    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    #[must_use]
    pub fn edge_data(&self) -> &[Edge] {
        &self.edges
    }

    #[must_use]
    pub fn offsets(&self) -> &[u32] {
        &self.offset
    }
}

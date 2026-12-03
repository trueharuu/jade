use jade_core::board::Board;
use jade_core::header::MASK;
use jade_core::piece::Piece;
use jade_core::placement::Move;

pub const MAX_PIECES: usize = 10;

pub const SHARDS: usize = 1 << 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Node(pub u64);

impl Node {
    #[must_use]
    pub const fn new(board: Board) -> Self {
        Self(board.0 & MASK)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge(pub Move, pub u32);

impl Edge {
    #[inline]
    #[must_use]
    pub const fn new(mv: Move, next: u32) -> Self {
        Self(mv, next)
    }

    #[inline]
    #[must_use]
    pub const fn next(self) -> u32 {
        self.1
    }

    #[inline]
    #[must_use]
    pub const fn mv(self) -> Move {
        self.0
    }
}

pub struct Graph {
    pub nodes: Box<[Node]>,
    pub edges: Box<[Edge]>,
    pub offset: Box<[u32]>,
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

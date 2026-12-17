use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_score::State;
use jade_solve::Best;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::memo;
use jade_solve::tiling;
use jade_solve::tiling::Placement;

/// The first PC of `best`, as start-frame placements, sorted by cells.
fn first_pc(start: Board<4>, best: &Best) -> Vec<Placement> {
    // Start row of each current row.
    let mut rows = [0u8, 1, 2, 3];
    let mut board = start;
    let mut out = Vec::new();
    for step in &best.steps {
        let mut cells = 0u64;
        let (mut used, mut lo, mut hi) = (0u8, 3u8, 0u8);
        let mut bits = step.cells();
        while bits != 0 {
            let i = u8::try_from(bits.trailing_zeros()).expect("below 64");
            bits &= bits - 1;
            let row = rows[usize::from(i / 10)];
            cells |= 1 << (row * 10 + i % 10);
            used |= 1 << row;
            (lo, hi) = (lo.min(row), hi.max(row));
        }
        let span = (lo..=hi).fold(0u8, |acc, r| acc | 1 << r);
        out.push(Placement {
            piece: step.piece,
            rot: step.rot,
            cells,
            skip: span & !used,
        });
        let filled = board.bits() | step.cells();
        let full = |r: usize| filled >> (10 * r) & 0x3ff == 0x3ff;
        let order: Vec<usize> = (0..4)
            .filter(|&r| full(r))
            .chain((0..4).filter(|&r| !full(r)))
            .collect();
        rows = [0, 1, 2, 3].map(|r| rows[order[r]]);
        let after = Board::from_bits(filled).clearshift();
        if jade_score::clear(board, after).1 {
            break;
        }
        board = after;
    }
    out.sort_by_key(|p| p.cells);
    out
}

fn counts(hold: Option<Piece>, queue: Queue) -> [u8; 7] {
    let mut counts = [0u8; 7];
    for p in hold
        .into_iter()
        .chain((0..queue.len()).filter_map(|i| queue.get(i)))
    {
        counts[p as usize] += 1;
    }
    counts
}

/// Every first PC that the search finds is one of the listed tilings.
fn check(board: Board<4>, queues: &[Queue]) -> usize {
    let mut solver = memo::Solver::default();
    let mut pcs = 0;
    for &q in queues {
        let Some(best) = solver.best(board, None, q, State::default()) else {
            continue;
        };
        pcs += 1;
        let path = first_pc(board, &best);
        let found = tiling::tilings(board, counts(None, q))
            .into_iter()
            .any(|t| {
                let mut placements = t.placements;
                placements.sort_by_key(|p| p.cells);
                // Rotations with equal cells are one placement in a tiling.
                placements.len() == path.len()
                    && placements
                        .iter()
                        .zip(&path)
                        .all(|(a, b)| (a.piece, a.cells, a.skip) == (b.piece, b.cells, b.skip))
            });
        assert!(found, "queue {q:?}: path {path:?} is not a listed tiling");
    }
    pcs
}

#[test]
fn jigsaw_paths_are_tilings() {
    assert_eq!(check(fixture::JIGSAW, &fixture::t_p4()), 587);
}

#[test]
fn pco_paths_are_tilings() {
    let queues: Vec<Queue> = fixture::jlo_p4().into_iter().step_by(10).collect();
    assert!(check(fixture::PCO, &queues) > 400);
}

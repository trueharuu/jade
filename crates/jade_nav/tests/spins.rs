use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_core::spin::Spin;
use jade_core::spin::Spins;
use jade_nav::movegen;
use jade_nav::oracle;

const PIECES: [Piece; 7] = [
    Piece::T,
    Piece::I,
    Piece::J,
    Piece::L,
    Piece::O,
    Piece::S,
    Piece::Z,
];

fn board<const H: usize>(cells: &[(usize, usize)]) -> Board<H> {
    Board::from_bits(cells.iter().fold(0, |acc, &(c, r)| acc | 1 << (r * 10 + c)))
}

/// Mini and full placements as sorted `(spin, rot, col, row)` of the pivot.
fn spins<const H: usize>(
    b: Board<H>,
    piece: Piece,
    rule: Spins,
) -> Vec<(Spin, usize, usize, usize)> {
    let sets = oracle::placements_spin(b, piece, rule);
    let mut out = Vec::new();
    for (spin, set) in [Spin::Mini, Spin::Full].into_iter().zip(&sets[1..]) {
        for (rot, placed) in set.iter().enumerate() {
            let mut bits = placed.bits();
            while bits != 0 {
                let pivot = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                out.push((spin, rot, pivot % 10, pivot / 10));
            }
        }
    }
    out.sort_unstable();
    out
}

/// mina's board with every T-spin case: corner minis, full spins, a TST kick, and an
/// immobile T with two corners.
fn every_t_spin() -> Board<6> {
    board(&[
        (0, 0),
        (0, 2),
        (0, 3),
        (2, 0),
        (3, 0),
        (3, 1),
        (1, 4),
        (2, 2),
        (3, 2),
        (8, 0),
        (5, 2),
        (6, 2),
        (6, 0),
        (4, 4),
    ])
}

const T_SPINS: [(Spin, usize, usize, usize); 11] = [
    (Spin::Mini, 0, 7, 1),
    // Three corners and one empty front corner. The 4th kick from the T pointing down at
    // (4, 3) gives a mini. The TST kick from the T pointing up at (5, 3) gives a full.
    (Spin::Mini, 1, 4, 1),
    (Spin::Mini, 1, 7, 1),
    (Spin::Mini, 3, 9, 1),
    (Spin::Full, 0, 1, 1),
    (Spin::Full, 1, 1, 1),
    // The TST route of (4, 1), above.
    (Spin::Full, 1, 4, 1),
    (Spin::Full, 2, 1, 1),
    (Spin::Full, 2, 7, 1),
    (Spin::Full, 3, 1, 1),
    (Spin::Full, 3, 7, 1),
];

#[test]
fn every_t_spin_under_t() {
    assert_eq!(spins(every_t_spin(), Piece::T, Spins::T), T_SPINS);
}

#[test]
fn every_t_spin_under_all() {
    let mut want = T_SPINS.to_vec();
    // Two corners, but it cannot move: a mini under `All` only.
    want.push((Spin::Mini, 2, 5, 1));
    want.sort_unstable();
    assert_eq!(spins(every_t_spin(), Piece::T, Spins::All), want);
}

#[test]
fn tsd_slot_is_full() {
    let b = board::<4>(&[
        (2, 2),
        (0, 1),
        (1, 1),
        (5, 1),
        (6, 1),
        (7, 1),
        (8, 1),
        (9, 1),
        (0, 0),
        (1, 0),
        (2, 0),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
    ]);
    assert!(spins(b, Piece::T, Spins::T).contains(&(Spin::Full, 2, 3, 1)));
}

#[test]
fn immobile_s_and_i_are_full_under_all_only() {
    // S: a hole the S fills exactly, under a ledge.
    let s = board::<4>(&[
        (0, 1),
        (1, 1),
        (4, 1),
        (5, 1),
        (6, 1),
        (7, 1),
        (8, 1),
        (9, 1),
        (0, 0),
        (3, 0),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
    ]);
    assert_eq!(spins(s, Piece::S, Spins::All), [(Spin::Full, 2, 2, 1)]);
    assert_eq!(spins(s, Piece::S, Spins::T), []);
    // I: flat in a tunnel, with a cell above its left end.
    let i = board::<4>(&[
        (0, 1),
        (1, 1),
        (5, 1),
        (6, 1),
        (7, 1),
        (8, 1),
        (9, 1),
        (0, 0),
        (5, 0),
        (6, 0),
        (7, 0),
        (8, 0),
        (9, 0),
    ]);
    let all = spins(i, Piece::I, Spins::All);
    assert!(!all.is_empty() && all.iter().all(|s| s.0 == Spin::Full));
    assert_eq!(spins(i, Piece::I, Spins::T), []);
}

fn check_invariants<const H: usize>(bits: u64) {
    let b = Board::<H>::from_bits(bits & Board::<H>::full().bits());
    for piece in PIECES {
        let all = movegen::placements(b, piece);
        let mut previous: Option<[[Board<H>; 4]; 3]> = None;
        for rule in [Spins::None, Spins::T, Spins::All] {
            let sets = oracle::placements_spin(b, piece, rule);
            assert_eq!(
                movegen::placements_spin(b, piece, rule),
                sets,
                "movegen {piece:?} {rule:?} H={H} board {:#x}",
                b.bits()
            );
            for rot in 0..4 {
                let [none, mini, full] = sets.map(|s| s[rot].bits());
                assert_eq!(none | mini | full, all[rot].bits(), "{piece:?} {rule:?}");
            }
            if rule == Spins::None || piece == Piece::O || (piece != Piece::T && rule == Spins::T) {
                assert_eq!(sets[0], all, "{piece:?} {rule:?} gives no spins");
                assert_eq!(sets[1], [Board::empty(); 4]);
                assert_eq!(sets[2], [Board::empty(); 4]);
            }
            // A route keeps its kind, or gains one, under a later rule.
            if let Some([_, mini, full]) = previous {
                for rot in 0..4 {
                    assert_eq!(full[rot].bits() & !sets[2][rot].bits(), 0);
                    assert_eq!(mini[rot].bits() & !sets[1][rot].bits(), 0);
                }
            }
            previous = Some(sets);
        }
    }
}

#[test]
fn spin_sets_cover_placements() {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..100 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        check_invariants::<4>(state);
        check_invariants::<6>(state >> 4);
    }
}

#[test]
fn movegen_matches_oracle_on_known_boards() {
    let b = every_t_spin();
    for piece in PIECES {
        for rule in [Spins::None, Spins::T, Spins::All] {
            assert_eq!(
                movegen::placements_spin(b, piece, rule),
                oracle::placements_spin(b, piece, rule),
                "{piece:?} {rule:?}"
            );
        }
    }
}

/// mina's example: soft drop, move right, rotate left and hard drop gives a mini. Rotate
/// left, move right and hard drop gives no spin. Both kinds are reported.
#[test]
fn one_placement_with_two_kinds() {
    let b = board::<4>(&(0..9).map(|c| (c, 0)).collect::<Vec<_>>());
    for spins in [
        oracle::placements_spin(b, Piece::T, Spins::T),
        movegen::placements_spin(b, Piece::T, Spins::T),
    ] {
        let at = 1u64 << 19;
        assert_eq!(spins[0][3].bits() & at, at, "no-spin route");
        assert_eq!(spins[1][3].bits() & at, at, "mini route");
        assert_eq!(spins[2][3].bits() & at, 0, "no full route");
    }
}

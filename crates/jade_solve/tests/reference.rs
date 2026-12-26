use jade_core::board::Board;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::spin::Spin;
use jade_core::spin::Spins;
use jade_nav::movegen;
use jade_score::State;
use jade_solve::Best;
use jade_solve::Queue;
use jade_solve::Take;
use jade_solve::fixture;
use jade_solve::memo;
use jade_solve::reference;
use jade_solve::takes;

const FULL: u64 = (1 << 40) - 1;
/// Four full rows less column 9.
const I_SLOT: u64 = FULL & !((1 | 1 << 10 | 1 << 20 | 1 << 30) << 9);

fn queue(pieces: &[Piece]) -> Queue {
    Queue::new(pieces).expect("short queue")
}

/// Plays `best` again from the start. Panics if a step is not a real placement, does not
/// follow the hold rules, or the score differs. Returns (ends in a PC, has a PC).
fn replay_any<const H: usize>(
    mut board: Board<H>,
    q: Queue,
    mut state: State,
    best: &Best,
) -> (bool, bool) {
    let (mut pos, mut hold) = (0, None);
    let mut score = 0;
    let (mut pc, mut any_pc) = (false, false);
    for step in &best.steps {
        let take = takes(q, pos, hold)
            .into_iter()
            .flatten()
            .find(|t| t.piece == step.piece)
            .expect("step follows the hold rules");
        let (px, py) = PIVOT[step.piece as usize][usize::from(step.rot)];
        let pivot = u32::from(step.origin)
            + u32::from(py.unsigned_abs()) * 10
            + u32::from(px.unsigned_abs());
        let sets = movegen::placements_spin(board, step.piece, Spins::T);
        assert!(
            sets[step.spin as usize][usize::from(step.rot)].bits() >> pivot & 1 == 1,
            "step is a placement with its spin: {step:?}"
        );
        let after = Board::from_bits(board.bits() | step.cells()).clearshift();
        let (lines, is_pc) = jade_score::clear(board, after);
        let (next, event) = state.apply(step.spin, lines, is_pc);
        score += event.score();
        state = next;
        pc = is_pc;
        any_pc |= is_pc;
        board = if is_pc { Board::empty() } else { after };
        (hold, pos) = (take.hold, take.next);
    }
    assert_eq!(score, best.score);
    (pc, any_pc)
}

/// [`replay_any`], and the path must end in a PC.
fn replay<const H: usize>(board: Board<H>, q: Queue, state: State, best: &Best) {
    assert!(replay_any(board, q, state, best).0, "path ends in a PC");
}

fn solve<const H: usize>(board: u64, pieces: &[Piece]) -> Option<Best> {
    check(Board::<H>::from_bits(board), queue(pieces))
}

/// Runs search A and search B. They must agree on the score, and both paths must replay.
fn check<const H: usize>(b: Board<H>, q: Queue) -> Option<Best> {
    let best = reference::best(b, q, State::default());
    let fast = memo::best(b, q, State::default());
    assert_eq!(
        best.as_ref().map(|x| x.score),
        fast.as_ref().map(|x| x.score)
    );
    if let Some(fast) = &fast {
        replay(b, q, State::default(), fast);
    }
    let best = best?;
    replay(b, q, State::default(), &best);
    Some(best)
}

#[test]
fn queue_round_trip() {
    let pieces = [
        Piece::Z,
        Piece::T,
        Piece::O,
        Piece::I,
        Piece::S,
        Piece::L,
        Piece::J,
    ];
    let q = queue(&pieces);
    assert_eq!(q.len(), 7);
    assert_eq!(
        (0..8).map(|i| q.get(i)).collect::<Vec<_>>(),
        pieces
            .map(Some)
            .into_iter()
            .chain([None])
            .collect::<Vec<_>>()
    );
    assert!(Queue::new(&[Piece::T; Queue::CAP]).is_some());
    assert!(Queue::new(&[Piece::T; Queue::CAP + 1]).is_none());
}

#[test]
fn hold_rules() {
    let q = queue(&[Piece::T, Piece::I]);
    let take = |piece, hold, next| Some(Take { piece, hold, next });
    assert_eq!(
        takes(q, 0, None),
        [take(Piece::T, None, 1), take(Piece::I, Some(Piece::T), 2)]
    );
    assert_eq!(
        takes(q, 0, Some(Piece::O)),
        [
            take(Piece::T, Some(Piece::O), 1),
            take(Piece::O, Some(Piece::T), 1)
        ]
    );
    assert_eq!(
        takes(q, 0, Some(Piece::T)),
        [take(Piece::T, Some(Piece::T), 1), None]
    );
    assert_eq!(takes(q, 1, None), [take(Piece::I, None, 2), None]);
    assert_eq!(takes(q, 2, Some(Piece::O)), [take(Piece::O, None, 2), None]);
    assert_eq!(takes(q, 2, None), [None, None]);
}

#[test]
fn tetris_pc() {
    let best = solve::<4>(I_SLOT, &[Piece::I]).expect("I fills the slot");
    // Tetris 800, PC 3000.
    assert_eq!(best.score, 3800);
    assert_eq!(best.steps.len(), 1);
}

#[test]
fn pc_through_hold() {
    let best = solve::<4>(I_SLOT, &[Piece::O, Piece::I]).expect("hold O, place I");
    assert_eq!((best.score, best.steps[0].piece), (3800, Piece::I));
    let best = solve::<4>(I_SLOT, &[Piece::I, Piece::O]).expect("held I at the front");
    assert_eq!((best.score, best.steps[0].piece), (3800, Piece::I));
}

#[test]
fn no_pc() {
    assert_eq!(solve::<4>(0, &[Piece::I]), None);
    assert_eq!(solve::<4>(I_SLOT, &[Piece::O]), None);
}

#[test]
fn mini_then_pc() {
    // ___#######
    // #__#######
    // ___#######
    // The T must rotate under (0,1): a mini single, 200. Then J clears 2 for a PC:
    // double 300, combo 1 adds 50, PC 3000.
    let best = solve::<4>(0x3f8f_e7f8, &[Piece::T, Piece::J]).expect("T then J");
    assert_eq!(best.score, 3550);
    assert_eq!(
        (best.steps[0].piece, best.steps[0].spin),
        (Piece::T, Spin::Mini)
    );
}

#[test]
fn chained_pc() {
    // Tetris PC 3800. Then five O fill two rows: double 300, PC 3000. The O placements with
    // no clear end the combo, and a double is not a difficult clear, so no bonus. The fifth O
    // is needed for the second PC, so the queue has six pieces.
    let mut pieces = vec![Piece::I];
    pieces.extend([Piece::O; 5]);
    let best = solve::<4>(I_SLOT, &pieces).expect("two PCs");
    assert_eq!(best.score, 7100);
    assert_eq!(best.steps.len(), 6);
}

#[test]
fn jigsaw_t_p4() {
    let queues = fixture::t_p4();
    // One solver for all queues: its cache must not change a result.
    let mut warm = memo::Solver::<4>::default();
    let mut pcs = 0;
    for &q in &queues {
        let best = check(fixture::JIGSAW, q);
        let shared = warm.best(fixture::JIGSAW, q, State::default());
        assert_eq!(best.map(|b| b.score), shared.as_ref().map(|b| b.score));
        if let Some(shared) = &shared {
            replay(fixture::JIGSAW, q, State::default(), shared);
        }
        pcs += usize::from(shared.is_some());
    }
    // jade_old's fixture `tests/jigsaw` gives 587/840 with hold.
    assert_eq!((pcs, queues.len()), (587, 840));
}

/// Random near-PC boards: a full board with 2 to 4 piece shapes cut out. The queue is those
/// pieces in random order, sometimes with one random piece more. The column test in search B
/// must not remove a path that search A finds.
#[test]
fn random_holes() {
    let pcs = count_pcs::<4>(0x2545_f491_4f6c_dd1d, 300);
    assert!(pcs > 50 && pcs < 250, "{pcs} of 300 have a PC");
}

#[test]
fn random_holes_six_lines() {
    let pcs = count_pcs::<6>(0x9e37_79b9_7f4a_7c15, 300);
    assert!(pcs > 50 && pcs < 250, "{pcs} of 300 have a PC");
}

/// Returns how many of `count` boards have a PC. Each board is checked against search A.
fn count_pcs<const H: usize>(seed: u64, count: usize) -> usize {
    let full = (1u64 << (10 * H)) - 1;
    let mut seed = seed;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n).expect("below n")
    };
    let (mut pcs, mut total) = (0, 0);
    while total < count {
        let mut bits = full;
        let mut pieces = Vec::new();
        for _ in 0..2 + next(3) {
            let piece = Piece::ALL[next(7)];
            let cells = jade_core::piece::MASK[piece as usize][next(4)] << next(10 * H as u64);
            let cols = (0..10 * H).filter(|b| cells >> b & 1 == 1).map(|b| b % 10);
            let (lo, hi) = cols.fold((9, 0), |(lo, hi), c| (c.min(lo), c.max(hi)));
            // Keep shapes on the board and without a wrap between columns 9 and 0.
            if cells & !full == 0 && cells & bits == cells && hi - lo < 4 {
                bits &= !cells;
                pieces.push(piece);
            }
        }
        if pieces.is_empty() {
            continue;
        }
        if next(2) == 0 {
            pieces.push(Piece::ALL[next(7)]);
        }
        for i in (1..pieces.len()).rev() {
            pieces.swap(i, next(i as u64 + 1));
        }
        total += 1;
        // Full rows go to the bottom, as after any placement.
        let board = Board::<H>::from_bits(bits).clearshift().bits();
        pcs += usize::from(solve::<H>(board, &pieces).is_some());
    }
    pcs
}

#[test]
fn pco_jlo_p4_sample() {
    let queues = fixture::jlo_p4();
    assert_eq!(queues.len(), 5040);
    // Search A takes about 0.1 s per queue here, so check every 252nd: 20 queues.
    let mut warm = memo::Solver::<4>::default();
    for &q in queues.iter().step_by(252) {
        let best = check(fixture::PCO, q);
        let shared = warm.best(fixture::PCO, q, State::default());
        assert_eq!(best.map(|b| b.score), shared.as_ref().map(|b| b.score));
    }
}

/// Runs the partial reference and `Solver<4>::outcome`. They must agree on the kind and the
/// score, and the path must replay. A PC outcome scores at least the PC-only best.
fn check_outcome(solver: &mut memo::Solver<4>, b: Board<4>, q: Queue) {
    let want = reference::outcome(b, q, State::default());
    let got = solver.outcome(b, q, State::default());
    let kind = |o: &Option<memo::Outcome>| match o {
        Some(memo::Outcome::Pc(x)) => Some((true, x.score)),
        Some(memo::Outcome::Partial(x)) => Some((false, x.score)),
        None => None,
    };
    assert_eq!(kind(&want), kind(&got), "{b:?} {q:?}");
    match got {
        Some(memo::Outcome::Pc(x)) => {
            assert!(replay_any(b, q, State::default(), &x).1, "path has a PC");
            let pc_only = solver.best(b, q, State::default());
            assert!(pc_only.is_some_and(|p| p.score <= x.score));
        }
        Some(memo::Outcome::Partial(x)) => {
            assert_ne!(x.steps.len(), 0);
            assert!(!replay_any(b, q, State::default(), &x).1, "path has no PC");
        }
        None => {}
    }
}

#[test]
fn partial_outcomes() {
    let mut solver = memo::Solver::<4>::default();
    let t = |s: &str| {
        queue(
            &s.chars()
                .map(|c| Piece::try_from(c).expect("piece"))
                .collect::<Vec<_>>(),
        )
    };
    // No PC: an O cannot fill the I slot, and a T cannot either.
    check_outcome(&mut solver, Board::from_bits(I_SLOT), t("O"));
    check_outcome(&mut solver, Board::from_bits(I_SLOT), t("TO"));
    // PC with a tail: a tetris PC, then pieces on the empty board.
    check_outcome(&mut solver, Board::from_bits(I_SLOT), t("ITO"));
    for q in fixture::t_p4().into_iter().step_by(40) {
        check_outcome(&mut solver, fixture::JIGSAW, q);
    }
}

#[test]
fn partial_random_holes() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n).expect("below n")
    };
    let mut solver = memo::Solver::<4>::default();
    let mut partials = 0;
    for _ in 0..300 {
        let mut bits = FULL;
        for _ in 0..2 + next(2) {
            let cells = jade_core::piece::MASK[next(7)][next(4)] << next(40);
            let cols = (0..40).filter(|b| cells >> b & 1 == 1).map(|b| b % 10);
            let (lo, hi) = cols.fold((9, 0), |(lo, hi), c| (c.min(lo), c.max(hi)));
            if cells & !FULL == 0 && cells & bits == cells && hi - lo < 4 {
                bits &= !cells;
            }
        }
        let mut pieces: Vec<_> = (0..2 + next(2)).map(|_| Piece::ALL[next(7)]).collect();
        // Half the cases have one more piece at the front, which stands for a held piece.
        if next(2) == 0 {
            pieces.insert(0, Piece::ALL[next(7)]);
        }
        let b = Board::<4>::from_bits(bits).clearshift();
        let q = queue(&pieces);
        partials += usize::from(matches!(
            solver.outcome(b, q, State::default()),
            Some(memo::Outcome::Partial(_))
        ));
        check_outcome(&mut solver, b, q);
    }
    assert!(partials > 10, "{partials} of 300 are partial");
}

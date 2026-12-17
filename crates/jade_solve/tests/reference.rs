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
use jade_solve::reference;
use jade_solve::takes;

const FULL: u64 = (1 << 40) - 1;
/// Four full rows less column 9.
const I_SLOT: u64 = FULL & !((1 | 1 << 10 | 1 << 20 | 1 << 30) << 9);

fn queue(pieces: &[Piece]) -> Queue {
    Queue::new(pieces).expect("short queue")
}

/// Plays `best` again from the start and returns its score. Panics if a step is not a real
/// placement, does not follow the hold rules, or the path does not end in a PC.
fn replay(
    mut board: Board<4>,
    mut hold: Option<Piece>,
    q: Queue,
    mut state: State,
    best: &Best,
) -> u32 {
    let mut pos = 0;
    let mut score = 0;
    let mut pc = false;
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
        board = if is_pc { Board::empty() } else { after };
        (hold, pos) = (take.hold, take.next);
    }
    assert!(pc, "path ends in a PC");
    assert_eq!(score, best.score);
    score
}

fn solve(board: u64, hold: Option<Piece>, pieces: &[Piece]) -> Option<Best> {
    let (b, q) = (Board::from_bits(board), queue(pieces));
    let best = reference::best(b, hold, q, State::default())?;
    replay(b, hold, q, State::default(), &best);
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
    let best = solve(I_SLOT, None, &[Piece::I]).expect("I fills the slot");
    // Tetris 800, PC 3000.
    assert_eq!(best.score, 3800);
    assert_eq!(best.steps.len(), 1);
}

#[test]
fn pc_through_hold() {
    let best = solve(I_SLOT, None, &[Piece::O, Piece::I]).expect("hold O, place I");
    assert_eq!((best.score, best.steps[0].piece), (3800, Piece::I));
    let best = solve(I_SLOT, Some(Piece::I), &[Piece::O]).expect("place the held I");
    assert_eq!((best.score, best.steps[0].piece), (3800, Piece::I));
}

#[test]
fn no_pc() {
    assert_eq!(solve(0, None, &[Piece::I]), None);
    assert_eq!(solve(I_SLOT, None, &[Piece::O]), None);
}

#[test]
fn mini_then_pc() {
    // ___#######
    // #__#######
    // ___#######
    // The T must rotate under (0,1): a mini single, 200. Then J clears 2 for a PC:
    // double 300, combo 1 adds 50, PC 3000.
    let best = solve(0x3f8f_e7f8, None, &[Piece::T, Piece::J]).expect("T then J");
    assert_eq!(best.score, 3550);
    assert_eq!(
        (best.steps[0].piece, best.steps[0].spin),
        (Piece::T, Spin::Mini)
    );
}

#[test]
fn chained_pc() {
    // Tetris PC 3800. Then five O fill two rows: double 300, PC 3000. The O placements with
    // no clear end the combo, and a double is not a difficult clear, so no bonus. O starts in
    // hold, so the hold choice does not double the search at each step.
    let mut pieces = vec![Piece::I];
    pieces.extend([Piece::O; 4]);
    let best = solve(I_SLOT, Some(Piece::O), &pieces).expect("two PCs");
    assert_eq!(best.score, 7100);
    assert_eq!(best.steps.len(), 6);
}

/// mina's jigsaw case, top row first:
///
/// ```text
/// ###______#
/// ##_______#
/// ###_##__##
/// ##########
/// ```
const JIGSAW: u64 = 0x3ff | 0x337 << 10 | 0x203 << 20 | 0x207 << 30;

#[test]
fn jigsaw_t_p4() {
    let rest: Vec<Piece> = Piece::ALL.into_iter().collect();
    let mut total = 0;
    let mut pcs = 0;
    for a in &rest {
        for b in &rest {
            for c in &rest {
                for d in &rest {
                    let four = [*a, *b, *c, *d];
                    if (1..4).any(|i| four[..i].contains(&four[i])) {
                        continue;
                    }
                    total += 1;
                    let pieces = [Piece::T, *a, *b, *c, *d];
                    pcs += usize::from(solve(JIGSAW, None, &pieces).is_some());
                }
            }
        }
    }
    // jade_old's fixture `tests/jigsaw` gives 587/840 with hold.
    assert_eq!((pcs, total), (587, 840));
}

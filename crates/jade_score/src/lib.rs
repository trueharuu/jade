//! In-game score, the `jade_old` model. See `docs/scoring.md`.

use std::fmt::Display;

use jade_core::board::Board;
use jade_core::spin::Spin;

/// B2B and combo state between placements.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct State {
    pub b2b: bool,
    /// `None` when the last placement cleared no lines.
    pub combo: Option<u32>,
}

/// One placement, as the score sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    /// The clear gets the B2B bonus.
    pub b2b: bool,
    pub combo: Option<u32>,
    /// Any piece. Non-T spins score as T-spins do.
    pub spin: Spin,
    pub lines: u32,
    pub pc: bool,
}

impl State {
    /// The state after a placement, and its event.
    ///
    /// A placement that clears no lines resets the combo and keeps B2B.
    #[must_use]
    pub const fn apply(self, spin: Spin, lines: u32, pc: bool) -> (Self, Event) {
        if lines == 0 {
            let event = Event {
                b2b: false,
                combo: None,
                spin,
                lines,
                pc,
            };
            return (
                Self {
                    b2b: self.b2b,
                    combo: None,
                },
                event,
            );
        }
        let difficult = !matches!(spin, Spin::None) || lines == 4;
        let combo = match self.combo {
            Some(c) => c + 1,
            None => 0,
        };
        let event = Event {
            b2b: self.b2b && difficult,
            combo: Some(combo),
            spin,
            lines,
            pc,
        };
        (
            Self {
                b2b: difficult,
                combo: Some(combo),
            },
            event,
        )
    }
}

/// The `jade_old` label: `B2B TSD+2 PC`.
impl Display for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.b2b {
            f.write_str("B2B ")?;
        }
        let spin = match self.spin {
            Spin::None => "",
            Spin::Mini => "TSM",
            Spin::Full => "TS",
        };
        let base = match (self.spin, self.lines) {
            (_, 0) => "0",
            (Spin::None, 1) => "1",
            (Spin::None, 2) => "2",
            (Spin::None, 3) => "3",
            (Spin::None, _) => "Quad",
            (_, 1) => "S",
            (_, 2) => "D",
            (_, 3) => "T",
            (_, _) => "Q",
        };
        f.write_str(spin)?;
        f.write_str(base)?;
        if let Some(combo @ 1..) = self.combo {
            write!(f, "+{combo}")?;
        }
        if self.pc {
            f.write_str(" PC")?;
        }
        Ok(())
    }
}

impl Event {
    #[must_use]
    pub const fn score(&self) -> u32 {
        debug_assert!(self.lines <= 4);
        debug_assert!(!self.pc || self.lines > 0);
        let plain = match self.lines {
            0 => 0,
            1 => 100,
            2 => 300,
            3 => 500,
            _ => 800,
        };
        let base = match self.spin {
            Spin::None => plain,
            Spin::Mini => plain + 100,
            Spin::Full => 400 * (self.lines + 1),
        };
        // A zero-line event has no B2B, combo or perfect clear term.
        if self.lines == 0 {
            return base;
        }
        // Every base is a multiple of 100, so the half is exact.
        let mut score = if self.b2b { base + base / 2 } else { base };
        if let Some(combo) = self.combo {
            score += 50 * combo;
        }
        if self.pc {
            score += 3000;
        }
        score
    }
}

/// Lines that one placement clears, and whether it leaves a perfect clear.
///
/// `before` is the board before the piece locks. `after` is the board after `clearshift`.
/// Full rows stay in the board, so the lines are the full rows of `after` less those of
/// `before`. A perfect clear clears a line and leaves only full rows.
///
/// # Panics
///
/// If `after` has fewer full rows than `before`, so it does not come from `before`.
#[must_use]
pub fn clear<const H: usize>(before: Board<H>, after: Board<H>) -> (u32, bool) {
    let full = |b: Board<H>| b.clearshift_with_count().1;
    let rows = full(after);
    let lines = rows
        .checked_sub(full(before))
        .expect("`after` keeps every full row of `before`");
    let lines = u32::try_from(lines).expect("at most H rows clear");
    (lines, lines > 0 && after == Board::lines(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(spin: Spin, lines: u32, b2b: bool) -> Event {
        Event {
            b2b,
            combo: None,
            spin,
            lines,
            pc: false,
        }
    }

    #[test]
    fn base_table() {
        let table = [
            (Spin::None, [0, 100, 300, 500, 800]),
            (Spin::Mini, [100, 200, 400, 600, 900]),
            (Spin::Full, [400, 800, 1200, 1600, 2000]),
        ];
        for (spin, row) in table {
            for (lines, want) in (0..).zip(row) {
                assert_eq!(event(spin, lines, false).score(), want, "{spin:?} {lines}");
            }
        }
    }

    #[test]
    fn b2b_is_half_again_on_clears_only() {
        assert_eq!(event(Spin::Full, 2, true).score(), 1800);
        assert_eq!(event(Spin::Full, 3, true).score(), 2400);
        assert_eq!(event(Spin::Mini, 1, true).score(), 300);
        assert_eq!(event(Spin::None, 4, true).score(), 1200);
        assert_eq!(event(Spin::Full, 0, true).score(), 400);
    }

    #[test]
    fn combo_and_pc_add_on_top() {
        let e = Event {
            b2b: true,
            combo: Some(3),
            spin: Spin::None,
            lines: 4,
            pc: true,
        };
        assert_eq!(e.score(), 1200 + 150 + 3000);
    }

    #[test]
    fn chain_of_clears() {
        let mut state = State::default();
        let mut scores = Vec::new();
        for (spin, lines) in [
            (Spin::None, 4),
            (Spin::Full, 2),
            (Spin::None, 1),
            (Spin::None, 2),
        ] {
            let (next, e) = state.apply(spin, lines, false);
            scores.push(e.score());
            state = next;
        }
        // Tetris, B2B TSD with combo 1, single with combo 2, double with combo 3.
        assert_eq!(scores, [800, 1800 + 50, 100 + 100, 300 + 150]);
        assert_eq!(
            state,
            State {
                b2b: false,
                combo: Some(3)
            }
        );
    }

    #[test]
    fn zero_line_spin_keeps_b2b_and_resets_combo() {
        let start = State {
            b2b: true,
            combo: Some(2),
        };
        let (state, e) = start.apply(Spin::Full, 0, false);
        assert_eq!(e.score(), 400);
        assert_eq!(
            state,
            State {
                b2b: true,
                combo: None
            }
        );
        let (_, e) = state.apply(Spin::Full, 1, false);
        assert_eq!(e.score(), 1200);
    }

    #[test]
    fn plain_clear_ends_b2b() {
        let (state, _) = State::default().apply(Spin::None, 4, false);
        let (state, _) = state.apply(Spin::None, 1, false);
        assert!(!state.b2b);
        let (_, e) = state.apply(Spin::None, 4, false);
        assert!(!e.b2b);
    }

    /// A board from rows written top first.
    fn rows<const H: usize>(rows: &[u64]) -> Board<H> {
        Board::from_bits(rows.iter().fold(0, |acc, r| acc << 10 | r))
    }

    #[test]
    fn clear_counts_new_rows_only() {
        // Bottom row full from an earlier clear. Two cells fill row 1. A cell stays in row 2.
        let before = rows::<4>(&[0, 1, 0x0ff, 0x3ff]);
        let after = Board::from_bits(before.bits() | 0x300 << 10).clearshift();
        assert_eq!(clear(before, after), (1, false));
        // No new full row: not a perfect clear, even on an all-full board.
        let full = Board::<4>::lines(2);
        assert_eq!(clear(full, full), (0, false));
    }

    #[test]
    fn perfect_clears() {
        let before = rows::<4>(&[0, 0, 0x3fe, 0x3fe]);
        let after = Board::from_bits(before.bits() | 1 | 1 << 10).clearshift();
        assert_eq!(clear(before, after), (2, true));
        // H=6 with two old full rows: the PC clears the four rows above them.
        let before = rows::<6>(&[0, 0, 0x3fe, 0x3fe, 0x3ff, 0x3ff]);
        let after = Board::from_bits(before.bits() | 1 << 20 | 1 << 30).clearshift();
        assert_eq!(clear(before, after), (2, true));
    }
}

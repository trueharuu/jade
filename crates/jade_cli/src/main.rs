//! The `jade` command line.

use std::time::Instant;

use clap::Parser;
use clap::Subcommand;
use clap::ValueEnum;
use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_nav::render;
use jade_score::State;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::memo;
use jade_solve::memo::Outcome;
use jade_solve::reference;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// The best path that ends in a PC, on a 4-line board with hold and T-spins.
    Score {
        /// Pieces in order, from T I J L O S Z. For example `TIJLO`.
        #[arg(value_parser = parse_queue)]
        queue: Queue,
        /// Rows, top first, split by `/`. `#` is a filled cell, `_` an empty one. Missing top rows are empty.
        #[arg(short, long, value_parser = parse_board, default_value = "")]
        board: Board<4>,
        /// The piece in hold at the start.
        #[arg(long, value_parser = parse_piece)]
        hold: Option<Piece>,
        /// Without a PC, return the best partial path. See `docs/partial.md`.
        #[arg(long)]
        partial: bool,
        #[arg(long, value_enum, default_value_t = Search::Memo)]
        search: Search,
    },
    /// Mean time per best-score call over every queue of a fixture.
    Bench {
        #[arg(long, value_enum, default_value_t = Fixture::Jigsaw)]
        fixture: Fixture,
        /// Without a PC, return the best partial path. See `docs/partial.md`.
        #[arg(long)]
        partial: bool,
        #[arg(long, value_enum, default_value_t = Search::Memo)]
        search: Search,
        /// Passes over all queues.
        #[arg(long, default_value_t = 10)]
        rounds: u32,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Fixture {
    /// `T*p4` on the jigsaw board: 840 queues.
    Jigsaw,
    /// `[JLO]!*p4` on PCO: 5,040 queues.
    Pco,
}

impl Fixture {
    fn cases(self) -> (Board<4>, Vec<Queue>) {
        match self {
            Self::Jigsaw => (fixture::JIGSAW, fixture::t_p4()),
            Self::Pco => (fixture::PCO, fixture::jlo_p4()),
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Search {
    /// Search A: every path. Slow; for checks.
    Reference,
    /// Search B: value memo, with a new field cache for each call.
    Memo,
    /// Search B with one field cache for all calls.
    Warm,
}

impl Search {
    fn run(
        self,
        solver: &mut memo::Solver,
        board: Board<4>,
        hold: Option<Piece>,
        queue: Queue,
        partial: bool,
    ) -> Option<Outcome> {
        if partial {
            return match self {
                Self::Reference => reference::outcome(board, hold, queue, State::default()),
                Self::Memo => memo::Solver::default().outcome(board, hold, queue, State::default()),
                Self::Warm => solver.outcome(board, hold, queue, State::default()),
            };
        }
        let best = match self {
            Self::Reference => reference::best(board, hold, queue, State::default()),
            Self::Memo => memo::best(board, hold, queue, State::default()),
            Self::Warm => solver.best(board, hold, queue, State::default()),
        };
        best.map(Outcome::Pc)
    }
}

fn parse_piece(text: &str) -> Result<Piece, String> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Piece::try_from(c).map_err(|c| format!("unknown piece `{c}`")),
        _ => Err("give one piece".to_owned()),
    }
}

fn parse_queue(text: &str) -> Result<Queue, String> {
    let pieces = text
        .chars()
        .map(|c| Piece::try_from(c).map_err(|c| format!("unknown piece `{c}`")))
        .collect::<Result<Vec<_>, _>>()?;
    Queue::new(&pieces).ok_or_else(|| format!("more than {} pieces", Queue::CAP))
}

fn parse_board(text: &str) -> Result<Board<4>, String> {
    let rows: Vec<&str> = text.split('/').filter(|r| !r.is_empty()).collect();
    if rows.len() > 4 {
        return Err("more than 4 rows".to_owned());
    }
    let mut bits = 0u64;
    for (row, line) in rows.iter().rev().enumerate() {
        if line.chars().count() != 10 {
            return Err(format!("row `{line}` is not 10 cells wide"));
        }
        for (col, c) in line.chars().enumerate() {
            match c {
                '#' => bits |= 1 << (row * 10 + col),
                '_' => {}
                other => return Err(format!("unknown cell `{other}`")),
            }
        }
    }
    Ok(Board::from_bits(bits))
}

fn main() {
    match Cli::parse().command {
        Command::Score {
            queue,
            board,
            hold,
            search,
            partial,
        } => {
            let start = Instant::now();
            let outcome = search.run(&mut memo::Solver::default(), board, hold, queue, partial);
            let time = start.elapsed();
            let (best, kind) = match outcome {
                Some(Outcome::Pc(best)) => (best, "PC"),
                Some(Outcome::Partial(best)) => (best, "Partial, no PC"),
                None => {
                    println!("{}", if partial { "No placement." } else { "No PC." });
                    println!("Time: {:.3} ms", time.as_secs_f64() * 1e3);
                    return;
                }
            };
            let mut field = board;
            for step in &best.steps {
                println!("{:?} {:?}", step.piece, step.spin);
                print!(
                    "{}",
                    render::placement(field, step.piece, step.rot.into(), step.pivot() as usize)
                );
                let after = Board::from_bits(field.bits() | step.cells()).clearshift();
                field = if jade_score::clear(field, after).1 {
                    Board::empty()
                } else {
                    after
                };
            }
            println!("{kind}. Score: {}", best.score);
            println!("Time: {:.3} ms", time.as_secs_f64() * 1e3);
        }
        Command::Bench {
            fixture,
            search,
            partial,
            rounds,
        } => {
            let (board, queues) = fixture.cases();
            let mut solver = memo::Solver::default();
            let (mut pcs, mut partials) = (0, 0);
            let mut times = Vec::new();
            for _ in 0..rounds {
                let start = Instant::now();
                (pcs, partials) = (0, 0);
                for &q in &queues {
                    match search.run(&mut solver, board, None, q, partial) {
                        Some(Outcome::Pc(_)) => pcs += 1,
                        Some(Outcome::Partial(_)) => partials += 1,
                        None => {}
                    }
                }
                times.push(start.elapsed().as_secs_f64());
            }
            let per_call =
                1e6 / f64::from(u32::try_from(queues.len()).expect("fewer than 2^32 queues"));
            let total: f64 = times.iter().sum();
            println!("PCs: {pcs}/{}", queues.len());
            if partial {
                println!("Partials: {partials}/{}", queues.len());
            }
            println!("Rounds: {rounds} of {} calls", queues.len());
            println!("Total: {total:.3} s");
            println!(
                "Mean: {:.1} µs per call",
                total * per_call / f64::from(rounds)
            );
            if let [first, rest @ ..] = times.as_slice()
                && !rest.is_empty()
            {
                println!("First round: {:.1} µs per call", first * per_call);
                println!(
                    "Later rounds: {:.1} µs per call",
                    rest.iter().sum::<f64>() * per_call / f64::from(rounds - 1)
                );
            }
        }
    }
}

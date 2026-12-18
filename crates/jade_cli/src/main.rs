//! The `jade` command line.

use std::time::Instant;

use clap::Parser;
use clap::Subcommand;
use clap::ValueEnum;
use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_fumen::Fumen;
use jade_score::State;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::fumen::score_fumen;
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
        /// Pieces in order, from T I J L O S Z. For example `TIJLO`. Hold starts empty; put a
        /// held piece first.
        #[arg(short, long, value_parser = parse_queue)]
        pattern: Queue,
        /// A v115 fumen. Its first page's field is the board. Empty when absent.
        #[arg(short, long, value_parser = parse_field)]
        field: Option<Board<4>>,
        /// Without a PC, return the best partial path. See `docs/partial.md`.
        #[arg(short = 'P', long)]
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
        queue: Queue,
        partial: bool,
    ) -> Option<Outcome> {
        if partial {
            return match self {
                Self::Reference => reference::outcome(board, queue, State::default()),
                Self::Memo => memo::Solver::default().outcome(board, queue, State::default()),
                Self::Warm => solver.outcome(board, queue, State::default()),
            };
        }
        let best = match self {
            Self::Reference => reference::best(board, queue, State::default()),
            Self::Memo => memo::best(board, queue, State::default()),
            Self::Warm => solver.best(board, queue, State::default()),
        };
        best.map(Outcome::Pc)
    }
}

fn parse_queue(text: &str) -> Result<Queue, String> {
    let pieces = text
        .chars()
        .map(|c| Piece::try_from(c).map_err(|c| format!("unknown piece `{c}`")))
        .collect::<Result<Vec<_>, _>>()?;
    Queue::new(&pieces).ok_or_else(|| format!("more than {} pieces", Queue::CAP))
}

fn parse_field(text: &str) -> Result<Board<4>, String> {
    let fumen: Fumen = text.parse().map_err(|e: jade_fumen::Error| e.to_string())?;
    let page = fumen.pages.first().ok_or("fumen has no pages")?;
    page.field
        .board::<4>()
        .map_err(|e: jade_fumen::Error| e.to_string())
}

fn main() {
    match Cli::parse().command {
        Command::Score {
            pattern: queue,
            field,
            search,
            partial,
        } => {
            let board = field.unwrap_or(Board::empty());
            let i = Instant::now();
            let outcome = search.run(&mut memo::Solver::default(), board, queue, partial);
            eprintln!("{:?}", i.elapsed());

            let Some(Outcome::Pc(best) | Outcome::Partial(best)) = outcome else {
                eprintln!("no solve");
                return;
            };

            let fumen =
                score_fumen(board, State::default(), &best).expect("solver paths fit the field");
            println!("{}", fumen.encode().expect("solver paths fit the field"));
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
                    match search.run(&mut solver, board, q, partial) {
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

//! The `jade` command line.

use std::path::PathBuf;
use std::time::Instant;

use clap::Parser;
use clap::Subcommand;
use clap::ValueEnum;
use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_fumen::Field;
use jade_fumen::Fumen;
use jade_score::State;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::fumen::score_fumen;
use jade_solve::memo;
use jade_solve::memo::Outcome;
use jade_solve::oqb::Bag;
use jade_solve::oqb::{self};
use jade_solve::reference;
use jade_solve::setups;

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
    /// The OQB tree: reveals until the known pieces can PC. See `docs/oqb-tree.md`.
    Oqb {
        /// Known pieces in order, as for `score`.
        #[arg(short = 'p', long = "pattern", value_parser = parse_queue)]
        known: Queue,
        /// A v115 fumen. Its first page's field is the board. Empty when absent.
        #[arg(short, long, value_parser = parse_field)]
        field: Option<Board<4>>,
        /// Pieces the next reveal can be. A bag refills to all seven when empty.
        #[arg(short, long, value_parser = parse_bag, default_value = "TIJLOSZ")]
        bag: Bag,
        /// Writes the JSON to this file. Without it, the JSON goes to stdout.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Stop when only enough pieces to fill the field are known.
        #[arg(long)]
        strict: bool,
    },
    /// Every distinct setup that the pieces can build, one fumen per line. Any order; line
    /// clears allowed.
    Setups {
        /// Pieces as a multiset, as for `score`. Repeats are allowed.
        #[arg(short, long, value_parser = parse_queue)]
        pattern: Queue,
        /// A v115 fumen. Its first page's field is the start. Empty when absent.
        #[arg(short, long, value_parser = parse_start)]
        field: Option<Box<Field>>,
        /// Use at most this many pieces. Defaults to all of them.
        #[arg(short, long)]
        n: Option<usize>,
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
    let pieces = parse_pieces(text)?;
    Queue::new(&pieces).ok_or_else(|| format!("more than {} pieces", Queue::CAP))
}

fn parse_pieces(text: &str) -> Result<Vec<Piece>, String> {
    let pieces = text
        .chars()
        .map(|c| Piece::try_from(c).map_err(|c| format!("unknown piece `{c}`")))
        .collect::<Result<Vec<_>, _>>()?;
    if pieces.len() > Queue::CAP {
        return Err(format!("more than {} pieces", Queue::CAP));
    }
    Ok(pieces)
}

fn parse_bag(text: &str) -> Result<Bag, String> {
    let pieces = parse_pieces(text)?;
    if pieces.is_empty() {
        return Err("the bag is empty".to_owned());
    }
    Ok(Bag::new(&pieces))
}

fn parse_start(text: &str) -> Result<Box<Field>, String> {
    let fumen: Fumen = text.parse().map_err(|e: jade_fumen::Error| e.to_string())?;
    let page = fumen.pages.first().ok_or("fumen has no pages")?;
    Ok(Box::new(page.field))
}

/// One fumen per setup. `n` limits the piece count and defaults to every piece.
fn print_setups(pattern: Queue, field: Option<Box<Field>>, n: Option<usize>) {
    let pieces: Vec<Piece> = (0..pattern.len()).filter_map(|i| pattern.get(i)).collect();
    let start = *field.unwrap_or_default();
    let i = Instant::now();
    let found = match setups::setups(start, &pieces, n.unwrap_or(pieces.len())) {
        Ok(found) => found,
        Err(e) => {
            eprintln!("cannot build the setups: {e}");
            return;
        }
    };
    eprintln!("{} setups in {:?}", found.len(), i.elapsed());
    for (_, seq) in found {
        let fumen = Fumen::glue(start, &seq).expect("setup placements fit the field");
        println!(
            "{}",
            fumen.encode().expect("setup placements fit the field")
        );
    }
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
        Command::Oqb {
            known,
            field,
            bag,
            out,
            strict,
        } => {
            let board = field.unwrap_or(Board::empty());
            let pieces: Vec<Piece> = (0..known.len()).filter_map(|i| known.get(i)).collect();
            if pieces.is_empty() {
                eprintln!("the known queue needs at least one piece");
                return;
            }
            let i = Instant::now();
            let tree = match oqb::build(board, &pieces, bag, strict) {
                Ok(tree) => tree,
                Err(e) => {
                    eprintln!("cannot build the tree: {e}");
                    return;
                }
            };
            eprintln!("{:?}", i.elapsed());
            let json = oqb::json(&tree);
            match out {
                Some(path) => {
                    if let Err(e) = std::fs::write(&path, json) {
                        eprintln!("cannot write {}: {e}", path.display());
                    }
                }
                None => println!("{json}"),
            }
        }
        Command::Setups { pattern, field, n } => print_setups(pattern, field, n),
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

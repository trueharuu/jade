//! The `jade` command line.

use std::path::PathBuf;
use std::time::Instant;

use clap::Parser;
use clap::Subcommand;
use clap::ValueEnum;
use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_fumen::Fumen;
use jade_pattern::MAX_LEN;
use jade_pattern::Pattern;
use jade_pattern::condense;
use jade_score::State;
use jade_solve::Queue;
use jade_solve::fixture;
use jade_solve::fumen::score_fumen;
use jade_solve::mean::score_queues;
use jade_solve::memo;
use jade_solve::memo::Outcome;
use jade_solve::oqb::Bag;
use jade_solve::oqb::{self};
use jade_solve::reference;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// The best path that ends in a PC, with hold and T-spins. A pattern with
    /// more than one queue gives the mean score over its queues. See `docs/pattern.md`.
    Score {
        /// Pattern of queues, as in `docs/pattern.md`. For example `TIJLO` or `T*p4`. Hold starts
        /// empty; put a held piece first.
        #[arg(short, long, value_parser = parse_pattern)]
        pattern: Pattern,
        /// A v115 fumen. Its first page's field is the board. Empty when absent.
        #[arg(short, long, value_parser = parse_fumen)]
        field: Option<Fumen>,
        /// Board height in lines.
        #[arg(long, value_enum, default_value_t = Lines::Four)]
        lines: Lines,
        /// Without a PC, return the best partial path. See `docs/partial.md`. One queue only.
        #[arg(short = 'P', long)]
        partial: bool,
        #[arg(long, value_enum, default_value_t = Search::Memo)]
        search: Search,
        /// The least PC rate for a mean score. Queues that fail count as 0. Mean score only.
        #[arg(long)]
        cutoff: Option<f64>,
    },
    /// The OQB tree: reveals until the known pieces can PC. See `docs/oqb-tree.md`.
    Oqb {
        /// Known pieces in order, as for `score`.
        #[arg(short = 'p', long = "pattern", value_parser = parse_queue)]
        known: Queue,
        /// A v115 fumen. Its first page's field is the board. Empty when absent.
        #[arg(short, long, value_parser = parse_fumen)]
        field: Option<Fumen>,
        /// Board height in lines.
        #[arg(long, value_enum, default_value_t = Lines::Four)]
        lines: Lines,
        /// Pieces the next reveal can be. A bag refills to all seven when empty.
        #[arg(short, long, value_parser = parse_bag, default_value = "TIJLOSZ")]
        bag: Bag,
        /// Writes the JSON to this file. Without it, the JSON goes to stdout.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Stop when only enough pieces to fill the field are known.
        #[arg(long)]
        strict: bool,
        /// Merge nodes that take the same action. See `docs/oqb-compact.md`.
        #[arg(long)]
        compact: bool,
    },
    /// The scoring events of each OQB leaf, grouped by event list. Same arguments as `oqb`.
    Leaves {
        /// Known pieces in order, as for `score`.
        #[arg(short = 'p', long = "pattern", value_parser = parse_queue)]
        known: Queue,
        /// A v115 fumen. Its first page's field is the board. Empty when absent.
        #[arg(short, long, value_parser = parse_fumen)]
        field: Option<Fumen>,
        /// Board height in lines.
        #[arg(long, value_enum, default_value_t = Lines::Four)]
        lines: Lines,
        /// Pieces the next reveal can be. A bag refills to all seven when empty.
        #[arg(short, long, value_parser = parse_bag, default_value = "TIJLOSZ")]
        bag: Bag,
        /// Stop when only enough pieces to fill the field are known.
        #[arg(long)]
        strict: bool,
    },
    /// Pattern tools. See `docs/pattern.md` and `docs/condense.md`.
    Pattern {
        #[command(subcommand)]
        command: PatternCommand,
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

#[derive(Subcommand)]
enum PatternCommand {
    /// Every queue of the pattern, one per line.
    Expand {
        #[arg(value_parser = parse_pattern)]
        pattern: Pattern,
    },
    /// The number of queues of the pattern.
    Count {
        #[arg(value_parser = parse_pattern)]
        pattern: Pattern,
    },
    /// The smallest pattern whose expansion is exactly the queues of the pattern.
    Condense {
        #[arg(value_parser = parse_pattern)]
        pattern: Pattern,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Lines {
    #[value(name = "4")]
    Four,
    #[value(name = "6")]
    Six,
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
    fn run<const H: usize>(
        self,
        solver: &mut memo::Solver<H>,
        board: Board<H>,
        queue: Queue,
        partial: bool,
    ) -> Option<Outcome> {
        if partial {
            return match self {
                Self::Reference => reference::outcome(board, queue, State::default()),
                Self::Memo => memo::Solver::<H>::default().outcome(board, queue, State::default()),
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

fn parse_pattern(text: &str) -> Result<Pattern, String> {
    Pattern::parse(text).map_err(|e| e.to_string())
}

/// Every queue of `pattern`. `Pattern::parse` keeps each queue within `Queue::CAP`.
fn pattern_queues(pattern: &Pattern) -> Vec<Queue> {
    pattern
        .expand()
        .iter()
        .map(|pieces| Queue::new(pieces).expect("pattern parse checks the queue length"))
        .collect()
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

fn parse_fumen(text: &str) -> Result<Fumen, String> {
    text.parse().map_err(|e: jade_fumen::Error| e.to_string())
}

/// The first page's field at height `H`. Empty when absent. Exits when the field does not fit.
fn field_board<const H: usize>(field: Option<&Fumen>) -> Board<H> {
    let Some(fumen) = field else {
        return Board::empty();
    };
    let Some(page) = fumen.pages.first() else {
        eprintln!("error: fumen has no pages");
        std::process::exit(2);
    };
    match page.field.board::<H>() {
        Ok(board) => board.clearshift(),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    }
}

fn score(
    pattern: &Pattern,
    field: Option<&Fumen>,
    lines: Lines,
    search: Search,
    partial: bool,
    cutoff: Option<f64>,
) {
    match lines {
        Lines::Four => score_board(pattern, field_board::<4>(field), search, partial, cutoff),
        Lines::Six => score_board(pattern, field_board::<6>(field), search, partial, cutoff),
    }
}

/// One queue prints its best path as a fumen. More queues print a fumen for each group of
/// queues with the same events, then the PC rate and mean score.
#[allow(clippy::cast_precision_loss)]
fn score_board<const H: usize>(
    pattern: &Pattern,
    board: Board<H>,
    search: Search,
    partial: bool,
    cutoff: Option<f64>,
) {
    let queues = pattern_queues(pattern);

    if queues.len() != 1 || cutoff.is_some() {
        if partial || matches!(search, Search::Reference) {
            eprintln!("error: --partial and --search reference need one queue");
            std::process::exit(2);
        }
        let i = Instant::now();
        let scored = score_queues(&mut memo::Solver::<H>::default(), board, &queues, cutoff);
        eprintln!("{:?}", i.elapsed());
        let Some(scored) = scored else {
            println!("below cutoff");
            return;
        };
        let total = scored.mean.queues;
        println!("n\td\tp\tscore\tevent list\tqueue list");
        for group in &scored.groups {
            let n = group.queues.len();
            let queues: Vec<String> = group
                .queues
                .iter()
                .map(|q| {
                    (0..q.len())
                        .filter_map(|i| q.get(i))
                        .map(|p| format!("{p:?}"))
                        .collect::<Vec<_>>()
                        .concat()
                })
                .collect();
            println!(
                "{n}\t{total}\t{:.6}\t{}\t{}\t{}",
                n as f64 / total as f64,
                group.best.score,
                group.events.join(", "),
                queues.join(";"),
            );
        }
        return;
    }

    let i = Instant::now();
    let outcome = search.run(&mut memo::Solver::<H>::default(), board, queues[0], partial);
    eprintln!("{:?}", i.elapsed());

    let Some(Outcome::Pc(best) | Outcome::Partial(best)) = outcome else {
        eprintln!("no solve");
        return;
    };

    let fumen = score_fumen(board, State::default(), &best).expect("solver paths fit the field");
    println!("{}", fumen.encode().expect("solver paths fit the field"));
}

/// Builds the OQB tree at the board height of `lines`. Prints the reason and returns `None`
/// when it fails.
fn oqb_tree(
    lines: Lines,
    known: &Queue,
    field: Option<&Fumen>,
    bag: Bag,
    strict: bool,
) -> Option<oqb::Node> {
    match lines {
        Lines::Four => build_tree(known, field_board::<4>(field), bag, strict),
        Lines::Six => build_tree(known, field_board::<6>(field), bag, strict),
    }
}

fn build_tree<const H: usize>(
    known: &Queue,
    board: Board<H>,
    bag: Bag,
    strict: bool,
) -> Option<oqb::Node> {
    let pieces: Vec<Piece> = (0..known.len()).filter_map(|i| known.get(i)).collect();
    if pieces.is_empty() {
        eprintln!("the known queue needs at least one piece");
        return None;
    }
    let i = Instant::now();
    let tree = match oqb::build(board, &pieces, bag, strict) {
        Ok(tree) => tree,
        Err(e) => {
            eprintln!("cannot build the tree: {e}");
            return None;
        }
    };
    eprintln!("{:?}", i.elapsed());
    Some(tree)
}

/// One row per event list. `n` and `d` count reveal orders, one per queue, not tree leaves.
#[allow(clippy::cast_precision_loss)]
fn oqb_leaves(tree: &oqb::Node) {
    let (total, cases) = oqb::cases(tree);
    println!("n\td\tp\tscore\tscoring events\tfumen\treveal orders");
    for case in &cases {
        let n = case.orders.len();
        println!(
            "{n}\t{total}\t{:.6}\t{}\t{}\t{}\t{}",
            n as f64 / total as f64,
            case.score,
            case.events,
            case.fumen,
            case.orders.join(";"),
        );
    }
}

fn pattern_command(command: PatternCommand) {
    match command {
        PatternCommand::Expand { pattern } => {
            for queue in pattern.expand() {
                let pieces: Vec<String> = queue.iter().map(|p| format!("{p:?}")).collect();
                println!("{}", pieces.concat());
            }
        }
        PatternCommand::Count { pattern } => println!("{}", pattern.expand().len()),
        PatternCommand::Condense { pattern: input } => {
            let Some(pattern) = condense(&input.expand()) else {
                eprintln!("cannot condense: no queues, or a queue over {MAX_LEN} pieces");
                std::process::exit(2);
            };
            println!("{pattern}");
        }
    }
}

fn main() {
    match Cli::parse().command {
        Command::Score {
            pattern,
            field,
            lines,
            search,
            partial,
            cutoff,
        } => score(&pattern, field.as_ref(), lines, search, partial, cutoff),
        Command::Pattern { command } => pattern_command(command),
        Command::Oqb {
            known,
            field,
            lines,
            bag,
            out,
            strict,
            compact,
        } => {
            let Some(tree) = oqb_tree(lines, &known, field.as_ref(), bag, strict) else {
                return;
            };
            let json = if compact {
                oqb::Compact::from(&tree).json()
            } else {
                oqb::json(&tree)
            };
            match out {
                Some(path) => {
                    if let Err(e) = std::fs::write(&path, json) {
                        eprintln!("cannot write {}: {e}", path.display());
                    }
                }
                None => println!("{json}"),
            }
        }
        Command::Leaves {
            known,
            field,
            lines,
            bag,
            strict,
        } => {
            if let Some(tree) = oqb_tree(lines, &known, field.as_ref(), bag, strict) {
                oqb_leaves(&tree);
            }
        }
        Command::Bench {
            fixture,
            search,
            partial,
            rounds,
        } => {
            let (board, queues) = fixture.cases();
            let mut solver = memo::Solver::<4>::default();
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

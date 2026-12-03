//! CLI for the jade solver.

use std::collections::BTreeSet;
use std::fmt::Display;

use jade_oqb::bag::Bag;
use rayon::prelude::*;
use std::ops::Deref;
use std::str::FromStr;

use clap::Parser;

use fumen::Fumen;
use itertools::Itertools;

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_core::queue::Queue;
use jade_core::render::BAR;
use jade_core::render::BOTTOM_LEFT;
use jade_core::render::BOTTOM_RIGHT;
use jade_core::render::CELL;
use jade_core::render::EMPTY;
use jade_core::render::LINE;
use jade_core::render::TOP_LEFT;
use jade_core::render::TOP_RIGHT;
use jade_core::render::cell;
use jade_core::rotation::Rotation;
use jade_pattern::Pattern;
use jade_pattern::disjoint::DisjointPattern;

use jade_score::Options;
use jade_solve::congruents::congruents;
use jade_solve::evaluate::Evaluator;
use jade_solve::fumen::encode_fumen;
use jade_solve::fumen::encode_placements;
use jade_solve::fumen::join;
use jade_solve::fumen::unglue;
use jade_solve::percent::percent;
use jade_solve::saves::Saves;
use jade_solve::setup::setups;
use jade_solve::solve;

/// jade solver CLI.
#[derive(clap::Parser)]
pub struct Program {
    #[clap(subcommand)]
    cmd: Command,
}

/// Available commands.
#[derive(clap::Subcommand)]
pub enum Command {
    /// Expand or count pattern queues.
    #[clap(subcommand)]
    Pattern(PatternSubcommand),

    /// Decide whether the queue can perform a perfect clear on the given field.
    Solve {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: Pattern,
        /// Starting field for the solve, as a fumen. Defaults to an empty
        /// field.
        #[arg(short, long)]
        field: Option<String>,
        /// Pieces allowed as the final hold.
        #[arg(short, long, default_value_t = Saves::empty())]
        save: Saves,

        /// Whether to support hold.
        #[arg(long, default_value_t = Hold(true))]
        hold: Hold,

        /// Whether to allow 2-line PCs to count as a success.
        #[arg(long)]
        two_line: bool,
    },

    /// Returns the proportion of queues that can perform a perfect clear on the
    /// given field.
    Percent {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: Pattern,
        /// Starting field for the solve, as a fumen. Defaults to an empty
        /// field.
        #[arg(short, long)]
        field: Option<String>,
        /// Pieces allowed as the final hold.
        #[arg(short, long, default_value_t = Saves::empty())]
        save: Saves,
        /// Whether to support hold.
        #[arg(long, default_value_t = Hold(true))]
        hold: Hold,
        /// Whether to allow 2-line PCs to count as a success.
        #[arg(long)]
        two_line: bool,
    },

    /// Finds all setups of `n` pieces that have some probability (or higher) of
    /// performing a perfect clear with the remaining pieces.
    Setup {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: DisjointPattern,

        /// The amount of pieces to place from `pattern` for the setup.
        #[arg(short, long)]
        n: usize,

        /// The minimum probability of a perfect clear for a setup to be
        /// reported. If no cutoff is specified, the best setup is reported
        /// instead.
        #[arg(short, long)]
        cutoff: Option<f64>,

        /// Report at most this many setups. Requires auto mode, so no
        /// `--cutoff`. Rows of the same rate keep the order they were found
        /// in.
        #[arg(short, long)]
        limit: Option<usize>,

        /// Pieces allowed as the final hold.
        #[arg(short, long, default_value_t = Saves::empty())]
        save: Saves,

        /// Whether to support hold.
        #[arg(long, default_value_t = Hold(true))]
        hold: Hold,

        /// Report all congruents that can be built using the used pieces.
        #[arg(long)]
        build: bool,
    },

    /// Reports every move sequence that builds the given field.
    Congruents {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: Pattern,

        /// The field to build.
        #[arg(short, long)]
        field: String,

        /// Whether to support hold.
        #[arg(long, default_value_t = Hold(true))]
        hold: Hold,
    },

    /// Report perfect-clear rates by saved piece.
    Saves {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: Pattern,

        /// Starting field for the solve.
        #[arg(short, long)]
        field: Option<String>,

        /// The save criteria to consider.
        #[arg(short, long, default_value_t = Saves::all())]
        save: Saves,
    },

    /// Finds the best scoring paths for a set of queues
    Score {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: Pattern,

        /// Starting field for the solve as a fumen.
        #[arg(short, long)]
        field: Option<String>,

        /// Pieces allowed as the final hold.
        #[arg(short, long, default_value_t = Saves::empty())]
        save: Saves,

        /// Whether to support hold.
        #[arg(long, default_value_t = Hold(true))]
        hold: Hold,

        /// Enable partial scoring for queues that do not perfect clear.
        #[arg(long, default_value_t = false)]
        partial: bool,
    },

    /// Finds the single best scoring path for a single queue
    Scoring {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: Queue,

        /// Starting field for the solve as a fumen.
        #[arg(short, long)]
        field: Option<String>,

        /// Pieces allowed as the final hold.
        #[arg(short, long, default_value_t = Saves::empty())]
        save: Saves,

        /// Whether to support hold.
        #[arg(long, default_value_t = Hold(true))]
        hold: Hold,

        /// Enable partial scoring for queues that do not perfect clear.
        #[arg(long, default_value_t = false)]
        partial: bool,
    },

    /// Build a decision tree for a queue.
    Tree {
        #[arg(short, long)]
        /// Piece pattern to expand.
        pattern: Queue,
        #[arg(short, long)]
        /// Bag of pieces for the search.
        bag: Bag,
        /// Starting field.
        #[arg(short, long)]
        field: Option<String>,
        /// Stop when only enough pieces to fill the field are known.
        #[arg(long)]
        strict: bool,
        /// Enable partial scoring for suffixes that do not perfect clear.
        #[arg(long)]
        partial: bool,
    },

    /// Render fields.
    Render {
        /// Fields to render.
        fields: Vec<String>,
    },
}

/// Pattern operations.
#[derive(clap::Subcommand)]
pub enum PatternSubcommand {
    /// Expand a pattern into queues.
    Expand {
        /// Piece pattern to expand.
        pattern: Pattern,
        #[arg(short, long, default_value_t = String::from("\n"))]
        /// Separator between expanded queues.
        separator: String,
    },

    /// Count queues in a pattern.
    Count {
        /// Piece pattern to expand.
        pattern: Pattern,
    },
}

/// Hold mode (use or avoid).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold(bool);

impl FromStr for Hold {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "use" => Ok(Hold(true)),
            "avoid" => Ok(Hold(false)),
            _ => Err(format!("invalid hold value: {s}")),
        }
    }
}

impl Display for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 {
            write!(f, "use")
        } else {
            write!(f, "avoid")
        }
    }
}

impl Deref for Hold {
    type Target = bool;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Letterize.
#[must_use]
pub fn letterize(x: usize) -> String {
    // returns `x` as a base-26 string with 'A' as 0, 'B' as 1, ..., 'Z' as 25,
    // 'AA' as 26, etc.
    let mut x = x;
    let mut s = String::new();
    loop {
        let c = (x % 26) as u8 + b'A';
        s.push(c as char);
        x /= 26;
        if x == 0 {
            break;
        }
    }

    s.chars().rev().collect()
}

/// Main.
pub fn main() {
    let program = Program::parse();

    match program.cmd {
        Command::Render { fields } => {
            for (i, field) in fields.iter().enumerate() {
                let f = Fumen::decode(field).unwrap();
                for (j, page) in f.pages.iter().enumerate() {
                    println!("{}{}:", i + 1, letterize(j));

                    println!("{TOP_LEFT}{}{TOP_RIGHT}", LINE.repeat(10));
                    for y in (0..6).rev() {
                        print!("{BAR}");
                        for x in page.field[y] {
                            print!(
                                "{}",
                                match x {
                                    fumen::CellColor::Empty => EMPTY.to_string(),
                                    fumen::CellColor::I => cell(Piece::I, EMPTY),
                                    fumen::CellColor::O => cell(Piece::O, EMPTY),
                                    fumen::CellColor::T => cell(Piece::T, EMPTY),
                                    fumen::CellColor::L => cell(Piece::L, EMPTY),
                                    fumen::CellColor::J => cell(Piece::J, EMPTY),
                                    fumen::CellColor::S => cell(Piece::S, EMPTY),
                                    fumen::CellColor::Z => cell(Piece::Z, EMPTY),
                                    fumen::CellColor::Grey => CELL.to_string(),
                                }
                            );
                        }
                        println!("{BAR}");
                    }
                    println!("{BOTTOM_LEFT}{}{BOTTOM_RIGHT}", LINE.repeat(10));
                }
            }
        }

        Command::Pattern(pattern_cmd) => match pattern_cmd {
            PatternSubcommand::Expand { pattern, separator } => {
                let expanded = pattern.expand();

                println!(
                    "{}",
                    expanded.iter().map(ToString::to_string).join(&separator)
                );
            }

            PatternSubcommand::Count { pattern } => {
                let expanded = pattern.expand();
                println!("{}", expanded.len());
            }
        },

        Command::Solve {
            pattern,
            field,
            save,
            hold,
            two_line
        } => {
            let board = parse_board(field.as_deref());

            let queues = pattern.expand();

            if queues.len() > 1 {
                eprintln!("error: pattern must expand to a single queue");
                std::process::exit(2);
            }

            let queue = &queues.first().unwrap();
            if solve::reachable(board, queue, two_line, save, *hold) {
                std::process::exit(0);
            }
            std::process::exit(1);
        }

        Command::Percent {
            pattern,
            field,
            save,
            hold,
            two_line,
        } => {
            let board = parse_board(field.as_deref());
            let queues = pattern.expand();
            let (n, d) = percent(board, queues, save, *hold, two_line);
            let p = n as f64 / d as f64;
            let mp = minimum_precision(d).max(2) - 2;
            println!("{n}/{d} ({:.mp$}%)", p * 100.0);
        }

        Command::Setup {
            pattern,
            n,
            cutoff,
            limit,
            hold,
            save,
            build,
        } => {
            if limit.is_some() && cutoff.is_some() {
                eprintln!("error: --limit cannot be used with --cutoff");
                std::process::exit(2);
            }

            let ss = setups(&pattern.clone(), n, *hold);

            eprintln!(
                "{} ({})",
                ss.values().map(std::vec::Vec::len).sum::<usize>(),
                ss.keys().join(" ")
            );

            let pat = pattern.join().expand();

            // A cutoff of 1.0 means "only setups that always clear", which is
            // the threshold `percent` applied per board. Below 1.0 the setup
            // just has to reach that rate. With no cutoff, the evaluator
            // tracks the best rate instead.
            // Without a cutoff the evaluator keeps the best rates it has seen,
            // so a limit tells it how many rates to hold.
            let evaluator = Evaluator::with_limit(cutoff, limit.unwrap_or(1));

            // Results are printed at the end. Without a cutoff the best rate
            // can grow during the run, so `keep` decides what to report.
            let mut results: Vec<(Queue, Board, u64, u64)> = Vec::new();

            for (queue, boards) in ss {
                // The remaining queues after the setup consumed its pieces.
                // The dedup has to happen after `consume`: it is not
                // injective, so distinct queues can consume to the same
                // queue and `run_group` expects distinct solves.
                let solves: Vec<Vec<Piece>> = pat
                    .iter()
                    .map(|x| x.consume(&queue))
                    .collect::<BTreeSet<_>>()
                    .iter()
                    .map(|x| x.as_slice().to_vec())
                    .collect();

                let d = solves.len() as u64;

                // The evaluator parallelises over the boards itself.
                for (board, n) in evaluator.run_group(&solves, &boards, save, *hold) {
                    results.push((queue, board, n, d));
                }
            }

            results.retain(|&(_, _, n, d)| evaluator.keep(n, d));

            // The sort is stable, so rows of equal rate keep the order the
            // search found them in.
            results.sort_by(|a, b| rate(b.2, b.3).total_cmp(&rate(a.2, a.3)));
            if let Some(limit) = limit {
                results.truncate(limit);
            }

            for (queue, board, n, d) in &results {
                let p = rate(*n, *d);
                let mp = minimum_precision(*d);
                let left = if build {
                    let congruent_fumens: Vec<String> = congruents(*board, &[*queue], *hold)
                        .iter()
                        .map(|x| unglue(&encode_placements(&Board::empty(), x)).unwrap())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect();
                    let refs: Vec<&str> = congruent_fumens.iter().map(String::as_str).collect();
                    join(&refs)
                } else {
                    encode_fumen(board)
                };
                println!("{left}\t{n}\t{d}\t{p:.mp$}\t{queue}");
            }
        }

        Command::Congruents {
            pattern,
            field,
            hold,
        } => {
            let target = parse_board(Some(&field));
            let queues: Vec<Queue> = pattern.expand().into_iter().collect();

            congruents(target, &queues, *hold)
                .iter()
                .map(|x| encode_placements(&Board::empty(), x))
                .map(|x| unglue(&x).unwrap().clone())
                .collect::<BTreeSet<_>>()
                .iter()
                .for_each(|x| println!("{x}"));
        }

        Command::Saves {
            pattern,
            field,
            save,
        } => {
            let board = parse_board(field.as_deref());

            for piece in Piece::ALL {
                if !save.has(piece) {
                    continue;
                }

                // run percent with this specific piece as save
                let queues = pattern.expand();
                let mut save = Saves::empty();
                save.add(piece);
                let (n, d) = percent(board, queues, save, true, false);
                let p = n as f64 / d as f64;
                let mp = minimum_precision(d) - 2;
                println!("{piece}: {n}/{d} ({:.mp$}%)", p * 100.0);
            }
        }

        Command::Score {
            pattern,
            field,
            save,
            hold,
            partial,
        } => {
            let board = parse_board(field.as_deref());

            let queues = pattern.expand();
            let total = queues.len();

            let results: Vec<_> = queues
                .par_iter()
                .map(|queue| {
                    let mut opts = Options::new(save, *hold);
                    opts.partial = partial;
                    opts.best(board, queue.as_slice())
                })
                .collect();

            let mut solved = 0usize;
            let mut score_sum: u64 = 0;
            let mut groups: std::collections::BTreeMap<(String, u32), usize> =
                std::collections::BTreeMap::new();

            for res in results {
                match res {
                    Some(r) => {
                        if r.events.iter().last().is_some_and(|e| e.pc) {
                            solved += 1;
                        }
                        score_sum += u64::from(r.score);
                        let events = r
                            .events
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(", ");
                        *groups.entry((events, r.score)).or_insert(0) += 1;
                    }
                    None => {
                        *groups.entry((String::new(), 0)).or_insert(0) += 1;
                    }
                }
            }

            let mut rows: Vec<((String, u32), usize)> = groups.into_iter().collect();
            rows.sort_by(|a, b| {
                b.0.1
                    .cmp(&a.0.1)
                    .then(b.1.cmp(&a.1))
                    .then(a.0.0.cmp(&b.0.0))
            });

            for ((events, score), count) in rows {
                println!("{count}\t{score}\t{events}");
            }

            let average = if total == 0 {
                0.0
            } else {
                score_sum as f64 / total as f64
            };
            eprintln!("{average} ({solved}/{total})");
        }

        Command::Scoring {
            pattern: queue,
            field,
            save,
            hold,
            partial,
        } => {
            let board = parse_board(field.as_deref());

            let mut opts = Options::new(save, *hold);
            opts.partial = partial;
            if let Some(res) = opts.best(board, queue.as_slice()) {
                let mut b = board;
                let mut f = Fumen::default();
                let mut cleared = 0i32;
                for (i, &m) in res.moves.iter().enumerate() {
                    let page = f.add_page();
                    if i == 0 {
                        let rows = 4usize;
                        for y in 0..rows {
                            for x in 0..10 {
                                if board.get(x as i32, y as i32) {
                                    page.field[y][x] = fumen::CellColor::Grey;
                                }
                            }
                        }
                    }
                    page.piece = Some(fumen::Piece {
                        kind: match m.piece() {
                            Piece::I => fumen::PieceType::I,
                            Piece::O => fumen::PieceType::O,
                            Piece::T => fumen::PieceType::T,
                            Piece::L => fumen::PieceType::L,
                            Piece::J => fumen::PieceType::J,
                            Piece::S => fumen::PieceType::S,
                            Piece::Z => fumen::PieceType::Z,
                        },
                        rotation: match m.rotation() {
                            Rotation::North => fumen::RotationState::North,
                            Rotation::East => fumen::RotationState::East,
                            Rotation::South => fumen::RotationState::South,
                            Rotation::West => fumen::RotationState::West,
                        },
                        x: m.x() as u32,
                        y: (m.y() - cleared) as u32,
                    });
                    page.comment = Some(format!("{}", res.events[i]));
                    let lines_this = (b | m.mask()).line_clears().saturating_sub(if i == 0 {
                        0
                    } else {
                        b.line_clears()
                    });
                    // apply placement for b tracking
                    b |= m.mask();
                    b = b.clearshift();
                    cleared += lines_this;
                }

                println!("{}", res.score);
                println!("{}", f.encode());
                println!("{}", res.events.iter().map(ToString::to_string).join(", "));
            } else {
                eprintln!("error: no solution");
                std::process::exit(1);
            }
        }

        Command::Tree {
            pattern: queue,
            bag,
            field,
            strict,
            partial,
        } => {
            let field = parse_board(field.as_deref());
            let mut queue = queue;
            let hold = if queue.is_empty() {
                None
            } else {
                let h = queue.as_slice()[0];
                queue.pop_front();
                Some(h)
            };
            let tree = jade_oqb::oqb(field, queue, bag, hold, strict, partial);
            println!("{}", tree.to_indented_string(field));
        }
    }
}

/// Decodes the `--field` argument, or returns an empty field when it is absent.
/// Exits the process if the fumen cannot be decoded.
fn parse_board(field: Option<&str>) -> Board {
    match field {
        Some(s) => match jade_solve::parse_fumen(s) {
            Ok(board) => board,
            Err(msg) => {
                eprintln!("error: failed to parse fumen: {msg}");
                std::process::exit(2);
            }
        },
        None => Board::empty(),
    }
}

/// Returns the success rate of `n` solves out of `d`.
fn rate(n: u64, d: u64) -> f64 {
    n as f64 / d as f64
}

/// Returns the minimum precision such that no two values with denominator
/// `denom` map to the same value.
const fn minimum_precision(denom: u64) -> usize {
    denom.ilog10() as usize + 1
}

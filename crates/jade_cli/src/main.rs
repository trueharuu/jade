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
        #[arg(long, value_enum, default_value_t = Search::Memo)]
        search: Search,
    },
    /// Mean time per best-score call over the 840 `T*p4` queues on the jigsaw board.
    Bench {
        #[arg(long, value_enum, default_value_t = Search::Memo)]
        search: Search,
        /// Passes over all queues.
        #[arg(long, default_value_t = 10)]
        rounds: u32,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Search {
    /// Search A: every path. Slow; for checks.
    Reference,
    /// Search B: value memo.
    Memo,
}

impl Search {
    fn best(self, board: Board<4>, hold: Option<Piece>, queue: Queue) -> Option<jade_solve::Best> {
        match self {
            Self::Reference => reference::best(board, hold, queue, State::default()),
            Self::Memo => memo::best(board, hold, queue, State::default()),
        }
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
        } => {
            let start = Instant::now();
            let best = search.best(board, hold, queue);
            let time = start.elapsed();
            let Some(best) = best else {
                println!("No PC.");
                println!("Time: {:.3} ms", time.as_secs_f64() * 1e3);
                return;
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
            println!("Score: {}", best.score);
            println!("Time: {:.3} ms", time.as_secs_f64() * 1e3);
        }
        Command::Bench { search, rounds } => {
            let queues = fixture::t_p4();
            let start = Instant::now();
            let mut pcs = 0;
            for _ in 0..rounds {
                pcs = queues
                    .iter()
                    .filter(|&&q| search.best(fixture::JIGSAW, None, q).is_some())
                    .count();
            }
            let calls = u32::try_from(queues.len()).expect("840 queues") * rounds;
            let time = start.elapsed();
            println!("PCs: {pcs}/{}", queues.len());
            println!("Calls: {calls}");
            println!("Total: {:.3} s", time.as_secs_f64());
            println!(
                "Mean: {:.1} µs per call",
                time.as_secs_f64() * 1e6 / f64::from(calls)
            );
        }
    }
}

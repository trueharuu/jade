//! Writes one TSV row per queue of a pattern, in the OQB sheet layout. Headers are not written.
//!
//! Usage: `jade_sheet <PATTERN> [START] [COUNT] [--strict]`. The bag of each queue is the pieces
//! that its last four pieces do not use.

use std::process::exit;

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_pattern::Pattern;
use jade_solve::oqb::Bag;
use jade_solve::oqb::Case;
use jade_solve::oqb::{self};

fn main() {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let strict = all.iter().any(|a| a == "--strict");
    let mut args = all.iter().filter(|a| *a != "--strict");
    let pattern: Pattern = args
        .next()
        .unwrap_or_else(|| usage())
        .parse()
        .unwrap_or_else(|e| {
            eprintln!("{e}");
            exit(2)
        });
    let start = args.next().map_or(0, |s| parse_count(s));
    let count = args.next().map_or(usize::MAX, |s| parse_count(s));

    let queues = pattern.expand();
    let end = start.saturating_add(count).min(queues.len());
    for queue in &queues[start.min(end)..end] {
        match row(queue, strict) {
            Ok(row) => println!("{row}"),
            Err(e) => {
                eprintln!("{}: {e}", queue_text(queue));
                exit(1)
            }
        }
    }
}

fn usage() -> ! {
    eprintln!("usage: jade_sheet <PATTERN> [START] [COUNT] [--strict]");
    exit(2)
}

fn parse_count(text: &str) -> usize {
    text.parse().unwrap_or_else(|_| usage())
}

/// The sheet row for one queue: the queue, the raw tree, then each case's chance, score, events,
/// fumen and reveal orders.
fn row(queue: &[Piece], strict: bool) -> Result<String, jade_fumen::Error> {
    let last = &queue[queue.len().saturating_sub(4)..];
    let rest: Vec<Piece> = Piece::ALL
        .into_iter()
        .filter(|p| !last.contains(p))
        .collect();
    let tree = oqb::build(Board::<4>::empty(), queue, Bag::new(&rest), strict)?;
    let (total, cases) = oqb::cases(&tree);

    let mut cells = vec![queue_text(queue), oqb::json(&tree)];
    for case in &cases {
        cells.push(chance(case, total));
        cells.push(case.score.to_string());
        cells.push(case.events.clone());
        cells.push(if case.fumen.is_empty() {
            String::new()
        } else {
            format!("=FUMEN(\"{}\")", case.fumen)
        });
        cells.push(case.orders.join(";"));
    }
    // Pads to the sheet width: the queue, the tree and six cases of five cells each.
    cells.resize(COLUMNS, String::new());
    Ok(cells.join("\t"))
}

const COLUMNS: usize = 1 + 1 + 6 * 5;

fn chance(case: &Case, total: usize) -> String {
    format!("={}/{total}", case.orders.len())
}

fn queue_text(queue: &[Piece]) -> String {
    queue
        .iter()
        .fold(String::new(), |text, p| format!("{text}{p:?}"))
}

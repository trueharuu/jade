//! Step 1 of `docs/gpu-leaf-search.md`: collect the small case's leaves and time the CPU solver.
//!
//! Run: `cargo run -q --release -p jade_gpu --example leaves -- <out.txt>`.
//! Each output line: `board state queue score`, with `-` for a leaf without a PC.

use std::fmt::Write as _;
use std::io::Write as _;
use std::time::Instant;

use jade_core::piece::Piece;
use jade_fumen::Fumen;
use jade_solve::Queue;
use jade_solve::memo::Solver;
use jade_solve::oqb::Bag;
use jade_solve::oqb::leaf_inputs;

fn main() {
    let out_path = std::env::args().nth(1).expect("an output path");
    let fumen: Fumen = "v115@PhA8GeD8GeC8JeAgH".parse().expect("valid fumen");
    let field = fumen.pages[0]
        .field
        .board::<4>()
        .expect("fits a 4-line board");
    let known = [
        Piece::J,
        Piece::I,
        Piece::T,
        Piece::L,
        Piece::O,
        Piece::I,
        Piece::O,
    ];
    let bag = Bag::new(&[Piece::S, Piece::T, Piece::J, Piece::L, Piece::Z]);
    let leaves = leaf_inputs(field, &known, bag);

    let mut solver = Solver::<4>::default();
    let mut lines = String::new();
    let mut with_pc = 0usize;
    let start = Instant::now();
    for leaf in &leaves {
        let queue = Queue::new(&leaf.queue).expect("a leaf queue fits");
        let score = solver.best(leaf.board, queue, leaf.state).map(|b| b.score);
        let text = score.map_or_else(|| "-".to_string(), |s| s.to_string());
        with_pc += usize::from(score.is_some());
        let queue_text = leaf.queue.iter().fold(String::new(), |mut s, p| {
            write!(s, "{p:?}").expect("writing to a String");
            s
        });
        let b2b = u8::from(leaf.state.b2b);
        let combo = leaf.state.combo.map_or(0, |c| c + 1);
        writeln!(
            lines,
            "{} {b2b} {combo} {queue_text} {text}",
            leaf.board.bits()
        )
        .expect("writing to a String");
    }
    let elapsed = start.elapsed();

    let count = f64::from(u32::try_from(leaves.len()).expect("fewer than 2^32 leaves"));
    let rate = count / elapsed.as_secs_f64();
    println!(
        "leaves {} with_pc {} without {} cpu_time {:.3} s rate {rate:.0} leaves/s",
        leaves.len(),
        with_pc,
        leaves.len() - with_pc,
        elapsed.as_secs_f64(),
    );
    std::fs::File::create(&out_path)
        .and_then(|mut f| f.write_all(lines.as_bytes()))
        .expect("writing the leaf file");
}

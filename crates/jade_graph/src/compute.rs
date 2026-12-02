use std::io::Write;
use std::time::Duration;

use jade_core::board::Board;
use jade_core::header::MASK;
use jade_core::header::PLAY_LINES;
use jade_core::piece::Piece;
use rayon::iter::ParallelIterator;
use rayon::slice::ParallelSliceMut;

use crate::map::Counter;
use crate::map::FrozenMap;
use crate::map::ShardedMap;

#[cfg(feature = "six-line")]
pub const MAX_PIECES: usize = 15;
#[cfg(not(feature = "six-line"))]
pub const MAX_PIECES: usize = 10;

const SHARDS: usize = 1 << 12;

#[must_use]
pub fn compute() -> Vec<Board> {
    let mut stages: Vec<FrozenMap<()>> = Vec::with_capacity(MAX_PIECES + 1);

    let first = ShardedMap::<(), SHARDS>::new();
    first
        .shard(key(Board::empty()))
        .lock()
        .insert(key(Board::empty()), ());
    stages.push(first.freeze());

    for iter in 1..=MAX_PIECES {
        let prev = &stages[iter - 1];
        let next = ShardedMap::<(), SHARDS>::new();
        let total = prev.len();
        let counter = Counter::new();

        std::thread::scope(|s| {
            s.spawn(|| {
                loop {
                    let n = counter.get();
                    eprint!("\r{iter}: {n}/{total}");
                    std::io::stderr().flush().ok();
                    if n as usize == total {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });

            prev.par_iter().for_each(|(&k, ())| {
                let b = Board(u128::from(k));
                counter.inc();

                for piece in Piece::ALL {
                    let buf = jade_nav::moves::<false>(b, piece);
                    for mv in &buf {
                        let nx = (b | mv.mask()).clearshift();
                        if nx.has_isolated_cell() || nx.has_imbalanced_split() {
                            continue;
                        }

                        let nk = key(nx);
                        next.shard(nk).lock().insert(nk, ());
                    }
                }
            });
        });

        eprintln!();
        stages.push(next.freeze());
    }

    let full = key(Board::lines(PLAY_LINES));
    let mut work = {
        let m = ShardedMap::<(), SHARDS>::new();
        m.shard(full).lock().insert(full, ());
        m.freeze()
    };
    let mut all_boards = vec![Board(u128::from(full))];

    for i in (1..=MAX_PIECES).rev() {
        eprintln!("{i}-piece boards: {}", work.len());
        let prev = std::mem::replace(&mut stages[i - 1], ShardedMap::<(), SHARDS>::new().freeze());
        let next_work = ShardedMap::<(), SHARDS>::new();

        prev.par_iter().for_each(|(&k, ())| {
            let b = Board(u128::from(k));
            for piece in Piece::ALL {
                let buf = jade_nav::moves::<false>(b, piece);
                for mv in &buf {
                    let nx = (b | mv.mask()).clearshift();
                    if nx.has_isolated_cell() || nx.has_imbalanced_split() {
                        continue;
                    }

                    if work.get(key(nx)).is_some() {
                        next_work.shard(k).lock().insert(k, ());
                        return;
                    }
                }
            }
        });

        let next_work = next_work.freeze();
        let mut boards: Vec<Board> = next_work
            .par_iter()
            .map(|(&k, ())| Board(u128::from(k)))
            .collect();
        all_boards.append(&mut boards);
        work = next_work;
    }

    all_boards.par_sort_unstable_by_key(|b| b.0);
    all_boards
}

#[must_use]
pub const fn key(b: Board) -> u64 {
    (b.0 & MASK) as u64
}

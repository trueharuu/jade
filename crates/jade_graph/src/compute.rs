use std::fs::File;
use std::fs::{self};
use std::io::BufReader;
use std::io::BufWriter;
use std::io::Read;
use std::io::Write;
use std::io::{self};
use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use jade_core::board::Board;
use jade_core::header::PLAY_LINES;
use jade_core::piece::Piece;
use rayon::iter::IntoParallelRefIterator;
use rayon::iter::ParallelIterator;
use rayon::slice::ParallelSliceMut;

use crate::graph::MAX_PIECES;
use crate::graph::Node;
use crate::graph::SHARDS;
use crate::map::Counter;
use crate::map::ShardedMap;

pub fn forward(dir: impl AsRef<Path>, from: usize, to: usize) -> io::Result<()> {
    let dir = dir.as_ref();
    fs::create_dir_all(dir)?;

    if from == 1 && !dir.join("stage-0.bin").exists() {
        write_stage(&dir.join("stage-0.bin"), &[Node::new(Board::empty()).0])?;
    }

    for iter in from..=to {
        let now = Instant::now();
        let prev_path = dir.join(format!("stage-{}.bin", iter - 1));
        let next_path = dir.join(format!("stage-{iter}.bin"));
        let next = ShardedMap::<(), SHARDS>::new();
        let total = file_key_count(&prev_path)?;
        let counter = Counter::new();

        let read_result = std::sync::Mutex::new(Ok(()));

        std::thread::scope(|s| {
            s.spawn(|| {
                loop {
                    let n = counter.get();
                    eprint!(
                        "\r{iter}: {n}/{total} {:.2}% {:.2}s ({}/s)",
                        n as f64 / total as f64 * 100.0,
                        now.elapsed().as_secs_f64(),
                        human(n as f64 / now.elapsed().as_secs_f64())
                    );
                    io::stderr().flush().ok();
                    if n as usize == total {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });

            let r = read_stage_chunks(&prev_path, 1 << 14, |chunk| {
                chunk.par_iter().for_each(|&k| {
                    let b = Board(u128::from(k));
                    counter.inc();

                    for piece in Piece::ALL {
                        let buf = jade_nav::moves::<false>(b, piece);
                        for mv in &buf {
                            let nx = (b | mv.mask()).clearshift();
                            if nx.has_isolated_cell() || nx.has_imbalanced_split() {
                                continue;
                            }
                            let nk = Node::new(nx).0;
                            next.shard(nk).lock().insert(nk, ());
                        }
                    }
                });
            });
            if let Err(e) = r {
                *read_result.lock().expect("lock") = Err(e);
            }
        });

        read_result.into_inner().expect("lock")?;
        eprintln!();

        let mut keys = next.freeze().into_keys();
        keys.par_sort_unstable();
        write_stage(&next_path, &keys)?;
    }

    Ok(())
}

pub fn backward(dir: impl AsRef<Path>, from: usize, to: usize) -> io::Result<()> {
    let dir = dir.as_ref();
    let n = MAX_PIECES;
    let legal_n = dir.join(format!("legal-{n}.bin"));
    if !legal_n.exists() {
        let full = Node::new(Board::lines(PLAY_LINES)).0;
        write_stage(&legal_n, &[full])?;
    }

    let mut work = read_stage(&dir.join(format!(
        "legal-{}.bin",
        if from >= n { n } else { from + 1 }
    )))?;

    for i in (to..=from).rev() {
        if i >= n {
            continue;
        }
        let now = Instant::now();
        let stage_path = dir.join(format!("stage-{i}.bin"));
        let legal_path = dir.join(format!("legal-{i}.bin"));
        if legal_path.exists() {
            work = read_stage(&legal_path)?;
            continue;
        }

        let total = file_key_count(&stage_path)?;
        let next = ShardedMap::<(), SHARDS>::new();
        let counter = Counter::new();
        let read_result = std::sync::Mutex::new(Ok(()));

        std::thread::scope(|s| {
            s.spawn(|| {
                loop {
                    let done = counter.get();
                    eprint!(
                        "\rlegal {i}: {done}/{total} {:.2}% {:.2}s ({}/s)",
                        done as f64 / total as f64 * 100.0,
                        now.elapsed().as_secs_f64(),
                        human(done as f64 / now.elapsed().as_secs_f64())
                    );
                    io::stderr().flush().ok();
                    if done as usize == total {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });

            let r = read_stage_chunks(&stage_path, 1 << 14, |chunk| {
                chunk.par_iter().for_each(|&k| {
                    let b = Board(u128::from(k));
                    counter.inc();

                    for piece in Piece::ALL {
                        let buf = jade_nav::moves::<false>(b, piece);
                        for mv in &buf {
                            let nx = (b | mv.mask()).clearshift();
                            if nx.has_isolated_cell() || nx.has_imbalanced_split() {
                                continue;
                            }
                            let nk = Node::new(nx).0;
                            if work.binary_search(&nk).is_ok() {
                                next.shard(k).lock().insert(k, ());
                                return;
                            }
                        }
                    }
                });
            });
            if let Err(e) = r {
                *read_result.lock().expect("lock") = Err(e);
            }
        });

        read_result.into_inner().expect("lock")?;
        eprintln!();

        let mut keys = next.freeze().into_keys();
        keys.par_sort_unstable();
        write_stage(&legal_path, &keys)?;
        work = keys;
    }

    Ok(())
}

fn file_key_count(path: &Path) -> io::Result<usize> {
    Ok(fs::metadata(path)?.len() as usize / 8)
}

fn write_stage(path: &Path, keys: &[u64]) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    for &k in keys {
        w.write_all(&k.to_le_bytes())?;
    }
    w.flush()
}

fn read_stage(path: &Path) -> io::Result<Vec<u64>> {
    let mut keys = Vec::new();
    read_stage_chunks(path, 1 << 14, |chunk| keys.extend_from_slice(chunk))?;
    Ok(keys)
}

fn read_stage_chunks(path: &Path, chunk_len: usize, mut f: impl FnMut(&[u64])) -> io::Result<()> {
    let mut r = BufReader::new(File::open(path)?);
    let mut buf = vec![0u8; chunk_len * 8];
    loop {
        let mut read = 0;
        while read < buf.len() {
            let n = r.read(&mut buf[read..])?;
            if n == 0 {
                break;
            }
            read += n;
        }
        if read == 0 {
            break;
        }
        if read % 8 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "stage file length is not a multiple of 8",
            ));
        }
        let keys: Vec<u64> = buf[..read]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&b| u64::from_le_bytes(b))
            .collect();
        f(&keys);
        if read < buf.len() {
            break;
        }
    }
    Ok(())
}

#[must_use]
pub fn human(f: f64) -> String {
    if f < 1e3 {
        format!("{f:.2}")
    } else if f < 1e6 {
        format!("{:.2}K", f / 1e3)
    } else if f < 1e9 {
        format!("{:.2}M", f / 1e6)
    } else if f < 1e12 {
        format!("{:.2}B", f / 1e9)
    } else {
        format!("{:.2}T", f / 1e12)
    }
}

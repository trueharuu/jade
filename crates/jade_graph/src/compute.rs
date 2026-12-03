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
use jade_core::placement::Move;
use rayon::iter::IndexedParallelIterator;
use rayon::iter::IntoParallelIterator;
use rayon::iter::IntoParallelRefIterator;
use rayon::iter::IntoParallelRefMutIterator;
use rayon::iter::ParallelIterator;
use rayon::slice::ParallelSliceMut;

use crate::graph::Edge;
use crate::graph::Graph;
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
                    let b = Board(k);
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
                    let b = Board(k);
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

pub fn merge_legal(dir: impl AsRef<Path>) -> io::Result<Vec<Node>> {
    let dir = dir.as_ref();
    let mut nodes = Vec::new();
    for i in 0..=MAX_PIECES {
        let path = dir.join(format!("legal-{i}.bin"));
        if !path.exists() {
            continue;
        }
        read_stage_chunks(&path, 1 << 14, |chunk| {
            nodes.extend(chunk.iter().copied().map(Node));
        })?;
    }
    nodes.par_sort_unstable();
    Ok(nodes)
}

pub fn build(dir: impl AsRef<Path>) -> io::Result<Graph> {
    let nodes = merge_legal(dir)?;
    let node_count = nodes.len();
    let mut counts = vec![0u32; node_count * Piece::NB];

    counts.par_iter_mut().enumerate().for_each(|(idx, count)| {
        let node = idx / Piece::NB;
        let Some(piece) = Piece::from_u8((idx % Piece::NB) as u8) else {
            return;
        };
        let b = Board(nodes[node].0);
        let mut n = 0u32;
        for mv in &jade_nav::moves::<true>(b, piece) {
            let nx = (b | mv.mask()).clearshift();
            if nx.has_isolated_cell() || nx.has_imbalanced_split() {
                continue;
            }
            if nodes.binary_search(&Node::new(nx)).is_ok() {
                n += 1;
            }
        }
        *count = n;
    });

    let mut offsets = Vec::with_capacity(node_count * Piece::NB + 1);
    let mut sum = 0u32;
    for &c in &counts {
        offsets.push(sum);
        sum += c;
    }
    offsets.push(sum);
    let edge_count = sum as usize;

    let mut edges = vec![Edge::new(jade_core::placement::Move::null(), 0); edge_count];

    let edge_buf = EdgeBuf(edges.as_mut_ptr());
    let nodes_ref = &nodes;
    let offsets_ref = &offsets;
    (0..node_count).into_par_iter().for_each(move |node| {
        let b = Board(nodes_ref[node].0);
        let mut pos = offsets_ref[node * Piece::NB] as usize;
        for piece in Piece::ALL {
            for mv in &jade_nav::moves::<true>(b, piece) {
                let nx = (b | mv.mask()).clearshift();
                if nx.has_isolated_cell() || nx.has_imbalanced_split() {
                    continue;
                }
                let Some(next) = nodes_ref.binary_search(&Node::new(nx)).ok() else {
                    continue;
                };
                unsafe {
                    edge_buf.write(pos, Edge::new(mv, next as u32));
                }
                pos += 1;
            }
        }
    });

    Ok(Graph::from_parts(
        nodes.into_boxed_slice(),
        edges.into_boxed_slice(),
        offsets.into_boxed_slice(),
    ))
}

#[derive(Clone, Copy)]
struct EdgeBuf(*mut Edge);

impl EdgeBuf {
    unsafe fn write(self, pos: usize, edge: Edge) {
        unsafe {
            *self.0.add(pos) = edge;
        }
    }
}

unsafe impl Send for EdgeBuf {}
unsafe impl Sync for EdgeBuf {}

pub fn write_graph(path: impl AsRef<Path>, graph: &Graph) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(b"JADEGRPH")?;
    w.write_all(&2u32.to_le_bytes())?;
    w.write_all(&(PLAY_LINES as u32).to_le_bytes())?;
    w.write_all(&(MAX_PIECES as u32).to_le_bytes())?;
    w.write_all(&(graph.nodes().len() as u64).to_le_bytes())?;
    w.write_all(&(graph.edge_data().len() as u64).to_le_bytes())?;
    for n in graph.nodes() {
        w.write_all(&n.0.to_le_bytes())?;
    }
    for &o in graph.offsets() {
        w.write_all(&o.to_le_bytes())?;
    }
    for e in graph.edge_data() {
        w.write_all(&e.0.raw().to_le_bytes())?;
        w.write_all(&e.1.to_le_bytes())?;
    }
    w.flush()
}

pub fn read_graph(path: impl AsRef<Path>) -> io::Result<Graph> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic)?;
    if &magic != b"JADEGRPH" {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad magic"));
    }
    let version = read_u32(&mut r)?;
    if version != 2 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad version"));
    }
    let _play_lines = read_u32(&mut r)?;
    let _max_pieces = read_u32(&mut r)?;
    let node_count = read_u64(&mut r)? as usize;
    let edge_count = read_u64(&mut r)? as usize;

    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        nodes.push(Node(read_u64(&mut r)?));
    }
    let mut offsets = Vec::with_capacity(node_count * Piece::NB + 1);
    for _ in 0..=node_count * Piece::NB {
        offsets.push(read_u32(&mut r)?);
    }
    let mut edges = Vec::with_capacity(edge_count);
    for _ in 0..edge_count {
        edges.push(Edge(
            unsafe { Move::from_raw(read_u32(&mut r)?) },
            read_u32(&mut r)?,
        ));
    }

    Ok(Graph::from_parts(
        nodes.into_boxed_slice(),
        edges.into_boxed_slice(),
        offsets.into_boxed_slice(),
    ))
}

fn read_u32(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(r: &mut impl Read) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

#[derive(Debug, Clone)]
pub struct Stats {
    pub nodes: usize,
    pub edges: usize,
    pub average_edges_per_node: f64,
    /// `N_k`: number of nodes of depth k (k pieces placed).
    pub depth_counts: Vec<u64>,
    /// `d_k`: average out-degree in layer k, `(edges leaving layer k) / N_k`.
    pub depth_average_out_degree: Vec<f64>,
}

#[must_use]
pub fn stats(graph: &Graph) -> Stats {
    let nodes = graph.nodes().len();
    let edges = graph.edge_data().len();
    // Every node holds exactly 4 filled cells per piece; no full row is
    // removed, so depth k equals popcount / 4.
    let mut depth_counts = vec![0u64; MAX_PIECES + 1];
    let mut depth_out_edges = vec![0u64; MAX_PIECES + 1];
    for (i, n) in graph.nodes().iter().enumerate() {
        let depth = (n.0.count_ones() / 4) as usize;
        let base = i * Piece::NB;
        let out = u64::from(graph.offsets()[base + Piece::NB] - graph.offsets()[base]);
        if let Some(slot) = depth_counts.get_mut(depth) {
            *slot += 1;
        }
        if let Some(slot) = depth_out_edges.get_mut(depth) {
            *slot += out;
        }
    }
    let depth_average_out_degree = depth_counts
        .iter()
        .zip(&depth_out_edges)
        .map(|(&n, &e)| if n == 0 { 0.0 } else { e as f64 / n as f64 })
        .collect();
    Stats {
        nodes,
        edges,
        average_edges_per_node: if nodes == 0 {
            0.0
        } else {
            edges as f64 / nodes as f64
        },
        depth_counts,
        depth_average_out_degree,
    }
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

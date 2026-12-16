//! GPU movegen. Runs on any adapter that wgpu finds.

mod shader;

use jade_core::board::Board;
use jade_core::piece::Piece;
use shader::Output;
use wgpu::util::DeviceExt;

/// The first hardware adapter wgpu finds, or `None` when no GPU is usable.
///
/// Software adapters are rejected, so the GPU path never runs on the CPU.
#[must_use]
pub fn request_adapter() -> Option<wgpu::Adapter> {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .ok()?;
    (adapter.get_info().device_type != wgpu::DeviceType::Cpu).then_some(adapter)
}

const PIECES: [Piece; 7] = [
    Piece::T,
    Piece::I,
    Piece::J,
    Piece::L,
    Piece::O,
    Piece::S,
    Piece::Z,
];

/// A device with compiled kernels for boards of height `H`.
pub struct Gpu<const H: usize> {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Indexed by `Piece as usize`.
    pivots: [wgpu::ComputePipeline; 7],
    /// Indexed by `Piece as usize`.
    counts: [wgpu::ComputePipeline; 7],
}

fn pipeline(device: &wgpu::Device, source: String) -> wgpu::ComputePipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: None,
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    })
}

impl<const H: usize> Gpu<H> {
    /// A device on the first hardware adapter, or `None` when no GPU is usable.
    #[must_use]
    pub fn new() -> Option<Self> {
        let adapter = request_adapter()?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        let pivots = PIECES.map(|p| pipeline(&device, shader::source(H, p, Output::Pivots)));
        let counts = PIECES.map(|p| pipeline(&device, shader::source(H, p, Output::Count)));
        Some(Self {
            device,
            queue,
            pivots,
            counts,
        })
    }

    /// `jade_nav::movegen::placements` for every board, in one dispatch.
    ///
    /// # Panics
    ///
    /// If the device fails to map the result buffer.
    #[must_use]
    pub fn placements_batch(&self, boards: &[Board<H>], piece: Piece) -> Vec<[Board<H>; 4]> {
        self.dispatch(&self.pivots[piece as usize], boards, 32, |bytes| {
            bytes
                .as_chunks::<32>()
                .0
                .iter()
                .map(|board| {
                    let words = board.as_chunks::<8>().0;
                    std::array::from_fn(|rot| Board::from_bits(u64::from_le_bytes(words[rot])))
                })
                .collect()
        })
    }

    /// The number of distinct placements over all boards: the last ply of perft.
    ///
    /// Placements with the same cells count once.
    ///
    /// # Panics
    ///
    /// If the device fails to map the result buffer.
    #[must_use]
    pub fn leaves(&self, boards: &[Board<H>], piece: Piece) -> u64 {
        self.dispatch(&self.counts[piece as usize], boards, 4, |bytes| {
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&c| u64::from(u32::from_le_bytes(c)))
                .sum()
        })
    }

    /// Runs `pipeline` with one thread per board, then reads `stride` bytes per board.
    fn dispatch<R>(
        &self,
        pipeline: &wgpu::ComputePipeline,
        boards: &[Board<H>],
        stride: usize,
        read: impl FnOnce(&[u8]) -> R,
    ) -> R {
        if boards.is_empty() {
            return read(&[]);
        }
        let input: Vec<u8> = boards.iter().flat_map(|b| b.bits().to_le_bytes()).collect();
        let size = (boards.len() * stride) as u64;
        let input = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: &input,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });

        // Wide batches spill into y, because one dimension holds at most 65,535 workgroups.
        let groups = u32::try_from(boards.len().div_ceil(shader::WORKGROUP as usize))
            .expect("batch fits in u32 workgroups");
        let x = groups.min(self.device.limits().max_compute_workgroups_per_dimension);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(x, groups.div_ceil(x), 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, size);
        self.queue.submit([encoder.finish()]);

        readback.map_async(wgpu::MapMode::Read, .., |r| {
            r.expect("readback buffer maps");
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device finishes the dispatch");
        read(&readback.get_mapped_range(..).expect("readback is mapped"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jade_core::piece::MASK;
    use jade_core::piece::PIVOT;
    use jade_nav::movegen::placements;

    #[test]
    fn hardware_adapter_is_reported_or_skipped() {
        let Some(adapter) = request_adapter() else {
            eprintln!("no hardware GPU adapter found, test skipped");
            return;
        };
        println!("{:?}", adapter.get_info());
    }

    /// Distinct cell sets of one board's placements, by listing every placement.
    fn distinct_cells<const H: usize>(placed: &[Board<H>; 4], piece: Piece) -> u64 {
        let p = piece as usize;
        let mut cells = std::collections::BTreeSet::new();
        for (rot, placed) in placed.iter().enumerate() {
            let (px, py) = PIVOT[p][rot];
            let shift = usize::from(py.unsigned_abs()) * 10 + usize::from(px.unsigned_abs());
            let mut bits = placed.bits();
            while bits != 0 {
                cells.insert(MASK[p][rot] << (bits.trailing_zeros() as usize - shift));
                bits &= bits - 1;
            }
        }
        cells.len() as u64
    }

    /// Deterministic boards: an xorshift stream, with the top rows cleared at random.
    fn boards<const H: usize>(count: usize) -> Vec<Board<H>> {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        (0..count)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let rows = (state >> 60) as usize % (H + 1);
                Board::from_bits(state & ((1 << (10 * rows)) - 1) & ((1 << (10 * H)) - 1))
            })
            .chain([Board::empty()])
            .collect()
    }

    fn matches_cpu<const H: usize>() {
        let Some(gpu) = Gpu::<H>::new() else {
            eprintln!("no hardware GPU adapter found, test skipped");
            return;
        };
        let boards = boards::<H>(5000);
        for piece in PIECES {
            let batch = gpu.placements_batch(&boards, piece);
            for (board, got) in boards.iter().zip(&batch) {
                assert_eq!(*got, placements(*board, piece), "H={H} {piece:?} {board:?}");
            }
            let cells: u64 = boards
                .iter()
                .map(|&b| distinct_cells(&placements(b, piece), piece))
                .sum();
            assert_eq!(gpu.leaves(&boards, piece), cells, "H={H} {piece:?}");
        }
    }

    #[test]
    fn placements_batch_matches_cpu() {
        matches_cpu::<4>();
        matches_cpu::<6>();
    }
}

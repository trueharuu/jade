# GPU movegen

## Objective

Run `placements` on the GPU for a large batch of boards in one dispatch.
The GPU returns the same placements as the CPU movegen, board by board.
The goal is the throughput of perft: 100M nodes/s single-threaded territory is the CPU goal, and the GPU must beat it in batch.

## Current behaviour

- `placements_x4::<H>` runs the search on four boards with `Simd<u64, 4>` lanes. See `docs/movegen-simd-batch.md`.
- `placements::<H>` runs one board. Both use the same generic helpers in `crates/jade_nav/src/movegen.rs`.
- Perft runs on the CPU only. `--parallel` splits work across rayon threads.
- No GPU code exists in the repository.
- The WSL GPU path is present: `/dev/dxg` and the Intel driver under `/usr/lib/wsl/drivers`. No Vulkan loader or Mesa driver is installed, so wgpu finds no adapter.

## Proposed behaviour

A new crate `crates/jade_gpu` exposes:

```rust
pub fn placements_batch<const H: usize>(boards: &[Board<H>], piece: Piece) -> Vec<[[Board<H>; 4]; 4]>
```

It returns the same value as `boards.iter().map(|b| placements(b, piece))`, as a batch.

The first version does only `placements`. Perft still counts on the CPU.
Later steps move leaf counting and child generation to the device (see Alternatives).

## Design

### Language and API: decision needed

WGSL has no 64-bit integer type. A `u64` board needs two `u32` words, or a lane type made of two `u32` halves.
This choice decides the whole backend:

| Option                                           | Stack                    | u64             | Portability       | Cost                                |
| ------------------------------------------------ | ------------------------ | --------------- | ----------------- | ----------------------------------- |
| A. CUDA through a Rust binding                   | CUDA kernel, NVIDIA only | native `u64`    | NVIDIA only       | new dependency and a CUDA toolkit   |
| B. wgpu with WGSL                                | Vulkan, Metal, DX12      | two `u32` words | any GPU           | every 64-bit op becomes a word pair |
| C. Vulkan compute with `GL_ARB_gpu_shader_int64` | Vulkan, GLSL             | native `u64`    | most desktop GPUs | extension support varies            |

Decision: B, wgpu with WGSL. The repository must run without NVIDIA hardware.
Option B keeps the bit layout exactly, but splits each word in two.
Option A would keep `u64` but tie the code to one vendor. It is rejected.

### Memory layout

- Input: one `u64` per board, packed as `[lo, hi]` `u32` pairs for B.
- Output: four rotations times four `u64` boards per input board, as `[u32; 32]` per board for B.
- Boards live in one storage buffer. One dispatch covers the whole batch.

### Kernel shape

- One thread per board. Each thread runs the same algorithm as `lanes::<H, 1, P>`.
- The piece is a specialisation constant. One pipeline per piece, per height.
- Kick tables and masks are constant arrays in the shader. They come from `jade_core` through code generation, not by hand.
- The fixpoint loop runs until the thread's frontier is empty. Threads in a warp finish at different times. This is the main risk.

### Rust side

- `wgpu` is the only new dependency for B. It replaces nothing in the CPU path.
- The crate builds without a GPU. Tests skip when no adapter exists.
- Keep `jade_nav` free of GPU code. `jade_gpu` depends on `jade_core` and `jade_nav`.

## Alternatives

- **Batch on the CPU first.** `placements_x4` already gives four boards per call. Measure the CPU batch before committing to a GPU.
- **CPU-side reference only.** The GPU result must match `movegen::placements` exactly. The CPU stays the reference, as AGENTS.md requires.
- **Device-side perft.** Later: one thread per placement locks the piece, clears rows, and labels the child board. Nothing returns to the CPU until the leaf count. Fusion reports this as its last stage.
- **Dead ends, from fusion's notes.** Perft transposition tables gave a 1.01x repeat rate. Reusing the parent's reach set was 3x slower. Kogge-Stone sweeps on the CPU were 1.8x slower. Avoid these on the device too, unless new data changes the result.

## Risks

- **No GPU here.** This machine has no GPU device. Shader code can be written and type-checked, but not run. Measurement needs another machine.
- **Divergence.** Threads run different numbers of passes. The slowest thread in a warp sets the time.
- **Word-pair cost.** Option B doubles the shift and mask work. The gain must beat that cost.
- **Mismatch.** A GPU result that differs from the CPU is a bug in the shader or the layout. Test every board.
- **Dispatch overhead.** Small batches lose to the CPU. Find the batch size where the GPU wins.

## Tests

- Unit test: `placements_batch` equals `placements` for every board in a fixed set, for every piece, at H=4 and H=6. Skip when no adapter exists.
- Soak: compare 50,000 random boards with the CPU result, as in the existing soak.
- Perft: when device perft exists, H=4 `IOLJSZT` must give 1,989,861 and H=6 `TIJLOSZ` must give 376,113,263.
- Measure: boards per second and nodes per second, on one machine, against the CPU batch and the CPU serial path.

## Steps

1. Choose the backend. Done: B (wgpu with WGSL).
2. Add `crates/jade_gpu` with a device check and a no-op dispatch. Test that the adapter is found when present.
3. Port `lanes::<H, 1, P>` to a WGSL or CUDA kernel for one piece (T). Keep the same kick order and the same masks.
4. Add `placements_batch` and the equality test for T at H=4.
5. Extend to all pieces and H=6.
6. Measure batch throughput against the CPU batch. Keep the backend only if it wins.
7. Plan device-side leaf counting in a separate document before any code.

## Status

- Plan written. No code yet.
- Blocked on userspace only: the WSL GPU path exists, but no Vulkan loader or Mesa D3D12 (dzn) driver is installed. `vulkan-dzn` is installed and loads. Device creation fails: `ID3D12DeviceFactory::CreateDevice failed`. The `MESA_D3D12_DEFAULT_ADAPTER_NAME` override did not help. Cause not found.
- Backend decided: B, wgpu with WGSL. Step 1 done.
- Step 2 done: `crates/jade_gpu` probes for a hardware wgpu adapter. Software adapters are rejected. The test skips when none exists. In WSL it skips, because the only adapter is llvmpipe.
- On native Windows the probe finds Intel(R) UHD Graphics: integrated, Vulkan backend, subgroup size 8 to 32.
- Steps 3 to 5 done. `jade_gpu::shader` writes one WGSL kernel per piece and height. All masks and kicks are literals from `jade_core`.
- `Gpu::placements_batch` replaces the free function above. It returns `Vec<[Board<H>; 4]>`, one entry per board, as `placements` does.
- The equality test passes on the Intel UHD adapter: 5,001 boards, all pieces, H=4 and H=6.
- `Gpu<H>` compiles the seven pipelines once, in `new`.
- Step 6 measured with `cargo run -q --release -p jade_gpu --example throughput`. Same laptop, Intel UHD, best of three runs.
- Input: the first `TIJLOSZ` perft frontier with at least 2^20 boards, cut to 2^20. Every piece runs on the same boards.
- GPU time is end to end: upload, dispatch and readback. Wall-clock varies about 30%.

Millions of boards per second, H=6:

| Piece | CPU serial | CPU x4 | GPU, batch 2^17 | GPU, batch 2^20 |
|---|---|---|---|---|
| T | 0.96 | 1.89 | 12.1 | 15.6 |
| I | 0.78 | 1.97 | 17.2 | 16.8 |
| J | 0.68 | 1.97 | 20.8 | 19.8 |
| L | 0.80 | 2.04 | 16.9 | 20.3 |
| O | 39.8 | 53.4 | 24.5 | 21.9 |
| S | 0.90 | 2.33 | 16.7 | 20.9 |
| Z | 0.90 | 2.44 | 15.9 | 18.6 |

H=4 gives the same picture: T is 3.50 on CPU x4 and 18.7 on the GPU at batch 2^20.

- Result: the GPU wins by 5 to 10 times for every piece except O. Keep the backend.
- O has no kicks, so the CPU is faster. Use the CPU for O.
- Batches of 2^14 are 1.5 to 2 times slower than 2^17. The GPU needs large batches.
- Assumption, not measured: GPU time is about 50 ms per 2^20 boards for every piece, so transfer or allocation may set the limit, not the kernel. Check with timestamp queries before tuning the kernel.
- Perft moved to `crates/jade_perft`. `--gpu` runs a hybrid: the GPU generates placements in batches of 2^18 boards. The CPU dedups cells, locks pieces, clears rows and counts. O stays on the CPU.
- Hybrid perft counts match: H=4 `TIJLOSZ` 1,750,926, H=4 `IOLJSZT` 1,989,861, H=6 `TIJLOSZ` 376,113,263.

H=6 `TIJLOSZ`, same laptop, one run each:

| Mode | Time | Nodes/s |
|---|---|---|
| serial | 22.8 s | 18.7M |
| `--gpu` | 10.8 s, 12.6 s | 39.4M, 33.8M |
| `--parallel` | 7.5 s | 57.1M |

- The hybrid is about 2 times faster than serial. It is slower than `--parallel`, and it uses one CPU thread.
- Step 7 done: see `docs/perft-gpu-leaves.md`. Leaf counting on the GPU gives 108M to 124M nodes/s at H=6.

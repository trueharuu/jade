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
- Next: run the probe on Windows to see the real adapter.

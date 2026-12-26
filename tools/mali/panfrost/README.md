<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# yakogl-mali-panfrost

A user-space runner over the panfrost kernel driver's uAPI, for the
job-manager Malis under Linux: the Mali-G31 (Bifrost, arch 7) of the Orange
Pi Zero 2W. It stands beside `tools/mali/panthor/`, which does the same for
the CSF Malis over panthor. Item 10 of section 7 of
`docs/notes/pre-study-orange-pi-zero-2w.md`: on Linux first, a defect is
either in what this tree builds or in the kernel side, and the runner tells
the two apart. It never ships in an image.

## Licence and sources

panfrost is GPL-2.0 only. Its sources are read for facts and cited by file
and line; no code of it is here. The structures and ioctl numbers in
`src/uapi.rs` are written from Mesa 26.2.1's
`include/drm-uapi/panfrost_drm.h` (MIT), the file
`third_party/mesa-26.2.1/include/drm-uapi/panfrost_drm.h` vendors. The job
descriptors in `src/job.rs` are hand-packed from Mesa 26.2.1's
`src/panfrost/genxml/v7.xml` (MIT), read from the release tarball named in
`third_party/mesa-26.2.1/UPSTREAM`; no generator output is committed.
`pf_tri`'s frame is packed with the generated v7 packers of
`src/mali/genxml/v7.rs`, and its shader programs are Mesa 26.2.1's
compiler output for the two programs `tri/pf_tri.*`, embedded as bytes
with their provenance (`src/tri_shaders.rs`). The `tri/*.bundle` files are
yakogl's own compiler output (`src/shaderc/online/mali/snir/
bifrost_tri_tests.rs` writes them).

## Files

| File | What it is |
| --- | --- |
| `src/uapi.rs` | the panfrost ioctls and structures, and the DRM core ones the crate calls |
| `src/dev.rs` | the device (open, GET_PARAM), buffers (CREATE_BO, MMAP_BO, GET_BO_OFFSET, MADVISE, WAIT_BO), syncobjs, SUBMIT |
| `src/job.rs` | the v7 Job Header and Write Value job, packed by hand with each field's `v7.xml` line |
| `src/bin/pf_probe.rs` | the board probe (below) |
| `src/osal.rs` | the library's development OSAL over panfrost (`OsalOps`): buffers, the two-chain kick (`OsalMaliJobKick`), the GPU, thread and heap queries |
| `src/frame.rs` | the job-manager frame parts: a descriptor buffer layout, the job chain (`pan_jc_add_job`), the tiler heap and context, the framebuffer descriptor for one linear RGBA8 target, the fragment job, exception names, the host dump for `pf_decode` |
| `src/tri.rs` | `pf_tri`'s frame (one IDVS draw) built from a shader bundle, and its expected pictures |
| `src/tri_shaders.rs`, `tri/pf_tri.vert`, `tri/pf_tri.frag` | the shader programs as Mesa compiles them, and their GLSL |
| `src/bundle.rs` | the shader bundle: a program's bytes and the shader facts the descriptors take; its format; Mesa's programs as one |
| `tri/pf_tri.bundle`, `tri/pf_mix.bundle`, `tri/pf_mix.vert`, `tri/pf_mix.frag` | yakogl's compile of `tri/pf_tri.*` and of a second pair (below) |
| `src/tri_mesa_tests.rs`, `src/tri_mesa_consts.rs` | tests: each of `pf_tri`'s descriptors against Mesa's bytes for the same draw |
| `src/bin/pf_tri.rs` | the triangle (below) |
| `pf_decode.c`, `tri_ref.sh`, `tri_ref.py`, `tri/tri_ref.allow` | Mesa's pandecode over `pf_tri`'s frame, compared with Mesa's own frame (below) |
| `uapi_pins.c`, `uapi_pins.sh`, `uapi_pins.expected` | the C compiler's sizes, offsets, ioctl numbers and constants for the header, which the `uapi` tests compare with |
| `job_ref.c`, `job_ref.sh`, `job_ref.expected` | Mesa's own packer for the `job` tests' cases, which those tests compare with |
| `src/jm_walk.rs`, `src/bin/jm_ref_cut.rs` | the v7 job-chain walker that prints a frame as `path: value` lines, and the tool that cuts Mesa's dumped memory into an excerpt |
| `src/kick_dump.rs` | `PF_KICK_DUMP`: a kick's frame walked and its bytes in hex as it is submitted, by the OSAL and the mock (`pf_gltest`, below) |
| `jm_ref.sh`, `jm_ref/` | the arch-7 builder (`src/mali/jm/`) against Mesa's own G31 frames: the scenes (`scenes.txt`, the shaders they draw), Mesa's excerpts (`<scene>.mem`) and the named differences (`<scene>.allow`, `common.allow`) |
| `src/gl_tri.rs`, `src/bin/pf_gl.rs`, `tests/gl_tri.rs`, `tests/gl_cells.rs` | the GL triangle and the four dEQP-sized grids through the library (below), and their host tests over a G31 mock OSAL |
| `src/mock_g31.rs` | the G31 mock OSAL: answers as the board's panfrost does and keeps every buffer and kick (the host tests' and `pf_gltest --mock`'s) |
| `src/gl_scene.rs`, `tests/gl_ref.rs`, `jm_ref/gl/` | every jm_ref scene drawn through EGL and GL on the mock and walked against Mesa's excerpt; the GL path's own scenes |
| `src/bin/pf_gltest.rs`, `tests/gltest_mock.rs` | gl_test on the G31 (below), and its host run on the mock |
| `tests/jm_tri.rs`, `tests/jm_ref.rs`, `tests/jm_programs.rs` | `pf_tri`'s frame rebuilt through `jm/` to its bytes; every scene built through `jm/` and compared field by field with Mesa's; the program records the scenes draw |
| `internal_ref.py` | Mesa's frame shaders for the G31 (the colour, depth, stencil and depth/stencil preloads) drawn on the shim, cut into `tools/mali/testdata/v7/internal/` (NIR, the three BIR prints, the code), which the product's own build of them is held to (`src/shaderc/online/mali/snir/preload_bifrost_tests.rs`) |

## Addresses are the kernel's

panthor gives user space a VM and a bind at an address of its choosing;
panfrost does not. It has one GPU address space per open file and no bind:
CREATE_BO maps the whole buffer at an address the kernel picks and returns
(`panfrost_drm.h:156-163`; Linux v6.18 `panfrost_drv.c:145-147`,
`panfrost_gem.c:148-182`), inside `[32 MiB, 4 GiB)`
(`panfrost_mmu.c:746`; Mesa 26.2.1 `src/panfrost/lib/kmod/panfrost_kmod.c:505-519`).
Mesa's kmod refuses any caller-chosen address (`panfrost_kmod.c:521-621`).
An executable buffer (no NOEXEC) is aligned to its own size so that it never
crosses a 16 MiB boundary, and kept off a 4 GiB boundary
(`panfrost_gem.c:168-177`, `panfrost_mmu.c:697-717`).

This crate builds that in: a `GpuAddr` comes only from a live `Bo`
(`Bo::gpu`, `Bo::at`), SUBMIT's job-chain address is a `GpuAddr`, and the
chain's buffers are listed by `Bo`. A descriptor that holds an address is
therefore packed after the buffer it points at exists.

What the Mali back end and its OSAL assume today, and what a panfrost OSAL
needs instead:

- **Descriptors already follow allocation.** `src/mali` builds every block at
  the address `gpu_alloc` returned: `Arena::new(label, base, mem)`
  (`src/mali/arena.rs:98`) over each buffer (`src/mali/backend.rs:1410-1421`).
  Nothing in `src/mali` chooses an address, so the back end needs no change
  for that.
- **The tiler heap.** `OsalMaliHeap` is panthor's heap: a heap context the
  kernel made, its first chunk and the chunk size
  (`src/core/osal/mali.rs:99-109`). The back end refuses a heap context of 0
  (`src/mali/backend.rs:1377-1386`), names the first chunk in the context's
  heap descriptor (`src/mali/backend.rs:1425-1427`, `src/mali/frame.rs:494`)
  and runs `HEAP_SET` from the context (`src/mali/backend.rs:1439`,
  `src/mali/frame.rs:428-440`). On panfrost the heap is one HEAP buffer the
  OSAL creates (`BoKind::Heap`: kernel address, pages allocated on GPU
  faults, no CPU mapping) and the frame's tiler heap descriptor names its
  start and end. The heap query needs a job-manager form (start, size) and
  the arch-7 frame builder reads that one; there is no `HEAP_SET`.
- **The kick.** `OsalMaliKick` is one command stream
  (`src/core/osal/mali.rs:111-122`). A job-manager kick is up to two chain
  heads, the vertex/tiler chain (requirements 0, job slot 1) and the
  fragment chain (`PANFROST_JD_REQ_FS`, slot 0) (Linux v6.18
  `panfrost_job.c:106-113`), and SUBMIT takes the handles of every buffer
  the chains reference: the kernel keeps those alive for the job and puts
  the job's fence on them (`panfrost_drv.c:163-200`, `panfrost_job.c:287-295`
  and `:326`). The OSAL can list its live buffers itself (the panthor OSAL
  keeps them in one map, `tools/mali/panthor/src/osal.rs:63`), so the kick
  carries the two heads.
- **Below 4 GiB.** The back end's host-test mock hands out addresses from
  `0x40_0000_0000` and a heap above that (`src/mali/backend_tests.rs:26-32`).
  A v7 mock hands out addresses below 4 GiB, as panfrost does; otherwise a
  v7 field that keeps only 32 bits passes the tests and fails on the board.
  The blend shader check that a blend program and the fragment program share
  their upper 32 bits (`src/mali/frame.rs:4025`) always holds under panfrost
  and stays as it is.
- **Code buffers.** `OSAL_MEM_GPU_EXEC` maps to a buffer without NOEXEC
  (`BoKind::Code`). The kernel's alignment keeps one such buffer inside one
  16 MiB window; a program must not span two buffers.

The panthor tools that do choose addresses, and so do not carry over as
they are: the runner's bump allocator and `Bo::new_at`
(`tools/mali/panthor/src/dev.rs:363-420`, `:540-563`); `panthor-replay`,
which binds a trace's buffers at the trace's own addresses
(`tools/mali/panthor/src/bin/panthor-replay.rs:276`), where a panfrost
replay relocates every pointer instead; and the OSAL's `map_phys`, which
binds a window of a buffer a second time at a fresh address
(`tools/mali/panthor/src/osal.rs:20`, `tools/mali/panthor/src/dev.rs:596-620`).
Under panfrost a buffer has one address per open file, so a window is the
owning buffer's address plus the offset, with no second mapping: the
panfrost OSAL's `map_phys` (`src/osal.rs`) gives that address and the
buffer's own CPU mapping, and keeps the buffer open until its last window
is freed (an EGL window surface or an EGLImage of a native buffer).

## The uAPI version

`Device::open` requires panfrost 1.1 or later: 1.1 added the NOEXEC and HEAP
flags (Linux v6.18 `panfrost_drv.c:695-697`), which every CREATE_BO here
passes; Mesa requires the same (`panfrost_kmod.c:261-265`). Mesa 26.2.1's
header is newer than Linux v6.18's: its `drm_panfrost_submit` ends with
`jm_ctx_handle` and `pad`, so its SUBMIT number encodes 48 bytes where v6.18's
encodes 40. The DRM core takes the size from the caller's number and copies
or zero-fills to the driver's (Linux v6.18 `drm_ioctl.c:854-892`), and
`jm_ctx_handle` 0 is the default context, so the 48-byte SUBMIT works on
both. A parameter the kernel does not know answers EINVAL
(`panfrost_drv.c:112-113`); `Device::param` returns it as absent.

## pf_probe

```
pf_probe [render node]
```

Without an argument it opens `YAKOGL_MALI_DEV` if set, else the first of
`/dev/dri/renderD128` to `renderD135` that panfrost drives. It prints:

1. its build (`git describe`) and the driver's name and version;
2. every GET_PARAM of the header, by number and name, or `absent (EINVAL)`;
   then Mesa's GPU id (`GPU_PROD_ID << 16 | GPU_REVISION`) and its bits 31:28
   (the arch, for every id but the Midgard ones);
3. a job buffer and a target buffer (NOEXEC) and a heap buffer (HEAP and
   NOEXEC): each one's handle, size, flags and the address the kernel
   chose, with GET_BO_OFFSET beside it (a difference is a failure);
   MADVISE WILLNEED on the two mapped buffers and its `retained`;
4. one Write Value job (Immediate 64) packed at the job buffer's address,
   writing a 64-bit value at `target + 0x100`, which holds the value's
   complement before the run; its bytes in hex;
5. the SUBMIT (requirements 0, both buffers, an out syncobj), the syncobj
   wait and WAIT_BO on the target (5 s each), the job header's exception
   status and first incomplete task as the GPU left them, and the target's
   value.

The last line is `pf_probe: PASS` when the target holds the value and both
waits finished, else `pf_probe: FAIL (<reasons>)`. Exit status: 0 pass,
1 fail, 2 when the device could not be opened or a call up to the SUBMIT
failed (`pf_probe: cannot run: ...`).

### Build for the board

The board has no tool chain, so the binary is static. The musl target
links with the Rust tool chain's own `rust-lld`; no cross gcc is needed:

```
rustup target add aarch64-unknown-linux-musl
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo build -p yakogl-mali-panfrost --release --target aarch64-unknown-linux-musl \
  --bin pf_probe --bin pf_tri --bin pf_gl
```

(`pf_gltest` links gl_test.c and is built with the cross gcc, below.)

The binaries are `target/aarch64-unknown-linux-musl/release/pf_probe` and
`pf_tri` under the cargo target directory.

### Run on the board

Copy the binary to the board and run it as a user that may open the render
node (root, or a member of the node's group):

```
scp target/aarch64-unknown-linux-musl/release/pf_probe <user>@<board>:/tmp/
ssh <user>@<board> /tmp/pf_probe
```

A failed job also shows in the kernel log (`dmesg`), which the probe does
not read.

## pf_tri

```
pf_tri [--shaders BUNDLE] [--out DIR] [render node]
pf_tri [--shaders BUNDLE] --dump FILE
```

One triangle (red, green and blue corners) on a 64x64 RGBA8 target cleared
to `40 80 c0 00`, with Mesa's frame for the same draw on the G31: the
vertex/tiler chain is one Indexed Vertex (IDVS) job, the fragment chain one
Fragment job, submitted in that order (requirements 0, then
`PANFROST_JD_REQ_FS` waiting on the first one's syncobj). The target is
linear, not AFBC (the G31 has none) and not u-interleaved tiled as Mesa's
texture is: the CPU reads a linear target back row by row, so the check
needs no detiling code that could itself be wrong. The node is opened as
`pf_probe` opens it.

It prints the four buffers (descriptors, code, target, 128 MiB tiler heap)
and the address the kernel chose for each, every descriptor's address, the
syncobj waits and WAIT_BO (5 s each), each job's header after the run
(exception status with its name, first incomplete task, fault pointer, the
32 bytes), the target's first 64 bytes (`ee` is the sentinel it held
before the frame: a fragment job that never wrote shows as `ee`), the
centre pixel (32,32) and the corners (0,0) and (63,63) against the
expected ones, the coverage (pixels with alpha 255; the expected range
counts the few pixel centres within 1/32 pixel of an edge as either way)
and the first 16 pixels that differ. It writes `DIR/pf_tri.rgba` (the
target, row 0 first, row 0 being window y 0), `DIR/pf_tri.ppm` (the same,
flipped so GL's origin is at the bottom) and `DIR/pf_tri.txt` (the printed
summary); with `--shaders`, `DIR/pf_tri-<name>.*`. The last line is `pf_tri: PASS` when both jobs ended DONE and the
target is the expected picture (covered pixels within 3 of the
interpolated colour, F16 varyings and dithering; every other pixel the
clear colour exactly), else `pf_tri: FAIL (<reasons>)`. Exit status as
`pf_probe`'s.

The kernel's lines for a failed job, in `dmesg` (Linux v6.18):

- `js fault, js=<slot>, status=<name>, head=0x..., tail=0x...`
  (`panfrost_job.c:445`): a job ended in a fault; slot 1 is the
  vertex/tiler chain, slot 0 the fragment chain.
- `gpu sched timeout, js=<slot>, config=0x..., status=0x..., head=0x...,
  tail=0x..., sched_job=...` (`panfrost_job.c:776`): a chain did not finish.
- `Unhandled Page fault in AS<n> at VA 0x...` (`panfrost_mmu.c:851`): a GPU
  address outside every buffer; compare the VA with the addresses
  `pf_tri` printed.
- `GPU Fault 0x... (<name>) at 0x...` (`panfrost_gpu.c:39`).

`--dump FILE` needs no GPU: it packs the frame at fixed host addresses
and writes it for `pf_decode`.

### Shader bundles

Without `--shaders` the programs are Mesa's (`src/tri_shaders.rs`,
`Bundle::mesa_tri`). `--shaders BUNDLE` draws with a bundle's programs
instead: every shader fact a descriptor takes (register count, preloads,
the varying program's offset, push uniform words, sysvals, uniform buffer
count, attributes, the varying layout of both stages, message preloads,
waits, the fragment flags behind early-ZS and forward pixel kill, the
blend's register type) is read from the bundle, and the frame refuses by
name what it does not build (a texture, a user uniform, thread storage, a
depth or stencil write, an attribute other than `pos` and `col`). The
bundle's name picks the expected picture. The format is in
`src/bundle.rs`: text, one fact per line, the first line
`yakogl-mali-shader-bundle 1`, the last `end`.

The bundles are written on the host by yakogl's arch-7 compile from the
GLSL in `tri/`:

```
YAKOGL_PF_BUNDLE_UPDATE=1 cargo test -p yakogl-shaderc-mali --no-default-features \
  --features host-test,gpu-mali,shaderc-online,no-shader-table --lib bifrost_tri
```

Without the variable the test fails when a committed bundle is not the
compile's output. The same tests hold the compile's bytes to Mesa's for
both pairs.

- `pf_tri`: `tri/pf_tri.*`, `gl_FragColor = v_col`. Its bundle is Mesa's
  program, byte for byte and fact for fact (`bundle.rs`'s and
  `tri_mesa_tests.rs`'s tests): `pf_tri --shaders tri/pf_tri.bundle` builds
  the very frame `pf_tri` does.
- `pf_mix`: `tri/pf_mix.*`, a vec3 and a float varying (`col.bgr`,
  `col.g`) which the compile packs into one three-component slot, and a
  fragment shader of a few ALU operations: red `1 - B`, green `G/2 + 1/4`,
  blue `R + G/2`, alpha 1. The corners become (1, 1/4, 1), (1, 3/4, 1/2)
  and (0, 1/4, 0) (magenta, a light orange, a dark green); the picture is
  the triangle shaded so, the same coverage as `pf_tri`'s.

### The frame, against Mesa's

Mesa 26.2.1's gallium driver builds a draw on arch 7 so
(`src/gallium/drivers/panfrost/pan_jm.c`, `src/panfrost/lib/pan_desc.c`):

- `GENX(jm_launch_draw)` (`pan_jm.c:951-1027`): an IDVS vertex shader gets
  one `INDEXED_VERTEX_JOB` with its invocation (`:963-977`), primitive and
  fragment draw (`jm_emit_tiler_job`, `:845-874`; `jm_emit_primitive`,
  `:693-765`; `jm_emit_tiler_draw`, `:514-687`) and vertex draw
  (`jm_emit_vertex_draw`, `:477-489`), added to the vertex/tiler chain
  (`:1014-1021`; `pan_jc_add_job`, `src/panfrost/lib/pan_jc.h:138-212`).
- The tiler heap and context (`jm_emit_tiler_desc`, `pan_jm.c:412-458`)
  over the device's 128 MiB heap (`pan_device.c:101-102`).
- The framebuffer descriptor (`GENX(pan_emit_fbd)`, `pan_desc.c:1369-1514`)
  and the fragment job (`GENX(jm_emit_fragment_job)`, `pan_jm.c:280-297`).
- `GENX(jm_submit_batch)` (`pan_jm.c:190-230`): the two chains, one SUBMIT
  each.

`src/frame.rs` builds the chain, the tiler context and the framebuffer in
separate functions; `src/tri.rs` puts the draw together. Two host checks
hold it to Mesa's:

- `cargo test -p yakogl-mali-panfrost` (`src/tri_mesa_tests.rs`): every
  descriptor, unpacked with the v7 packer, against Mesa's bytes for the
  same program, with only the addresses and the differences below put in
  Mesa's place.
- `tools/mali/panfrost/tri_ref.sh <shim work dir> [out dir] [bundle]`:
  Mesa's reference draw on the drm-shim's G31 (`tools/mali/drm_shim_ref.sh run
  --gpu g31`, in a tree its `build` form made), `pf_decode` (Mesa's
  pandecode and Bifrost disassembler, built against that tree) over
  `pf_tri --dump`, and `tri_ref.py`, which compares the two decodes line by
  line after taking out the addresses and accepts only the differences
  `tri/tri_ref.allow` names. Its last line is `tri_ref: PASS` or
  `tri_ref: FAIL`; a missing or unbuilt tree prints `tri_ref: MISSING` and
  exits 3. With a bundle name (`pf_tri`, `pf_mix`) Mesa draws
  `tri/<bundle>.vert` and `.frag` and `pf_tri` the bundle's programs, so
  the comparison covers the compile's bytes (disassembled) and shader facts
  too. `python3 -I tools/mali/panfrost/tri_ref.py --selftest` checks the
  comparer.

What differs, each a rule of `tri/tri_ref.allow` and a replaced field in
`src/tri_mesa_tests.rs`: Mesa draws six vertices (`gl_ref.py`), `pf_tri`
three; Mesa's vertex data sits in its upload buffer (the attribute buffer
runs to that buffer's end, the second record's offset is 32); Mesa's
texture has a CRC buffer, so its framebuffer has the ZS/CRC extension and
tag 3; Mesa's target is u-interleaved tiled; the clear colours.

## pf_gl

```
pf_gl [--pf-tri | --cells]
```

A GL program on the G31 through the library alone: EGL and the GL calls,
the back end's arch-7 path (`src/mali/backend_jm.rs`, the frame of
`src/mali/jm/`), the programs compiled for the G31 by our Bifrost compile
at their link (feature `mali-bifrost`) and this crate's OSAL. No
Mesa. The default is tools/mali/panthor's `panthor-gl` default program:
a 64x64 FBO cleared blue, two red triangles over the left half,
`glReadPixels`; it expects red 2048, blue 2048, other 0, misplaced 0.
`--pf-tri` draws `pf_tri`'s scene (its shaders, vertices, colours and
clear) through GL and holds the read-back to `pf_tri`'s verdict. `--cells`
draws four indexed grids of 127x127 vertices, one a quarter of the
target, each its own colour, as a dEQP-GLES2 texture.vertex case draws
its cells: their vertex and index data spend the frame's data pool after
two of them, so the back end submits the frame and draws the other two in
a second one that starts from the first's image (`src/mali/backend_jm.rs`
`add_draw`). It expects every pixel its quarter's colour. The node
is `YAKOGL_MALI_DEV`, else `/dev/dri/renderD128`. The last line is
`pf_gl: <what>: PASS`, `FAIL` or `ERROR <why>`; exit 0 on PASS.

It is built as `pf_probe` is (above). `cargo test --test gl_tri` runs
both programs over a mock OSAL that answers as the G31 does and holds the
frame of `pf_tri`'s scene to the frame `jm/` builds from Mesa's programs
(`tests/jm_programs.rs`), byte for byte: the descriptors, the kick and
the program bytes. `cargo test --test gl_ref` draws every scene of
`jm_ref/scenes.txt` and `jm_ref/gl/scenes.txt` through GL the same way
(`src/gl_scene.rs`, gl_ref.py's calls) and walks the frame against
Mesa's excerpt, with the scene's allow rules; a scene the path refuses
is listed in the test with its whole reason. Under `--features
report-es2` the tests load `jm_ref/es2.allow` and `jm_ref/gl/es2.allow`
too, which name what an ES 2.0 context samples otherwise than Mesa's ES 3
context (a cube map is not seamless), and leave out the GL scenes whose
calls ES 2.0 does not have (`NOT_DRIVEN_ES2` in `tests/gl_ref.rs`).
`cargo test --test gl_cells` runs `--cells` on the mock and checks the two
kicks.

## pf_gltest

```
pf_gltest [--mock] [--set | --sweep | <case>...] [--timeout S] [--max-wedged N]
pf_gltest [--mock] --one <case>
```

gl_test (`driver/tools/pvrlab/gl_test.c`, the GL suite every board
runs) on the G31 through the library and this crate's OSAL:
tools/mali/panthor's `panthor-gltest` for the job manager, with its
arguments, verdicts (`PASS`, `FAIL`, `REFUSED`, `SKIP`, `NO-CASE`,
`FAULT`, `HANG`, `NOT-STARTED`), lines, closing table and refusal
histogram. Each case runs in a `--one` child of its own; a case's
`result` line reads

```
pf_gltest: result case C run_rc R case_rc X draws_refused N work_lost L job_faults F first_bad B got 0x.. want 0x..
```

`job_faults` replaces panthor's group and VM states: panfrost reports a
faulted job only in the kernel log and signals its syncobj all the same,
so the OSAL reads the Job Header of every job of each completed kick and
counts the ones whose exception status is not DONE (as Mesa's
`PAN_MESA_DEBUG=sync` does, `pandecode_abort_on_fault`); the first one is
printed as `pf_gltest: job fault: ...`, and a case with any is a FAULT.
The node is `YAKOGL_MALI_DEV`, else `/dev/dri/renderD128`.

`PF_KICK_DUMP=all` (or `PF_KICK_DUMP=14,15`, the OSAL's kick numbers
from 1, as a `job fault: kick N` line names them) prints each such kick's
frame as it is submitted (`src/kick_dump.rs`): the chains walked by
`src/jm_walk.rs`, then every byte the walk read, in hex at its GPU
address, each line `pf_kick N: `. On the board it is what to send back
with a faulted kick; under `--mock` it is the same frame on the host.

`--mock` runs every child on the G31 mock OSAL instead, on any host: no
GPU runs the kicks, so a case's pixel checks read what the CPU wrote and
its PASS or FAIL means nothing. What it tells is which cases the GL path
builds (neither REFUSED nor FAULT) and the refusals grouped by reason,
which the board's run is then expected to repeat.
`cargo test --test gltest_mock` holds a few of those verdicts.

### Build for the board

gl_test.c is C, so `pf_gltest` needs the aarch64 cross gcc (Debian's
`aarch64-linux-gnu-gcc`, or `MALI_DEQP_TOOLCHAIN` of `tools/cts/deps.toml`:
`tools/cts/deps-env.sh --build --board nanopc_t6 MALI_DEQP_TOOLCHAIN`),
and is linked static against its glibc, as `panthor-gltest` is:

```
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C target-feature=+crt-static" \
  cargo build -p yakogl-mali-panfrost --release --target aarch64-unknown-linux-gnu --bin pf_gltest
```

The musl build of the other binaries (above, `rust-lld`) does not compile
gl_test.c; name them (`--bin pf_probe --bin pf_tri --bin pf_gl`), since
`pf_gltest` does not link without it.

### Run on the board

```
scp <target dir>/aarch64-unknown-linux-gnu/release/pf_gltest <user>@<board>:/tmp/
ssh <user>@<board> /tmp/pf_gltest --set
```

`--set` (the default) is gl_test.c's regression list; `--sweep` every
case number. The exit status is 1 when a case reads FAIL, FAULT or HANG
or the sweep stopped, 2 on a usage error, else 0 (a REFUSED case is not a
failure: it is the histogram's).
A faulted job also shows in `dmesg`.

## Host checks

- `cargo test -p yakogl-mali-panfrost`: the layout pins, the job bytes
  against Mesa's, the buffer flags, the wait deadline, `pf_tri`'s frame
  parts and descriptors against Mesa's, and its expected picture.
- `tools/mali/panfrost/tri_ref.sh <shim work dir>`: `pf_tri`'s frame
  through Mesa's pandecode against Mesa's own (above).
- `tools/mali/panfrost/jm_ref.sh <shim work dir> [--check] [scene...]`: draws the
  scenes on Mesa's G31 drm-shim and rewrites their excerpts; `--check`
  compares the run with the committed ones instead (the gate row
  `mali-jm-ref`, a gap without `MESA_SHIM_WORK`). `cargo test --test
  jm_ref` then compares jm with the excerpts and writes both walks to
  `build/jm_ref/<scene>.{mesa,jm}.lines`.
- `tools/mali/panfrost/uapi_pins.sh`: rebuilds the pins from the vendored
  header (host gcc; and aarch64 under qemu-aarch64 when
  `aarch64-linux-gnu-gcc` and `qemu-aarch64` are on `PATH`).
  `UAPI_PINS_UPDATE=1` rewrites `uapi_pins.expected`. Without
  `third_party/mesa-26.2.1/include/drm-uapi/panfrost_drm.h` in the tree it
  says so and exits 2.
- `tools/mali/panfrost/job_ref.sh <Mesa 26.2.1 src/panfrost/genxml/v7.xml>`:
  packs the `job` tests' cases with Mesa's `gen_pack.py` output and compares
  them with `job_ref.expected`. `JOB_REF_UPDATE=1` rewrites it.
- The gate rows: `clippy` and `test` of the crate (`tools/mali/check.rows`)
  and its aarch64 clippy (`tools/gate/rows/mali-panfrost-aarch64-clippy.sh`).

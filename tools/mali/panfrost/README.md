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

## Files

| File | What it is |
| --- | --- |
| `src/uapi.rs` | the panfrost ioctls and structures, and the DRM core ones the crate calls |
| `src/dev.rs` | the device (open, GET_PARAM), buffers (CREATE_BO, MMAP_BO, GET_BO_OFFSET, MADVISE, WAIT_BO), syncobjs, SUBMIT |
| `src/job.rs` | the v7 Job Header and Write Value job, packed by hand with each field's `v7.xml` line |
| `src/bin/pf_probe.rs` | the board probe (below) |
| `uapi_pins.c`, `uapi_pins.sh`, `uapi_pins.expected` | the C compiler's sizes, offsets, ioctl numbers and constants for the header, which the `uapi` tests compare with |
| `job_ref.c`, `job_ref.sh`, `job_ref.expected` | Mesa's own packer for the `job` tests' cases, which those tests compare with |
| `tests/opi_frame_blob.rs`, `tests/jm_tri_frame/`, `tri/pf_tri_g31.ppm` | the Zephyr probe `opi_gpu_tri`'s frame, generated from `jm/`'s build of `pf_tri`'s triangle into `driver/rust/src/board/orangepi_zero2w_frame.rs`, with the picture the board's GPU drew of it |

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
owning buffer's address plus the offset, with no second mapping.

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
  cargo build -p yakogl-mali-panfrost --release --target aarch64-unknown-linux-musl
```

The binary is `target/aarch64-unknown-linux-musl/release/pf_probe` under the
cargo target directory.

### Run on the board

Copy the binary to the board and run it as a user that may open the render
node (root, or a member of the node's group):

```
scp target/aarch64-unknown-linux-musl/release/pf_probe <user>@<board>:/tmp/
ssh <user>@<board> /tmp/pf_probe
```

A failed job also shows in the kernel log (`dmesg`), which the probe does
not read.

## Host checks

- `cargo test -p yakogl-mali-panfrost`: the layout pins, the job bytes
  against Mesa's, the buffer flags and the wait deadline.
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

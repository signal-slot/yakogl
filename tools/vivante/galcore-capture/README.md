<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2027 Signal Slot, Inc. -->
# galcore-capture: the command buffers NXP's GL driver commits

NXP's closed GL library hands its command buffers to the kernel driver,
galcore, with an `ioctl()`. `galcore_capture.c` is an `LD_PRELOAD` library
that copies those buffers into files on their way; `decode.py` prints them as
register writes. It is for reading what NXP's driver tells a GPU that ours
also drives (issues #7, #36745).

The library reads and never writes the caller's memory, and passes every call
on as it was made. Its one call of its own is a version query before the first
commit, which galcore answers from constants, without the GPU.

Captured buffers are NXP's driver's output: they stay out of the repository.

## Use

```sh
tools/vivante/galcore-capture/build.sh      # build/galcore-capture/libgalcore_capture.so, aarch64
```

On the board, with the library copied to it:

```sh
mkdir /dev/shm/cap
GALCORE_CAPTURE_DIR=/dev/shm/cap GALCORE_CAPTURE_SKIP=200 GALCORE_CAPTURE_KEEP=8 \
    LD_PRELOAD=/dev/shm/libgalcore_capture.so glmark2-es2 ...
```

| variable | meaning | unset |
|---|---|---|
| `GALCORE_CAPTURE_DIR` | an existing directory without an earlier capture's `index.txt` | nothing is captured |
| `GALCORE_CAPTURE_SKIP` | commits to let pass first | 0 |
| `GALCORE_CAPTURE_KEEP` | commits to copy after those | 16 |
| `GALCORE_CAPTURE_CODE` | `1`: also save the programs those commits draw with | `0`: no programs |

The unit is the commit, not the frame: the ioctl does not say where a frame
ends, and a frame may take more than one commit. At its exit the process says
how many commits it made (also with `KEEP=0`). Two runs of different frame
counts give the commits per frame, and the ones before the first frame.

Back on the host:

```sh
tools/vivante/galcore-capture/decode.py <capture dir> [--commit N]...
```

prints each state write as address, name (from `driver/src/vivante/hw/`) and
value, and every other command as `../cs_decode.py` does. It exits 1 when the
capture is not whole. `../cs_decode.py` reads a `.cs` file too, for its
`--final-state`.

A saved program is printed after its commit, a line per instruction with its
four words. With `YAKOGL_TOOLS` naming a `yakogl-tools` binary (`cargo build
-p yakogl-tools`), each line also has the text of its `etna-dis`; an
instruction that `etna-dis` does not know is marked and the rest still printed.

## Programs

The commands name the vertex and the pixel program by GPU address and length
only. With `GALCORE_CAPTURE_CODE=1` the library finds the process's own CPU
mapping of that address and saves the program's words as they are at the
commit:

- It keeps a list of buffers from the results of the calls that make them:
  allocate and wrap give a buffer's handle and size, lock its GPU address, its
  CPU address, or both. An unlock or a release takes the addresses off the
  list before the driver gets the call. A GPU address belongs to the buffer
  that was locked at it last, per hardware type.
- Of each of these calls it needs only the part of the blocks it reads (the
  table below). With a shorter block it says `a call with a short interface
  block` and saves no program from there on; the commits are still copied.
- It reads the commands of every commit up to the last kept one, skipped ones
  too, because a program set once stays set; it keeps this per galcore
  context. The states are `VS_INST_ADDR` with `VS_HALTI5_RANGE_HIGH`, and
  `PS_INST_ADDR` with `PS_HALTI5_RANGE_HIGH`: a GPU that is told its programs
  in other states gets a report, not a program.
- At each draw of a kept commit it saves the two programs in effect, each once
  per commit. A program is read only if it lies whole in a listed buffer that
  has a CPU address now. Otherwise nothing is read, and the reason is an
  `error` line of the index and a line on stderr.

| call | input, bytes at least | output, bytes at least | NXP's driver on the i.MX 8M Nano, in / out |
|---|---|---|---|
| allocate | header (40) | 80 | 80 / 80 |
| wrap | header (40) | 96 | not called |
| release | 44 | not read | 44 / 40 |
| lock | 84 | 64 | 88 / 88 |
| unlock | 72 | not read | 80 / 40 |

The limits are where the last field read ends (`galcore_layout.h`).
`GC_IFACE_SIZE`, 384, is the whole block, which a caller need not pass; a
call whose input is shorter than the header is not looked at.

The library must be loaded from the process's start: a buffer locked before it
came is not on the list. It does not see the device being closed.

## What is written

- `commit-<number>.cs`: each piece of the commit, in the order the driver
  runs them, as a 32-bit byte length and that many bytes.
- `commit-<number>.<vertex|pixel>-<GPU address>-<instructions>.bin`, with
  `GALCORE_CAPTURE_CODE`: a program's words and nothing else, which
  `yakogl-tools etna-dis <file>` reads too.
- `index.txt`: a line per commit (time, thread, the size of the block the
  caller passed), a line per piece (its words, core, engine, GPU address),
  a line per program saved, a line per error, and at a normal exit the totals. A process that is killed
  leaves no `end` line; the commits before it are whole.

A piece is the caller's own commands: what lies between the two ends it
reserves for the driver. galcore fills those ends after the call (a pipe
select in front; a fence and a link behind), so at the time of the copy they
hold nothing that will run.

A capture does not show:

- what galcore adds: those ends, and its own context buffer, which it runs
  before a commit when the commit's context is not the one that ran last (a
  process's first commit, or after another process's work);
- memory the stream only points at: textures, vertices, and shader code
  without `GALCORE_CAPTURE_CODE`;
- a semaphore that galcore patches into the buffer (`patches 1` on the piece
  says there is a patch list; most kinds change no word).

## Where the layout comes from

`galcore_layout.h` has numbers only. They hold for galcore
**6.4.11.p4.1190909**, a 64-bit process, and were read from `nxp-imx/linux-imx`
tag `lf-6.18.20-2.0.0` (commit `b096ce610e956cc2596006343df8a2a26ed6e019`),
under `drivers/mxc/gpu-viv/hal/`:

| file | what | sha256 |
|---|---|---|
| `kernel/inc/shared/gc_hal_driver_shared.h` | the request number, the interface block, the commit, the calls about a buffer | `23bea75037675c20567eb8d77e103fd4d859e65c2634935065db75d1501df222` |
| `kernel/inc/shared/gc_hal_enum_shared.h` | the command codes, a lock's and an unlock's bits | `1850b25702be8416c3a84380afe2e77b8cbfc55b5d4dd20ea0d9841ef92b527d` |
| `os/linux/kernel/gc_hal_kernel_os.h` | the ioctl's argument | `1988bb84632a42183f49540a7d52137d3faecaca25c4ed50c9b2fb44569822d9` |
| `kernel/inc/gc_hal_version.h` | the version | `e56d49ce11ee400d954c1bd9fe0bc91552acb1ed8bb628c4a1d167eb4097677c` |

How the driver uses them was read from `os/linux/kernel/gc_hal_kernel_driver.c`
(`drv_ioctl`), `kernel/gc_hal_kernel.c` (`_Commit`) and
`kernel/gc_hal_kernel_command.c` (`gckCOMMAND_Commit`, `_CommitWaitLinkOnce`):

- The ioctl's argument points at the interface block, whose body is the
  commit. The commit names its buffer by the caller's own CPU address, and
  the driver itself writes the reserved ends through that address.
- A commit is split in two ways, both linked lists of user addresses: a list
  of sub-commits (one per core), and in each a list of buffer pieces. The
  library follows both as the driver does.

How a buffer gets and loses its addresses was read from `kernel/gc_hal_kernel.c`
(`gckKERNEL_Dispatch`, `_AllocateLinearMemory`, `_WrapUserMemory`,
`_LockVideoMemory`, `_UnlockVideoMemory`, `_ReleaseVideoMemory`),
`kernel/gc_hal_kernel_video_memory.c` (`gckVIDMEM_NODE_LockCPU`,
`gckVIDMEM_NODE_UnlockCPU`) and `os/linux/kernel/gc_hal_kernel_os.c`
(`gckOS_LockPages`, `gckOS_UnlockPages`):

- Only a lock returns both addresses. Its bits say which it is asked for; one
  asked for the GPU address alone returns 0 as the CPU address, and one asked
  for the mapping alone leaves the GPU address as the caller had it.
- Allocate and wrap return the handle and the size, no address. The map call
  returns a CPU address without a GPU address, so the library leaves it out.
- The driver counts a buffer's mappings, and some memory stays mapped after an
  unlock. The library takes the first unlock as the end: it may then report a
  program it could have read, but reads none that is gone.
- A failed call has its error in the interface block; the `ioctl()` itself
  returns 0.

**Another version.** Before the first commit the library asks the running
galcore for its version. If it is not the one above, build number included,
it says so on stderr and captures nothing. For another version, read the
fields again from that version's files (the offsets follow from the C
structures; let a compiler print them with `offsetof`) and change
`galcore_layout.h`, `selftest/fake.h` and this section.

## When nothing is captured

Every refusal is one `galcore-capture:` line on stderr. `0 commits seen` at
exit means that the process made no commit through libc's `ioctl()` on a
device node named `galcore`: another process does the drawing, or the library
enters the kernel without libc, which a preload library cannot see.

## Self-test

`selftest/selftest.py` runs the library on the host between clients that
commit known words and a fake galcore. The calls about a buffer have the
block sizes of the table above (wrap: 96 / 96), each block ending where
unmapped memory begins, and each limit is tried with one byte less.
It needs a C compiler only.

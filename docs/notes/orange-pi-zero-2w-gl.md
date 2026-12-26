<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GL ES on the Orange Pi Zero 2W's Mali-G31 under Zephyr

What stands between the arch-7 back end (`docs/notes/mali-arch7-backend.md`)
and the H618's GPU in a Zephyr image: the OSAL of a job-manager Mali, the
image's memory, and the hand-off to the display
(`docs/notes/orange-pi-zero-2w-hdmi.md`). The first image is
`tools/probes/orangepi_zero2w/opi_gl_tri` (issue #33058, stage 6).

## The parts

| Part | Where |
|---|---|
| The ops' logic | `driver/rust` `board::orangepi_zero2w_osal`, over `gpu::mali::jm` |
| Its C entries | `ffi::h618_osal`, `yd_h618_osal_*` in `yakogl_drivers.h` |
| The OSAL table, the memory, the log | `src/osal/zephyr_mali_jm.c` |
| Mapping, power and the end of the run | `driver/zephyr/lib/board/orangepi_zero2w/orangepi_zero2w_mali.c` |
| The switch | Kconfig `YAKOGL_MALI_BIFROST`, on for this board |

`src/osal/zephyr_mali.c` is the OSAL of the Malis with a CSF firmware. The two
share the ops table and nothing below it: there is no firmware here, no
command queue, no doorbell and no protected region, so the build takes one
file or the other.

## Decisions

- **A kick is synchronous.** `submit` runs the vertex/tiler chain on slot 1,
  polls it to its end, then runs the fragment chain on slot 0. The back end
  builds a frame's two chains so that the second needs all of the first, and
  the board's images have no GPU interrupt. A fence that was given out is
  complete, so `wait` never waits. The price is that the CPU does not record
  the next frame while the GPU draws; an application that needs both has to
  have the slots' `_NEXT` registers and the interrupt.
- **One address space, mapped once.** The heap and the whole carve-out are
  mapped at the bring-up. Nothing is mapped later, so no TLB flush can be
  forgotten. The carve-out is executable as a whole, because its pages change
  use. The heap is not.
- **The heap does not grow.** Linux maps heap pages on the tiler's translation
  faults (`panfrost_mmu.c:544-655`). Here the heap is one buffer of
  `YAKOGL_MALI_JM_HEAP_BYTES`; a frame that needs more is lost, with `-EIO`
  and the fault on the console.
- **Programs stay inside 16 MiB.** Bifrost's program counter has 24 bits, so a
  buffer with `OSAL_MEM_GPU_EXEC` does not cross a 16 MiB boundary of the GPU
  address. The carve-out starts at one.
- **A free waits for one frame at most.** With no kick outstanding, only the
  frame being recorded can still name a freed buffer. Its pages are held until
  the next kick has run, or until the back end says that no frame is open.
- **A lost kick restarts the GPU.** The job manager is reset and brought up
  again over the same tables, at most 16 times in an image. After that every
  kick is refused; the console says so once.
- **The CPU's side is non-cacheable**, so the cache ops do nothing. The jobs'
  start and end flags do the GPU's caches.
- **The compile allocates.** The Bifrost compiler uses Rust's `alloc`. Its
  allocator is the C library's heap (`capi/src/lib.rs`, feature
  `mali-bifrost`), beside the panic handler and for its reason: an archive has
  one of each. An allocation that fails is a panic, not a link error of the
  program.
- **Each Rust archive has its own allocator.** An application in Rust brings a
  global allocator of its own. `capi/assemble.cmake` makes the runtime's
  symbols of `libyakogl.a` local, the allocator's among them, so the two never
  meet at the link. A block is freed by the archive that allocated it: nothing
  allocated in Rust crosses the GL ABI.

## The memory of `opi_gl_tri`

All of it is in the image's RAM (256 MiB from 0x40200000), so nothing overlaps
the console's copy at 0x64000000. The first block is one `.noinit` array,
2 MiB aligned, zeroed and then made non-cacheable in place.

| What | Size | GPU address |
|---|---|---|
| tiler heap | 16 MiB | 0x08000000 |
| carve-out: buffers, textures, programs, descriptors | 48 MiB less the window | 0x10000000 |
| the window, the carve-out's last bytes | 1280 x 720 x 4 | 0x12c7c000 |
| page tables, after the carve-out | 35 pages | none |
| the compile's scratch (`.bss`, cached) | 16 MiB | none |
| the C heap (`.bss`, cached) | 1 MiB (8 MiB with the board layer) | none |
| the main stack | 256 KiB | none |

The window is a full 1280x720 target: the display engine reads linear lines
and does not scale, so a smaller one would only be a smaller picture.

## The board layer

An image with `YAKOGL_BOARD` (the examples, `opi_gl_spin`) takes its window and
its screen from `board_orangepi_zero2w.c` and its settings from `app.conf`
beside it.

- **Windows** are parts of the carve-out's last `YAKOGL_MALI_WINDOW_BYTES`,
  which the OSAL's allocator leaves alone. The sizes in `app.conf` hold three
  full screens there. An EGL window that is double-buffered takes one of them
  and gets its ring's other two buffers from the rest of the carve-out.
- **eglSwapBuffers blocks** until the frame before the one just drawn is on the
  screen: `board_show()` waits for the vertical blanking (the HDMI note, "An
  animated picture"). The kick before it is synchronous, so a buffer that is
  shown is finished. A frame whose CPU and GPU time is more than a refresh
  period costs whole periods.
- **The watchdog** is fed by the main loop, through `board_watchdog_feed()`,
  `board_progress()` and `board_show()`; no timer feeds it. Between two of them
  a program has 16 s, and building its shaders is what takes longest: the
  compile runs in `glLinkProgram`. An application that links many programs in
  a row calls `board_watchdog_feed()` after each.
- **The console** gets one line a second about the frames, and none a frame.

## The Slint sample

`examples/slint` runs on the board layer with `slint.conf`. Its window is the
design's 1024x600, in the middle of the screen, so that its first frame is
checked against the reference points. The demo's vehicle drives the picture, as
on the other boards; there is no touch input.

`tools/mali/panfrost`'s `pf_slint` runs the same Rust archive on a host over the
G31 mock and prints what the image has to hold. The sizes follow from it:

| What | Needed | In the image |
|---|---|---|
| the C heap: one link, and the programs' sources, which stay | 2.2 MiB and 0.4 MiB | 8 MiB |
| the compile's scratch | under 2 MiB | 16 MiB |
| the shader store (`YAKOGL_SHADERC_KEEP_BYTES`) | 0.35 MiB | 1 MiB |
| the main stack | between 128 and 192 KiB | 512 KiB |
| the UI heap (`main.c`) | under 1 MiB | 48 MiB |
| GPU memory, three windows of 7.1 MiB in all among it | 19 MiB | 48 MiB |
| the tiler heap | not known to the mock | 16 MiB |

The first frame links every program FemtoVG has, 36 of them, before anything is
drawn. A link takes about 36 times as long on the board as on the host that
measured it (`opi_gl_tri`'s program on both), so the whole is longer than a
watchdog period and one link is far shorter. The sample feeds the watchdog
after each link: a link that hangs is still reset.

FemtoVG's fragment programs reach the arch-7 compiler's translation from GLSL
with shapes that `src/shaderc/online/nir/from_ir/` has to know (a matrix
constructor inside a product, a call returned as it is). A shape it does not
know is refused by name and the link fails: there is no second path on arch 7.

## Where a frame's time can go

- **The CPU never reads the GPU's memory back.** It is mapped non-cacheable, so
  each load is a trip to the DRAM, and `memcmp` in the image reads a byte at a
  time. The back end looks up a draw's programs by comparing their code with
  what the frame already holds: it compares with a cached copy
  (`backend_jm.rs`, `jm_arenas`), the same rule as on arch 10
  (`src/mali/arena.rs`, `Arena::with_copy`).
- **The sample clears before it draws** (`SLINT_CLEAR_FIRST`). Slint draws a
  gradient background as a rectangle and clears nothing. A window surface keeps
  its picture over a swap (`EGL_BUFFER_PRESERVED`), so without a clear the GPU
  first loads the old picture into every tile.
- **The caches are on** in the image: Zephyr turns the MMU and both caches on
  before `main` (`arch/arm64/core/reset.c`, `mmu.c`), and the image's RAM is
  write-back.
- **The CPU's clock is the SPL's.** U-Boot sets 1008 MHz once the PMIC has
  answered, and stays at 408 MHz if it has not
  (`uboot:board/sunxi/board.c`, `uboot:arch/arm/mach-sunxi/clock_sun50i_h6.c`).
  Nothing in the image changes it. Linux's faster rates, up to 1512 MHz, go with
  a higher core voltage (`sun50i-h616-cpu-opp.dtsi`), which means writing to
  the PMIC.
- **The GPU runs at 216 MHz, half of what Linux uses.**
  `YAKOGL_ORANGEPI_ZERO2W_GPU_432MHZ` gives it the full rate. It is off, because
  the voltage of the GPU's supply has not been read under this boot.

`slint_prof.conf` after `slint.conf` builds the sample with the frame's time by
part on the console (`examples/slint/src/frame_profile.c` names each number).

## The picture's way to the screen

`opi_gl_tri`'s window surface is single-buffered over memory the display engine is
reading (`GLES_NATIVE_WINDOW_SCANOUT`, `EGL_SINGLE_BUFFER`); there is no
present. The bytes are R, G, B, A, the display engine's XBGR8888.

The arch-7 path draws a window surface with its first line at the top: the
state tracker's `flip_y`, which the viewport and the winding take. A texture
or a framebuffer object keeps GL's order. Nothing in the image turns the
picture.

The display comes up before the GPU. Its end-of-run hook then runs first, so
the display engine has stopped reading before the GPU is turned off.

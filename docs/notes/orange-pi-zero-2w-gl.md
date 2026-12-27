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

- **A kick runs beside the CPU.** `submit` starts the vertex/tiler chain on
  slot 1 and returns; the fragment chain on slot 0 starts when the first has
  ended, and the next kick after that. One kick runs and one waits. A third
  waits in `submit` for the running one. Kicks do not overlap each other,
  because they share the tiler heap. "A kick in flight" below has the rules.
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
- **A free waits for the kicks that can name the buffer.** These are the ones
  outstanding and the frame being recorded. The pages come back when the last
  of them has ended. An allocation that finds no room waits for the oldest kick
  and tries again.
- **A lost kick restarts the GPU.** The job manager is reset and brought up
  again over the same tables, any number of times over an image's life. After 16
  in a row with no kick complete in between, every later kick is refused; the
  console says so once. The kick waiting behind the lost one starts after the
  restart.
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

## A kick in flight

The state is `board::orangepi_zero2w_osal`; `zephyr_mali_jm.c` calls it with the
interrupts locked, so the interrupt and the callers take turns.

- **The interrupt chains, the callers complete.** The GPU's job interrupt (SPI
  95, `linux:arch/arm64/boot/dts/allwinner/sun50i-h616.dtsi:153-160`) starts the
  fragment chain and the next kick. This is what the V3D's OSAL does with its
  bins and renders. The Malis with a firmware need no interrupt for it: there
  the firmware chains. Restarts, frees and the log are never done in the
  interrupt.
- **The interrupt is not needed for the result.** Each OSAL call, and each look
  of a wait (every 10 us), does the same step as the interrupt. A lost
  interrupt costs the overlap, not a frame. The console counts who saw the
  ends.
- **A storm ends.** After 64 interrupts in a row with nothing to do, the GPU's
  job interrupts are masked and the GIC line is disabled for the rest of the
  run. The callers go on as above.
- **A chain has 500 ms** from its start, by the clock. The next call then stops
  it, and its kick is lost. A wait is therefore bounded by its own kick and the
  one before it.
- **A frame's memory is its own while its kick is in flight.** The back end has
  two sets of arenas and waits for a set's fence before it uses it again
  (`src/mali/backend.rs`, `wait_slot`).
- **A failure costs one kick.** After a fault of the job, a fault of the address
  space or a chain past its time, the slot is given no next job, a running one is
  hard-stopped (10 ms), the fault is acknowledged, AS0 is disabled, and the GPU
  is reset, powered and given its quirks, tables and interrupts again. Linux does
  the same steps, but the reset only after a timeout: a faulting job alone does
  not reset this GPU (`linux:drivers/gpu/drm/panfrost/panfrost_job.c`,
  `panfrost_job_handle_err`, `panfrost_reset`; `panfrost_mmu.c:820-895`;
  `panfrost_device.c:389-409`). Here every loss does, so there is one way back.
  The next frame needs nothing of the lost one: the tiler heap's descriptor is
  written anew for every frame. `tools/probes/orangepi_zero2w/opi_gl_fault`
  provokes each of these on the board.
- **The end of the run** turns the GPU off with the interrupts locked, whatever
  is in flight: the running chain is stopped, and a waiting kick is not started.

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
  full screens there, or four windows of 1024x600. An EGL window that is double-buffered takes one of them
  and gets its ring's other two buffers from the rest of the carve-out.
- **eglSwapBuffers blocks** until the frame before the one just drawn is on the
  screen. It waits for that frame's fence, then `board_show()` waits for the
  vertical blanking (the HDMI note, "An animated picture"), so a buffer that is
  shown is finished. The frame just drawn runs meanwhile. A frame costs whole
  refresh periods, as many as the longer of its CPU and GPU time needs.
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

The sample shows its windows itself (`SLINT_PIPELINE`): it swaps frame k, waits
for the fence of k - 1 and shows k - 1. The picture is one frame later than
without. It has four windows, so that the one it draws into left the screen a
whole period earlier, whichever way the display engine takes a new address.

`tools/mali/panfrost`'s `pf_slint` runs the same Rust archive on a host over the
G31 mock and prints what the image has to hold. The sizes follow from it:

| What | Needed | In the image |
|---|---|---|
| the C heap: one link, and the programs' sources, which stay | 2.2 MiB and 0.4 MiB | 8 MiB |
| the compile's scratch | under 2 MiB | 16 MiB |
| the shader store (`YAKOGL_SHADERC_KEEP_BYTES`) | 0.35 MiB | 1 MiB |
| the main stack | between 128 and 192 KiB | 512 KiB |
| the UI heap (`main.c`) | under 1 MiB | 48 MiB |
| GPU memory, four windows of 9.5 MiB in all among it | 22 MiB | 48 MiB |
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
  each load is a trip to the DRAM.
- **A draw's programs are found by name**: the serial its link gave the program
  (`KeptProgram::serial`, never an address, which a later link may be given
  again). Only a program's first draw in a frame compares code, with a cached
  copy (`src/mali/arch.rs`, `Jm::upload_named`; `Arena::with_copy`), because
  two programs may share a stage's binary. The tables the frame builder reads
  of a program are kept under the same serial (`backend_jm.rs`, `KeptTables`).
- **A draw's descriptors are composed in cached memory** and copied to the
  GPU's memory once per draw (`src/mali/arena.rs`, `Arena::with_stage`). Written
  in place, a block goes to the DRAM twice, once as zeros.
- **A draw's varying buffers are not zeroed** (`Pool::alloc_gpu_only`). The
  vertex job writes them before anything reads them, and the CPU never does.
- **The GPU's memory stays mapped non-cacheable**, as in every Mali OSAL here.
  What a draw still costs there is one pass of aligned 16-byte stores and no
  load. A cached arena would save those stores and pay for a line fill or a
  write-back each, a clean before the kick, and page attributes of its own in
  the carve-out. `slint_prof.conf` prints what a 16-byte store costs either
  way; the mapping is worth changing, for all arenas the CPU writes and at the
  one place that already flushes them (`backend_jm.rs`, `submit_open`), only if
  those two numbers are far apart.
- **A draw does not move its own state about.** On a data cache of 32 KiB a
  record of 8 KiB set to its defaults is a quarter of it, and the copy's source
  another quarter. The GL core leaves out the texture bindings
  (`GlesDraw::reset`), and a pool is resumed from as little as makes its chunks
  (`Chunk` in `src/mali/arena.rs`).
- **A descriptor that repeats is packed once** (`src/mali/jm/packed.rs`). The
  draw still writes its own copy, so what the GPU gets does not change.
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
- **The GPU runs at 432 MHz, as under Linux, if its supply reads high
  enough, and at 216 MHz if it does not.** That is
  `YAKOGL_ORANGEPI_ZERO2W_GPU_432MHZ`, on by default (owner, 2026-12-27);
  the next section says how the image knows the supply.

### How the Rust code is built

Two settings of the image decide more of the CPU's time than any code in it:
unaligned words and the C library's memory functions.

- **Unaligned words** (`YAKOGL_RUST_UNALIGNED`, on for this board).
  `aarch64-unknown-none` has `+strict-align`: any word the compiler cannot prove
  aligned is loaded and stored a byte at a time and put together with shifts.
  Descriptors are byte arrays, so that was most of the back end's work. The
  option builds the YakoGL archive and the sample's with
  `-Z llvm-target-feature=-strict-align`, which rustc wants with
  `-Z build-std` (rust-lang/rust issue 162235; the same in
  `-C target-feature` is to become an error).
- **What it needs of the memory.** An unaligned access is one instruction on
  Normal memory, cacheable or not, with SCTLR_EL1.A clear. On Device memory it
  faults. The library has no pointer to Device memory here: the carve-out is
  `K_MEM_ARM_NORMAL_NC`, and `map_phys` refuses an address outside it. The
  registers, the RTC and the log are `K_MEM_CACHE_NONE`, which is Device memory
  on arm64; the drivers archive, which has them, keeps `+strict-align`.
  Zephyr's reset code clears the A bit of the level it is entered at, EL2 on
  this board, so `z_arm64_el1_plat_init` (`noua.c`) clears EL1's.
- **The C library's memory functions** (`CONFIG_SPEED_OPTIMIZATIONS`). A Rust
  archive brings `memcpy`, `memset` and `memcmp` of its own, and the first on
  the link line gives them to the whole image. `capi/assemble.cmake` makes them
  local, for the sample's archive too. The image then has picolibc's, which for
  an image built for size are byte loops.
- **The sample's generic crates** (`SLINT_RUST_SPEED`). `rust/Cargo.toml.in`
  builds the generated item tree and what is instantiated in it for size; here
  the whole archive is built for speed.

The other boards' images are not built this way. Their Mali, GC7000 and V3D
code has the same byte loads (`docs/notes/gc-slow-shadow-refract.md`), so the
option is worth a session on each, after a look at what their OSALs map as
Device memory.

### The instructions of a frame, without the board

The sample's image runs in `qemu-system-aarch64` with
`tools/probes/orangepi_zero2w/noua/qemu_virt.overlay` once the GPU, the display
and the CCU are stubbed. With `-icount shift=0` its clock counts instructions,
so the `prof:` lines are instruction counts. For code that stays in the caches
these came out as the board's microseconds; what the board takes longer is its
misses and its uncached stores.

`slint_prof.conf` after `slint.conf` builds the sample with the frame's time by
part on the console (`examples/slint/src/frame_profile.c` names each number).

## The GPU's supply and its rate

The GPU's supply is `vdd-gpu-sys`, DCDC1 of the AXP313A at address 0x36 on
`r_i2c` (`linux:arch/arm64/boot/dts/allwinner/sun50i-h618-orangepi-zero2w.dts:72-75,96-105,128-133`).
The devicetree allows 810 to 990 mV. Linux sets 900 mV for 432 MHz. U-Boot's
SPL sets DCDC2 and DCDC3 only (`uboot:arch/arm/mach-sunxi/axp_spl.c:56-66`), so
under this boot the supply is what the PMIC starts with.

- Every GL image reads the supply before the GPU's clock runs and prints
  `vdd-gpu-sys N mV (register 0x13 = 0x..)` (`driver/rust/src/soc/h618.rs`,
  `gpu_rail`). It writes no register of the PMIC. The I2C master
  (`ip/sunxi_twi.rs`) has no call that could.
- With the 432 MHz option, the GPU runs at 432 MHz if DCDC1 is on and at 900 mV
  or more. Otherwise, also when the PMIC does not answer, it runs at 216 MHz
  and the console says so.
- The rate is chosen once, with the GPU's gate closed. No clock changes under a
  running GPU. Linux moves the GPU to a second clock while its PLL changes
  (`linux:drivers/clk/sunxi-ng/ccu-sun50i-h616.c:1154-1165,1245-1250`); an image
  that changed the rate later would have to do that too.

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

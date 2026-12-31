<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Showing an EGL window without a CPU copy (Armadillo-X2, Pi 4 family)

A window smaller than the screen is copied by the CPU at every swap on the
Armadillo-X2 and on the Pi 4 and reTerminal. This note chooses the design that
removes the copy: the board lends EGL a ring of screen-shaped buffers, EGL
draws the window into the top-left corner of each, and a show is a flip. It
also gives the rejected alternatives and the changes in order.

A design. Change 1 is in the tree, with host tests and no board run of the
code itself yet; the other changes are not built. Line numbers are those of
`2cce728e8`. "Not verified" marks what only a board can answer.

## The choice in short

1. A new optional OSAL op, `scanout_acquire`, gives EGL the window's colour
   buffers: physical addresses, one stride, and how many. The board owns the
   memory. `scanout_release` gives the ring back.
2. Each buffer has the screen's pitch and the screen's rows. The window is at
   its (0,0), the rest is black.
3. The ring has four buffers. EGL picks the next one with the existing
   `display_busy`, as on the AM62P (`docs/notes/am62p-flip-latch.md`).
4. On the X2 the ring is in the GPU carve-out, and the LCDIF flips by address
   without waiting. On the Pi 4 family it is one firmware framebuffer four
   screens tall, and the flip is a pan.
5. A board without the op, or whose op refuses, keeps today's path unchanged.
   The AM62P and the NanoPC-T6 need no op: their display scans any buffer at
   any stride, so what EGL allocates is already scanned in place.

## What happens today

| | Armadillo-X2 | Pi 4, reTerminal |
|---|---|---|
| EGL's ring | the native window and two carve-out buffers, packed stride (`window_buffers_ready`, `src/gl/egl.rs:2412`) | the same |
| Show | `yakogl_zephyr_present` (`driver/zephyr/lib/board/common/board.c`) to `board_show` | the same |
| Copy | row by row into a screen-sized carve-out buffer (`imx8mp/board_imx8mp.c:444`) | row by row into the firmware framebuffer (`rpi4/board_rpi4.c:329`) |
| Memory read | Normal non-cacheable | Normal non-cacheable |
| Then | `imx8mp_display_set_fb` on the latch thread (`board_imx8mp.c:127`) | nothing: the copy goes into the rows being scanned |

The cost is in the slices `tools/cts/log/2026-12-30-x2-glmark2-10cc4fdc-cpuarms`
and `tools/cts/log/2026-12-30-reterminal-glmark2-a0d82e11-cpuarms` (the swap
column against the waits).

The Pi 4's copy writes into the buffer on the screen, so it can also tear.
The new design removes that too.

`CONFIG_YAKOGL_BOARD_SCANOUT_VIEW` is not the answer. It gives one view, and
`eglCreateWindowSurface` refuses it for `EGL_BACK_BUFFER`
(`src/gl/egl.rs:1431`), because the frame would be on the screen while it is
drawn. The option and its default stay as they are.

## The interface between the platform and EGL

In `include/gles_osal.h` and `src/core/osal/mod.rs`, a pair of its own that
the OSAL's `query` hands out (`OSAL_QUERY_SCANOUT`). It is not in
`struct osal_ops`: Rust tables of that struct are written out in full in
about 940 files, most of them tests, so a new field would touch them all and
break every open change that adds one.

```c
#define OSAL_SCANOUT_MAX 4
struct osal_scanout {
	uint32_t stride_bytes;             /* of every buffer */
	uint32_t count;                    /* buffers in phys[] */
	uint64_t phys[OSAL_SCANOUT_MAX];   /* first pixel of the window in each */
};
struct osal_scanout_ops {
	int  (*scanout_acquire)(uint32_t width, uint32_t height, uint32_t format,
				struct osal_scanout *out);
	void (*scanout_release)(void);
};
```

- **Pitch**: `stride_bytes`. It becomes `EglSurface::stride_bytes` and
  `EglSurface::pitch`, which the back ends already honour for a view
  (`context::set_default_pitch`).
- **Rows and alignment**: the board meets the display's demands itself,
  because it makes the memory. EGL needs only the window's own `height` rows.
  An op that returned a list of demands for EGL to allocate by would not work
  on the Pi 4, where only the firmware's own framebuffer can be panned.
- **Memory**: EGL maps each `phys` for the GPU with the existing `map_phys`.
  Every Zephyr OSAL with `present` has it. EGL never frees these buffers.
- **Checks in EGL**: the stride goes through the rule of
  `native_window_pitch` (whole pixels, an even number, at least the window's
  width), and `count` must be 4 with `display_busy` present. Otherwise EGL
  releases the ring and uses today's path. So it does when `display_busy`
  reports all four at once: there is then no buffer for the first frame.
- **Errors**: `-ENOTSUP` (no such display, or a shape it cannot show),
  `-EBUSY` (another surface has the ring), `-ENOMEM`. All mean "today's path",
  and the board prints one line with the reason.

### When EGL takes the ring

In `create_window_surface`, for a surface with `back` set. From the first
frame on, every frame goes into the ring, so there is one stride per surface
and no first frame to copy. The native window the application passed is
checked as today but not drawn into.

An application must therefore not read its window's memory under
`EGL_BACK_BUFFER`. It already cannot rely on that after the first swap. The
examples that do read it (`examples/triangle`, `triangle-rust`, `femtovg`,
`slint`) ask for `EGL_SINGLE_BUFFER`, so they never take the ring. So do the
cases of `driver/tools/pvrlab/gl_test.c`, except `case_tearbars`, which has a
back-buffered window and reads it with `glReadPixels`, as glmark2 does.

The first buffer is one that `display_busy` does not report, because a ring
used before may still be on the screen.

### When EGL gives it back

`destroy_surface` waits for the GPU (`backend::finish`), calls
`backend::attachment_gone` for each buffer and then `scanout_release`. In
today's ring the library's buffers are freed there.

The contract of `scanout_release`: EGL and the GPU no longer touch the ring.
The memory stays the board's, so the last frame stays on the screen. The board
returns to the state in which `board_show` of any other window is visible: a
single-buffered window, a surface the op refused, or a second surface that
outlives this one. What that takes differs:

- **X2**: nothing. A copied show flips to one of the board's own screen
  buffers, whatever the LCDIF scans.
- **Pi 4 family**: the pan must go back to row 0; see "Back to the first
  screen" below.

There is one ring because there is one screen. A second window surface alive
at the same time gets `-EBUSY` and takes today's path. Its copy must not go
into a lent buffer. The X2 copies into its own screen buffers, which it
allocates at the first copied show as now. The Pi 4 has no fifth screen, so
there `board_show` of any other window answers `-EBUSY` and prints one line
while the ring is lent. That is a loss against today, for a case no sample in
the tree has. It ends with the release.

A scan-out view on the Pi 4 family (`s_view`) is the same memory as the ring.
So the op answers `-ENOTSUP` once `board_window()` has handed out a view, and
`board_window()` hands out a plain window, not a view, while the ring is lent.

## What the area around the window shows

Black. The display scans a whole screen from each buffer's first row: the
LCDIF has one layer the size of the mode (`driver/rust/src/ip/lcdifv3.rs`,
`configure`), and a pan moves a whole screen. So each buffer needs the
screen's rows, not the window's, or the next buffer's picture would show below
the window. The GPU writes only the window's rectangle, so the board clears the
rest: at `scanout_acquire` every buffer the display does not hold. A buffer it
still holds from before (the last frame of an earlier ring, or the boot
console) is marked, and `display_busy` clears it the first time it finds it
free, before it answers so. EGL draws only into a buffer reported free, so no
buffer is drawn uncleared, none is cleared while it is scanned, and the old
picture stays until the first new frame. What the GPU leaves alone:

- V3D: the tile store ends at `image_width_pixels` and the job's height
  (`driver/src/v3d/v3d_job.c`).
- GC7000UL: the pixel engine is scissored to the target. The resolve engine
  takes only targets that are exact multiples of its 16x4 unit
  (`src/vivante/tiled_rt.rs`, `spec_of`; `src/vivante/rs_clear.rs`,
  `aligned`), so it writes no padding.

The console text beside the window on the Pi 4 is lost while a ring is in use,
because it would be in one buffer of four and flicker. It goes to the UART
only. The record screen at the end of a run stays: `freeze_record_screen`
draws on the rows that are shown. On the X2 the console is a UART already.

## How many buffers

Four. At the moment EGL picks a buffer for frame N+1:

| Buffer | Held by |
|---|---|
| frame N | the GPU (just submitted) |
| frame N-1 | the display: just presented, perhaps not taken yet |
| an older frame | the display: scanned until N-1 is taken |
| the fourth | free: frame N+1 goes here |

This holds only if a later flip *replaces* one the display has not taken yet,
so that at most two buffers are ever busy. The proof is in
`docs/notes/am62p-flip-latch.md`; `next_window_buffer` (`src/gl/egl.rs:2444`)
implements it. `board_display_busy()` may answer too many, never too few.

Three buffers would need a present that waits for the display, which locks
every light frame to the refresh rate. A blind ring of any size is unsafe
above some frame rate (option A of that note).

### The X2's flip and busy answer

`lcdifv3::set_fb` writes the address, sets `SHADOW_LOAD_EN` and spins until
the next VSYNC. A latch thread used to hide the spin, but it held up to three
buffers (scanned, latching, asked), so a ring that never waits would have
needed five. Change 1 replaced the thread by a flip that does not wait,
`lcdifv3::flip`. State: `shown` and `pending`.

1. Read `SHADOW_LOAD_EN`. If it is clear, `pending` was taken: it is `shown`
   now.
2. Write the new address P. All ring buffers are below 4 GiB, so only the
   low word changes and the write is one store. The code refuses an address in
   another 4 GiB while one is pending (`-EAGAIN`); the board layer then waits
   for the pending load and flips again.
3. Read `SHADOW_LOAD_EN` again. If it is still set, the old `pending` was
   never taken and is free. If it went clear, a VSYNC fell in between and took
   either the old `pending` or P. Then the old `shown` is free, and the old
   `pending` counts as `shown`.
4. Set `SHADOW_LOAD_EN`; `pending` is P.

In both cases at most two buffers are busy. `display_busy` repeats step 1 and
answers `shown` and `pending`. It reads `SHADOW_LOAD_EN` and nothing else: the
address register reads back the last write, and the scanned address cannot be
read.

**Answered on the board:** an address written while `SHADOW_LOAD_EN` is set
replaces the pending one. The probe `tools/probes/armadillo_x2/lcdif_flip`
wrote a second address before the VSYNC and held the picture; in both runs of
the slice `tools/cts/log/2026-12-30-x2-probe-0cee9c6b-lcdif-flip/` every held
picture on the HDMI capture showed the second address. So there is no latch
thread, and the ring has four buffers.

What that evidence does not cover:

- The probe's own verdict from the registers was `unknown`: the address
  register reads the last write, so no pair could be judged from registers.
  The answer rests on the captured pictures alone.
- A controller that loads the first address and the second one frame later
  also ends on the second picture. Only the probe's stream of flips could show
  that, as single frames of the first colour, and the few captures of the
  stream could all have missed them. It is not fully excluded. If it were so,
  a buffer called free after step 3 could be scanned for one more frame.
- The held pairs wrote the second address down to 200 us before the VSYNC.
  Writes closer than that, and a VSYNC between the steps of the write, were
  not seen on the board. The host tests of `lcdifv3.rs` put a VSYNC before
  each register access of a flip, on a model that loads the address written
  last; that tests the rule, not the hardware.

The board check of change 1 looks for exactly these: a frame of an older
picture, or a torn one, with `SCREEN_BUFFERS` 3.

### The Pi 4's flip and busy answer

The flip is `rpi_fb_pan` (`SET_VIRTUAL_OFFSET`, `rpi4/rpi_mbox.c`). The
firmware answers before the screen changes, and its answer does not say when
the old rows are given up. `SET_VSYNC` is no help: it blocks for longer than
one refresh as measured (`rpi4/rpi_mbox.h`).

The hardware can tell. The display block (HVS, `hvs@7e400000` in Linux's
`bcm2711.dtsi`) has readable registers: the active display list
(`SCALER_DISPLACTx`), a frame counter per channel (`SCALER_DISPSTAT1/2`), and
the list memory, which holds the pointer of the scanned plane (Linux
`vc4_regs.h`, `vc4_plane.c`). The board layer reads them and writes none: the
firmware owns the block. `display_busy` then answers:

- the buffer whose rows the active list points at;
- the buffer panned to last;
- every buffer panned to since the last frame start that the reader has seen.

**Not verified:** which channel the firmware uses, whether it rewrites the
pointer in place or swaps lists, and whether a pan before the frame start
replaces the one before it. Change 4 is a probe for exactly these. The rule
for its result:

| The probe shows | The Pi 4 family does |
|---|---|
| the scanned row can be read, and a later pan replaces an earlier one | the ring of four, as designed |
| the row can be read, but pans queue | the board pans only when the last pan was taken, and needs a fifth buffer |
| the row cannot be read | stays with the copy; a guess by elapsed time is not acceptable |

## What the firmware grants

- The recorded runs got one screen: 1280x720, 720 rows, pitch 5120
  (the `board: rpi4 framebuffer` line in the Pi 4 and reTerminal slices).
- A framebuffer of 1920x1440 with 1920x720 shown was granted and panned
  (`rpi4/rpi_mbox.h`, the removed `v3d_fb_flip` sample).
- **Not verified:** 1280x2880, which the ring needs. It is about a third
  larger than the largest grant known, and comes from the firmware's memory
  (`gpu_mem`), not from the image's.
- A refusal is already handled: `rpi_fb_alloc_virtual` returns `-ERANGE` or
  `-EIO`, and `board_rpi4_init` prints the grant and asks for one screen
  again. The op then answers `-ENOTSUP` and the window is copied.

The framebuffer is asked for at boot, before the window's size is known, so
the board always asks for four screens. The window starts in the second
screen: the first one is on the display with the boot console.

### Back to the first screen

The copy path of `board_show` always writes screen 0 (`board_rpi4.c:329`) and
never pans, because today only a view moves the screen from row 0.
After a ring whose last frame is in screen 1, 2 or 3, each later copied show
would be invisible and still return 0. So one step, `home`, restores "no ring
is lent, so the screen starts at row 0". `s_shown_y` is the row panned to last:

1. `s_shown_y` is 0: done. This covers a ring that was never shown, and one
   whose last frame is in screen 0.
2. Wait until the busy answer no longer holds screen 0. A newer pan has already
   replaced it, so that is the next frame start. The wait is bounded by a few
   refresh periods; when it runs out, `home` fails and has written nothing.
3. Copy the whole screen at `s_shown_y` to screen 0: the last frame with its
   black surround. The source is only read, and screen 0 is not scanned. A
   "to be cleared" mark on screen 0 is dropped.
4. `rpi_fb_pan(0)`. When the firmware took it, `s_shown_y` is 0 and the pan is
   recorded for the busy answer like any other. The old screen counts as held
   until the display has left it, also for a ring acquired at once afterwards.
   When it did not, `home` fails and `s_shown_y` stays.

`scanout_release` runs `home`. It returns nothing, so a failure prints one
line, and `board_show` runs `home` again before a copy whenever `s_shown_y` is
not 0 and no ring is lent. If it fails there too, the show answers `-EIO` and
does not copy: a show that cannot be seen never reports success. Once a view
is handed out there is no ring and `home` does not run: screen 0 is then the
application's memory, and `show_view` pans as today.

The picture does not change at the release, and the cost is one screen's copy
per destroyed surface, not per frame. From then on a copied show is what it is
today, a write into the rows being scanned, with today's tearing. The console
stays on the UART.

### Other means on the Pi 4 family

| Means | For | Against |
|---|---|---|
| Taller framebuffer, pan (**chosen**) | the calls exist and ran (`rpi_fb_alloc_virtual`, `rpi_fb_pan`, `pan_row`) | firmware memory; a mailbox call per frame |
| Firmware plane, `SET_PLANE` (0x00048015, used by Linux's `vc4_firmware_kms.c`) | scans any ARM address with the window's own stride and position: no screen-sized buffers, the console stays | never tried here; it needs a vblank source as well |
| Writing the HVS display list ourselves | full control | two owners of one block; the firmware may rewrite the list at any time |
| `SET_PHYSICAL`/`ALLOCATE` again per frame | none | a mode set; it resets the offset (`rpi_mbox.h`) |

If the 2880-row grant is refused, `SET_PLANE` is the next thing to try. It
fits the same OSAL op.

## What each GPU demands of the render target

| GPU | Pitch | Base address | Evidence |
|---|---|---|---|
| GC7000UL (X2) | `PE_COLOR_STRIDE` in bytes, linear; even whole pixels | the LCDIF wants 8 bytes, the board allocates on 64 | `src/vivante/backend.rs:3093`; `draw_pitch` |
| V3D 4.2 (Pi 4 family) | raster stride in bytes, 20 bits | mapped by 4 KiB pages; `map_phys` keeps the offset in the page | `src/v3d/backend.rs`, `V3dJobTarget::stride`; `src/osal/zephyr_v3d.c`, `z_map_phys` |
| LCDIF | a multiple of 64 bytes, at most 65535 | 8 bytes, below 2^36 | `driver/rust/src/ip/lcdifv3.rs`, `check_layer` |

- The X2's pitch is 1920 * 4 = 7680 bytes, a multiple of 64. The Pi's 5120
  meets the V3D's rule. Both paths already draw at a view's wider pitch.
- A Pi buffer starts at a whole screen row. At 1280x720 that is also a page
  start. The board refuses the ring if a mode breaks this.
- The GC7000UL's tiled window shadow (`docs/notes/gc-tiled-window.md`) is
  resolved into the ring buffer inside the frame's own kick. It excludes
  windows flagged as scan-out. A ring window is not one: it carries no
  `GLES_NATIVE_WINDOW_SCANOUT` and is never drawn while scanned.
- 4x windows resolve with the target's stride on both GPUs. On the GC7000UL an
  unaligned size goes through a temporary (`emit_resolve`).

**Map each buffer once.** The V3D OSAL never takes a `map_phys` address range
back and keeps 32 CPU views (`V3D_WINDOWS`, `src/osal/v3d_windows.h`). A call
for a range that one of them covers gets that view again, so the four mappings
of a surface are made once, however often the surface is made and destroyed.
The GC7000 OSAL does the same for the carve-out (`gc_render_map_phys`).

## Memory

Sizes follow from the modes; 1 screen is pitch times rows.

| Board | Mode | One buffer | Ring of 4 | Taken from |
|---|---|---|---|---|
| X2, glmark2 and example overlays | 1920x1080 | 8,294,400 B | 33,177,600 B | 240 MiB carve-out |
| X2, board devicetree | 1920x1200 | 9,216,000 B | 36,864,000 B | 128 MiB carve-out |
| Verdin i.MX8MP | 1280x800 | 4,096,000 B | 16,384,000 B | 64 MiB, glmark2 240 MiB |
| Pi 4, reTerminal | 1280x720 | 3,686,400 B | 14,745,600 B | firmware memory |

- With the ring, the two library buffers (1,920,000 B each at 800x600) and the
  X2's screen buffers (1 to 3 screens) are not allocated. Against
  `SCREEN_BUFFERS=3` the X2 needs 4.5 MB more, against the default 1
  21 MB more.
- On the Pi the carve-out gets the two library buffers back.
- A back end that keeps one window depth buffer per colour buffer
  (`resolve_ds_storage`, `src/gl/draw.rs`) needs one more of them, because the
  ring grows from three to four. The slots suffice (`DS_SLOTS` is 32).
- How much of its carve-out a glmark2 run uses on the X2 is not in the slice
  above; change 3 records it. An image with a small carve-out that cannot give
  four screens gets `-ENOMEM` and the copy.

## Swap interval 0 and 1

- **0**: the swap waits for the frame before (`wait_kick`), flips, and
  returns. Frames faster than the screen replace each other. No shown frame is
  incomplete.
- **1**: the swap flips and then calls `wait_vblank`, which on the X2 returns
  when this flip was taken (`SHADOW_LOAD_EN` clear). That is one period, as in
  "Waits per swap" of `docs/notes/imx8mp-frame-floor.md`. The wait sleeps
  between reads instead of spinning. `present` returns 0.
- **2 and more**: each further wait sets `SHADOW_LOAD_EN` again with the same
  address, as `yakogl_zephyr_wait_vblank` does now.
- The Pi 4 has no `.wait_vblank` today, so interval 1 does not pace. With the
  HVS frame counter it can. That changes the timing of applications, so it is
  a change of its own (change 6).

## Preserved contents and read-back

- After a swap the next buffer holds an older frame, as with today's ring. The
  age changes from the ring's fixed one to "whichever buffer was free". EGL
  1.5 leaves the colour buffer undefined unless the surface asks for
  `EGL_BUFFER_PRESERVED`. `eglQuerySurface` answers `EGL_BUFFER_PRESERVED` for
  these windows today, which is already untrue for a double-buffered one. It
  needs its own fix. A preserving swap would need a copy, by the GPU.
- `glReadPixels` before the swap reads the buffer just drawn, through the CPU
  view of `map_phys`, at `default_pitch`. The view has the same memory type as
  today's window buffers, so it costs the same.
- Depth and stencil are the surface's own and do not change place.

## Why #793 drew wrong, and why this does not repeat it

#793 let `board_show` return at once when the LCDIF already scanned the shown
address. glmark2 drew wrong on the board the same day and #923 reverted it.
**The cause was never confirmed** (`docs/notes/imx8mp-frame-floor.md`,
"Proposed fix"). At that commit two things were true at once:

1. The 800x600 window was copied into the *one* screen buffer the LCDIF was
   scanning, now several times a period.
2. EGL did not double-buffer yet. Its swap returned with the frame still on
   the GPU, so the copy could read an unfinished window
   (`docs/notes/egl-swap-timeline.md`, timeline 1). The wait in the show had
   given the GPU time to finish.

| Condition for a whole picture | #793 | This design |
|---|---|---|
| a frame is complete before it is shown | no | yes: the swap waits for the frame's last kick before `present` |
| nobody writes the scanned buffer | no | yes: no copy, EGL draws only into a buffer `display_busy` calls free, and the board clears only such buffers |
| the display's holdings are known | no | yes: read from the hardware |
| the picture was looked at | no | required before the change lands |

If the cause was something else that the wait hid, only the picture check
finds it. So the X2 changes need a capture of the HDMI output, not only the
glmark2 picture values: those are read from the GPU's buffer and cannot see
the screen.

## Rejected alternatives

- **The GPU does the copy.** It frees the CPU but keeps the double memory
  traffic, takes GPU time from every frame, and still needs free screen
  buffers, a flip and the busy rule. So it needs all of this design and adds a
  pass. The V3D 4.2's copy unit cannot do it (its output here is tiled only,
  `v3d_tex_tfu_pack`); it would be a full tile job. The GC7000UL's resolve
  engine could, for sizes that are multiples of 16x4. It remains the way out
  for a display that cannot scan the GPU's format.
- **Faster memcpy or a cached window.** The memory functions are already the
  common ones (`docs/notes/zephyr-memory-access.md`). A cached view needs an
  invalidate per frame and still moves every byte.
- **Another thread or a DMA engine copies.** The bytes still move, and the
  frame is shown later.
- **Allow `SCANOUT_VIEW` for `EGL_BACK_BUFFER`.** One buffer cannot be both
  scanned and drawn.
- **`board_window()` hands out the ring's first buffer.** It would change the
  stride of every sample's window, also of those that show it themselves with
  `EGL_SINGLE_BUFFER`.
- **EGL takes the ring at the first swap.** The first frame would have
  another stride and would need a copy.
- **An LCDIF layer of the window's size**, with the background colour around
  it. It would need no screen-sized buffers. Whether the layer may be smaller
  than the mode is not known; Linux always sets both to the mode
  (`lcdif_kms.c`). It fits the same op later, as a smaller stride.
- **Render at the screen's size.** It changes what the application asked for
  and costs more GPU time.

## What stays a copy, and why

| Case | Why |
|---|---|
| `EGL_SINGLE_BUFFER` windows smaller than the screen, shown by the application | one buffer: scanning it would show the drawing |
| a second window surface at the same time | one ring for one screen |
| the firmware refuses the tall framebuffer, or the carve-out has no four screens | no memory the display can scan |
| i.MX8MP with route 3 (`board_route3.c`) | the M7 owns the flip and has its own ring; the op answers `-ENOTSUP` |
| Verdin iMX95 (`board_verdin_imx95.c`) | the board is away; its display takes an address, so it can supply the op later |
| STM32MP257F-DK | its display code belongs to plan #629; it can supply the op later |
| Pi 5 (`board_bcm2712.c`) | the board layer gives no window yet; the op fits its framebuffer when it does |

The i.MX 8M Nano and the OK3572-C have no screen in the board layer. The AM62P
and NanoPC-T6 do not copy. The Orange Pi Zero 2W scans the window in place and
waits for the blanking.

## The changes, in order

Each line is one pull request. Board results are slices under
`tools/cts/log/`. A new test declares its gate row in its own header.

### 1. i.MX8MP: a flip that does not wait, and `display_busy`

- Files: `driver/rust/src/ip/lcdifv3.rs` (`flip`, `busy`, tests on the model
  with a VSYNC at each step), `driver/rust/src/ffi/imx8mp_dsi.rs`,
  `driver/rust/src/ffi/hdmi.rs`, `driver/rust/include/yakogl_drivers.h`,
  `driver/src/display/imx8mp_lcdif.c`, `imx8mp_lcdif_rust.c`,
  `imx8mp_lcdif_adopt.c`, `imx8mp_display.c`, `imx8mp_display.h`,
  `driver/drivers/display/display_yakogl_imx8mp_hdmi.c`,
  `driver/zephyr/lib/board/imx8mp/board_imx8mp.c` (the latch thread goes),
  `imx8mp/host/latch_model.c` and its shim, `driver/zephyr/lib/board/Kconfig`
  (select `YAKOGL_BOARD_DISPLAY_BUSY`), `src/osal/zephyr_gc.c`
  (`.display_busy`).
- In-place and one-screen-buffer shows keep their wait for the latch.
- In the tree. `imx8mp_display_flip` and `imx8mp_display_busy` are the calls
  of the display drivers; the board layer waits for a latch by asking between
  sleeps. `display_yakogl_imx8mp_lcdif.c` (the adopt-only Rust device) and
  `display_internal.h` changed too, and the model's manual VSYNC is in
  `model_hdmi.rs`. The board selects `YAKOGL_BOARD_DISPLAY_BUSY` except with
  route 3, so EGL keeps four window buffers there.
- Board check, X2 with its HDMI capture. The two plain colours are done (the
  probe above). Still to do: glmark2 with `SCREEN_BUFFERS` 1 and 3: whole
  pictures, no GPU reset, timing at 1 as before.

### 2. EGL and the OSAL: the ring op, supplied by nobody

- Files: `include/gles_osal.h`, `src/core/osal/mod.rs`, `src/abi_layout.rs`,
  `src/abi_layout_check.c`, `src/gl/egl.rs`, `src/osal/osal_internal.h`,
  `src/osal/OSAL_NOTES.md`, a new `tests/egl_scanout_ring.rs`. The Zephyr
  side (an answer to `OSAL_QUERY_SCANOUT` in the OSAL's `z_query`, over weak
  hooks of `driver/zephyr/lib/board/common/board.c`) comes with the first
  board that supplies the pair, in changes 3 and 5.
- The test, on the fake display of `tests/egl_swap_latch.rs`: no frame is
  drawn into a held buffer from 0.5 to 100 swaps a period; the stride reaches
  the draw and `glReadPixels`; a refusal gives today's sequence; destroy and
  create again reuses the ring; a second surface is refused. When the surface
  with the ring is destroyed, `scanout_release` comes once, after the GPU is
  done, and no ring buffer is presented after it; the refused surface lives on
  and its next swaps present its own buffers.
- Board check: a short glmark2 run on the X2 shows the same pictures and still
  counts copies. The op is absent, so nothing else can change.

### 3. i.MX8MP: the board lends the ring

- Files: `driver/zephyr/lib/board/imx8mp/board_imx8mp.c`,
  `imx8mp/host/latch_model.c`, `driver/zephyr/lib/board/Kconfig` (help text),
  `include/yakogl_board.h`.
- `board_show` of a ring address clears nothing and copies nothing: it flips
  and returns 0. The ring is allocated at the first acquire and kept. An
  acquire after a release clears by the rule in "What the area around the
  window shows".
- Board check, X2: gl_test, then the six scenes of the slice above at swap
  interval 0. `board_show_copies()` is 0, the captures show whole frames in a
  black surround (terrain, shadow and refract over many frames), no GPU
  reset, and the picture values match. Compare the swap column with the slice.
  Then one Slint image, to see that the single-buffer path did not change,
  and the ring surface destroyed before a single-buffered window is shown: the
  capture has the new window.

### 4. Pi 4 family: a probe of the tall framebuffer and the HVS

- Files: a new probe under `tools/probes/rpi_4/`; no library code.
- It asks for 1280x2880, prints the grant, pans between four plain colours at
  several rates, and logs for each pan the frame counter, the active list and
  the plane's pointer. It writes no HVS register.
- Board check: the reTerminal with its HDMI capture. The result picks the row
  of the table in "The Pi 4's flip and busy answer".

### 5. Pi 4 family: the board lends the ring

- Files: `driver/zephyr/lib/board/rpi4/board_rpi4.c`, a read-only HVS reader
  beside it, `driver/rust/src/board/rpi4.rs` (which row each buffer starts at,
  the busy rule, the steps of `home`, tests), `driver/rust/src/ffi/board.rs`,
  `driver/rust/include/yakogl_drivers.h`, `driver/zephyr/lib/board/Kconfig`,
  `src/osal/zephyr_v3d.c` (`.display_busy`). `board_rpi4.c` gets `home` in `scanout_release` and before the
  copy in `board_show`, and the refusals between the ring and a view.
- Host tests in `rpi4.rs`: `home` from each of the four screens, with the last
  pan taken and not yet taken; it never writes a held screen; a refused pan or
  a screen 0 that stays held leaves the row as it was, and the next show tries
  again; a ring acquired right after a release starts in a free buffer.
- Board check: the reTerminal, gl_test and the six scenes, as in change 3,
  and the record screen at the end. Then the release, with captures: end a
  ring surface on each of the four screens in turn. The last frame must stay.
  A single-buffered window shown next must appear, and so must the swaps of a
  second surface that was refused while the ring was lent. Then a new ring
  surface, smaller than the first: black around it, nothing of the old frame.
  Last, one run on the Pi 4, because its firmware memory may be set
  differently.

### 6. Pi 4 family: `wait_vblank` from the HVS frame counter

- Files: `src/osal/zephyr_v3d.c`, `board_rpi4.c`, `rpi4.rs`.
- Board check: the reTerminal, one light scene at interval 1 runs at the
  refresh rate and at interval 0 does not.

### 7. i.MX8MP: remove the screen-buffer option

- After change 3 only single-buffered windows are copied on the X2.
  `CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS` then has one sensible value,
  three: one scanned, one pending, one to copy into. They are allocated at the
  first copied show, fewer when the carve-out is short, so the option can go.
- Files: `driver/zephyr/lib/board/Kconfig`, `board_imx8mp.c`,
  `imx8mp/host/run.sh`, `latch_model.c`, and the image settings that name it.
- Board check: the X2, one Slint image without the view.

Changes 1 to 3 and 4 to 6 are independent, except that 5 needs 2.

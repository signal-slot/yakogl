<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Showing an EGL window without a CPU copy (Armadillo-X2, Pi 4 family)

A window smaller than the screen is copied by the CPU at every swap on the
Armadillo-X2 and on the Pi 4 and reTerminal. This note chooses the design that
removes the copy: the board lends EGL a ring of screen-shaped buffers, EGL
draws the window into the top-left corner of each, and a show is a flip. The
Armadillo-X2 gets the ring. The Pi 4 family keeps its copy, because its
firmware gave no way to build one. The note also gives the rejected
alternatives and the changes in order.

Where it stands:

- EGL and the OSAL's ring op (change 2) are in the tree. No board supplies the
  op yet, so every board still shows a window as "What happens today" says.
- The X2's flip that does not wait (change 1) was written and checked on the
  board, then taken out of main again because it broke the target's checks
  (`85d25da8b`). It has to land again.
- The board answered the X2's flip question, except for a write just before
  the VSYNC, which is open ("The X2's flip and busy answer").
- The probes of the Pi 4 family have run. Its changes that need a ring are
  dropped ("What the firmware grants").

Line numbers are those of `2cce728e8`.

## The choice in short

1. A new optional OSAL op, `scanout_acquire`, gives EGL the window's colour
   buffers: physical addresses, one stride, and how many. The board owns the
   memory. `scanout_release` gives the ring back.
2. Each buffer has the screen's pitch and the screen's rows. The window is at
   its (0,0), the rest is black.
3. The ring has four buffers. EGL picks the next one with the existing
   `display_busy`, as on the AM62P (`docs/notes/am62p-flip-latch.md`).
4. On the X2 the ring is in the GPU carve-out, and the LCDIF flips by address
   without waiting. The Pi 4 family supplies no op and keeps its copy.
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
It goes on doing both.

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
  where only the firmware's own memory can be shown, as with the Pi 4 family's
  pan.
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
outlives this one. The X2 has nothing to do for that: a copied show flips to
one of the board's own screen buffers, whatever the LCDIF scans.

There is one ring because there is one screen. A second window surface alive
at the same time gets `-EBUSY` and takes today's path. Its copy must not go
into a lent buffer: the X2 copies into its own screen buffers, which it
allocates at the first copied show as now.

## What the area around the window shows

Black. The display scans a whole screen from each buffer's first row: the
LCDIF has one layer the size of the mode (`driver/rust/src/ip/lcdifv3.rs`,
`configure`). So each buffer needs the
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
  fills a colour target (`src/vivante/backend.rs`, `rs_clear_of`) or resolves
  a 4x window only when its width is a multiple of 16 and its height of 4,
  so it writes no padding.

On the X2 the console is a UART, so a ring takes no text off the screen.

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
the next VSYNC. The latch thread hides the spin but holds up to three buffers
(scanned, latching, asked), so a ring that never waits would need five. The
design replaces the thread by a flip that does not wait. State: `shown` and
`pending`.

1. Read `SHADOW_LOAD_EN`. If it is clear, `pending` was taken: it is `shown`
   now.
2. Write the new address P. All ring buffers are below 4 GiB, so only the
   low word changes and the write is one store.
3. Read `SHADOW_LOAD_EN` again. If it is still set, the old `pending` was
   never taken and is free. If it went clear, a VSYNC fell in between and took
   either the old `pending` or P. Then the old `shown` is free, and the old
   `pending` counts as `shown`.
4. Set `SHADOW_LOAD_EN`; `pending` is P.

In both cases at most two buffers are busy. `display_busy` repeats step 1 and
answers `shown` and `pending`. The scanned address cannot be read: the address
register reads back the last write.

This rests on a later flip replacing the pending one: the address written
while `SHADOW_LOAD_EN` is set is the one the VSYNC loads. Nothing seen on the
Armadillo-X2 contradicts it, so the ring of four goes ahead. The evidence is
the HDMI captures of `tools/probes/armadillo_x2/lcdif_flip`, which held pairs
of writes and then streamed them
(`tools/cts/log/2026-12-30-x2-probe-0cee9c6b-lcdif-flip/`), and the check of
change 1, which showed whole pictures with one and with three screen buffers
(`tools/cts/log/2026-12-31-x2-glmark2-0d5fb15c-flip/`).

**Open: a write just before the VSYNC.** A controller could take an address
written in the last microseconds one frame late: it would load the first
address at that VSYNC and the second at the next. The board has not been asked.

- A held pair ends on the second picture in either case, and the held pairs
  wrote the second address no closer than 200 us to the VSYNC.
- The probe's stream writes the second address at once or halfway to the
  VSYNC, and a few captures can miss a single frame of the first colour.
- No VSYNC was placed between the steps of the write. Change 1's host tests
  did that, on a model that loads the address written last, so they tested the
  rule and not the hardware. `85d25da8b` removed them with change 1, and they
  come back when it lands again.

The probe has four late arms for this ("The late arms" in
`tools/probes/armadillo_x2/lcdif_flip/README.md`): in every frame red is
pending and green is written 200, 60, 20 or 5 us before the VSYNC. They have
not run on the board. A share of red pictures clearly above what the raced and
skipped pairs explain means a late load. The busy answer then has to count one
more buffer as held, and the ring needs a fifth buffer.

### The Pi 4 family: no ring

The Pi 4 and the reTerminal keep the copy, with its CPU time and its tearing.
Neither of the two ways tried to show a buffer without it worked, as measured
on the reTerminal (CM4, not the Raspberry Pi 4).

## What the firmware grants

The ring was to be one firmware framebuffer four screens tall, flipped by a
pan. The firmware refuses it
(`tools/cts/log/2026-12-30-reterminal-display-557bb968-fbpan/`):

| Screen | Granted at most | Refused | Rows in memory the refusal answers |
|---|---|---|---|
| 1280x720 | 1280x2160 | 1280x2880 | 2560 |
| 1824x984 | 1824x1968 | 1824x2952, 1824x3936 | 2560 |

- The refusal is already handled: `rpi_fb_alloc_virtual` returns `-ERANGE` or
  `-EIO`, and `board_rpi4_init` prints the grant and asks for one screen
  again.
- The same 2560 rows at both widths suggest a cap on the height, not on the
  memory. If so, a framebuffer of at most 640 rows might be granted four
  screens. That is an inference and is untested; it would also change how the
  display scales the picture.
- The probes ran under the runner's minimal `tryboot.txt`, which replaces
  `config.txt` for that boot, so none of Linux's overlays or settings applied.
  Another firmware or `config.txt` was not tried.

### Other means on the Pi 4 family

| Means | Outcome |
|---|---|
| Taller framebuffer, pan (the choice until the probe) | four screens are refused, see above |
| Firmware plane, `SET_PLANE` (0x00048015, used by Linux's `vc4_firmware_kms.c`) | no usable path: the firmware left the tag unanswered, and no plane appeared on the screen (`tools/cts/log/2026-12-31-reterminal-display-b47e7498-fbplane/`). Why is not known; another firmware or `config.txt` was not tried |
| Writing the HVS display list ourselves | rejected, not tried: two owners of one block; the firmware may rewrite the list at any time |
| `SET_PHYSICAL`/`ALLOCATE` again per frame | rejected: a mode set; it resets the offset (`rpi_mbox.h`) |

### What a later attempt would need

A firmware or `config.txt` that grants four screens, or shows a plane, comes
first. With a tall framebuffer the rest is:

- **Flip**: `rpi_fb_pan` (`SET_VIRTUAL_OFFSET`, `rpi4/rpi_mbox.c`). The
  firmware answers before the screen changes. `SET_VSYNC` is no help
  (`rpi4/rpi_mbox.h`).
- **Busy answer**: from the display block (HVS), read and never written. At
  1280x720 the probe could read the scanned row from the plane's fetch
  address, a pan was taken at a frame step, and a later pan replaced an earlier
  one (the `fbpan` slice). The answer is the buffer scanned, the buffer panned
  to last and every buffer panned to since the last frame start seen.
- **Back to row 0**: a copied show writes screen 0 and never pans. So at the
  release, and before a later copy, the board has to bring the last frame to
  screen 0 and pan there, without writing a scanned screen, and answer an
  error rather than copy where nothing can be seen.
- **While the ring is lent**: there is no spare screen, so
  `board_show` of any other window answers `-EBUSY` and `board_window()` hands
  out a plain window. Once it has handed out a view (`s_view`, the same
  memory), the op answers `-ENOTSUP`.
- **Buffers**: each starts at a whole screen row, which at 1280x720 is also a
  page start.
- **Console**: its text would be in one buffer of four and flicker, so it goes
  to the UART only while the ring is lent.

## What each GPU demands of the render target

| GPU | Pitch | Base address | Evidence |
|---|---|---|---|
| GC7000UL (X2) | `PE_COLOR_STRIDE` in bytes, linear; even whole pixels | the LCDIF wants 8 bytes, the board allocates on 64 | `src/vivante/backend.rs:3093`; `draw_pitch` |
| V3D 4.2 (Pi 4 family) | raster stride in bytes, 20 bits | mapped by 4 KiB pages; `map_phys` keeps the offset in the page | `src/v3d/backend.rs`, `V3dJobTarget::stride`; `src/osal/zephyr_v3d.c`, `z_map_phys` |
| LCDIF | a multiple of 64 bytes, at most 65535 | 8 bytes, below 2^36 | `driver/rust/src/ip/lcdifv3.rs`, `check_layer` |

- The X2's pitch is 1920 * 4 = 7680 bytes, a multiple of 64. The Pi's 5120
  meets the V3D's rule. Both paths already draw at a view's wider pitch.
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

- With the ring, the two library buffers (1,920,000 B each at 800x600) and the
  X2's screen buffers (1 to 3 screens) are not allocated. Against
  `SCREEN_BUFFERS=3` the X2 needs 4.5 MB more, against the default 1
  21 MB more.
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
- The Pi 4 has no `.wait_vblank`, so interval 1 does not pace there. Change 6,
  which was to add it, is dropped with the ring.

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
| the picture was looked at | no | required before each change lands |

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
| Pi 4 family (Pi 4, reTerminal) | the firmware refuses four screens and showed no plane ("What the firmware grants") |
| the carve-out has no four screens | no memory for the ring |
| i.MX8MP with route 3 (`board_route3.c`) | the M7 owns the flip and has its own ring; the op answers `-ENOTSUP` |
| Verdin iMX95 (`board_verdin_imx95.c`) | the board is away; its display takes an address, so it can supply the op later |
| STM32MP257F-DK | its display code belongs to plan #629; it can supply the op later |
| Pi 5 (`board_bcm2712.c`) | the board layer gives no window yet; the op fits its framebuffer when it does |

The i.MX 8M Nano and the OK3572-C have no screen in the board layer. The AM62P
and NanoPC-T6 do not copy. The Orange Pi Zero 2W scans the window in place and
waits for the blanking.

## The changes, in order

Each line is one pull request. Board results are slices under
`tools/cts/log/`. A new test declares its gate row in its own header. The
numbers stay as first given; 5 and 6 are dropped.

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
- Written as `0d5fb15cb` and checked on the X2 (the slice named in "The X2's
  flip and busy answer"), then taken out of main again by `85d25da8b`. It has
  to land again.
- Board check, X2 with its HDMI capture: first two plain colours, the second
  flipped while the first is pending, and the capture must show the second.
  Then glmark2 with `SCREEN_BUFFERS` 1 and 3: whole pictures, no GPU reset,
  timing at 1 as before.

### 2. EGL and the OSAL: the ring op, supplied by nobody

- Files: `include/gles_osal.h`, `src/core/osal/mod.rs`, `src/abi_layout.rs`,
  `src/abi_layout_check.c`, `src/gl/egl.rs`, `src/osal/osal_internal.h`,
  `src/osal/OSAL_NOTES.md`, a new `tests/egl_scanout_ring.rs`. The Zephyr
  side (an answer to `OSAL_QUERY_SCANOUT` in the OSAL's `z_query`, over weak
  hooks of `driver/zephyr/lib/board/common/board.c`) comes with the first
  board that supplies the pair, in change 3.
- In the tree.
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

### 4. Pi 4 family: probes of the firmware

- Done: `tools/probes/rpi_4b/fb_pan` (the tall framebuffer and the HVS) and
  `tools/probes/rpi_4b/fb_plane` (`SET_PLANE`), both run on the reTerminal. No
  library code. The outcome is in "What the firmware grants".

### 5 and 6. Dropped

The lent ring on the Pi 4 family (5) and its `wait_vblank` from the HVS frame
counter (6).

### 7. i.MX8MP: remove the screen-buffer option

- After change 3 only single-buffered windows are copied on the X2.
  `CONFIG_YAKOGL_BOARD_IMX8MP_SCREEN_BUFFERS` then has one sensible value,
  three: one scanned, one pending, one to copy into. They are allocated at the
  first copied show, fewer when the carve-out is short, so the option can go.
- Files: `driver/zephyr/lib/board/Kconfig`, `board_imx8mp.c`,
  `imx8mp/host/run.sh`, `latch_model.c`, and the image settings that name it.
- Board check: the X2, one Slint image without the view.

Changes 3 and 7 need change 1 back in the tree.

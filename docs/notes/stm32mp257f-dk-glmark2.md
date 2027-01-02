<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2-es2 on the HDMI panel (layout, build and run length)

The STM32MP257F-DK's glmark2-es2 on HDMI: the memory map above 0xa0000000,
the image and its build, the run length, the display path, and what the board
shows now: the verdict on each default scene, in the console frame dump and on
the HDMI output, is in the table of section 6.2, and the window is scanned in
place. The 5x5 blur, terrain and refract are slower than the display; terrain
and refract are bound by the GPU.

No score, frame time or count of a run is written here: they live in the
slice directories under `tools/cts/log/` that the sections name. Issues #7
and #1281.

## 1. The memory map above 0xa0000000

Sources: the glmark2 overlay `driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_stm32mp257fxx_a35.overlay`
(called "overlay" here), the board DTS `driver/boards/st/stm32mp257f_dk/stm32mp257f_dk_stm32mp257fxx_a35.dts`,
`driver/zephyr/lib/board/stm32mp2/app.overlay` (only the GPU node's clock; it
sets no memory), and the runner `tools/board-stm32mp2.sh` (`LOAD_END`).

| range | size | what | declared in |
| --- | --- | --- | --- |
| 0xa0000000 - 0xafffffff | 256 MiB | the image: `zephyr,sram` (`a35_ddr_section`), link and load address. Most of the image is its 96 MiB heap, a BSS arena (`prj.conf`) | board DTS |
| 0xb0000000 - 0xbeffffff | 240 MiB | `gpu_carveout_glmark2`, no-map: the GPU's whole pool and the glmark2 window | overlay (`&gpu` memory-region) |
| 0xbf000000 - 0xbfffffff | 16 MiB | `ltdc_fb`, no-map, `chosen yakogl,ltdc-fb`: the LTDC driver's own frame buffer. The LTDC node's `fb-size` is 8 MiB, which the driver uses (one 1080p XRGB8888 frame, 8294400 B); the upper 8 MiB are unused | overlay |
| 0xc0000000 - 0xfa7fffff | about 1 GiB | nothing declared (System RAM) | board DTS: RAM 0x84000000 + 0x76800000 |
| 0xfa800000 - 0xfe7fffff | 64 MiB | `gpu_reserved`, the board's GPU area; **not used by this image**: the overlay's `&gpu` memory-region replaces it | board DTS |
| 0xfe800000 - 0xfeffffff | 8 MiB | LTDC secure layer (RISAF4 region 13), not used | `stm32mp257f-dk-display-bringup.md` |
| 0xff000000 - 0xffffffff | 16 MiB | LTDC rotation buffer (region 14), not used | same |

Checks, all met:

- **No overlap.** The image ends at 0xb0000000, where the carve-out starts;
  the carve-out ends at 0xbf000000 (0xb0000000 + 0x0f000000), where `ltdc_fb`
  starts; `ltdc_fb` ends at 0xc0000000, below `gpu_reserved` and both LTDC
  secure areas.
- **4 MiB alignment and below 4 GiB** (the GC MMU's and the LTDC's 32-bit
  `CFBAR`'s need): 0xb0000000 and 0xbf000000 are multiples of 4 MiB; the
  carve-out is 240 MiB, 60 of the 64 slave tables (`GC_STLB_COUNT`, `gc_internal.h`);
  the highest address used is below 0xc0000000.
- **The go window.** The runner accepts an image whose header footprint is at
  most `LOAD_END - 0xa0000000`, 256 MiB (`LOAD_END=0xb0000000`). The image's
  header footprint must fit that window (load window `0xa0000000..0xb0000000`);
  check each build with `tools/board-stm32mp2.sh --dry-run run <zephyr.bin>`.
  The footprint is the 96 MiB heap plus the image and moves with each commit,
  so no byte count is kept here.
  The carve-out is a run-time mapping, not part of the loaded file.
- **ltdc_fb against the largest mode.** The LTDC driver takes
  `min(region, fb-size)` = 8 MiB and refuses a mode whose one frame does not
  fit (`mode_fits`). 1920x1080 XRGB8888 is pitch 7680, 8294400 B: it fits with
  94208 B to spare. 1280x720 fits. The driver holds one frame, not two.
- **Virtual space.** Zephyr maps the carve-out (`gc_render.c`,
  `k_mem_map_phys_bare`) into the kernel's virtual window, which starts at
  0xa0000000 and is `CONFIG_KERNEL_VM_SIZE` long; free pieces are handed out
  from the top down. The LTDC driver maps `ltdc_fb` 1:1
  (`K_MEM_DIRECT_MAP`), so the window must end at or below 0xbf000000: else
  the carve-out's mapping can take that address first and the frame buffer's
  mapping fails. The conf sets `CONFIG_KERNEL_VM_SIZE=0x1f000000`: the window
  is 0xa0000000-0xbf000000, 496 MiB. It holds the image and the carve-out
  (240 MiB), and the rest is for the device mappings and run-time
  allocations.
- **Bus-master access.** The carve-out is System RAM inside RISAF4 region 9
  (non-secure, CID0/1 read/write), not the known-open region 10. The GPU and
  the LTDC both reach their memory (section 6.6). `board_window()` checks the
  window with `stm32_ltdc_board_fb_check` (a `display_power:` line says region
  and verdict).

`tests/stm32mp2_reserved_memory.rs` checks the board overlays'
`reserved-memory` nodes: no overlap with each other or the image, and none
across the end of the kernel's virtual window.

## 2. The image and how to build it

The board layer is on (`CONFIG_YAKOGL_BOARD`, with OP-TEE's watchdog
`CONFIG_YAKOGL_STM32MP2_WDOG`, which the layer requires); the GPU is the
STM32MP257F's `GCNANOULTRA31_VIP2` (`CONFIG_YAKOGL_VIVANTE_ST`). Values that the
run depends on:

| Kconfig | value |
| --- | --- |
| `CONFIG_YAKOGL_STM32MP2_LIFETIME_S` | 900 |
| `CONFIG_KERNEL_VM_SIZE` | 0x1f000000 |
| `CONFIG_YAKOGL_VIVANTE_ST` | y |
| `CONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE` | 100663296 (96 MiB) |
| `CONFIG_GLMARK2_SIZE` | "800x600", the `Kconfig` default, as on the other boards |
| `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET` | y, the default (section 6.4) |

The command (from the repository root, `-Werror` on our C files as the gate's
Zephyr image rows build them):

```
ZEPHYR_WS=<west workspace> ZEPHYR_SDK_INSTALL_DIR=<zephyr sdk>
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d <build dir> \
  <repository>/driver/samples/zephyr/glmark2 -- "-DZEPHYR_MODULES=$mods" \
  "-DYAKOGL_DIR=<repository>" -DYAKOGL_WERROR=ON "-DGLMARK2_SRC=<glmark2 sources>"
```

The build needs no `hal_stm32` among the modules: the image of
`tools/cts/log/2027-01-02-mp2-glmark2-f75fe425-clear-display/` was built without
it.

Add `'-DCONFIG_GLMARK2_ARGS="-b build"'` (the double quotes are part of the
value) for a one-scene image; without them Kconfig refuses the string. A
window of the HDMI mode's size takes
`'-DCONFIG_GLMARK2_SIZE="1920x1080"'`; both sizes are scanned in place
(section 4). The image must fit the runner's load window
`0xa0000000..0xb0000000`; `tools/board-stm32mp2.sh --dry-run run <zephyr.bin>
<logdir>` checks it (the go window, the AArch64 header and the watchdog
marker).

## 3. Run length

The layer's lifetime is `CONFIG_YAKOGL_STM32MP2_LIFETIME_S`, default 20 s; the
glmark2 conf sets **900**. `stm32mp2_wdog.c` arms OP-TEE's watchdog (32 s) at
boot and feeds it every second until the lifetime, then the layer resets the
board through PSCI. So a 32 s bound applies only to a hang, and a run can last
up to 900 s.

**The whole default list fits one boot.** 33 scenes of 10 s are about 330 s,
plus about 0.2 s per shader compile (`prj.conf`: a few minutes in all),
under 900 s. The one-shot is one `go` per boot, and nothing in the image
limits the list to a scene.

Pairing with the runner (`tools/board-stm32mp2.sh`):

- `RUN_BOUND` (default 120 s) is the bound on the image's end, and
  `RETURN_BOUND` (default 180 s) the bound on Linux coming back after it; the
  wait is `RUN_BOUND + RETURN_BOUND` (300 s by default), counted from the
  reboot command. The image's own clock starts later: Linux shuts down and
  U-Boot loads the image first, and the layer's lifetime (900 s) counts from
  the image's boot. So `RUN_BOUND=900` is too short: boot plus the lifetime
  already exceeds it. A 33-scene run must pass **`RUN_BOUND=960`** (the
  lifetime plus about 60 s of lead-in; the runner header says the same), and
  the total wait is then 960 + 180 = 1140 s. A normal run ends on its own well
  before that; the 960 s only matters when the image hangs or never prints its
  end, so the wait is not cut short by the layer's reset.
  `WDOG_BOUND` (default 120 s) replaces both bounds when the run is started
  with `--expect-watchdog` (an image that is meant to end by the layer's
  watchdog reset): the wait is then `WDOG_BOUND` seconds from the reboot
  command. A glmark2 run ends on its own and does not use it.
  The runner's defaults stay as they are: a session passes its own bound.
- A one-scene run (`-b build`) ends at the end of that scene; the lifetime is
  only the upper bound.
- The same image also boots standalone from the board's microSD
  (`tools/mp2s_session.sh`, `stm32mp257f-dk-standalone.md`).

**What a score means.** The 10 s scene is glmark2's measurement window, as on
the other boards, and the window is the same 800x600, so the DK's score is
comparable with theirs. A scene faster than the display's refresh is held at
it (section 6.3). The pictures are read by eye
(`imx8mp-glmark2-pictures-by-eye.md`).

## 4. The display path it scans out through

HDMI on the DK is LTDC -> DSI -> ADV7535 -> HDMI, four DSI lanes, not LVDS
(`stm32mp257f-dk-display.md`). The yakogl devices are `yakogl,stm32-ltdc`
(0x48010000), `yakogl,stm32-dsi` (0x48000000) and `yakogl,adv7535` on `&i2c2`
(0x40130000), in `driver/zephyr/lib/board/stm32mp2/stm32mp257f_dk_display.dtsi`,
which the glmark2 and gl_test overlays include. The mode is 1920x1080@60 when
the EDID prefers it, else 1280x720@60; 1080p60 is the largest the bridge
accepts. `fb-size` 0x800000 holds one 1080p XRGB8888 frame (pitch 7680). In
the glmark2 overlay `ltdc_fb` is 16 MiB and the driver uses its first 8 MiB.

The glmark2 side:

- `NativeStateBoard` makes the window from `board_window(W, H)` with `W x H`
  from `CONFIG_GLMARK2_SIZE`. An 800x600 window (pitch 3200) is in the GPU
  carve-out, and `board_show()` points the LTDC's layer at it with a layer
  window of its size and pitch (top left of the screen, the background outside
  it).
- EGL double-buffers the window in a ring of three: the native window and two
  buffers of its own from the carve-out, 64-byte aligned. `board_show()` flips
  the layer to the buffer just rendered and waits for the one reload in
  `set_fb`. A ring buffer is scanned once `stm32_ltdc_board_fb_check` has
  accepted it: its base on the LTDC's 8-byte bus, its range in memory the
  LTDC may read. A window of the mode's size is flipped in the same way, as
  the full screen.
- The fallback is a copy into `ltdc_fb`, for a window that neither in-place
  path takes, such as a buffer the LTDC may not read or one off its bus
  alignment.
- On both in-place paths a buffer shown twice in a row is taken as rendered in
  place and is not scanned: from then on it is copied into the board's second
  window buffer, or into `ltdc_fb` when the second is the one scanned, until
  another buffer is shown. A window taller than the mode has no second buffer,
  so its repeated part goes into `ltdc_fb` each time. The mode-sized path has
  had this rule since f41f811e5; `host/show_model.c` in the board layer's
  directory pins it there.
- Every copy is counted in the `board: show time` lines, and each reason is
  printed once.
- `eglSwapBuffers` shows the frame of the swap before (`src/gl/egl.rs`), so
  the HDMI output is two frames behind a console frame dump of the frame being
  drawn.

## 5. Follow-ups

None is listed here: open work is in GitHub issues.

## 6. What the board shows

### 6.1 Runs

The slices below are of one commit, which each `slice.txt` names, with the
image's default lane-z profile and the flop reset on, at 800x600.

- `tools/cts/log/2027-01-01-mp2-glmark2-a799bb7f/`: the 33 default scenes,
  booted standalone from the microSD, a by-eye verdict per scene and boot from
  NanoKVM frames of the HDMI output.
- `tools/cts/log/2027-01-01-mp2-glmark2-a799bb7f-dump-d/` (table rows 0-10),
  `-dump-e/` (rows 11-21) and `-dump-f/` (rows 22-32): one scene a boot, each
  judged in the decoded console frame dump
  (`tools/cts/mp2-glmark2-dumps.sh`, `tools/cts/glmark2-fb.py`) and in a
  NanoKVM frame of the same scene.

The NanoKVM capture shows limited-range BT.709 values decoded as full-range
BT.601 (black reads as 16); ST's own Linux desktop reads the same way on that
output. Put a dump through the same conversion before calling a colour wrong.

The NanoKVM answers a screenshot request with the frame of the request before
it: take two screenshots and use the second
(`tools/cts/log/2027-01-01-mp2-glmark2-ad981bff-terrain-list/`).

The `mp2` column of `tools/cts/glmark2-pictures.txt` holds the looked-at lines
of `tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7/`. The tally against another
board's column does not decide a scene: the poses and the pictures' crc differ.
By eye decides.

### 6.2 Per-scene table

Default benchmark order, numbered from 0 as in `tools/cts/glmark2-pictures.txt`.
*Dump* and *KVM* are the verdicts of the slices in 6.1. *Old fault* is the
group of 6.7 that the scene's wrong picture of the first runs belonged to.

| # | scene | dump | KVM | old fault |
| --- | --- | --- | --- | --- |
| 0 | build use-vbo=false | right | right | G3 |
| 1 | build use-vbo=true | right | right | G3 |
| 2 | texture nearest | right | right | G6 |
| 3 | texture linear | right | right | G6 |
| 4 | texture mipmap | right | right | G6 |
| 5 | shading gouraud | right | right | G3 |
| 6 | shading blinn-phong-inf | right | right | G3 |
| 7 | shading phong | right | right | G1 |
| 8 | shading cel | right | right | G1 |
| 9 | bump high-poly | right | right | G3 |
| 10 | bump normals | right | right | G1 |
| 11 | bump height | right | right | G3, G2 |
| 12 | effect2d 3x3 edge | right | right | G6 |
| 13 | effect2d 5x5 blur | right | right | G6 |
| 14 | pulsar | right | right | none |
| 15 | desktop blur | right | right | G6 |
| 16 | desktop shadow | right | right | none |
| 17 | buffer map, not interleaved | right | right | none |
| 18 | buffer subdata | right | right | none |
| 19 | buffer map, interleaved | right | right | none |
| 20 | ideas | right | right | G1 |
| 21 | jellyfish | right | right | G2 |
| 22 | terrain | right | right | G1 |
| 23 | shadow | right | right | G6, G1 |
| 24 | refract | right | right | G1 |
| 25 | conditionals fs0 vs0 | right | right | G2, G5 |
| 26 | conditionals fs5 vs0 | right | right | G2, G5, G1 |
| 27 | conditionals fs0 vs5 | right | right | G2, G5 |
| 28 | function low | right | right | G2, G5 |
| 29 | function medium | right | right | G2, G5, G1 |
| 30 | loop fragment-loop=false | right | right | G2, G5 |
| 31 | loop fragment-uniform=false | right | right | G2, G5 |
| 32 | loop fragment-uniform=true | right | right | G2, G5, G1 |

The 33-scene slice notes two things seen in single KVM frames: a short broken
lit line inside the tube's shadow in ideas (20), not compared with another
board, and a small lit opening between the tail's shadow and the body's in
shadow (23), closed in the next frame.

The shadow scene (23) had a second, later fault: dark blocks over the floor and
no horse shadow from 020b7c735 (owned tiled storage by default) on
(`tools/cts/log/2026-12-30-mp2-glmark2-d9581af4-shadow/` is right,
`-020b7c73-shadow/` wrong). 6ebef51dc (SINGLE_BUFFER 2 for a draw with only a
super-tiled depth surface) is the fix made for it, and the slices of 6.1 show
the scene right. No DK run has an image that differs in that commit alone.

### 6.3 The display and the slow scenes

A show is one vertical-blanking reload, so the display allows one frame a
period. A show waits for that reload only: with a second frame wait after it,
a frame that rendered in under two periods took three, and the copy of a window
into `ltdc_fb` took a period of its own (P1). Every show in the 33-scene slice is in place and none is copied, so
the scenes that draw faster than the refresh sit at it; their frame rate says
nothing about the GPU. The 5x5 blur (13), terrain (22) and refract (24) take
longer than a period. Terrain and refract are bound by the GPU (P2, P3):
nothing in the present path waits for refract, whose frames leave the GPU
almost never idle.

### 6.4 The lane-z fault

`stm32mp257f-dk-lane-z.md` has the history. What holds:

- The first reading, a float literal in the instruction read wrong in lane z,
  was refuted on the board. The constant-file placement it led to
  (4bba247ee) changes nothing there.
- The GPU came up without galcore's PPU flop-reset job, and lanes z and w then
  read wrong in a way that differs from boot to boot. The ring init runs that
  job by default since 63cd4bafb
  (`CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET`).
- With the job on, none of the ST profile's compiler lowerings is needed for
  right results (dEQP-GLES2
  `tools/cts/log/2026-12-29-mp2-gles2-f521b3ae-splitsoff/` and its three
  sibling slices, named in the lane-z note's 6.14; all from warm boots). The profile keeps the
  fragment and vertex `mul`/`mad` splits for speed (6.14 there). The dot-product lowering
  (a40822e0c) and the vertex output split (c8a66147d) were taken out again
  (1a28d2f91). An image built with the flop reset off has neither of them.
  The vertex split is not free: it costs refract GPU time (P3).

### 6.5 What the host models

The host harness runs the scenes through the Vivante back end with the ST
profile and the DK's 240 MiB pool with no GL error, refused program or pool
exhaustion. It draws nothing, so it is no picture reference: pictures and GPU
time are the board's.

### 6.6 The layout on the board

From the console of `tools/cts/log/2027-01-01-mp2-glmark2-a799bb7f/`
(`boot1.console.txt`): the carve-out is mapped (`carveout: 0xb0000000 (240 MiB)
at 0xafe00000`), the GPU MMU's master table is at 0xb0000000 with the carve-out
identity-mapped, the window is at 0xb0060000 and `ltdc_fb` at 0xbf000000, and
both are in `risaf4 region 9`. So the VM window of section 1 holds, and both
the GPU and the LTDC reach their memory.

### 6.7 Findings by cause

G1 to G6 are the groups of wrong pictures of the first runs, judged by eye
against the i.MX8MP, which draws them right with the same compiler. None of
their symptoms is in the slices of 6.1.

- **G1, speckle or 2-pixel stripes on fragment colour paths; G2, torn, missing
  or displaced vertex geometry; G3, lit surfaces blotched, saturated or too
  bright; G6, blue raised on 2-pixel columns** in textured scenes. Cause, as
  far as the lane-z note supports one: the per-boot wrong lanes z and w of 6.4,
  removed by the flop reset (63cd4bafb). The note's evidence is dEQP-GLES2 and
  gl_test; no glmark2 run isolates one change for one scene. For these scenes
  the evidence is that the symptom is gone: first in
  `tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7/`, whose image had 4bba247ee,
  a40822e0c, c8a66147d and the flop reset together, and then in the slices of
  6.1, whose image no longer has a40822e0c's or c8a66147d's lowering. So those
  two are not what keeps the pictures right, and 4bba247ee was refuted as a
  cure (6.4). G6 was once put down to a fault of `texld` results; the lane-z
  note does not bear that out.
- **G4 was withdrawn**: its differences (14, 16 to 19) were the reference's
  animation or wave phase, not faults.
- **G5, darker grid scenes**, was the symptom of G2's missing triangles.
- **P1, the display ceiling was the copy of the window, not the GPU.** An
  800x600 window was copied into `ltdc_fb` every frame. ee582101b scans it
  through a layer window and flips the ring; the LTDC check then still refused
  EGL's two buffers, asking for a 4 KiB base that was only a proposal.
  ae0eea64c asks for the LTDC's 8-byte bus (`FB_ALIGN` in
  `driver/rust/src/soc/stm32mp2/display.rs`), and fd1140a24 flips a window of
  the mode's size too. Confirmed: the 33-scene slice of 6.1 scans every show in
  place with none copied; the mode-sized window is
  `tools/cts/log/2026-12-30-mp2-glmark2-2670d722-mode-ring-before/` and
  `-fd1140a2-mode-ring-after/`.
- **P2, terrain is bound by the GPU**, at the core clock the firmware sets.
  `chain_open_kick` moves most of its wait from `gl` to `swap` and is a small
  gain, not a fix
  (`tools/cts/log/2026-12-29-mp2-glmark2-b1f028f3-slow-chainkickab/`). The
  lane-z lowerings as a whole are not its main cost: with none it is slower
  (`tools/cts/log/2026-12-30-mp2-glmark2-f597842b-slow-lanez2/`), and with only
  the two `mul`/`mad` splits it is faster than with the four the profile then
  had (`-slow-lanez11/`), which is what the profile keeps (1a28d2f91).
- **P2, terrain's slow frames: the cause is open.** A frame has a fast or a
  slow cost. In a slow frame the first kick, the terrain's own pass, draws and
  writes what a fast one does, with the same quads, and reads far more memory;
  the reads account for the extra time
  (`tools/cts/log/2027-01-01-mp2-glmark2-4bacbf3c-terrain-kicks/`).
  - **Which frames are slow** follows the scene list, the scene's options, the
    lane-z mode and the boot. At the profile's compile (mode 0) one list had
    none in the default form or without bloom; without tilt-shift, and without
    both passes, they came at a regular interval
    (`tools/cts/log/2026-12-30-mp2-glmark2-75c96f25-terrain-series/`, which
    also has them at irregular places with no lowering, mode 2). The default
    form is not free of them: it can be slow throughout, and that goes with
    the number of frames drawn before it
    (`tools/cts/log/2027-01-02-mp2-glmark2-201012f8-counter-setup/`). Their
    interval follows the work done (the terrain-kicks slice above). Another
    list, with other options, had no slow first kick
    (`tools/cts/log/2027-01-01-mp2-glmark2-fa7426f5-terrain-phase/`), while
    the first list still had them on a later commit
    (`tools/cts/log/2027-01-01-mp2-glmark2-ad981bff-terrain-list/`).
  - **A later place in the boot is enough for them to be absent.** A second
    pass through the list in the same boot, with no state word changed, has
    none in any scene. What the later place changes is not known. The render
    target, command buffer, arena and program addresses alone do not decide it;
    vertex-buffer and texture addresses are not logged
    (`tools/cts/log/2027-01-02-mp2-glmark2-a6430a51-terrain-start/`). So judge
    a cure in the first pass after a GPU reset, against another image's first
    pass with the same list.
  - **`GL_USC_CONTROL` does not remove them**, set from the start of the boot
    (the terrain-start slice); it changes what a first kick reads and costs.
    The slow frames missing with the word in
    `tools/cts/log/2027-01-02-mp2-glmark2-6c04d9ea-terrain-usc/` came from that
    arm's place.
  - **Ruled out:** a bad stream slot and the number of slots; a conflict of the
    logged addresses; leftover bytes behind the stream (default form and
    without tilt-shift); old contents, at a kick's start, of each cache the
    invalidate mask names, the MMU's translations included; a lock to the CPU
    or the display (the terrain-kicks slice and
    `tools/cts/log/2027-01-01-mp2-glmark2-68afa407-terrain-knobs/`); the
    programs' place
    (`tools/cts/log/2027-01-02-mp2-glmark2-bf98472c-program-align/`). Not ruled
    out: a cache that misses all through the kick, a state that an
    invalidation keeps, and the front end's vertex cache.
  - **Refetched programs:** enough for a fast kick, not shown for a slow one. A
    gl_test draw of terrain's shape reads, by exclusion mostly its program,
    enough bytes an instruction to supply a fast first kick and far too few
    for a slow one
    (`tools/cts/log/2027-01-02-mp2-gltest-a752f7f3-vsfs-terrain/`). That does
    not rule it out: only the fastest of three draws is printed, and the shape
    is not terrain's own (indexed, fewer quads, no vertex textures, no depth
    buffer).
  - **Who reads the extra bytes is not known.** With
    `CONFIG_YAKOGL_STM32MP2_GC_VENDOR_SETUP=1` the kick log's `sh` and `tx`
    count. Between slow and fast kicks, fragment and vertex instructions,
    pixels, quads and texture reads stay level: the slow kick does no extra
    shading, and the reader is not the texture unit. The one memory-client
    counter, `mc`, does not count
    (`tools/cts/log/2027-01-02-mp2-glmark2-201012f8-counter-setup/`). Open:
    instruction, vertex and constant fetch, depth and colour reads, and the
    MMU's own.
- **P3, refract is GPU time that shows up in `swap`, not a present stall**: the
  GPU is almost never idle in the frame. `chain_open_kick` mostly moves the
  wait from `gl` to `swap` and gains a little
  (`tools/cts/log/2026-12-29-mp2-glmark2-b1f028f3-slow-chainkickab/`). Linear
  render targets were a part of the cost, not the main one
  (`-slow-tiledrtab/`); owned tiled storage is the default since 020b7c735.
  Vertex work is not the larger part of the GPU time
  (`tools/cts/log/2027-01-01-mp2-glmark2-63870f77-refract-models/`). A frame is
  three kicks: the clears and the model into the 1600x1200 texture, that
  texture's mipmap levels, and the model into the window. The part that follows
  neither vertices nor pixels was mostly in the first
  (`tools/cts/log/2027-01-01-mp2-glmark2-b691634a-refract-kicks/`; that
  slice's log counts bytes at about half the real number, so only its ratios
  hold: 07f451816 counts 16 bytes a step).
- **P3, refract's clears were dear because of the layout: fixed.** The resolve
  engine was told that an owned target, tiled colour or super-tiled depth, is
  linear. 416ccb401 names the real layout (`rs_clear_of`,
  `src/vivante/backend.rs`), and the first kick is cheaper for it
  (`tools/cts/log/2027-01-02-mp2-glmark2-d42f164f-clear-form/`, which also
  shows that the other difference from Mesa, the mask of a depth-only clear,
  does not matter to the cost;
  `tools/cts/log/2027-01-02-mp2-glmark2-f75fe425-clear-display/`, the default
  build). What one clear of the depth target still costs is only an estimate:
  it is not timed alone.
- **P3, refract's two speeds followed the place of its programs: fixed.** In
  one scene list refract run after shadow was slower, with the loss in the pass
  into the window at the same number of quads
  (`tools/cts/log/2027-01-01-mp2-glmark2-a74637cb-refract-levels/`), and its
  place in the list did not matter by itself.
  `tools/cts/log/2027-01-01-mp2-glmark2-7ea663fb-refract-place/` narrowed it to
  the programs of that pass. The cause is a vertex program that does not start
  on a 256-byte boundary: since 067b7815e every program the draw path uploads
  does, and the slow speed is gone, also where the vertex and fragment programs
  still lie apart, which refutes their distance
  (`tools/cts/log/2027-01-02-mp2-glmark2-bf98472c-program-align/`). Why the
  long vertex program off the boundary reads more, when a short one does not,
  is not explained.
- **P3, the vertex split on refract.** The split alone costs GPU time with both
  models it was run on
  (`tools/cts/log/2027-01-01-mp2-glmark2-46cebc48-refract-split/`), and the
  alignment leaves that cost
  (`tools/cts/log/2027-01-02-mp2-glmark2-bf98472c-program-align/`). In the
  slice of the split and in
  `tools/cts/log/2027-01-01-mp2-glmark2-c3d1894e-refract-streams/` the
  interleaved bunny alone also read much more memory with it. Two vertex
  streams over the one buffer do not cause those reads: since df5214965 the
  interleaved arrays share one stream, and the extra reads were the same
  (`tools/cts/log/2027-01-02-mp2-glmark2-c5ed0118-stream-merge/`). They are
  gone with the programs on the boundary (the align slice). In that scene both
  programs had been off it, so this scene alone does not say which of the two
  mattered.
- **P3, what is open.** Refract still takes longer than a display period and
  is bound by the GPU
  (`tools/cts/log/2027-01-02-mp2-glmark2-a6430a51-terrain-start/`). No cause is
  known for what is left, nor for why the split costs it time. The three
  changes made on the way (clear layout, program boundary, shared stream) draw
  correctly in gl_test
  (`tools/cts/log/2027-01-02-mp2-gltest-dc8a62f8-defaults/`).
- **The first scene of a boot**: two things that were timed in it are fixed.
  The frame buffer check printed over the serial console inside the first shows
  (4749427a8 keeps a passing check quiet;
  `tools/cts/log/2027-01-01-mp2-glmark2-8bdea41b-first-show/`), and the display
  chain came up inside the first scene (c4aad3f79 brings it up in
  `board_window()`;
  `tools/cts/log/2027-01-02-mp2-glmark2-f75fe425-clear-display/`).
- **R1, `GL_RENDERER` named the GC7000UL on the DK.** Done: it comes from the
  active `ChipProfile` (77c45021f).

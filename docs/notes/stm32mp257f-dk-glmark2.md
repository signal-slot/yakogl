<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2-es2 on the HDMI panel (layout, build and run length)

The STM32MP257F-DK's glmark2-es2 at 800x600 on HDMI: the memory map above
0xa0000000, the image and its build, the run length, and the first board run
(all 33 scenes, from origin/main 77956ef0d): the per-scene verdict table
against the interim am62p reference, lane-z exposure marks, the display
ceiling and the findings by cause; the by-eye column is pending. No score,
frame time or count of a run is written here: the run's numbers live in its
record, `20261204-0808-glmark2-all33-77956ef0` (section 6.1), and in the
slice directory under `tools/cts/log/` once one is added.

Status: **the first board runs are in section 6.** All 33 default scenes ran
at 800x600 on the HDMI output in one boot, from origin/main image 77956ef0d:
no failed or refused scene, no GL error, no GPU reset or fault, and the GPU
memory stayed well inside the 240 MiB pool. All but one of the pictures
differ from the interim am62p reference; the by-eye check is **pending** (no
KVM screenshot was taken). Sections 1 to 5 were checked on the host at
5b557b96d (main) before the run. The overlay, the board DTS, the board
layer's `app.overlay` and the runner's go window were compared region by
region (section 1); the DK glmark2 image builds with `-Werror` in the default
and the `-b build` variants and fits the go window (section 2). One defect
was found and fixed in the conf: the kernel's virtual window ran over
`ltdc_fb` (section 1). The first run is roadmap item 3 after the U-Boot boot
plan (#357), started from ST's U-Boot by the one-shot of
`stm32mp257f-dk-uboot-boot.md`. Issues #7 and #1281. What still needs the
board is marked **open**.

The note was first written at 226cd9a2, when 0xb0000000 was claimed twice
(the 240 MiB GPU carve-out and the 32 MiB `ltdc_fb`). 448e4b6ad moved `ltdc_fb`
to 0xbf000000 and 110080eb1 builds the image for the STM32MP257's GPU
(`CONFIG_YAKOGL_VIVANTE_ST`); the double claim is gone.

## 1. The memory map above 0xa0000000

Sources: the glmark2 overlay `driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_stm32mp257fxx_a35.overlay`
(called "overlay" here), the board DTS `driver/boards/st/stm32mp257f_dk/stm32mp257f_dk_stm32mp257fxx_a35.dts`,
`driver/zephyr/lib/board/stm32mp2/app.overlay` (only the GPU node's clock; it
sets no memory), and the runner `tools/board-stm32mp2.sh` (`LOAD_END`).

| range | size | what | declared in |
| --- | --- | --- | --- |
| 0xa0000000 - 0xafffffff | 256 MiB | the image: `zephyr,sram` (`a35_ddr_section`), link and load address. The image is 161 MiB (169000960 B) with its 96 MiB heap, a BSS arena (`prj.conf`) | board DTS |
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
  most `LOAD_END - 0xa0000000`, 256 MiB (`LOAD_END=0xb0000000`). The image's is
  169000960 B (161 MiB); `tools/board-stm32mp2.sh --dry-run run` takes it.
  The carve-out is a run-time mapping, not part of the loaded file.
- **ltdc_fb against the largest mode.** The LTDC driver takes
  `min(region, fb-size)` = 8 MiB and refuses a mode whose one frame does not
  fit (`mode_fits`). 1920x1080 XRGB8888 is pitch 7680, 8294400 B: it fits with
  94208 B to spare. 1280x720 fits. The driver holds one frame, not two.
- **Virtual space (the defect).** Zephyr maps the carve-out
  (`gc_render.c`, `k_mem_map_phys_bare`) into the kernel's virtual window,
  which starts at 0xa0000000 and is `CONFIG_KERNEL_VM_SIZE` long; free pieces
  are handed out from the top down. The LTDC driver maps `ltdc_fb` 1:1
  (`K_MEM_DIRECT_MAP`), so with the old 0x20000000 (window to 0xc0000000) the
  carve-out's mapping would take 0xb1000000-0xbfffffff when it came first, and
  the frame buffer's mapping at 0xbf000000 would fail (`d->fb` NULL, step FB
  `-ENOMEM`). The conf now sets `CONFIG_KERNEL_VM_SIZE=0x1f000000`: the window
  is 0xa0000000-0xbf000000, 496 MiB, and `ltdc_fb` is outside it. It holds the
  image (161 MiB) and the carve-out (240 MiB) with about 95 MiB for the
  device mappings and run-time allocations. That the mapping works is
  **open** (the first board line `carveout: ... at` in the console, or its
  error `is KERNEL_VM_SIZE big enough?`).
- **Open: GPU bus-master access.** The carve-out is System RAM inside RISAF4
  region 9 (non-secure, CID0/1 read/write), not the known-open region 10.
  Whether the GPU master reaches 0xb0000000 is confirmed by the first run.
- **Open: LTDC bus-master access.** `board_window()` checks the window with
  `stm32_ltdc_board_fb_check` (a `display_power:` line says region and
  verdict); whether the LTDC master reaches 0xb0000000-0xbfffffff and
  `ltdc_fb` is confirmed by the first run (open question 2 of
  `stm32mp257f-dk-display.md`).

No `reserved-memory` overlap check exists in the tree; this table is it, by
hand.

## 2. The image and how to build it

The board layer is on (`CONFIG_YAKOGL_BOARD`, with OP-TEE's watchdog
`CONFIG_YAKOGL_STM32MP2_WDOG`, which the layer requires); the GPU is the
STM32MP257F's `GCNANOULTRA31_VIP2` (`CONFIG_YAKOGL_VIVANTE_ST`). Values that the
run depends on, from the built `.config`:

| Kconfig | value |
| --- | --- |
| `CONFIG_YAKOGL_STM32MP2_LIFETIME_S` | 900 |
| `CONFIG_KERNEL_VM_SIZE` | 0x1f000000 |
| `CONFIG_YAKOGL_VIVANTE_ST` | y |
| `CONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE` | 100663296 (96 MiB) |
| `CONFIG_GLMARK2_SIZE` | "1920x1080" (the mode: scanned in place) |

The command (from the repository root, `-Werror` on our C files as the gate's
Zephyr image rows build them in `tools/check.sh`, `zephyr_werror_image`):

```
ZEPHYR_WS=<west workspace> ZEPHYR_SDK_INSTALL_DIR=<zephyr sdk>
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d <build dir> \
  <repository>/driver/samples/zephyr/glmark2 -- "-DZEPHYR_MODULES=$mods" \
  "-DYAKOGL_DIR=<repository>" -DYAKOGL_WERROR=ON "-DGLMARK2_SRC=<glmark2 sources>"
```

Add `'-DCONFIG_GLMARK2_ARGS="-b build"'` (the double quotes are part of the
value) for the one-scene variant; without them Kconfig refuses the string.
Both variants built with exit 0 at 5b557b96d. `zephyr.bin` is 13198168 B, the
header's `image_size` 169000960 B, which `tools/board-stm32mp2.sh --dry-run run
<zephyr.bin> <logdir>` accepts (the go window, the AArch64 header and the
watchdog marker).

## 3. Run length

The layer's lifetime is `CONFIG_YAKOGL_STM32MP2_LIFETIME_S`, default 20 s; the
glmark2 conf sets **900**. `stm32mp2_wdog.c` arms OP-TEE's watchdog (32 s) at
boot and feeds it every second until the lifetime, then the layer resets the
board through PSCI. So the 32 s bound of the first design applies only to a
hang, and a run can last up to 900 s.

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
  The runner's defaults stay as they are: a session passes its own bound.
  The runner is item runner-glmark2's.
- A one-scene run (`-b build`) ends at the end of that scene; the lifetime is
  only the upper bound.
- 800x600 is smaller than the panel's mode (1920x1080 or 1280x720), so
  `board_show()` copies every frame into `ltdc_fb` (the fallback, counted as
  `board_show_copied`); that copy is in the frame time. Scanning in place
  needs a window of the mode's width.

**What a score means.** The 10 s scene is glmark2's measurement window, as on
the other boards, so the DK's score is comparable with theirs (the copy
into `ltdc_fb` is the DK's own cost). The pictures are read by eye
(`imx8mp-glmark2-pictures-by-eye.md`); the DK's dEQP-GLES2 failures (the
per-boot lane-z fault of section 6.4) may show in some scenes.

## 4. The display path it scans out through

HDMI on the DK is LTDC -> DSI -> ADV7535 -> HDMI, four DSI lanes, not LVDS
(`docs/notes/stm32mp257f-dk-display.md:47`). The yakogl devices are
`yakogl,stm32-ltdc` (0x48010000), `yakogl,stm32-dsi` (0x48000000) and
`yakogl,adv7535` on `&i2c2` (0x40130000)
(`mp2_display` overlay `:47-92`). The mode is the largest the driver may choose:
1920x1080@60 when the EDID prefers it, else 1280x720@60; 1080p60 is the
largest the bridge accepts (display.md `:262-267`; overlay `:79-81`). One frame
of 1080p XRGB8888 is pitch 7680, 8 294 400 B (display-bringup `:675-677`);
`fb-size` 0x800000 in the overlay is 8 MiB (`mp2_display overlay:88`), which holds one
1080p frame with 94 208 B to spare (display-bringup `:677`). In the glmark2 overlay
`ltdc_fb` is 16 MiB and the driver uses its first 8 MiB.

The glmark2 side:

- `NativeStateBoard` makes the window from `board_window(W, H)` with `W x H`
  from `CONFIG_GLMARK2_SIZE`, default 800x600 (`Kconfig`). 800x600 is not
  the panel's mode: `board_window()` allocates an 800x600 window (pitch 3200)
  in the GPU carve-out, and `board_show()` copies it into `ltdc_fb` for the
  mode's frame (section 3). The comparable-results choice stands; the first
  run shows whether the copy costs.
- The GPU renders to the window as the board gives it; `board_show()` shows
  it after each swap and waits for the LTDC (the reload in `set_fb`, then
  `wait_frame`). On the board the present takes three display periods, not
  the two read from the code (section 6.3).
- The RISAF4 and RIF reads of section 1 were answered by the first run
  (section 6.6): the carve-out and `ltdc_fb` are reachable.

## 5. Follow-ups, in order

| # | what | where | state |
| --- | --- | --- | --- |
| 1 | The double claim, the display chain in the glmark2 DK overlay and a layout that holds | `driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_*` | done (448e4b6ad, 110080eb1; the VM window fixed here) |
| 2 | `board_window()` / `board_show()` over the LTDC | `driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c` | done (in the tree) |
| 3 | The runner holds a long run (`RUN_BOUND=960`) and keeps the whole console log | `tools/board-stm32mp2.sh` | done (item runner-glmark2) |
| 4 | The first run: `-b build`, then a few scenes, then all 33, with a KVM picture per scene | board session | runs done (section 6); the KVM pictures are **open** (no screenshot in either session) |
| 5 | The per-scene table and causes | this note | done (section 6); the by-eye column is pending |
| 6 | One shared display overlay for gl_test, gc_triangle and glmark2 instead of three copies | `driver/zephyr/lib/board/stm32mp2/**` | open |
| 7 | A build-time check that fails on overlapping or VM-window-crossing `reserved-memory` nodes | a test or `BUILD_ASSERT` | open |
| 8 | A window of the mode's width (scan in place, no copy) if the copy limits the frame time | `board_stm32mp2.c`, the glmark2 conf | open |

## 6. The first glmark2-es2 run on the board

### 6.1 Runs and image

Two board sessions ran images built `-Werror` with the command of section 2,
started from ST's U-Boot by `tools/board-stm32mp2.sh` (`MP2_LIVE=1`, the
console read through the leased serial console and judged afterwards with
`tools/board-stm32mp2.sh judge`). Both runs ended on their own; the runner
restored the U-Boot environment and the board came back in ST's Linux.

- **All 33 scenes (the result of this section).** Image from origin/main
  `77956ef0d460799c2e351fe0de275e77a3506b66`, no local changes, no Kconfig
  override (`CONFIG_GLMARK2_ARGS=""`, 800x600, lifetime 900 s), `RUN_BOUND=960`.
  Record `20261204-0808-glmark2-all33-77956ef0` (gitignored, under
  `records/stm32mp257f-dk/`). All 33 scenes ran, none failed, none was
  unsupported; no GPU reset, no GL error recorded or raised, no draw on an
  incomplete texture, no refused draw; `glmark2: PASS`.
- **The first session.** Image from origin/main
  `e7d92d56c33bec777cc64cbed74ce2026c759e9a`, record
  `20261204-0735-glmark2-first-e7d92d56`: `-b build` alone and then five
  scenes (`build:use-vbo=false`, `texture:texture-filter=nearest`,
  `shading:shading=phong`, `terrain`, `jellyfish`). Its results agree with
  the 33-scene run in kind.

**Source of the results.** The score, the frame times and the probe values
of the runs are in the records named above (`scenes.tsv`, `console.txt`,
`gm-pictures-vs-am62p.txt`), not in this note. The record directories are not
on the machine this section was written on; the verdicts below are taken from
the sessions' reports and nothing was re-judged here.

**No screenshots.** The KVM's tool server did not connect in either session,
so no scene was looked at. The by-eye column says `pending board-eye33` in
every row; until it is filled, every picture verdict below rests on the
probe values alone.

### 6.2 Per-scene table

Default benchmark order, numbered from 0 as in `tools/cts/glmark2-pictures.txt`.
*Tally* is `tools/cts/common-tally.py --gm-pictures <console> am62p`:
**the am62p column is an interim reference** (the DK has no column of its
own; a DK picture line goes into `glmark2-pictures.txt` only after it was
looked at). A cell passes when every probe and the mean are within 8 levels
of the reference, the size is the same and the picture is not black; crc16
differences are not judged, since the boards' readbacks differ. The
probe values that decide each mismatch are in the record. *Lane z* is the
exposure to the f20 lane-z literal fault (6.4). *Cause* names the group of
6.7 (and, for slow scenes, the performance finding of 6.3). No scene
logged a GL error, a refused draw, a GPU fault or an out-of-memory line, so
every non-passing row is a picture mismatch.

| # | scene | tally vs am62p (interim) | by eye | lane z | cause |
| --- | --- | --- | --- | --- | --- |
| 0 | build use-vbo=false | mismatch | pending board-eye33 | possibly (vertex) | G3 |
| 1 | build use-vbo=true | mismatch | pending board-eye33 | possibly (vertex) | G3 |
| 2 | texture nearest | mismatch | pending board-eye33 | possibly (vertex) | G4 |
| 3 | texture linear | mismatch | pending board-eye33 | possibly (vertex) | G4 |
| 4 | texture mipmap | mismatch | pending board-eye33 | possibly (vertex) | G4 |
| 5 | shading gouraud | mismatch | pending board-eye33 | possibly (vertex) | G4 |
| 6 | shading blinn-phong-inf | mismatch | pending board-eye33 | possibly (vertex) | G3 |
| 7 | shading phong | mismatch | pending board-eye33 | possibly (vertex, lighting) | G2 |
| 8 | shading cel | mismatch | pending board-eye33 | **likely** | G1 |
| 9 | bump high-poly | mismatch | pending board-eye33 | possibly (vertex) | G3 |
| 10 | bump normals | mismatch | pending board-eye33 | **likely** | G1 |
| 11 | bump height | mismatch | pending board-eye33 | possibly (vertex) | G3 |
| 12 | effect2d 3x3 edge | mismatch | pending board-eye33 | **likely** | G1 |
| 13 | effect2d 5x5 blur | mismatch | pending board-eye33 | not | G4 (blue-only fault; candidates ranked) |
| 14 | pulsar | mismatch | pending board-eye33 | possibly (vertex) | G4 (phase, probable) |
| 15 | desktop blur | mismatch | pending board-eye33 | not | G4 (phase; tr weak reference) |
| 16 | desktop shadow | mismatch | pending board-eye33 | not | G4 (phase) |
| 17 | buffer map, not interleaved | mismatch | pending board-eye33 | possibly (vertex) | G4 (phase, probable); P1 |
| 18 | buffer subdata | match | pending board-eye33 | possibly (vertex) | (passes the tally) |
| 19 | buffer map, interleaved | mismatch | pending board-eye33 | possibly (vertex) | G4 (phase; weak reference); P1 |
| 20 | ideas | mismatch | pending board-eye33 | **likely** | G1 |
| 21 | jellyfish | mismatch | pending board-eye33 | possibly (vertex, sensitive) | G2 |
| 22 | terrain | mismatch | pending board-eye33 | **likely** | G1; P2 |
| 23 | shadow | mismatch | pending board-eye33 | possibly (vertex, sensitive) | G2 list, but blue-only with no literal path: G4 candidates |
| 24 | refract | mismatch | pending board-eye33 | **likely** | G1; P3 |
| 25 | conditionals fs0 vs0 | mismatch | pending board-eye33 | probe (vertex only) | G2 |
| 26 | conditionals fs5 vs0 | mismatch | pending board-eye33 | **likely** | G1 (plus the vertex loss of 25) |
| 27 | conditionals fs0 vs5 | mismatch | pending board-eye33 | possibly (vertex) | G2 |
| 28 | function low | mismatch | pending board-eye33 | possibly (vertex) | G2 |
| 29 | function medium | mismatch | pending board-eye33 | **likely** | G1 |
| 30 | loop fragment-loop=false | mismatch | pending board-eye33 | probe (vertex only) | G2 |
| 31 | loop fragment-uniform=false | mismatch | pending board-eye33 | probe (vertex only) | G2 |
| 32 | loop fragment-uniform=true | mismatch | pending board-eye33 | probe (vertex only) | G2 |

In sum: all 33 scenes ran; one matches the interim reference and 32 mismatch;
none failed, was refused, raised a GL error or ran out of GPU memory. The 33
picture lines the run printed (`--gm-picture-lines <console> stm32mp257f-dk`)
are in the record; they go into `tools/cts/glmark2-pictures.txt` only after
the eye check.

### 6.3 The display ceiling and the slow scenes

Every frame of a 800x600 window is copied into `ltdc_fb` (the console says
`board_show copies the 800x600 window`; the mode is 1920x1080, so the
picture is the top-left 800x600 of the screen) and then waits for the LTDC
twice: the reload in `stm32_ltdc_set_fb` and one period in
`stm32_ltdc_wait_frame`. Reading the code, the display-cost study put the
floor at two 60 Hz periods a frame, with steps of one period above it.
**The board shows three periods instead**: nearly every scene sits at that
one value, and the `swap` column of the `glmark2-frame:` lines, where
`eglSwapBuffers` presents through `board_show()`, holds almost all of it,
with `gl` far below a period for the simple scenes. So the ceiling is three
display periods, one more than the code reading predicts, and the cause is in
`board_show()`'s waits (P1). Above the ceiling the steps are one period.

- At the ceiling a scene's frame rate says nothing about the GPU: most
  scenes land on the same value whatever they draw, and the score is mostly
  the display.
- Scenes 17 and 19 (buffer map) land one period above the ceiling: the map
  path pushes the CPU's part over one more period.
- Terrain (22) is the only scene limited by the GPU side: its `gc frame`
  step dominates the frame (P2).
- Refract (24) has little GL time but stalls in `swap`, several times the
  ceiling. Something in the present path waits much longer for this scene
  (P3).

The frame times themselves are in the record.

### 6.4 The lane-z literal fault: the f20-immediate cause is refuted

The DK's own dEQP-GLES2 failures (`stm32mp257f-dk-p9.md`) were first put down
to an f20 lane-z literal fault: a float literal encoded in the instruction
(`build::Src::imm_f32`) reads wrong in lane z for about half the threads.
The host fix (lane-z-gate: on the ST profile, literals go into the constant
file, `const_file_src`) is on main. **The board refuted the cause.** Literal
placement makes no difference: with the literals in the constant file the
same excess still appears, and it changes from boot to boot (gl_test case
189 reads about 1.3125 times the expected value in one boot and 1.875 times
in another). A fault that scales a value by a per-boot factor is not
something the encoding of a literal decides. The DK's ST compile of dEQP's
TextureRenderer shader is byte-identical to the i.MX8MP's and has no
literals, and it still fails on the DK. The cause is **per boot and under
study** (the `mp2_bootstate` probe, which reads the GPU's operating point,
its real clock, the register window and the lane-z level in one boot). The
constant-file gate stays on main as the correct placement for the ST
profile, but it does not fix the DK's failures.

What this means for this note:

- This run's image (77956ef0d) predates the gate, but since the gate does not
  change the symptom, a rerun on a gate image alone would not separate the
  scenes. A rerun waits for the per-boot cause.
- The *lane z* column classifies each scene by its exposure to the
  f20-literal construct, read from main's listings of the glmark2 shaders
  compiled with `vivante-st` before the gate. It is an exposure table, not a
  prediction, and with the cause refuted it is a record of where the
  construct occurs, not of where the DK fails:
  - **likely** (8 scenes: 8, 10, 12, 20, 22, 24, 26, 29): a lane-z f20
    literal in the fragment shader on the colour or coordinate path. All 8
    mismatch. Effect2d edge (12) has a blue cast where black is expected and
    cel (8) clamps blue to full in the highlight.
  - **probe (vertex only)** (25, 30, 31, 32): the grid scenes, whose fragment
    shaders have no lane-z literal; the vertex stage's `mul tN, u3.xyzw,
    1.0:f20` is the only exposure. All four read darker than am62p, which
    fits missing triangles; the eye check decides.
  - **possibly (vertex)** (the other 18 scenes): a lane-z literal only in the
    vertex shader. Phong (7), jellyfish (21) and shadow (23) are the
    sensitive ones.
  - **not** (13, 15, 16): no lane-z literal. All three still mismatch, so a
    difference there has another cause (G4) or the same per-boot one.

### 6.5 What the host forecast

- The glmark2 shader corpus (69 shader texts) compiles and links with the ST
  profile with no refusal.
- The host harness ran all 33 scenes through the Vivante back end with the ST
  profile and the DK's 240 MiB pool: no GL error, no refused program, no
  pool exhaustion (terrain and refract are the largest users, far inside the pool). Its crc is the
  black frame's (the harness draws nothing), so it is no picture reference.

The board agrees on everything the host models: no refusal, no GL error, the
pool stayed well inside 240 MiB (nothing held
back or dropped). So every board difference is something the host does not
model: the per-boot lane-z fault, the real GPU's execution, or the display path.

### 6.6 The layout on the board (the open items of section 1)

From the first session's console: the carve-out is mapped (`carveout:
0xb0000000 (240 MiB) at 0xafe00000`), the GPU MMU is on with its page table
at 0xb0001000, the window is at 0xb0060000 and `ltdc_fb` at 0xbf000000, both
`risaf4 region 9 verdict 0`, and no MMU fault was logged. So the VM window of
section 1 holds, and both the GPU and the LTDC reach their memory. Lines
seen that did no visible harm: `E: invalid file name!!`, a `gc_irq: ...
bit23=0 expect=1 mismatch`, and an AHB_CONTROL read of 0xdeaddeac.

### 6.7 Findings by cause

No scene failed, was refused, raised a GL error or ran out of GPU memory.
The non-passing rows are wrong pictures by the interim reference, grouped
here; none is confirmed by eye yet. The image of this run is origin/main
`77956ef0d`, which is **before** lane-z-gate (`4bba247ee`, on main now:
the ST profile reads every float literal, vertex stage included, from the
constant file). At that commit the `vivante-st` and the GC7000UL listings of
the glmark2 shaders are byte-identical, so every DK-only difference is the
hardware's behaviour, not the compiler's output. The i.MX8MP, with the same
compiler and default profile, draws the am62p picture on every G1-G3 scene,
so the difference is the ST profile or the ST part.

- **G1. Wrong picture where a fragment shader has a lane-z f20 literal on its
  colour path** (8, 10, 12, 20, 22, 24, 26, 29). The f20-literal cause is
  refuted (6.4); the per-boot lane-z fault (`mp2_bootstate`, under study)
  is the leading cause. Evidence: the exposure table finds a literal on
  every one of these colour paths, and 12 (blue centre) and 8 (blue clamped
  to full) show the predicted symptom; but literal placement does not change
  the symptom on the board, so the literal is where the fault shows, not
  what causes it. Scene 26 also carries 25's vertex-stage loss (below). A
  rerun waits for the per-boot cause.
- **G2. Wrong picture where only the vertex stage is exposed** (21, 25, 27,
  28, 30, 31, 32; 7 moved to G3, 23 below). Cause (suspected): the per-boot
  fault in the vertex stage. In each vertex shader `gl_Position = M *
  vec4(p, 1.0)` compiles to `mul tN, u3.xyzw, 1.0:f20`. A wrong lane z
  there moves clip z; for the grid, an excess like the one gl_test shows
  (1.3125 to 1.875 times) takes z_ndc past the far plane, so a regular half
  of the vertices is clipped, which predicts a grid about 24 % darker. The
  board reads 24-27 % darker. Jellyfish draws with depth test off, so
  clipping alone removes the body; scene 27's black probe where a light
  value is expected fits the same clip. Scene 32 loses more on the
  fragment side, which points at lane-z integer immediates (a candidate for
  plan #426's knob mode 3). The test: once the per-boot cause is fixed,
  the grid means go back to the reference, jellyfish shows its body and
  27's probe is no longer black.
- **G3. Lit surfaces saturate to white with code byte-identical to the
  i.MX8MP's** (0, 1, 6, 7, 9, 11): build's centre white against grey,
  blinn-phong-inf's bottom-right white against blue, bump height white
  against grey, phong's centre white against dark blue. Gouraud (5) is the
  control case: no saturation, so the lit-colour path is hit, not blending
  or readback. Candidates, in the order the evidence favours: (1) the
  per-boot lane-z fault reaching the lighting through `rcp`/`rsq`-type
  instructions in `normalize` or the `pow(max(x, 0.0), 100.0)` specular
  (the exposure table finds only `gl_Position.z` on these colour paths, so
  the known literal rule does not explain them); (2) a hardware-execution
  difference of the ST part for `pow` with an argument at or below zero,
  which the code cannot show. The background matched am62p exactly, so
  readback or display is unlikely. Deciding data: scenes 0, 1, 5, 6, 9 and
  11 after the per-boot cause is fixed; if they stay white, a `gl_test` case
  `pow(max(x, 0.0), 100.0)` with x <= 0 on the DK and on the X2 settles
  candidate 2.
- **G4. Differences with no lane-z colour path** (2, 3, 4, 5, 13, 14, 15,
  16, 17, 19, and 23). It splits in two.
  - *Scenes 13 (blur) and 23 (shadow): a blue-channel fault, cause ranked
    but not proven.* Neither has a lane-z literal the exposure table
    counts, and the animation phase does not explain them: in both only
    blue moves. Scene 12 (blue centre where black is expected) is blue-only
    too, and it is the scene with the known lane-z literal. Candidates, in
    the order the evidence favours: (1) the same per-boot fault through a
    path the exposure table missed (the blur's kernel weights and
    texel-offset constants, and 23's shadow-map bias); the shared
    blue-only signature is the evidence; (2) a fault of the ST part in the
    third colour lane that only shows where a value is summed or compared
    (blur's accumulation, shadow's depth compare). This ranking comes from
    the table's own rows: the host study of the blur shader (g4-nolanez)
    did not reach this note, so the shader code itself has not been read
    for it. Deciding data: after the per-boot cause is fixed, 13's mean
    blue back within a level of am62p (candidate 1) or still off
    (candidate 2); the DK's mean R and G of 13 and a frame dump of 13 to
    see whether the whole picture or only one channel is shifted.
  - *The rest: animation phase at capture.* 2, 3, 4, 15, 16 and 19 are
    board differences; 5, 14 and 17 are probable ones. Evidence: the
    reference boards' own reruns spread at the animated probes, and the
    compiled code matches the boards that draw the reference picture. Do
    not compare a new DK column with am62p at those probes. Reference
    weakness: scene 19 and scene 15's tr probe are the only rows whose
    am62p reference is itself weak, so do not count them as DK faults
    without the DK's absolute values; scene 4's i.MX8MP top-left probe is
    unexplained and is no reference. 5 and 14 keep a vertex-lane-z
    alternative for the by-eye check.
- **P1. The display ceiling is three periods, not two** (all scenes; buffer
  map one period above). Cause: the 800x600 window never takes the in-place
  branch of `board_show` (`board_stm32mp2.c`), so the `memcpy` of the
  window takes more than a period, pushes the LTDC reload to the second
  vblank, and `wait_frame` adds one more: frame time = T x (ceil(c / T) + 1)
  for a copy time c and a period T. Fix, outside this note's files: a
  layer-window setter in `stm32_ltdc.rs` and a two-buffer flip in
  `display_yakogl_stm32_ltdc.c` and `board_stm32mp2.c`; confirm the copy
  time with a cycle-counter print on the next session. So the ceiling is
  the display, not the GPU: the score is display-bound, and scenes at the
  ceiling say nothing about their GL speed.
- **P2. Terrain's `gc frame` step is GPU-limited** (22). Cause: a GPU-bound
  scene (11 kicks against 4 frame slots), as on the X2; the present then
  runs in series with an idle GPU tail. Fix: `gc_chain_open_kick` as the
  product default, plus P1's non-blocking present. Separate from P1 though
  they interact.
- **P3. Refract stalls in `swap`** (24): the present path waits far longer
  for this scene than for any other. The excess is DK-only GPU time that
  lands in `gc_finish_previous` inside `eglSwapBuffers`. Ranked candidates:
  the per-boot lane-z fault scattering the dependent texture fetches; the
  D24X8 depth view on the ST part; DK memory bandwidth. Deciding data: the
  record's refract steps line, a run on a current main, and a PERF-page run
  (which needs a DK board selector). Separate from P1.
- **R1. glmark2's header reports `GL_RENDERER: Vivante GC7000UL (YakoGL)` on
  the DK.** Cause: `src/gl/state.rs` returns a literal for every Vivante
  build and ignores the profile. Fix: a `renderer` field in `ChipProfile`
  (the i.MX8MP row keeps `Vivante GC7000UL (YakoGL)` byte for byte, the ST
  row reads `Vivante GCNANOULTRA31_VIP2 (YakoGL)`) and `GL_RENDERER` taken
  from `ACTIVE.renderer`, as the Mali and PowerVR arms already do. Not a
  picture fault, but the record names the wrong GPU.

What is left: the eye check of all 33 pictures (board-eye33 and the
writeup-eye item fill the by-eye column), a DK column in
`tools/cts/glmark2-pictures.txt` from the looked-at lines, the per-boot
lane-z cause (`mp2_bootstate`, under study), and a rerun of the exposed
scenes (G1, G2 and G3) once that cause is fixed. That run should keep the
DK's full picture lines, the mean R/G of scene 13 and a frame dump of 13.
Not proven: the candidate choice for 13 and 23 (G4), the G3 candidates and
the P3 candidates.

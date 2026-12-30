<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2-es2 on the HDMI panel (layout, build and run length)

The STM32MP257F-DK's glmark2-es2 at 800x600 on HDMI: the memory map above
0xa0000000, the image and its build, the run length, and the first board runs
of the default scenes: the per-scene verdict table against the interim am62p
reference, lane-z exposure marks, the display ceiling and the findings by
cause; the by-eye column is from console frame dumps and, after `KVM:`, from
NanoKVM screenshots of the HDMI output (6.1). No score, frame time or count of a run
is written here: the run's numbers live in its record, the slice directory
`tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae/` (the runs are listed in
section 6.1).

Status: **the first board runs are in section 6.** The default scenes ran
at 800x600 on the HDMI output in one boot:
no failed or refused scene, no GL error, no GPU reset or fault, and the GPU
memory stayed well inside the 240 MiB pool. The pictures mostly
differ from the interim am62p reference; the by-eye check is from decoded console frame dumps
(6.1), not KVM screenshots: scenes 14, 16, 17, 18 and 19 look right, the
others are wrong. A later session
looked at the HDMI output of a newer image through the NanoKVM (6.1, the `KVM:`
part of each by-eye cell). Both sets of verdicts predate the ST profile's
defaults of lane-z knob modes 12 and 13 (`stm32mp257f-dk-lane-z.md` 6.12a).
The scenes were looked at again with those defaults in the image: the slice
`tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7/` has a by-eye verdict per scene
from NanoKVM frames, and every scene is right in them (6.2). Sections 1 to 5
were checked on the host at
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
| 0xa0000000 - 0xafffffff | 256 MiB | the image: `zephyr,sram` (`a35_ddr_section`), link and load address. The image is about 161 MiB with its 96 MiB heap, a BSS arena (`prj.conf`) | board DTS |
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
| `CONFIG_GLMARK2_SIZE` | "1920x1080" by default (the mode: scanned in place); "800x600" for the recorded runs, see below |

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
Both variants built with exit 0 at 5b557b96d. The image must fit the runner's
load window `0xa0000000..0xb0000000`; `tools/board-stm32mp2.sh --dry-run run
<zephyr.bin> <logdir>` checks it (the go window, the AArch64 header and the
watchdog marker).

**800x600 image.** Since 2473f0c9d the DK conf (`boards/stm32mp257f_dk_stm32mp257fxx_a35.conf`)
sets `CONFIG_GLMARK2_SIZE="1920x1080"`, scanned in place. Every recorded run
(the slices `tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae` and the dump-a/b/c
slices of 2026-12-13/14) was at 800x600, the `Kconfig` default. For reruns
(for example the lane-z recheck of scenes 12, 13, 2, 3, 4, 15, 16 and 24)
build with the same command above plus, after `--`, the override (double
quotes are part of the value, as for `CONFIG_GLMARK2_ARGS`):

```
'-DCONFIG_GLMARK2_SIZE="800x600"'
```

A command-line `-DCONFIG_...` overrides the board conf fragment. Both sizes
are scanned in place: 1920x1080 as the full screen, 800x600 through the
LTDC's layer window (section 4).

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
  `WDOG_BOUND` (default 120 s) replaces both bounds when the run is started
  with `--expect-watchdog` (an image that is meant to end by the layer's
  watchdog reset): the wait is then `WDOG_BOUND` seconds from the reboot
  command. A glmark2 run ends on its own and does not use it.
  The runner's defaults stay as they are: a session passes its own bound.
  The runner is item runner-glmark2's.
- A one-scene run (`-b build`) ends at the end of that scene; the lifetime is
  only the upper bound.
- 800x600 is smaller than the panel's mode (1920x1080 or 1280x720), so
  `board_show()` scans it through the LTDC's layer window, in place
  (section 4). No copy is in the frame time. The copy into `ltdc_fb` is the
  fallback for a buffer the LTDC cannot scan, counted as
  `board_show_copied`.

**What a score means.** The 10 s scene is glmark2's measurement window, as on
the other boards, so the DK's score is comparable with theirs (runs that
copied the window into `ltdc_fb` carry that cost: P1, section 6.7). The
pictures are read by eye (`imx8mp-glmark2-pictures-by-eye.md`); the DK's dEQP-GLES2 failures (the
per-boot lane-z fault of section 6.4) may show in the scenes of the earlier
runs.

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
  in the GPU carve-out, and `board_show()` points the LTDC's layer at it
  with a layer window of its size and pitch (top left of the screen, the
  background outside it). The comparable-results choice stands.
- EGL double-buffers that window in a ring of three: the native window and
  two buffers of its own from the carve-out, 64-byte aligned. `board_show()`
  flips the layer to the buffer just rendered and waits for the one reload
  in `set_fb`. A ring buffer is scanned once `stm32_ltdc_board_fb_check` has
  accepted it: its base on the LTDC's 8-byte bus, its range in memory the
  LTDC may read (P1, section 6.7).
- The RISAF4 and RIF reads of section 1 were answered by the first run
  (section 6.6): the carve-out and `ltdc_fb` are reachable.

## 5. Follow-ups, in order

| # | what | where | state |
| --- | --- | --- | --- |
| 1 | The double claim, the display chain in the glmark2 DK overlay and a layout that holds | `driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_*` | done (448e4b6ad, 110080eb1; the VM window fixed here) |
| 2 | `board_window()` / `board_show()` over the LTDC | `driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c` | done (in the tree) |
| 3 | The runner holds a long run (`RUN_BOUND=960`) and keeps the whole console log | `tools/board-stm32mp2.sh` | done (item runner-glmark2) |
| 4 | The first run: `-b build`, then a few scenes, then all 33, with a KVM picture per scene | board session | runs done (section 6); the KVM pictures were taken in the KVM session of 6.1 |
| 5 | The per-scene table and causes | this note | done (section 6); the by-eye column is from console frame dumps and, after `KVM:`, from the KVM session |
| 6 | One shared display overlay for gl_test, gc_triangle and glmark2 instead of three copies | `driver/zephyr/lib/board/stm32mp2/**` | open |
| 7 | A build-time check that fails on overlapping or VM-window-crossing `reserved-memory` nodes | a test or `BUILD_ASSERT` | open |
| 8 | A window of the mode's size (scan in place, no copy): the native window and the two buffers EGL adds to its ring | `board_stm32mp2.c`, the glmark2 conf | done in the code (`host/show_model.c` pins it); a board run is open |

## 6. The first glmark2-es2 run on the board

### 6.1 Runs and image

Two board sessions ran images built `-Werror` with the command of section 2,
started from ST's U-Boot by `tools/board-stm32mp2.sh` (`MP2_LIVE=1`, the
console read through the leased serial console and judged afterwards with
`tools/board-stm32mp2.sh judge`). Both runs ended on their own; the runner
restored the U-Boot environment and the board came back in ST's Linux.

- **All the default scenes (the result of this section).** Image from origin/main, no
  local changes, no Kconfig override (`CONFIG_GLMARK2_ARGS=""`, 800x600,
  lifetime 900 s), `RUN_BOUND=960`. Its record is gitignored, under
  `records/stm32mp257f-dk/`. Every scene ran, none failed, none was
  unsupported; no GPU reset, no GL error recorded or raised, no draw on an
  incomplete texture, no refused draw; `glmark2: PASS`.
- **The run of the slice.** Its image includes
  the lane-z gate `4bba247ee` and the knob's mode 3. The record is the slice
  `tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae/`; the per-scene table of 6.2
  is read from it. Same result in kind as the first run: no failed scene and
  no GL error (its summary line is in the slice's `console.txt`).
- **The first session.** Image from origin/main, record gitignored under
  `records/stm32mp257f-dk/`: `-b build` alone and then a few
  scenes (`build:use-vbo=false`, `texture:texture-filter=nearest`,
  `shading:shading=phong`, `terrain`, `jellyfish`). Its results agree with
  the run of all the scenes in kind.

**Source of the results.** The score, the frame times and the probe values
of the runs are in the records of the runs above (`scenes.tsv`, `console.txt`,
`gm-pictures-vs-am62p.txt`), not in this note. The record directories are not
on the machine this section was written on; the verdicts below are taken from
the sessions' reports and nothing was re-judged here.

**The first by-eye verdicts come from console frame dumps, not the KVM.**
The KVM's tool server did not connect in the first sessions and the slice run
was offered no screenshot tools. The by-eye column is therefore taken from
frames dumped over the serial console (`CONFIG_GLMARK2_FRAME_DUMP=y`, one
scene a boot at 800x600, decoded with `tools/cts/glmark2-fb.py`) and looked
at after decoding. They are not screenshots of the HDMI output. The three
slices are the source of every by-eye cell, named in it: `dump-a` is
`tools/cts/log/2026-12-13-mp2-glmark2-f1d9382c-dump-a/`, `dump-b` is
`tools/cts/log/2026-12-13-mp2-glmark2-ebdd2464-dump-b/` and `dump-c` is
`tools/cts/log/2026-12-14-mp2-glmark2-edef880a-dump-c/`; each one's
`cases.tsv` has the verdict, the frame time and the crc of every scene, none
of which is copied here. The dump slices ran on other image commits than the
slice of 6.2 (which has no pictures), one scene a boot.

**The KVM session (the `KVM:` part of each by-eye cell).** A later session
ran an image built from origin/main of its day with the command of section 2
at 800x600 and `CONFIG_GLMARK2_ARGS="-b :duration=20"`: the 33 default scenes,
20 s each, so that each scene stays on the screen long enough for a
screenshot. `tools/board-stm32mp2.sh run` started it (`MP2_NO_CONSOLE=1`,
`RUN_BOUND=960`); the leased serial console named the scene on the screen, and
the leased NanoKVM (target `stm32mp257f-dk-display`) gave one or two
1920x1080 JPEG screenshots of the HDMI output per scene. The 800x600 window
is the top left of the 1920x1080 mode; black reads as dark grey and white as
light grey in the capture. The session's record is gitignored, under
`records/stm32mp257f-dk/` (the screenshots and the image's commit are in its
`kvm/`). The verdicts are of that one boot. The boot before it in the same
session, the same tree with 10 s scenes, was not timed to the scenes, but
its few screenshots show other pictures: the horse of the build scenes
shattered into light and dark triangles, a crate face split along its
diagonal and the shading cat broken up. So a picture that is right in one
boot can be wrong in the next (the per-boot fault of 6.4), and a `KVM: right`
says what that boot showed, not that the scene is right in every boot.

### 6.2 Per-scene table

Run: the slice `tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae/` is the
record (its image contains the lane-z gate `4bba247ee` and the lane-z knob's
mode 3; the slice names the image's commit). The run's own score is its `glmark2 Score` line in
the slice's `console.txt`; the frame time of each scene is its row in the
slice's `cases.tsv`; the crc of each picture is its `glmark2-picture:` line in
`console.txt`. None of these values is copied here.

Default benchmark order, numbered from 0 as in `tools/cts/glmark2-pictures.txt`.
*Tally* is `tools/cts/common-tally.py --gm-pictures <console> am62p`:
**the am62p column is an interim reference** (this table was tallied before
the DK had a column of its own; a DK picture line goes into
`glmark2-pictures.txt` only after it was looked at, and the `mp2` column was
added from the slice named below the table). A cell passes when every probe and the mean are within 8 levels
of the reference, the size is the same and the picture is not black. The crc16
values of two boards' readbacks are never equal, so the crc does not decide;
the tally decides, and the probe values behind each mismatch are the tally's
output on the slice's `console.txt` (the symptom in the *cause* column is
read from it, in words). *By eye*: the verdict of the decoded console frame dump (6.1), with its
source slice; after `KVM:`, the verdict of the NanoKVM screenshot of the HDMI output in the
KVM session (6.1): a newer image and one boot of it. *Lane z* is the exposure to the f20
lane-z literal construct (6.4), read from the listings made before the gate;
it marks suspects, not causes. *Cause and draft* names the failure kind and
the group of 6.7, each of which has an issue draft in the report of the item
that wrote this table. No scene failed, was refused, raised a GL error or ran
out of GPU memory, so every non-passing row is a wrong picture. The tally
column is the interim reference; the by-eye column decides: scenes 14, 16,
17, 18 and 19 look right, the tally difference being reference
(animation phase, wave phase), and the others are wrong by eye. That is the
verdict of the dumps; the KVM verdicts are summed up below the table. Neither
set is from an image with the ST defaults of lane-z knob modes 12 and 13
(`stm32mp257f-dk-lane-z.md` 6.12a); the later verdicts are in the slice named
below the table.

| # | scene | tally vs am62p (interim) | by eye | lane z | cause (symptom) and draft |
| --- | --- | --- | --- | --- | --- |
| 0 | build use-vbo=false | mismatch | wrong: horse speckled per triangle in near-white and black, no smooth grey shading (dump-b); KVM: right: smooth grey horse, faint mottling on the flank | possibly (vertex) | G3 |
| 1 | build use-vbo=true | mismatch | wrong: same as row 0 (dump-b); KVM: right: same as row 0 | possibly (vertex) | G3 |
| 2 | texture nearest | mismatch | wrong: crate face in blue, yellow-grey and dark triangular bands, 2-pixel vertical blue stripes (column pattern mod 4) (dump-a); KVM: right: crate with its wood texture, no bands and no stripes | possibly (vertex) | G6; texld blue lane-z fault; may be lane-z affected |
| 3 | texture linear | mismatch | wrong: same as row 2 (dump-a); KVM: right: same as row 2 | possibly (vertex) | G6; texld blue lane-z fault; may be lane-z affected |
| 4 | texture mipmap | mismatch | wrong: same bands as rows 2-3, stripes on other columns of the mod-4 pattern (dump-a); KVM: right: same as row 2 | possibly (vertex) | G6; texld blue lane-z fault; may be lane-z affected |
| 5 | shading gouraud | mismatch | wrong: cat blotched per triangle in saturated blue and black blocks, lower corners saturated (dump-b); KVM: wrong: blue cat, the lit side mottled per triangle in lighter and darker facets | possibly (vertex) | G3 |
| 6 | shading blinn-phong-inf | mismatch | wrong: right blue gradient but per-pixel white speckle (specular saturating) (dump-b); KVM: wrong: smooth blue with the grey ambient side, the highlights broken into white speckle | possibly (vertex) | G3 |
| 7 | shading phong | mismatch | wrong: whole body a speckle of white, blue and black pixels instead of smooth blue with one highlight (dump-c); KVM: wrong: white speckle over the lit flank instead of one smooth highlight | possibly (vertex), sensitive | G1 (moved from G2: fragment-side speckle) |
| 8 | shading cel | mismatch | wrong: toon bands in place, white/cyan and black speckle on the flank and band edges (dump-c); KVM: wrong: green toon bands in place, the lightest band broken into speckle | **likely** | G1; may be lane-z affected |
| 9 | bump high-poly | mismatch | wrong: shape and light side right, radial streaks and yellow speckle on the surface (dump-b); KVM: right: asteroid with a smooth lit side and its relief | possibly (vertex) | G3 |
| 10 | bump normals | mismatch | wrong: broken white facets, 2-pixel vertical black/white stripes, black triangles (dump-c); KVM: right: same as row 9 | **likely** | G1; may be lane-z affected |
| 11 | bump height | mismatch | wrong: asteroid broken up, many triangles missing, the rest striped near-white (dump-b); KVM: right: same as row 9, no missing triangles | possibly (vertex) | G3 and G2 (missing triangles) |
| 12 | effect2d 3x3 edge | mismatch | wrong: should be black with faint edges; blue raised on alternate 2-pixel columns over the whole frame (dump-a); KVM: right: black with the faint edges of the logo, no stripes | **likely** (literal) and texld | G6; texld blue lane-z fault; may be lane-z affected |
| 13 | effect2d 5x5 blur | mismatch | wrong: layout right, red and green right, blue raised with 2-pixel vertical stripes (dump-a); KVM: right: blurred logo in its colours, no stripes | not (literal); texld | G6; texld blue lane-z fault; may be lane-z affected |
| 14 | pulsar | mismatch | right: blended quads with smooth gradients, no stripes; the tally difference is the animation phase (dump-a); KVM: right: blended quads with smooth gradients | possibly (vertex) | pass by eye (G4 withdrawn: reference difference) |
| 15 | desktop blur | mismatch | wrong: windows in place, blurred background has a blue cast with a period-4 blue ripple (fine vertical stripes) (dump-a); KVM: right: four windows over the blurred background, no blue cast and no ripple | not | G6; texld blue lane-z fault; may be lane-z affected |
| 16 | desktop shadow | mismatch | right: four windows with soft shadows (dump-a); KVM: right: four windows with soft shadows | not | pass by eye (G4 withdrawn: reference difference) |
| 17 | buffer map, not interleaved | mismatch | right: corrugated grid, wave phase differs only (dump-a); KVM: right: corrugated blue and white grid | possibly (vertex) | pass by eye (G4 withdrawn: reference difference) |
| 18 | buffer subdata | mismatch | right: same picture as rows 17 and 19 (dump-c); KVM: right: same as row 17 | possibly (vertex) | pass by eye (G4 withdrawn: reference difference) |
| 19 | buffer map, interleaved | mismatch | right: same picture as row 17 (dump-a); KVM: right: same as row 17 | possibly (vertex) | pass by eye (G4 withdrawn: reference difference) |
| 20 | ideas | mismatch | wrong: tubes shaded in 2-pixel vertical stripes, spray of white streaks above the logo (dump-c); KVM: wrong: table, logo, lamp light and shadows right; the tube highlights are vertical white streaks | **likely** | G1; may be lane-z affected |
| 21 | jellyfish | mismatch | wrong: background right, jellyfish shattered into displaced triangles with dark shards (dump-b); KVM: wrong: background right, the bell and tentacles shattered into shards with dark displaced triangles | possibly (vertex), sensitive | G2 |
| 22 | terrain | mismatch | wrong: layout right, orange-brown vertical streaks over the terrain, too red (dump-c); KVM: wrong: colours right, the surface torn into rows of small shards with the sky between them | **likely** | G1; slow: P2; may be lane-z affected |
| 23 | shadow | mismatch | wrong: horse faceted with dark speckled triangles, floor blue-cast with fine vertical stripes (dump-c); KVM: wrong: floor and shadow right, no cast and no stripes; the horse faceted in lighter and darker triangles | possibly (vertex), sensitive | G6 (floor stripes), G1 (speckle); may be lane-z affected |
| 24 | refract | mismatch | wrong: the bunny is salt-and-pepper speckle of white, blue and pink pixels, too bright (dump-a); KVM: wrong: the bunny is salt-and-pepper speckle of white, purple and pink | **likely** | G1 (speckle on a texld path, so G6 may share it); slow: P3; may be lane-z affected |
| 25 | conditionals fs0 vs0 | mismatch | wrong: grid and probes right, every cell cut into lit and black triangles, dark checker (dump-b); KVM: right: grey bands across whole cells, no missing triangles | probe (vertex only) | G2, G5 |
| 26 | conditionals fs5 vs0 | mismatch | wrong: grey noise grid, half of each cell's triangles missing in alternate rows (dump-c); KVM: right: grey noise in whole cells, no missing triangles | **likely** | G2, G5; fragment values only partly exact, G1 |
| 27 | conditionals fs0 vs5 | mismatch | wrong: probes match, grid rings torn by black triangle slivers and horizontal streaks (dump-b); KVM: wrong: bands right, every cell crossed by thin black slivers along its diagonal | possibly (vertex) | G2, G5 |
| 28 | function low | mismatch | wrong: cells drawn as half-black triangles with fine moire stripes (dump-b); KVM: right as far as the screenshot shows: moire in whole cells | possibly (vertex) | G2, G5 |
| 29 | function medium | mismatch | wrong: half the triangles missing in alternate rows (dump-c); KVM: right as far as the screenshot shows: same as row 28 | **likely** | G2, G5; fragment values partly exact, G1 |
| 30 | loop fragment-loop=false | mismatch | wrong: moire rings, grid torn by black slivers and horizontal streaks (dump-b); KVM: right as far as the screenshot shows: moire in whole cells; slivers like row 27's would not show in it | probe (vertex only) | G2, G5 |
| 31 | loop fragment-uniform=false | mismatch | wrong: fragment values exact, half the triangles missing in alternate rows (dump-c); KVM: right as far as the screenshot shows: same as row 30 | probe (vertex only) | G2, G5 |
| 32 | loop fragment-uniform=true | mismatch | wrong: grid geometry thrown apart, triangles stretched into streaks from the centre (dump-c); KVM: right as far as the screenshot shows: same as row 30, the grid in one piece | probe (vertex only) | G2, G5; fragment values partly exact, G1 |

Each row mismatches the am62p tally and none is black; by eye rows 14, 16,
17, 18 and 19 are right. Scene 18 (buffer
subdata) passed the tally in the first run and now differs only by its mean.
After the lane-z gate, cel (8), bump normals (10), refract (24) and
conditionals fs5 (26) moved towards the reference; 3x3 edge (12) and 5x5 blur
(13) did not change, so the gate is not their cause. Terrain (22) got slower
and refract (24) faster than in the first run.
In the KVM session (6.1, a newer image, one boot) the build, texture, bump,
effect2d, pulsar, desktop and buffer scenes (0-4, 9-19) and the grid scenes
without vertex steps or with moire (25, 26, 28-32) look right; the blue
stripes and the blue cast of the dumps (rows 2-4, 12, 13, 15, 23) are gone.
Still wrong on HDMI in that session: the shading scenes (5-8: facets,
speckled highlights),
ideas (20, highlights), jellyfish (21) and terrain (22) (torn geometry),
shadow (23, facets), refract (24, speckle) and conditionals with vertex
steps (27, slivers). Rows 28-32 are judged from JPEG screenshots in which
moire fills every cell: a sliver defect like row 27's would not show.
The picture lines are in the slice; they go into
`tools/cts/glmark2-pictures.txt` only after the eye check.

**The later look, with the ST defaults.** The slice
`tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7/` ran the default scenes from an
image with the ST defaults of lane-z knob modes 12 and 13 and with the ring
init's flop reset on (6.4). Its `cases.tsv` has a by-eye verdict per scene from
NanoKVM frames of the HDMI output, and every scene is right; `slice.txt` says
which frames are from a second boot of the same image. The by-eye cells above
are not updated from it. The run does not say which of the changes since the
KVM session made which scene right.

### 6.3 The display ceiling and the slow scenes

A show is one vertical-blanking reload: `board_show()` flips the LTDC's
layer to the ring buffer just rendered (section 4), so the display allows one
frame a period. The recorded runs did not reach that. In the first ones
(slice `tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae/`) `board_show()`
copied every frame into `ltdc_fb` and then waited for a frame event after the
reload. In the slice `tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7/` it
flipped the native window in place but still copied EGL's own two ring buffers, because the LTDC check refused
their addresses as `Unaligned` (P1, section 6.7). The copy is longer than a
period, so nearly every scene of these runs sits at one ceiling set by the
present: the `swap` column of the `glmark2-frame:` lines, where
`eglSwapBuffers` presents through `board_show()`, holds almost all of the
frame, with `gl` far below a period for the simple scenes. The points below
are read from the first runs.

- At the ceiling a scene's frame rate says nothing about the GPU: most
  scenes land on the same value whatever they draw, and the score is mostly
  the display.
- Scenes 17 and 19 (buffer map) land above the ceiling: the map
  path pushes the CPU's part over one more period.
- Terrain (22) is the only scene limited by the GPU side: its `gc frame`
  step dominates the frame (P2).
- Refract (24) has little GL time but stalls in `swap`, well beyond the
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
literals, and it failed on the DK too. The constant-file gate stays on main as
the correct placement for the ST profile, but it does not fix the DK's
failures.

What `stm32mp257f-dk-lane-z.md` establishes about the cause:

- The fault is **per boot**: each GPU power-on takes one of two gains on one
  fixed half of the pixels. The firmware's operating point and the real GPU
  clock do not predict it (its section 5), and the gain itself is not explained
  (6.1).
- The ST profile now compiles around it: the fragment and vertex `mul`/`mad`
  z/w splits (6.8, 6.9) and the defaults of knob modes 12 and 13, the dp3/dp4
  lowering and the vertex split over the output registers (6.11, 6.12, 6.12a).
  Its open causes and issue texts are in 6.10 and 6.13.
- With the ring init's PPU flop-reset job on, the per-boot gain is gone (6.10).
  That is the board default, `CONFIG_YAKOGL_STM32MP2_GC_FLOP_RESET`; its record
  is `tools/cts/log/2026-12-24-mp2-gles2-89192e49-flopinit/`.

What this means for this note:

- The first run's image predates the gate; the slice run's image
  has it. The slice's pictures moved for cel, bump normals,
  refract and conditionals fs5 and did not move for 3x3 edge and 5x5 blur, so
  the gate is a partial help at most. The later look with the ST defaults and
  the flop reset is in 6.2.
- The *lane z* column classifies each scene by its exposure to the
  f20-literal construct, read from main's listings of the glmark2 shaders
  compiled with `vivante-st` before the gate. It is an exposure table, not a
  prediction, and with the cause refuted it is a record of where the
  construct occurs, not of where the DK fails:
  - **likely** (8 scenes: 8, 10, 12, 20, 22, 24, 26, 29): a lane-z f20
    literal in the fragment shader on the colour or coordinate path. All of
    them mismatch. Effect2d edge (12) has a blue cast where black is expected and
    cel (8) clamps blue to full in the highlight.
  - **probe (vertex only)** (25, 30, 31, 32): the grid scenes, whose fragment
    shaders have no lane-z literal; the vertex stage's `mul tN, u3.xyzw,
    1.0:f20` is the only exposure. All of them read darker than am62p, which
    fits missing triangles; the eye check decides.
  - **possibly (vertex)** (the other 18 scenes): a lane-z literal only in the
    vertex shader. Phong (7), jellyfish (21) and shadow (23) are the
    sensitive ones.
  - **not** (13, 15, 16): no lane-z literal. Each still mismatches. Scene
    13's cause is G6 (the fault hits texld results, not literals); 15 and 16
    have another cause (G4) or the same per-boot one.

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
here (every row's cause column names its group; each group, P1-P3 and R1
has an issue draft in the report of the item that wrote this section, titled
with the group's heading below). The groups were checked against the decoded
console frame dumps of the slices named in 6.1 (`dump-a`, `dump-b`, `dump-c`):
**G2 is widened, G4 is withdrawn, G5 is folded into G2, 7 moves from G2 to G1,
and 2, 3, 4, 15 and 23 join G6.** All three dump images contain the literal
lane-z gate `4bba247ee` (checked: it is an ancestor of each image commit) and
none contains a gate for texld results, so the lane-z fault is as plan #426
left it on main; its texld gate is not on any of them. The scenes marked "may
be lane-z affected" in the table (2, 3, 4, 8, 10, 12, 13, 15, 20, 22, 23, 24)
were looked at again with the ST defaults (6.2).
The image of the first run of all the scenes
is **before** lane-z-gate (`4bba247ee`, on main now:
the ST profile reads every float literal, vertex stage included, from the
constant file). At that image's commit the `vivante-st` and the GC7000UL listings of
the glmark2 shaders are byte-identical, so every DK-only difference is the
hardware's behaviour, not the compiler's output. The i.MX8MP, with the same
compiler and default profile, draws the am62p picture on every G1-G3 scene,
so the difference is the ST profile or the ST part.

- **G1. Wrong picture where a fragment shader has a lane-z f20 literal on its
  colour path** (7, 8, 10, 20, 22, 24, 26, 29; confirmed by eye as speckle
  or 2-pixel stripes in 7, 8, 10, 20, 22, 24; 26, 29 and 32 also show G2
  damage and only part of their lit pixels equal the exact value). The lane-z fault of plan
  #426 first suspected; the f20-literal cause is refuted (6.4) and the
  per-boot lane-z fault (6.4) was the leading candidate.
  The exposure table finds a literal on every one of these colour paths, but
  literal placement does not change the symptom on the board, so the literal
  is where the fault shows, not what causes it. Scene 26 differs only at one
  bright probe, so it is the mildest of the group. The later look with the ST
  defaults and the flop reset is in 6.2.
- **G2, as the frames showed it (dump-a/b/c): vertex-stage geometry is
  wrong.** Jellyfish (21) is shattered into displaced triangles; the grid
  scenes (25-32) lose half their triangles in alternate rows, are cut into
  lit and black triangles or are thrown apart (32), even where every probe
  matches, so the probes alone understate it; bump height (11) also loses
  triangles. Scene 31's fragment values are exact, so its fault is only the
  vertex stage. Phong (7) and shadow (23) turned out to be fragment-side
  speckle and moved to G1 and G6. The text below is the first reading.
  G2 (original reading): wrong picture where only the vertex stage is
  exposed, and the picture is not uniformly dark (7, 21, 23): phong's centre white,
  jellyfish's top-right probe dark where the reference has the background
  blue (the centre is close to the reference, so this shows something dark
  where background is expected, not a missing body), shadow's ground with a
  blue cast at one probe. Suspected: the per-boot lane-z fault in the vertex
  stage, which dEQP shows less often than in the fragment stage. In each
  vertex shader `gl_Position = M * vec4(p, 1.0)` compiles to `mul tN, u3.xyzw,
  1.0:f20`, so a wrong lane z moves clip z; jellyfish draws with depth test
  off, so clipping alone would remove vertices there.
- **G3. Lit surfaces too bright or saturated with no lane-z literal on their
  colour path** (0, 1, 5, 6, 9, 11; confirmed by eye: per-triangle blotches
  and speckle in near-white or saturated blue; gouraud (5) moved here from
  G4, since it is blotched per triangle, not smooth): white at the centre where the reference is
  grey (build), saturated blue where the reference is darker blue
  (blinn-phong-inf), a slightly brighter mean (bump height, bump high-poly).
  The exposure table finds
  only `gl_Position.z` (and the harmless NormalMatrix column) in these
  shaders, so the known rule does not explain them. Either the per-boot fault reaches
  lane z through `rcp`/`rsq`-type instructions in the lighting's
  `normalize`, or it is another fault of the ST part. The first session's
  background matched am62p exactly, so a readback-format or display cause is
  unlikely. Gouraud (5) shows no saturation, so the lit-colour path is hit, not
  blending or readback. Deciding data: scenes 0, 1, 6, 9 and 11 with the
  per-boot fault out of the way (the later look of 6.2 finds them right by eye);
  had they stayed bright, a `gl_test` case
  `pow(max(x, 0.0), 100.0)` with x <= 0 on the DK and on the X2 tells whether
  the ST part executes `pow` differently.
- **G4 is withdrawn by the frames.** Scenes 14, 16, 17, 18 and 19 look right
  (the tally difference is the animation or wave phase), and 2, 3, 4 and 15
  show the texld blue stripes of G6; 5 went to G3. The original text:
  differences with no lane-z colour path, judged only against another
  board (2, 3, 4, 5, 14, 15, 16, 17, 18, 19; 12 and 13 moved to G6): the texture scenes'
  top-left corner and brighter mean, gouraud's lower corners, pulsar's probes, desktop's window colours, buffer map's centre. Scenes 15 and 16 have no
  lane-z literal at all. Some may be differences between the DK and the
  am62p (readback, aliasing, animation phase) rather than faults; the eye
  check and a DK reference column decide. Reference weakness: scene 19 and
  scene 15's tr probe are the only rows whose am62p reference is itself weak,
  so do not count them as DK faults without the DK's absolute values. Scene 23's
  blue-only difference needs the DK's mean R and G to tell a one-channel
  fault from a shifted picture (13's was settled in G6).
- **G5. The grid scenes are darker** (25-32; confirmed by eye as G2's
  missing and displaced triangles, so G5 is the symptom and G2 the cause): the mean is far outside the 8-level tolerance, darker in all three
  channels, and where a lit probe is off it is black where am62p has
  near-white (conditionals fs0 vs0: top right and lower left). Scene 26 does
  not belong here (one bright probe only, G1). A shared cause, most likely
  missing lit coverage of the grid, which fits clip z moved by the vertex-stage
  fault (a regular half of the vertices clipped predicts a grid about a quarter
  darker). The test: with the per-boot fault out of the way the grid means go
  back to the reference. Not confirmed by eye; the later look of 6.2 finds the
  grid scenes right by eye, which is not a reading of the means.
- **G6. Scenes 12 and 13 (effect2d 3x3 edge, 5x5 blur), and by the frames
  2, 3, 4, 15 and 23: the lane-z fault hits the blue channel of texld
  (texture read) results.** The dump frames show it as blue raised on a
  period-4 column pattern (2-pixel vertical stripes) in scenes 2, 3, 4,
  12, 13 and 15; 23's floor shows it too. Refract's speckle (24) is kept in G1;
  it may be the same fault; the later look of 6.2 finds no speckle. Cause, as proposed by the
  blur13 investigation: the DK's lane-z fault is not limited to literals; it
  also corrupts lane z of a texld result, which is the blue channel. Evidence:
  only blue shifts in 13 (R and G match); the scene's mean matches the
  `|0x700000` pattern; the ST shader listing of 13 has no lane-z literal, so
  the gate (which moved literals to the constant file) could not change it
  and did not; and dEQP-GLES2 `texture.format` fails the same way on the DK
  while the a8 formats (no blue channel) pass. It is not a compiler limit, a
  register spill or a texture-coordinate problem. Scene 12 has a literal too
  (so it is also "likely" in the exposure table), but its blue cast where
  black is expected is the same symptom. Both are **possibly affected by the
  lane-z fault**, not confirmed. Expected fix: plan #426's lane-z work
  (gating lane-z on texld results, and probably also literals). The
  literal gate `4bba247ee` is on main; no change that gates texld results
  is on main as of `c3fd05362af6`. The lane-z note does not bear out a fault of
  `texld` results: its section 2 has the groups that only `texld` pass and the
  failures going through the `u_colorScale` product. The later look of 6.2
  finds scenes 12 and 13 right, and the other scenes that sample textures
  (2, 3, 4, 15, 16, 24) too. Issue draft: "DK: lane-z fault hits the
  blue channel of texld results (glmark2 scenes 12 and 13, dEQP texture.format)".
- **P1. The display ceiling is the copy of the window, not the GPU** (all
  scenes). First cause: an 800x600 window never took the in-place branch of
  `board_show` (`board_stm32mp2.c`), so each frame was copied into `ltdc_fb`,
  and a frame wait followed the reload. Design since `ee582101b`: the layer
  window and the flipped ring of section 4, one reload a show. Second cause,
  seen in the slice `tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7/`
  (`display_power: fb ... refused: Unaligned`, and shows still counted as
  copied): `fb_check` (`driver/rust/src/soc/stm32mp2/display.rs`) wanted a
  4 KiB aligned base, a proposal of the bring-up note and no rule of the
  hardware, while EGL's own two ring buffers are 64-byte aligned, as every
  GPU allocation is. Only the native window was scanned in place. The check
  now asks what the LTDC needs, a base on its 8-byte bus, and whether the
  LTDC may read the range (RISAF4 regions 9 and 10, clear of the image and
  the secure layer). `host/show_model.c` pins it with 64-byte aligned ring
  buffers. A board run with this rule is **open**. In the runs before it,
  scenes at the ceiling say nothing about their GL speed.
- **P2. Terrain's `gc frame` step is GPU-limited** (22). Cause: a GPU-bound
  scene (more kicks a frame than there are frame slots), as on the X2; the present then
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

What is left: the pictures were looked at from console frame dumps (slices
`dump-a`, `dump-b`, `dump-c`), on the HDMI output through the KVM (6.1) and
again with the ST defaults (slice
`tools/cts/log/2026-12-28-mp2-glmark2-b5b51ed7/`, 6.2), and
`tools/cts/glmark2-pictures.txt` has the DK's `mp2` column from that last look.
The per-boot gain itself is still unexplained
(`stm32mp257f-dk-lane-z.md` 6.1), and its open causes are listed there (6.10).
Still to do here: the P1 display ceiling and P2/P3.

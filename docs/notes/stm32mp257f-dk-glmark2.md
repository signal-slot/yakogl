<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2-es2 on the HDMI panel (layout, build and run length)

The STM32MP257F-DK's glmark2-es2 at 800x600 on HDMI: the memory map above
0xa0000000, the image and its build, the run length, and the first board run
(all 33 scenes, score 18 from origin/main 77956ef0d): the per-scene table
against the interim am62p reference, lane-z exposure marks, the 50 ms
display ceiling and the findings by cause; the by-eye column is pending.

Status: **the first board runs are in section 6.** All 33 default scenes ran
at 800x600 on the HDMI output in one boot, from origin/main image 77956ef0d:
score 18, no failed or refused scene, no GL error, no GPU reset or fault, GPU
memory high-water 94.9 MB of the 240 MiB pool. 32 of 33 pictures differ
from the interim am62p reference; the by-eye check is **pending** (no KVM
screenshot was taken). Sections 1 to 5 were checked on the host at 5b557b96d
(main) before the run. The overlay, the board DTS, the board layer's `app.overlay` and
the runner's go window were compared region by region (section 1); the DK
glmark2 image builds with `-Werror` in the default and the `-b build`
variants and fits the go window (section 2). One defect was found and fixed
in the conf: the kernel's virtual window ran over `ltdc_fb` (section 1). The
first run is roadmap item 3 after the U-Boot boot plan (#357), started from
ST's U-Boot by the one-shot of `stm32mp257f-dk-uboot-boot.md`. Issues #7 and
#1281. What still needs the board is marked **open**.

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
| `CONFIG_GLMARK2_SIZE` | "800x600" |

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
plus about 0.2 s per shader compile (`prj.conf`: about 6-7 minutes in all),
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
  the total wait is then 960 + 180 = 1140 s. A normal run ends on its own at
  about 345 s; the 960 s only matters when the image hangs or never prints its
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
(`imx8mp-glmark2-pictures-by-eye.md`), and the DK's dEQP-GLES2 failures
from the f20 lane-z literal fault (plan #426) may show in some scenes.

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
  `wait_frame`). On the board this holds every scene at about 50 ms a frame,
  not the 33.3 ms read from the code (section 6.3).
- The RISAF4 and RIF reads of section 1 were answered by the first run
  (section 6.6): the carve-out and `ltdc_fb` are reachable.

## 5. Follow-ups, in order

| # | what | where | state |
| --- | --- | --- | --- |
| 1 | The double claim, the display chain in the glmark2 DK overlay and a layout that holds | `driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_*` | done (448e4b6ad, 110080eb1; the VM window fixed here) |
| 2 | `board_window()` / `board_show()` over the LTDC | `driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c` | done (in the tree) |
| 3 | The runner holds a long run (`RUN_BOUND=960`) and keeps the whole console log | `tools/board-stm32mp2.sh` | done (item runner-glmark2) |
| 4 | The first run: `-b build`, then a few scenes, then all 33, with a KVM picture per scene | board session | runs done (section 6); the KVM pictures are **open** (no screenshot in either session) |
| 5 | The per-scene table, score and causes | this note | done (section 6); the by-eye column is pending |
| 6 | One shared display overlay for gl_test, gc_triangle and glmark2 instead of three copies | `driver/zephyr/lib/board/stm32mp2/**` | open |
| 7 | A build-time check that fails on overlapping or VM-window-crossing `reserved-memory` nodes | a test or `BUILD_ASSERT` | open |
| 8 | A window of the mode's width (scan in place, no copy) if the copy limits the frame time | `board_stm32mp2.c`, the glmark2 conf | open |

## 6. The first glmark2-es2 run on the board

### 6.1 Runs, image and score

Two board sessions ran images built `-Werror` with the command of section 2,
started from ST's U-Boot by `tools/board-stm32mp2.sh` (`MP2_LIVE=1`, the
console read through the leased serial console and judged afterwards with
`tools/board-stm32mp2.sh judge`). Both runs ended on their own; the runner
restored the U-Boot environment and the board came back in ST's Linux.

- **All 33 scenes (the result of this section).** Image from origin/main
  `77956ef0d460799c2e351fe0de275e77a3506b66`, no local changes, no Kconfig
  override (`CONFIG_GLMARK2_ARGS=""`, 800x600, lifetime 900 s), `RUN_BOUND=960`.
  Record `20261204-0808-glmark2-all33-77956ef0` (gitignored, under
  `records/stm32mp257f-dk/`). The board's PSCI reset came at 344758 ms, so
  the 33 scenes take about 6 minutes; the runner's own work adds about 7.

  **Score line: `glmark2 Score: 18` — 33 scenes ran, 0 failed, 0 unsupported;
  GPU resets 0, GL errors recorded 0, GL errors raised 0, draws that sampled
  an incomplete texture 0, draws refused 0; `glmark2: PASS`. Image
  77956ef0d460799c2e351fe0de275e77a3506b66, record
  20261204-0808-glmark2-all33-77956ef0.**
- **The first session.** Image from origin/main
  `e7d92d56c33bec777cc64cbed74ce2026c759e9a`, record
  `20261204-0735-glmark2-first-e7d92d56`: `-b build` alone (score 19,
  51.0 ms a frame) and then five scenes (`build:use-vbo=false`,
  `texture:texture-filter=nearest`, `shading:shading=phong`, `terrain`,
  `jellyfish`; score 16). Its results agree with the 33-scene run; the
  numbers below are from the 33-scene run unless said otherwise.

**Source of the numbers.** The record directories are not on the machine
this section was written on. The table is taken from the 33-scene session's
report (its per-scene table, built from the record's `scenes.tsv`,
`console.txt` and `gm-pictures-vs-am62p.txt`), and the `-b build` and
terrain detail from the first session's report. Nothing was re-judged here.

**No screenshots.** The KVM's tool server did not connect in either session,
so no scene was looked at. The by-eye column says `pending board-eye33` in
every row; until it is filled, every picture verdict below rests on the
probe values alone.

### 6.2 Per-scene table

Default benchmark order, numbered from 0 as in `tools/cts/glmark2-pictures.txt`.
*Frame* is glmark2's frame time. *crc16/crc16q* is from the `glmark2-picture:`
line. *Tally* is `tools/cts/common-tally.py --gm-pictures <console> am62p`:
**the am62p column is an interim reference** (the DK has no column of its
own; a DK picture line goes into `glmark2-pictures.txt` only after it was
looked at). A cell passes when every probe and the mean are within 8 levels
of the reference, the size is the same and the picture is not black; crc16
differences are not judged, since the boards' readbacks differ. The
probe that decides each mismatch is given in brackets. *Lane z* is the
exposure to the f20 lane-z literal fault (6.4). *Cause* names the group of
6.7 (and, for slow scenes, the performance finding of 6.3). No scene
logged a GL error, a refused draw, a GPU fault or an out-of-memory line, so
every non-passing row is a picture mismatch.

| # | scene | frame ms | crc16/crc16q | tally vs am62p (interim) | by eye | lane z | cause |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | build use-vbo=false | 51.035 | 3c67/8809 | mismatch (c ffffff vs a4a4a4) | pending board-eye33 | possibly (vertex) | G3 |
| 1 | build use-vbo=true | 49.939 | ffb3/a1d6 | mismatch (c ffffff vs a4a4a4) | pending board-eye33 | possibly (vertex) | G3 |
| 2 | texture nearest | 50.003 | bd84/63cf | mismatch (c, tl, bl off 17-26) | pending board-eye33 | possibly (vertex) | G4 |
| 3 | texture linear | 49.926 | 4f44/7e18 | mismatch (tl off 28) | pending board-eye33 | possibly (vertex) | G4 |
| 4 | texture mipmap | 49.990 | 2185/ea2d | mismatch (tl off 29) | pending board-eye33 | possibly (vertex) | G4 |
| 5 | shading gouraud | 50.018 | a8dd/daab | mismatch (bl, br off 12-18) | pending board-eye33 | possibly (vertex) | G4 |
| 6 | shading blinn-phong-inf | 49.979 | 5924/fad3 | mismatch (br ffffff vs 1a1a8b) | pending board-eye33 | possibly (vertex) | G3 |
| 7 | shading phong | 49.960 | 4359/4869 | mismatch (c ffffff vs 0505a2) | pending board-eye33 | possibly (vertex, lighting) | G2 |
| 8 | shading cel | 50.052 | c915/8fa6 | mismatch (c b2e0ff vs 009900) | pending board-eye33 | **likely** | G1 |
| 9 | bump high-poly | 50.097 | 5122/3115 | mismatch (c off 58) | pending board-eye33 | possibly (vertex) | G3 |
| 10 | bump normals | 49.979 | aa58/6f67 | mismatch (c ffffff vs ababab) | pending board-eye33 | **likely** | G1 |
| 11 | bump height | 49.963 | d765/3c87 | mismatch (c ffffff vs 989898) | pending board-eye33 | possibly (vertex) | G3 |
| 12 | effect2d 3x3 edge | 49.990 | 5b4f/c72f | mismatch (c 0000e2 vs 000000) | pending board-eye33 | **likely** | G1 |
| 13 | effect2d 5x5 blur | 50.126 | 193d/11bc | mismatch (mean blue off 11) | pending board-eye33 | not | G4 (fault, cause open) |
| 14 | pulsar | 49.688 | 3b24/078e | mismatch (probes off 30-114) | pending board-eye33 | possibly (vertex) | G4 (phase, probable) |
| 15 | desktop blur | 50.027 | ee91/d1ee | mismatch (tr, bl c0c0c0 vs ffffff) | pending board-eye33 | not | G4 (phase; tr weak reference) |
| 16 | desktop shadow | 50.013 | 51db/f945 | mismatch (tr ffd133 vs c0c0c0) | pending board-eye33 | not | G4 (phase) |
| 17 | buffer map, not interleaved | 66.636 | 8b4c/f862 | mismatch (c off 107) | pending board-eye33 | possibly (vertex) | G4 (phase, probable); P1 |
| 18 | buffer subdata | 50.170 | 301e/7817 | **match** | pending board-eye33 | possibly (vertex) | (passes the tally) |
| 19 | buffer map, interleaved | 66.683 | 6558/ea18 | mismatch (c off 35) | pending board-eye33 | possibly (vertex) | G4 (phase; weak reference); P1 |
| 20 | ideas | 50.054 | 4346/07b3 | mismatch (c off 53) | pending board-eye33 | **likely** | G1 |
| 21 | jellyfish | 50.022 | 898f/984d | mismatch (mean off 17) | pending board-eye33 | possibly (vertex, sensitive) | G2 |
| 22 | terrain | 148.039 | d198/7e5f | mismatch (all probes, mean off 102) | pending board-eye33 | **likely** | G1; P2 |
| 23 | shadow | 50.010 | c921/458b | mismatch (br 4c4c78 vs 4c4c4c) | pending board-eye33 | possibly (vertex, sensitive) | G2 list, but blue-only with no literal path: cause open |
| 24 | refract | 181.414 | e500/033f | mismatch (c ffffff vs 3f1c1a) | pending board-eye33 | **likely** | G1; P3 |
| 25 | conditionals fs0 vs0 | 50.006 | bb6f/c548 | mismatch (mean 42 vs 57) | pending board-eye33 | probe (vertex only) | G2 |
| 26 | conditionals fs5 vs0 | 49.969 | bd48/535b | mismatch (br e2 vs 47) | pending board-eye33 | **likely** | G1 (plus the vertex loss of 25) |
| 27 | conditionals fs0 vs5 | 49.968 | e4d1/77d4 | mismatch (br 000000 vs f9f9f9) | pending board-eye33 | possibly (vertex) | G2 |
| 28 | function low | 49.970 | da94/1bb3 | mismatch (mean 40 vs 55) | pending board-eye33 | possibly (vertex) | G2 |
| 29 | function medium | 49.957 | 4cda/612c | mismatch (tr off 52) | pending board-eye33 | **likely** | G1 |
| 30 | loop fragment-loop=false | 49.956 | a135/6d88 | mismatch (mean 41 vs 54) | pending board-eye33 | probe (vertex only) | G2 |
| 31 | loop fragment-uniform=false | 49.948 | a4f5/32dd | mismatch (mean 41 vs 55) | pending board-eye33 | probe (vertex only) | G2 |
| 32 | loop fragment-uniform=true | 49.944 | 1905/3aee | mismatch (bl 23 vs 63, mean 29 vs 55) | pending board-eye33 | probe (vertex only) | G2 |

Totals: 33 attempted, 33 ran; 1 matches the interim reference, 32 mismatch;
0 failed, 0 refused, 0 GL errors, 0 out of GPU memory. The 33 picture lines
the run printed (`--gm-picture-lines <console> stm32mp257f-dk`) are in the
record; they go into `tools/cts/glmark2-pictures.txt` only after the eye check.

### 6.3 The display ceiling and the slow scenes

Every frame of a 800x600 window is copied into `ltdc_fb` (the console says
`board_show copies the 800x600 window`; the mode is 1920x1080, so the
picture is the top-left 800x600 of the screen) and then waits for the LTDC
twice: the reload in `stm32_ltdc_set_fb` and one period in
`stm32_ltdc_wait_frame`. Reading the code, the display-cost study put the
floor at about 33.3 ms (about 30 fps), with steps of one 60 Hz period
(16.7 ms) above it. **The board shows about 50 ms instead**: 29 of the 33
scenes sit at 49.7-51.0 ms (20-21 fps), and the `swap` column of the
`glmark2-frame:` lines, where `eglSwapBuffers` presents through
`board_show()`, holds about 49.8 ms of it, with `gl` well under 1 ms for the
simple scenes (`-b build`: gl 0.061 ms, swap 50.897 ms). So the ceiling is
three periods, one more than the code reading predicts, and the cause is in
`board_show()`'s waits (P1). Below the ceiling the steps are one period:
66.7 ms (15 fps) is the next.

- At the ceiling a scene's FPS says nothing about the GPU: 29 scenes read
  20 or 21 fps whatever they draw. The score of 18 is mostly the display.
- Scenes 17 and 19 (buffer map) land on the next step, 66.6 ms, with
  12-15 ms of GL time: the map path pushes the CPU's part over one period.
- Terrain (22): 148.0 ms a frame, of which 104.6 ms is GL time and 95.6 ms
  the `gc frame` step (the first session: 206 ms, `gc frame` 150.3 ms,
  `program` 10.4 ms). It is the only scene limited by the GPU side (P2).
- Refract (24): 181.4 ms a frame with only 39.7 ms of GL time and
  **136.5 ms in `swap`**, nearly three times the ceiling. Something in the
  present path waits much longer for this scene (P3).

### 6.4 The lane-z literal fault

The DK's own dEQP-GLES2 failures come from an f20 lane-z literal fault (a
float literal encoded in the instruction reads wrong in lane z for about half
the threads; `stm32mp257f-dk-p9.md`). Plan #426's fix (lane-z-gate) is **not
on main**, so the image of this run has the fault. The *lane z* column
classifies each scene by exposure, read from main's listings of the glmark2
shaders compiled with `vivante-st` (an exposure table, not a prediction; the
same construct both passes and fails in dEQP, e.g. vec3 `ceil` passes and
`sign` fails with the same lane-z `0.5:f20` add):

- **likely** (8 scenes: 8, 10, 12, 20, 22, 24, 26, 29): a lane-z f20 literal
  in the fragment shader on the colour or coordinate path. All 8 mismatch.
  Two match the predicted symptom closely: effect2d edge (12) has a blue
  centre (`0000e2`, a blue cast where black is expected) and cel (8) reads
  `b2e0ff` in the highlight, blue clamped to full.
- **probe (vertex only)** (25, 30, 31, 32): the grid scenes, whose fragment
  shaders have no lane-z literal. The vertex stage's `mul tN, u3.xyzw,
  1.0:f20` moves `gl_Position.z` past the far plane if the fault fires there,
  which makes holes in the grid. All four read a mean about 13-15 levels
  darker than am62p (41-42 against 54-57), and 32's bottom-left probe is 23
  against 63. Darker everywhere fits missing triangles over the black clear;
  the eye check decides whether these are holes or a difference in the
  grid's aliasing. If they are holes, the fault reaches the vertex stage in
  glmark2 too.
- **possibly (vertex)** (the other 18 scenes): a lane-z literal only in the
  vertex shader. Phong (7: the ModelView product moves
  `vertex_position.z`, so the lighting changes), jellyfish (21: the
  background quad's z/w and the wobble) and shadow (23: the shadow-map depth
  and `ShadowCoord.z`) are the sensitive ones.
- **not** (13, 15, 16): no lane-z literal. All three still mismatch, so a
  difference there has another cause (G4).

The 33-scene session marked its own suspects from the picture symptom
(saturated lighting: 0, 1, 6, 7, 8, 9, 10, 11, 21, 24); the column above
follows the exposure table instead, and G3 holds the saturating scenes that
the exposure table does not explain. **Rerun scenes 0, 1, 6-12 and 20-32
once lane-z-gate is on main** (the G1, G2 and G3 scenes of 6.7); a scene
that then matches was the fault.

### 6.5 What the host forecast

- The glmark2 shader corpus (69 shader texts) compiles and links with the ST
  profile with no refusal.
- The host harness ran all 33 scenes through the Vivante back end with the ST
  profile and the DK's 240 MiB pool: no GL error, no refused program, no
  pool exhaustion (terrain and refract peak at about 50 MB). Its crc is the
  black frame's (the harness draws nothing), so it is no picture reference.

The board agrees on everything the host models: no refusal, no GL error, the
pool peaked at 94.9 MB of 240 MiB (the first session: 62.5 MB, nothing held
back or dropped). So every board difference is something the host does not
model: the lane-z fault, the real GPU's execution, or the display path.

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
  colour path** (8, 10, 12, 20, 22, 24, 26, 29). Cause: the lane-z literal
  fault of `stm32mp257f-dk-p9.md`. Evidence: the exposure table finds the
  literal on every one of these colour paths, and 12 (blue centre) and 8
  (blue clamped to full) show the predicted symptom. Confirmed only by a
  rerun on an image that includes `4bba247ee`. Scene 26 also carries 25's
  vertex-stage loss (below), so its mean should read about 25 % low on top
  of the fragment fault; not checked yet.
- **G2. Wrong picture where only the vertex stage is exposed** (21, 25, 27,
  28, 30, 31, 32; 7 moved to G3, 23 below). Cause: the same fault in the
  vertex stage. In each vertex shader `gl_Position = M * vec4(p, 1.0)`
  compiles to `mul tN, u3.xyzw, 1.0:f20`; with 1.0 read as 1.875, clip z
  gains 0.875 times `M[3].z`. For the grid, z_ndc moves from 0.60 to 1.13,
  past the far plane, so half the vertices in a regular pattern are clipped,
  which predicts a grid 24 % darker; the board reads 24-27 % darker (means
  40-42 against 54-57). Jellyfish moves from 0.76 to about 1.43 and draws
  with depth test off, so clipping alone removes the body; scene 27's black
  probe where f9f9f9 is expected fits the same clip. Scene 32 loses more
  (a bottom-left of 23 against 63, mean about 20 % under 30 and 31) on the
  fragment side, which points at lane-z integer immediates (a candidate for
  plan #426's knob mode 3). The test: on an image with `4bba247ee` the
  grid means go back to about 54-57, jellyfish shows its body and 27's
  probe is no longer black; if so this group was the fault.
- **G3. Lit surfaces saturate to white with code byte-identical to the
  i.MX8MP's** (0, 1, 6, 7, 9, 11): build's centre ffffff against a0a0a0
  (i.MX8MP) and a4a4a4 (am62p), blinn-phong-inf's bottom-right ffffff
  against 1a1a8b, bump height ffffff against 989898, phong's centre ffffff
  against 0505a2, bump high-poly's centre off 58. Gouraud (5) is the control
  case: no saturation, so the lit-colour path is hit, not blending or
  readback. Candidates, in the order the evidence favours: (1) the lane-z literal fault, through a literal the
  exposure table did not count in the lighting shapes (the
  `pow(max(x, 0.0), 100.0)` specular); `4bba247ee` moved every literal
  into the constant file, so a rerun tests this; (2) a hardware-execution difference of the ST
  part for `pow` with an argument at or below zero, which the code
  cannot show. The background matched am62p exactly, so readback or display
  is unlikely. Deciding data: scenes 0, 1, 5, 6, 9 and 11 on an image that
  includes `4bba247ee` (build centre about a0-a4, blinn-phong-inf's bottom
  right about 1a1a8b, bump height's centre about 98 confirms candidate 1);
  if they stay ffffff, a `gl_test` case `pow(max(x, 0.0), 100.0)` with
  x <= 0 run on the DK and on the X2 settles candidate 2. An A/B on one
  image is possible with `CONFIG_YAKOGL_TEST_KNOBS=y` and
  `gc_debug_set_lane_z_literals(1)` before the first compile.
- **G4. Differences with no lane-z colour path** (2, 3, 4, 5, 13, 14, 15,
  16, 17, 19, and 23). It splits in two.
  - *Scene 13 (blur): a fault, cause open.* No lane-z literal at all, yet
    the mean blue is off 11, and it is the one scene of this
    group that the animation phase does not explain. It is the control for lane-z-gate: after
    `4bba247ee` it should still be off. No ranking of candidate causes is available yet: the host study of the
    blur shader (g4-nolanez) has not delivered one, so the cause stays open
    until it does. Scene 23 (shadow) is the same kind:
    only blue is off (4c4c78 against 4c4c4c) and there is no literal path,
    so its cause is open too.
  - *The rest: animation phase at capture.* 2, 3, 4, 15, 16 and 19 are
    board differences; 5, 14 and 17 are probable ones. Evidence: the
    reference boards' own reruns spread at the animated probes, and the
    compiled code matches the boards that draw the reference picture. Do not compare a new DK column with am62p at those probes.
    Reference weakness: scene 19 and scene 15's tr are the only rows whose
    am62p reference is itself weak, so do not count them as DK faults
    without the DK's absolute values; scene 4's i.MX8MP top-left (000000)
    is unexplained and is no reference. 5 and 14 keep a vertex-lane-z
    alternative for the by-eye check.
- **P1. The display ceiling is 50 ms, not 33.3 ms** (all scenes; 17 and 19 at
  66.6 ms). Cause: the 800x600 window never takes the in-place branch of
  `board_show` (`board_stm32mp2.c`), so the `memcpy` of the window (about
  17-33 ms, more than a period) pushes the LTDC reload to the second
  vblank and `wait_frame` adds one more: frame time = T x (ceil(c / T) + 1)
  for a copy time c and a period T. Fix, outside this note's files: a
  layer-window setter in `stm32_ltdc.rs` and a two-buffer flip in
  `display_yakogl_stm32_ltdc.c` and `board_stm32mp2.c`; confirm the copy
  time with a cycle-counter print on the next session. So 50 ms is the
  display, not the GPU: the score is display-bound, and scenes at 49.7-51.0
  ms say nothing about their GL speed.
- **P2. Terrain's `gc frame` step costs 95.6-150 ms a frame** (22). Cause:
  a GPU-bound scene (11 kicks against 4 frame slots), as on the X2 (157 ms,
  `gc frame` 117 ms); the present then runs in series with an idle GPU
  tail. Fix: `gc_chain_open_kick` as the product default, plus P1's
  non-blocking present. Separate from P1 though they interact.
- **P3. Refract spends 136.5 ms a frame in `swap`** (24), not the ~50 ms of
  every other scene. The excess is DK-only GPU time that lands in
  `gc_finish_previous` inside `eglSwapBuffers`. Ranked candidates: the
  lane-z fault scattering the dependent texture fetches (the image predates
  `4bba247ee`); the D24X8 depth view on the ST part; DK memory bandwidth.
  Deciding data: the record's refract steps line, a run on a current main,
  and a PERF-page run (which needs a DK board selector). Separate from P1.
- **R1. glmark2's header reports `GL_RENDERER: Vivante GC7000UL (YakoGL)` on
  the DK.** Cause: `src/gl/state.rs` returns a literal for every Vivante
  build and ignores the profile. Fix: a `renderer` field in `ChipProfile`
  (the i.MX8MP row keeps `Vivante GC7000UL (YakoGL)` byte for byte, the ST
  row reads `Vivante GCNANOULTRA31_VIP2 (YakoGL)`) and `GL_RENDERER` taken
  from `ACTIVE.renderer`, as the Mali and PowerVR arms already do. Not a
  picture fault, but the record names the wrong GPU.

What is left: the eye check of all 33 pictures (the by-eye column), a DK
column in `tools/cts/glmark2-pictures.txt` from the looked-at lines, and a
run on an image that includes `4bba247ee`, which decides G1, G2 and G3 and
whether 13 is still off. That run should keep the DK's full picture lines,
the mean R/G of scene 13 and a frame dump of 13. Open causes: 13 and 23,
and the final choice among the G3 and P3 candidates.

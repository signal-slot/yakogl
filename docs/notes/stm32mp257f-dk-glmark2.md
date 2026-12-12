<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2-es2 on the HDMI panel (layout, build and run length)

The STM32MP257F-DK's glmark2-es2 at 800x600 on HDMI: the memory map above
0xa0000000, the image and its build, the run length, and the first board run
(all 33 scenes, from origin/main 77956ef0d, and the slice run 03b1d7ae): the per-scene verdict table
against the interim am62p reference, lane-z exposure marks, the display
ceiling and the findings by cause; the by-eye column is pending. The run's record is the slice
`tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae/`; section 6.2 reads its
frame times and crcs and cites its score line.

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
- **The run of the slice.** Image from origin/main-reachable commit
  `03b1d7ae2ef9e600478fd2cacdb45503653389e2` (it includes the lane-z gate
  `4bba247ee` and the knob's mode 3). The record is the slice
  `tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae/`; the per-scene table of 6.2
  is read from it. Same result in kind: 33 scenes ran, no failure, no GL error.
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

**No screenshots.** The KVM's tool server did not connect in the first two
sessions, and the slice run was offered no screenshot tools either, so no
scene was looked at. The by-eye column says `pending KVM` in every row; until
it is filled, every picture verdict rests on the probe values alone.

### 6.2 Per-scene table

Run: the slice `tools/cts/log/2026-12-11-mp2-glmark2-03b1d7ae/` is the record
(image commit `03b1d7ae2ef9e600478fd2cacdb45503653389e2`, an ancestor of
origin/main `7bde40960b22`; it contains the lane-z gate `4bba247ee` and the
lane-z knob's mode 3). The run's own score line, from the slice's
`console.txt`: `glmark2 Score: 18`; its summary line says 33 scenes ran, 0
failed, 0 unsupported, GPU resets 0, GL errors recorded 0, GL errors raised 0,
draws refused 0. Frame times are the slice's `cases.tsv`; the crcs are the
`glmark2-picture:` lines of its `console.txt`.

Default benchmark order, numbered from 0 as in `tools/cts/glmark2-pictures.txt`.
*Tally* is `tools/cts/common-tally.py --gm-pictures <console> am62p`:
**the am62p column is an interim reference** (the DK has no column of its
own; a DK picture line goes into `glmark2-pictures.txt` only after it was
looked at). A cell passes when every probe and the mean are within 8 levels
of the reference, the size is the same and the picture is not black. The crc16
values of two boards' readbacks are never equal, so the crc is shown but does
not decide; the tally decides. *By eye*: the session had no KVM screenshot
tools, so every row is **pending KVM**. *Lane z* is the exposure to the f20
lane-z literal construct (6.4), read from the listings made before the gate;
it marks suspects, not causes. *Cause and draft* names the failure kind and
the group of 6.7, each of which has an issue draft in the report of the item
that wrote this table. No scene failed, was refused, raised a GL error or ran
out of GPU memory, so every non-passing row is a wrong picture.

| # | scene | frame time (ms) | crc16/crc16q | crc and tally vs am62p (interim) | by eye | lane z | cause and draft |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | build use-vbo=false | 51.026 | 1747/5b1e | differs (am62p dfec/b762); tally mismatch | pending KVM | possibly (vertex) | wrong picture (white where grey): G3 |
| 1 | build use-vbo=true | 49.94 | fa93/4579 | differs (am62p 332b/0b66); tally mismatch | pending KVM | possibly (vertex) | wrong picture (white where grey): G3 |
| 2 | texture nearest | 50.003 | 1863/d905 | differs (am62p c49b/9692); tally mismatch | pending KVM | possibly (vertex) | wrong picture: G4 |
| 3 | texture linear | 49.926 | 5b21/9c43 | differs (am62p 2dc4/3a6b); tally mismatch | pending KVM | possibly (vertex) | wrong picture: G4 |
| 4 | texture mipmap | 49.99 | 47e7/f4ce | differs (am62p 5317/8916); tally mismatch | pending KVM | possibly (vertex) | wrong picture: G4 |
| 5 | shading gouraud | 49.935 | 259c/83ba | differs (am62p f974/26c6); tally mismatch | pending KVM | possibly (vertex) | wrong picture: G4 |
| 6 | shading blinn-phong-inf | 49.979 | bdc3/3907 | differs (am62p c901/4c7c); tally mismatch | pending KVM | possibly (vertex) | wrong picture (white): G3 |
| 7 | shading phong | 49.961 | 79ad/ec6a | differs (am62p bae2/0226); tally mismatch | pending KVM | possibly (vertex) (sensitive) | wrong picture (centre white): G2 |
| 8 | shading cel | 49.97 | e16b/f560 | differs (am62p 0f93/0c5a); tally mismatch | pending KVM | **likely** | wrong picture: G1 |
| 9 | bump high-poly | 50.013 | eda8/1ae2 | differs (am62p fd79/3aa8); tally mismatch | pending KVM | possibly (vertex) | wrong picture (mild): G3 |
| 10 | bump normals | 49.978 | 75d8/63ab | differs (am62p e006/48e9); tally mismatch | pending KVM | **likely** | wrong picture (mild): G1 |
| 11 | bump height | 49.962 | 4058/dc7e | differs (am62p 4015/7013); tally mismatch | pending KVM | possibly (vertex) | wrong picture (mild): G3 |
| 12 | effect2d 3x3 edge | 49.99 | 5b4f/c72f | differs (am62p 2116/e900); tally mismatch | pending KVM | **likely** | wrong picture (blue where black): G4, no lane-z cause |
| 13 | effect2d 5x5 blur | 50.126 | 193d/11bc | differs (am62p e4c5/2953); tally mismatch | pending KVM | not | wrong picture (mild): G4, cause open |
| 14 | pulsar | 49.934 | a2a2/9562 | differs (am62p a68f/a371); tally mismatch | pending KVM | possibly (vertex) | wrong picture: G4 |
| 15 | desktop blur | 50.027 | 064e/9f3d | differs (am62p fb6f/fcda); tally mismatch | pending KVM | not | wrong picture: G4 |
| 16 | desktop shadow | 50.012 | 8f97/d94c | differs (am62p 1631/707b); tally mismatch | pending KVM | not | wrong picture: G4 |
| 17 | buffer map, not interleaved | 66.636 | 7318/fcf1 | differs (am62p 7469/10fd); tally mismatch | pending KVM | possibly (vertex) | wrong picture: G4; slow: P1 |
| 18 | buffer subdata | 50.169 | fc24/760d | differs (am62p 9500/3f66); tally mismatch | pending KVM | possibly (vertex) | wrong picture (mild): G4 |
| 19 | buffer map, interleaved | 50.178 | e947/318b | differs (am62p d8e7/309d); tally mismatch | pending KVM | possibly (vertex) | wrong picture: G4; P1 |
| 20 | ideas | 50.052 | 9a49/5b99 | differs (am62p f953/e1db); tally mismatch | pending KVM | **likely** | wrong picture: G1 |
| 21 | jellyfish | 49.964 | 2589/f1d1 | differs (am62p d3c2/0736); tally mismatch | pending KVM | possibly (vertex) (sensitive) | wrong picture (body missing): G2 |
| 22 | terrain | 205.638 | f313/8f68 | differs (am62p 698d/e01a); tally mismatch | pending KVM | **likely** | wrong picture: G1; slow: P2 |
| 23 | shadow | 50.011 | d388/d0d6 | differs (am62p 3229/d11e); tally mismatch | pending KVM | possibly (vertex) (sensitive) | wrong picture: G2 |
| 24 | refract | 62.647 | 2262/058c | differs (am62p 3049/f02e); tally mismatch | pending KVM | **likely** | wrong picture: G1; slow: P3 |
| 25 | conditionals fs0 vs0 | 50.009 | ecf2/4f1e | differs (am62p f14c/c00b); tally mismatch | pending KVM | probe (vertex only) | wrong picture (dark): G5 |
| 26 | conditionals fs5 vs0 | 49.969 | 193c/6d73 | differs (am62p bd97/988c); tally mismatch | pending KVM | **likely** | wrong picture: G1, G5 |
| 27 | conditionals fs0 vs5 | 49.968 | 24dc/afb5 | differs (am62p e701/fbdc); tally mismatch | pending KVM | possibly (vertex) | wrong picture (dark): G5 |
| 28 | function low | 49.97 | f896/734a | differs (am62p e9e8/3106); tally mismatch | pending KVM | possibly (vertex) | wrong picture (dark): G5 |
| 29 | function medium | 49.957 | 14c3/29db | differs (am62p 27bd/e8a4); tally mismatch | pending KVM | **likely** | wrong picture: G1, G5 |
| 30 | loop fragment-loop=false | 49.956 | 3c13/6c53 | differs (am62p 787d/55db); tally mismatch | pending KVM | probe (vertex only) | wrong picture (dark): G5 |
| 31 | loop fragment-uniform=false | 49.949 | 2e3f/aad4 | differs (am62p 4fd2/474b); tally mismatch | pending KVM | probe (vertex only) | wrong picture (dark): G5 |
| 32 | loop fragment-uniform=true | 49.945 | 2876/a5ff | differs (am62p c714/cc81); tally mismatch | pending KVM | probe (vertex only) | wrong picture (dark): G5 |

All 33 rows fail the tally against am62p; none is black. Scene 18 (buffer
subdata) matched in the first run and now differs only by its mean (off 10).
After the lane-z gate, cel (8), bump normals (10), refract (24) and
conditionals fs5 (26) moved towards the reference; 3x3 edge (12) and 5x5 blur
(13) did not change, so the gate is not their cause. Terrain (22) got slower
(148 to 205 ms) and refract (24) faster (181 to 63 ms) than in the first run.
The 33 picture lines are in the slice; they go into
`tools/cts/glmark2-pictures.txt` only after the eye check.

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

- The first run's image (77956ef0d) predates the gate; the slice run
  (03b1d7ae) has it. The slice's pictures moved for cel, bump normals,
  refract and conditionals fs5 and did not move for 3x3 edge and 5x5 blur, so
  the gate is a partial help at most. A rerun waits for the per-boot cause.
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
here; none is confirmed by eye yet.

- **G1. Wrong picture where a fragment shader has a lane-z f20 literal on its
  colour path** (8, 10, 20, 22, 24, 26, 29; scene 12 is listed with the
  exposed scenes of 6.4 but the gate did not move it, so it is G4). The lane-z fault of plan
  #426 first suspected; the cause is refuted (6.4) and the per-boot cause is
  under study. Rerun when it is found.
- **G2. Wrong picture where only the vertex stage is exposed, and the
  picture is not uniformly dark** (7, 21, 23): phong's centre white,
  jellyfish's body apparently missing (probe tr 070200 where am62p has the
  background blue), shadow's ground off (probe br).
  Suspected: the per-boot lane-z fault in the vertex stage, which dEQP shows
  less often than in the fragment stage.
- **G3. Lit surfaces saturate to white with no lane-z literal on their
  colour path** (0, 1, 6, 9, 11): white where the reference is grey or
  blue-grey (build, blinn-phong-inf, bump height, bump high-poly). The exposure table finds
  only `gl_Position.z` (and the harmless NormalMatrix column) in these
  shaders, so the known rule does not explain them. Either the per-boot fault reaches
  lane z through `rcp`/`rsq`-type instructions in the lighting's
  `normalize`, or it is another fault of the ST part. The first session's
  background matched am62p exactly, so a readback-format or display cause is
  unlikely.
- **G5. The grid scenes are uniformly darker** (25-32, which include 26 and
  29 of G1): mean 32 to 34 where am62p has 54 to 55 in all eight, with lit
  probes tr, bl and br present (for example conditionals fs0 vs0: tr and bl
  000000 where am62p has fdfdfd). A shared cause, most likely missing lit
  coverage of the grid; in the first run's G2 as a vertex-stage suspect. Not
  confirmed by eye.
- **G4. Differences with no lane-z colour path, judged only against another
  board** (2, 3, 4, 5, 12, 13, 14, 15, 16, 17, 18, 19): the texture scenes' dark
  corner where dark grey is expected, gouraud's lower corners, blur's mean
  blue, pulsar's probes, desktop's window colours, buffer map's centre. Scenes 13, 15 and 16 have no
  lane-z literal at all, and 12 and 13 did not change with the gate (13's
  cause is open here). Some may be differences between the DK and the
  am62p (readback, aliasing, animation phase) rather than faults; the eye
  check and a DK reference column decide.
- **P1. The display ceiling is three periods, not two** (all scenes; buffer
  map one period above): `board_show()` waits three 60 Hz periods a frame.
  With the 800x600 copy (follow-up 8) it bounds the DK's score far below the
  GPU.
- **P2. Terrain's `gc frame` step is GPU-limited** (22): it is the one scene
  whose time is the GPU's, not the present's.
- **P3. Refract stalls in `swap`** (24): the present path waits far longer
  for this scene than for any other.
- **R1. glmark2's header reports `GL_RENDERER: Vivante GC7000UL (YakoGL)` on
  the DK**: the string is fixed in `src/gl/state.rs`, while the `vivante-st`
  profile has the ST part's own name. Not a picture fault, but the record
  names the wrong GPU.

What is left: the eye check of all 33 pictures (the by-eye column is pending
KVM), a DK column in
`tools/cts/glmark2-pictures.txt` from the looked-at lines, the per-boot
lane-z cause (`mp2_bootstate`, under study), and a rerun of the exposed
scenes (G1, G2 and G3) once that cause is fixed.

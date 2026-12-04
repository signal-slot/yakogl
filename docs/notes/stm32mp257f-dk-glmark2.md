<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK: glmark2-es2 on the HDMI panel (layout, build and run length)

Status: **checked on the host at 5b557b96d (main), nothing has run on the
board yet.** The overlay, the board DTS, the board layer's `app.overlay` and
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

- `RUN_BOUND` (default 120 s) is the bound on the image's end, and the wait is
  `RUN_BOUND + RETURN_BOUND` (180 s). A 33-scene run needs
  **`RUN_BOUND=900`** (the lifetime), so the total is 1080 s.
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
  it after each swap and waits one frame.
- Open until a board run: the RISAF4 and RIF reads of section 1.

## 5. Follow-ups, in order

| # | what | where | state |
| --- | --- | --- | --- |
| 1 | The double claim, the display chain in the glmark2 DK overlay and a layout that holds | `driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_*` | done (448e4b6ad, 110080eb1; the VM window fixed here) |
| 2 | `board_window()` / `board_show()` over the LTDC | `driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c` | done (in the tree) |
| 3 | The runner holds a long run (`RUN_BOUND=900`) and keeps the whole console log | `tools/board-stm32mp2.sh` | item runner-glmark2 |
| 4 | The first run: `-b build`, then a few scenes, then all 33, with a KVM picture per scene | board session | open (the RISAF4 questions of section 1 are answered there) |
| 5 | The per-scene table, score and causes | this note | after the run |
| 6 | One shared display overlay for gl_test, gc_triangle and glmark2 instead of three copies | `driver/zephyr/lib/board/stm32mp2/**` | open |
| 7 | A build-time check that fails on overlapping or VM-window-crossing `reserved-memory` nodes | a test or `BUILD_ASSERT` | open |
| 8 | A window of the mode's width (scan in place, no copy) if the copy limits the frame time | `board_stm32mp2.c`, the glmark2 conf | open |

<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Raspberry Pi 5: what P13 (dEQP-GLES2 and glmark2) needs

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `46f93767`, `c4af4917`, `22c527cb`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Status: plan, every reference reread on the tip `ab919063` (2026-11-24);
sections 2, 3 and 7 updated at the tip `d2dbaa7e` (2026-11-27), where the
deqp `rpi_5` image links, the stage-1 tree exists and the first `gl_test`
board run has happened. No code is changed by this note; where a board
session has answered something since, the rows say so with their commit. It is item P13 of
`docs/notes/pre-study-rpi5.md` (section 8, row at `:619`: "dEQP-GLES2 and
glmark2 on the board", size L, depends on P8 to P10, done when "the Pi 4's
counts, or the refusals named"). It reads how the Pi 4 does the same two
things, what the Pi 5 images lack, what the 7.1 table will have after
P9/P10 (`docs/notes/v3d71-gl-table.md`), and ends with an ordered item list.
Every statement about the tree carries `file:line`; a figure that is only
expected, not measured, says so.

Read first: `docs/notes/v3d71-gl-table.md` (P9 figures, section 4 build
selection), `docs/notes/rpi5-display.md` (P11), `docs/notes/pi4-v3d-bringup.md`
("gl_test on the V3D", `:322`), `docs/online-shaderc/v3d-backend.md` "M8"
(`:3366`) and `driver/docs/glmark2.md`.

## 1. How the Pi 4 does it

### 1.1 The stage and the runner

`tools/cts/board-stage.sh <board> common|deqp` is the one entry the farm
calls (header usage `:9-17`, `usage()` `:181`). The Pi 4 is `pi4)
layout=rpi_4b key=RPI4` (`:188`): the layout names the host dependencies
(`needed_deps`, `:144-155`: the west workspace and SDK for every image, the
glmark2 source `GLMARK2_SRC` for `common` `:147`, the board's stage-1 tree
`DEQP_WORK` for `deqp` `:152`). The board comes from `BOARD_HOST`/`RESOURCE_RPI4_SSH`
and `BOARD_UART`/`RESOURCE_RPI4_CONSOLE_*` (`:298-307`; the Pi 4 also needs
`BOARD_HDMI_TIMINGS`, `:310-311`, and boots by tryboot, so it has no stale
one-shot images to clear, `:313`).

| Set | What the stage does | Where |
|---|---|---|
| `common` | `cts-common.sh pi4 build` (two images, labels GM glmark2 and GT gl_test, `tools/cts/common-tree.txt:14-17`) then `run` | `board-stage.sh:375-376`; `tools/cts/cts-common.sh:56-79`; images by `tools/cts/common-images.sh` (board table `:86-100`: `pi4) ZBOARD=rpi_4b`, no watchdog arm, marker `board: PM watchdog resets`; one `west build` per row `:212`) |
| `deqp` | `pi4-deqp-images.sh tools/cts/pi4-full-tree.txt build/deqp/pi4-<sha8>` builds 29 images, then `board.sh pi4 tree` runs them | `board-stage.sh:414-417`; `tools/cts/pi4-deqp-images.sh:11` (one line: `deqp-tree-images.sh rpi_4b`); the builder `tools/cts/deqp-tree-images.sh:157-159` (cmake + ninja of `driver/samples/zephyr/deqp` with `-DDEQP_SRC`/`-DDEQP_BUILD` from the stage 1 and one `-DCONFIG_DEQP_CASE=<filter>` per image; its board arms `:78-81` are `rpi_4b`, `nanopc_t6`, `verdin_imx95`) |

The table `tools/cts/pi4-full-tree.txt` has 29 `# image <LABEL>:` blocks
(`:15-71`), each case of the 17,165 mustpass names of
`tools/cts/gles2-mustpass.txt` in exactly one block (header `:7-9`). The one
image that needs more memory carries the marker `(with texture-2048.conf)`
(`:61`), which `deqp-tree-images.sh:100,117` turns into
`-DEXTRA_CONF_FILE=texture-2048.conf` (`driver/samples/zephyr/deqp/texture-2048.conf:30-31`:
72 MiB carve-out, 24 MiB of tiled copies). After each build the resolved
`.config` is checked to still be a conformance image
(`deqp-tree-images.sh:164`, `tools/cts/check-deqp-images.py`).

The runner is `tools/board.sh <board> tree <table> <outdir>`
(`TREE_IMAGE_DIR=<dir>` makes `<dir>/<label>/zephyr/zephyr.bin` the image of
a row, `tools/board.sh:182`; `tree_rows` `:2823`; `cmd_tree` `:2935`,
dispatched at `:3220`). `board.sh pi5` already exists for the probes (its
arm `:379-419`): tryboot, the BCM2712 PM watchdog as the way back to Linux
(marker `:391`), a 256 MiB load window (`YAKO_ADDR=0x200000;
LOAD_END=0x10200000`, `:390`; the comment above it, `:386-389`, still says
no `rpi_5` overlay exists, while gl_test's 96 MiB `rpi_5.overlay` is now in
the tree), a run bound of 420 s and a return bound of 420 s
(`RUN_BOUND_DEFAULT=420; RETURN_BOUND_DEFAULT=420`, `:419`), and an
end-line regex that **already contains the dEQP end lines**
`deqp: summary: ` and `v3d_deqp: build <sha> (DONE|INCOMPLETE|STOPPED)` and
gl_test's `v3d_gl_test RECORD end` (`:405`). So a Pi 5 `tree` run needs no new end
rule; it needs images that print those lines on the UART (section 3.2).

### 1.2 The images and their memory

| Image | Kconfig/board files on the Pi 4 | Figures |
|---|---|---|
| dEQP (`driver/samples/zephyr/deqp`) | `boards/rpi_4b.conf`, `boards/rpi_4b.overlay` | `CONFIG_YAKOGL_GPU_V3D=y` `:8`; carve-out 48 MiB `:9`; tiled copies 16 MiB `:14` (a 512x512 cube chain is 16 KiB over the 8 MiB default `:10-13`); compiler scratch 8 MiB `:23` (S16 and UA1 of the GLES3 tree need it, `:20-22`); `CONFIG_FPU_SHARING` `:28`, `MAX_XLAT_TABLES=128`, `KERNEL_VM_SIZE=0x20000000` `:32-33`; `sram0` is 256 MiB from 0x200000 (`rpi_4b.overlay:14`; the overlay comment `:5-7`: carve-out, scratch, dEQP code with 1.1 MB of test data and a 64 MiB C heap, `deqp/prj.conf:19`) |
| glmark2 (`driver/samples/zephyr/glmark2`) | `boards/rpi_4b.conf`, `boards/rpi_4b.overlay` | carve-out 96 MiB `:12` (refract's and terrain's needs, `:6-11`); tiled copies 24 MiB `:21`; `CONFIG_YAKOGL_V3D_TFU=y` `:31` (terrain's and refract's `glGenerateMipmap` is one TFU job per mip chain, `:24-29`); `MAX_XLAT_TABLES=192`, `KERNEL_VM_SIZE=0x20000000` `:38-39`; `sram0` 288 MiB from 0x200000, to 0x12200000 (`rpi_4b.overlay:16`, comment `:5-9`); 194,192 KiB RAM at the 48 MiB carve-out, the data files 9,420,183 B (`driver/docs/glmark2.md:425,411`) |
| gl_test (`driver/samples/zephyr/gl_test`) | `boards/rpi_4b.conf`, `.overlay` | carve-out 48 MiB `:7`; 96 MiB window (`.overlay:14`); the Pi 4 `main_rpi4.c` |

Both images also take the board layer: `CONFIG_YAKOGL_BOARD=y` in glmark2's
`prj.conf:6` (window, screen, record, watchdog, end line;
its `depends on` at `driver/zephyr/lib/board/Kconfig:76-78`) with `CONFIG_YAKOGL_BOARD_LIFETIME_S=900`
and `_HOLD_S=20` (`prj.conf:48-49`). The dEQP image has its own board file,
`driver/samples/zephyr/deqp/src/v3d_board.c`: mailbox, HDMI console, the EGL
default display with the V3D clock switch (`:10-14`, the wrap `:147`), the
result record (`:15-27`), the watchdog (`rpi_wdog_announce()`, `:1169`) and
a bounded lifetime: the PM watchdog is fed for `CONFIG_V3D_DEQP_LIFETIME_S`
(default 240) and the record is printed `V3D_DEQP_PHOTO_S` (30) s before it
(`deqp/Kconfig:175-190`). The CMake branch is `deqp/CMakeLists.txt:118-156`
(sources `v3d_board.c`, `rpi_mbox.c`, `fbcon.c` `:127`, `rpi_wdog.c` `:133`;
`RPI_WDOG_HOLD_S` `:150`); `--wrap=eglGetDisplay` and the info-log taps are
`:232-240`; `CMakeLists.txt:50` skips the common sample glue for V3D and
Mali.

### 1.3 What the Pi 4 measured (the bar)

- dEQP-GLES2: 29 rows, **17,126 pass, 0 fail, 34 NotSupported, 3 quality / 2
  compatibility warnings, 0 resets**, at `46f93767`, 2026-10-24
  (`db29c6ef3:tools/cts/RESULTS.md:34`). The 34 NotSupported are the same on three
  boards and accepted (`db29c6ef3:tools/cts/RESULTS.md:36`).
- glmark2-es2: **195, 33 scenes, 0 failed, 0 GL errors**, main `87881c78`,
  2026-11-24 (`board-stage.sh pi4 common`); gl_test 13 of 13; terrain 34.77
  ms a frame (`3386307f7:tools/cts/RESULTS.md:85`). The per-scene table's Pi 4 column is the run
  of `c4af4917`: terrain 161.79, shadow 7.34, refract 17.27, sum 347.45 ms
  (`3386307f7:tools/cts/RESULTS.md:218-261`).
- Stage 5's bar for the Pi 5 is the roadmap's: "the Pi 4's counts, or the
  refusals named" (`pre-study-rpi5.md:619`); P12 is the gate rows
  (`:618`), P11 the display (`:617`). Not a performance bar.

## 2. What the Pi 5 has today

| Piece | State | Citation |
|---|---|---|
| Zephyr option | `CONFIG_YAKOGL_GPU_V3D71` exists, selects the PM watchdog and the mailbox; binning is polled. Its help text still says the 7.1 TFU "is not driven yet (refused by name)" (`:121-122`), but the OSAL has its own 7.1 TFU entry `osal_v3d71_tfu` since `eeb4e485`; only the 4.2-shaped TFU entries stay refused | `zephyr/Kconfig:106-122`; `zephyr/CMakeLists.txt:98-111`; `src/osal/zephyr_v3d71.c:39-59` (`osal_v3d71_tfu_present` `:840`) |
| OSAL | VA space 512 MiB, carve-out is a `__noinit` static of `CONFIG_YAKOGL_V3D_CARVEOUT_BYTES`; init refuses unless the PM watchdog is armed; `osal_zephyr_v3d_default_platform()` answers the clock switch itself (`rpi5_v3d.c`), so a caller can pass `EGL_DEFAULT_DISPLAY` | `src/osal/zephyr_v3d71.c:106,114-120,201-205`; `driver/zephyr/lib/board/rpi5/rpi5_v3d.c:3-12,31` |
| Cargo feature, `yakogl_backend_v3d71` | **merged (`9f286b5e`)**: `gpu-v3d71 = ["gpu-v3d"]` (`Cargo.toml:109`), `table71` has a `mod` line (`src/v3d/mod.rs`) and is the build's `g_backend`, and the zephyr 7.1 library build passes `gpu-v3d71` to cargo (`79c8e4f2`). `table71` records clears and scissored draws into `v3d_job71` jobs (`dc6bca24`) and draws the clear quad of gl_test cases 5, 58, 66 and 102 with 59 and 67 refused by name (`fa704233`); a `gpu-v3d71` build links GL programs through `link71` (`c3216765`). **Caveat (measured on the board, `d2dbaa7e`):** the pure modules build their results in `Vec`s and `String`s, so the `mod` lines gate them on `host-test` (`src/v3d/mod.rs:40-73`); a product `gpu-v3d71` build carries the table alone and `table71::REF_NO_RECORDING` refuses every draw and clear (`src/v3d/table71.rs:93-128`). Giving the recording path a product form is open (`src/v3d/table71.rs` module docs, "A product build records nothing yet") | `docs/notes/v3d71-gl-table.md:35,86-109`; `docs/notes/v3d71-table71.md:19-22` |
| Pure modules | `admit71`, `attr71`, `backend71`, `backend71tex`, `clearplan71`, `draw71`, `ffi71`, `fill71`, `format71`, `frame71`, `glue71`, `ident71`, `limits71`, `mip71`, `prim71`, `record71`, `rt71`, `sampler71`, `texfill71`, `texglue71`, `texstate71`, `texture71`, `texuni71`, `tfuplan71`, `uniform71`, `zskeep71` | `ls src/v3d/*71*.rs` |
| C | `v3d_job71.{c,h}` (compared with Mesa's `gl_*.clif` jobs, 35 named differences), `v3d_tex71.*`, `v3d_tfu71.*`, `v3d_frame71_tri.c` | `v3d71-gl-table.md:181-191`; `driver/src/v3d/*71*` |
| Compiler | 7.1 online back end: es100 126 of 126; `qpu_corpus_71` 874 of 1090 (216 refusals, each listed); glmark2-es2's 69 linkable pairs all link; the dEQP-GLES2 `.test` library 1778 of 1778; harvested dEQP-GLES2 programs 9720 of 10599 (879 refused, 6 of them 7.1-only); points and lines variants 126 of 126; the GL link entry `link71` is merged (`966a39a5`) | `docs/notes/v3d71-backend.md:950-958,973-1014,801-824` |
| Uniform stream | `uniform71.rs` fills `CONSTANT`, `UNIFORM`, the four viewport words and **names every other contents a refusal**; the texture words are a separate merged module, `texuni71.rs` (`b066d160`), not yet wired | `src/v3d/uniform71.rs:13-22` |
| Board facts | triangle PASS (Mesa's shaders and ours), TFU mip-chain job PASS with `IOC` although `HUB_IDENT1` bit 17 reads 0 | `3386307f7:tools/cts/RESULTS.md:806-829` (rows `:823-825`); `v3d71-gl-table.md:227-237` |
| Console and screen | console is `uart10` at 115200 (`pre-study-rpi5.md:77`); `CONFIG_YAKOGL_BOARD_RPI5` gives a 32 bpp mailbox framebuffer, untried on the board, with no GPU platform, record screen or watchdog | `driver/zephyr/lib/board/Kconfig:39-49`; `rpi5/rpi5_screen.h:10`; `rpi5-display.md` sections 1-2 (the firmware's plane is RGB565; own 32 bpp plane is P11 stage 2, `rpi5_scanout32`) |
| Images for `rpi_5` | **gl_test** links `-Werror` (board files `1bb98759`: 48 MiB carve-out, `uart10`, no screen, `sram0` 96 MiB from 0x200000; the `V3D71` CMake branch and `main_rpi5.c` `dec352ac`; the link `85afd0cf`) and passes 6 of 6 on the board (`cf5b732e1`, section 7 item 7). **deqp** has `boards/rpi_5.conf` and `.overlay` and `driver/samples/zephyr/deqp/src/v3d71_board.c` (`35c98f25`): the Pi 4's deqp figures (48 MiB carve-out, 16 MiB tiled copies, 8 MiB scratch, `sram0` 256 MiB from 0x200000), the record over the UART with no screen, `CONFIG_YAKOGL_RPI5_WDOG_HOLD_S=240` held equal to `V3D_DEQP_LIFETIME_S` by `CMakeLists.txt`; the image links `-Werror` and `strings` shows `v3d_deqp: build` and the end formats (measured after `9f286b5e` and `79c8e4f2`). **glmark2** has `boards/rpi_5.conf` and `.overlay` and the board layer's BCM2712 arm (`a6bb122f`, `d4f95c29`) and builds `-Werror` | `driver/samples/zephyr/{gl_test,deqp,glmark2}/boards/rpi_5.*`, `deqp/src/v3d71_board.c` |
| Probes' memory | every probe image is 32 MiB of `sram0` from 0x200000 (low, below 4 GiB, U10) | `tools/probes/rpi_5/rpi5_triangle/boards/rpi_5.overlay:15-17` |
| Stage and tools | `rpi_5` **is** in `deps.toml`'s `DEQP_WORK` board case and `deps-env.sh`'s board list (`95eb8c3b`), and `deqp-tree-images.sh` has the `rpi_5` arm beside `pi5-full-tree.txt` (31 images) and `pi5-deqp-images.sh` (`e4001734`; its `images-selftest` case moved with it); still no `pi5` in `board-stage.sh`, `cts-common.sh` or `common-images.sh` (`stage71`), and `check.sh` still has no `rpi_5` gl_test, deqp or glmark2 row (the N5/N6 rows of `docs/notes/rpi5-gate-rows.md` section 3 are drafted, none added yet) | read at `d2dbaa7e` |

## 3. The images to build

### 3.1 Which images

1. **gl_test** (`GT`) for `rpi_5` — the P9 item `gltest71`, not P13's; its
   board files are merged, its link waits for `feat71` (section 2). It is
   the first thing the `common` stage runs and the 7.1 table's first board
   proof. P13 only needs it in `common-tree.txt`'s row (the row's
   `gl_test` line builds `driver/samples/zephyr/gl_test` with the board's
   files, `common-tree.txt:9-11`).
2. **glmark2** (`GM`) for `rpi_5`: `boards/rpi_5.conf` and `.overlay` in
   `driver/samples/zephyr/glmark2/boards/`.
3. **dEQP-GLES2**: `boards/rpi_5.conf` and `.overlay` in
   `driver/samples/zephyr/deqp/boards/`, one `tools/cts/pi5-full-tree.txt`
   (the Pi 4's 29 images, then re-cut where section 6 says), and
   `texture-2048.conf` as it is for T5.
4. A stage-1 tree for `rpi_5` (VK-GL-CTS at the pinned commit, about
   1.9 GB, built in place: `DEQP_WORK`, `tools/cts/deps.toml:401-415`). It
   is a **separate full build**: the cached sparse checkout
   `VK-GL-CTS-gles3` (`DEQP_GLES3_TEST_DIR`, `deps.toml:255-258`:
   `data/gles3/shaders` only, no `external/fetch_sources.py`) must **never**
   be used or named as `DEQP_WORK`; that entry's own note says a partial
   tree there would break the board build. The
   `cts-build-zephyr.sh` takes its compile flags from the deqp sample
   configured for the board (`tools/cts/cts-build-zephyr.sh:80-104`), so the
   sample must **configure** for `rpi_5` first (item D1 below); the A76's
   `-mcpu` then comes by itself.

### 3.2 What differs from the Pi 4 files (and why a new file, not an edit)

- **No `v3d_board.c` reuse as is.** The Pi 4 board file allocates the
  mailbox framebuffer and, **if that fails, returns before installing the
  record tap, the "v3d_deqp: build ..." line and the watchdog line**
  (`v3d_board.c:1150-1157`: `no screen: the UART still has every line`;
  the tap is installed at `:1162`, the build line `:1165`, the watchdog
  `:1169`). On
  the Pi 5 the firmware framebuffer is untried (`rpi5_screen.h:10-11`) and
  its plane is RGB565 (`rpi5-display.md`, section 1), while `fbcon` is 32 bpp
  only (`rpi5-display.md`, section 1). So a Pi 5 deqp image would print no
  `v3d_deqp: build ... DONE` line and `board.sh pi5` would end at its run
  bound with `verdict=no_end_line`. The Pi 5 needs a board file of its own
  that installs the tap and the record over the UART without a screen (the
  record already goes to the UART: `v3d_board.c:20-27`, `:352`, `:419-423`),
  arms the BCM2712 watchdog (`YAKOGL_RPI5_WDOG`, selected by
  `YAKOGL_GPU_V3D71`, `zephyr/Kconfig:109`, hold seconds
  `driver/zephyr/lib/board/Kconfig:17-21`) with the lifetime
  `V3D_DEQP_LIFETIME_S`, and passes `EGL_DEFAULT_DISPLAY` straight through
  (the OSAL's default platform, `rpi5_v3d.c:8-12,31`; the wrap in
  `deqp/CMakeLists.txt:232-240` is then needed only for the info-log taps).
  New files: `driver/samples/zephyr/deqp/src/v3d71_board.c`, and a
  `CONFIG_YAKOGL_GPU_V3D71` branch in `deqp/CMakeLists.txt:119` so the Pi 4
  branch `:118-156` stays byte-identical. gl_test's `rpi_5` link failure
  (section 2; per `1bb98759` the 4.2 branch links `rpi_wdog.c` and
  `rpi_mbox.c` a second time beside the board layer's `rpi5_wdog` and
  `rpi5_mbox`) is the same trap for the deqp sample.
- **Console**: UART only. The framebuffer console, the on-screen record and
  `fbcon` return with P11; until then the record is read from the UART by
  `board.sh pi5` (its console bridge `BOARD_UART`, never a path in a file).
- **glmark2**: `CONFIG_YAKOGL_BOARD` depends on `SOC_BCM2711` and three
  others, not `SOC_BCM2712` (`driver/zephyr/lib/board/Kconfig:76-77`), and
  `glmark2/prj.conf:6` sets it for every board. The Pi 5 needs either
  `SOC_BCM2712` added to that `depends on` (a shared file, small) or an
  override of the symbol in `boards/rpi_5.conf` plus a Pi 5 board layer
  (window, record, end line) over `CONFIG_YAKOGL_BOARD_RPI5`. Until the
  display (P11 stage 2) exists, glmark2 runs `--off-screen` (the FBO-sized
  window, `driver/docs/glmark2.md:324-326`): its per-scene numbers and
  `glmark2-picture:` readback values come from the UART and need no panel.
  That is a different measurement from on-screen (`glmark2.md:326`) and
  the RESULTS row must say so.
- **Zephyr board name** `rpi_5` in every list of boards: the stage-1 case
  `tools/cts/deps.toml:408-415`, the usage text `tools/cts/deps-env.sh:21`,
  `deqp-tree-images.sh:78-81` (`rpi_5) NAME=pi5-deqp-images ...
  BUILD_DEF=V3D_BUILD`, with `-DYAKOGL_WERROR=ON` as the T6 row has,
  `:80`; with it the `images-selftest.sh:403-404` case that uses `rpi_5` as
  the board without an arm) and `common-images.sh:86-100` (`pi5) ZBOARD=rpi_5 ARM=()`,
  `MARKER='board: PM watchdog resets'`, the string `board.sh pi5` already
  uses, `board.sh:391`). The wrapper `tools/cts/pi5-deqp-images.sh` is one
  line like `pi4-deqp-images.sh:11`.

**Settled (2026-11-27).** The deqp sample's `rpi_5` files merged as
`35c98f25` along exactly these lines: `driver/samples/zephyr/deqp/src/v3d71_board.c` installs the
record tap and prints `v3d_deqp: build ...` and the end lines over the UART
with no screen, arms the board layer's PM watchdog for
`V3D_DEQP_LIFETIME_S` (240 s, `CONFIG_YAKOGL_RPI5_WDOG_HOLD_S` held equal
to it by `CMakeLists.txt`, which refuses an image where they differ), and
`deqp/CMakeLists.txt` carries a `CONFIG_YAKOGL_GPU_V3D71` branch beside the
untouched Pi 4 one. The same trap for gl_test (the 4.2 branch linking
`rpi_wdog.c` and `rpi_mbox.c` a second time) was fixed by the `V3D71`
branch (`dec352ac`) and its link (`85afd0cf`).

### 3.3 Memory and binary size on the Pi 5

Starting values, taken from the Pi 4 files (the merged `rpi_5` board files
settled them; the note below the table says how):

| Image | `sram0` | carve-out / tiled copies / scratch | Why |
|---|---|---|---|
| gl_test | 96 MiB from 0x200000 | 48 / 8 (default) / 2 MiB | `gl_test/boards/rpi_4b.conf:7`, `.overlay:5,14` |
| dEQP | 256 MiB (to 0x10200000) | 48 / 16 / 8 MiB; T5: 72 / 24 | `deqp/boards/rpi_4b.conf:9,14,23`; `texture-2048.conf:30-31`; `board.sh:390` already allows exactly this window |
| glmark2 | 288 MiB (to 0x12200000) | 96 / 24 MiB, TFU on | `glmark2/boards/rpi_4b.conf:12,21,31`; `board.sh`'s `pi5` `LOAD_END` is 0x12200000 (item 6: the 288 MiB window, selftest-pinned) |

Settled in the merged board files: gl_test 96 MiB / 48 / 8 / 2
(`1bb98759`; the first board run `d2dbaa7e` needed no more), deqp 256 MiB /
48 / 16 / 8 (`35c98f25`), glmark2 288 MiB / 96 / 24 with the TFU on
(`a6bb122f`). `tools/board.sh`'s pi5 `LOAD_END` is still 0x10200000
(`:450`), 32 MiB short of the glmark2 image: the GM row waits for the
window rule of item 6.

Limits that bound these on the Pi 5:

- The GPU's address space is 512 MiB (`VA_SPACE 0x20000000`,
  `src/osal/zephyr_v3d71.c:114`), carve-out and its page table inside it
  (`:118-120`): glmark2's 96 MiB fits, with the same slack as on the Pi 4.
- `sram0` is a two-address-cell `reg <0x0 0x200000 SIZE>`
  (`rpi5_triangle/boards/rpi_5.overlay:15-17`); every image stays low, below
  4 GiB, because the V3D's page-table entries and the mailbox buffer
  address must fit (U10, `pre-study-rpi5.md:582`; the load address and EL
  are D1's answer: 0x200000, EL2, x0 = the DTB, `3386307f7:tools/cts/RESULTS.md:820`).
- Firmware memory. What the tree records: `rpi5_dtb/README.md:42-46` says
  the firmware "loaded the image at 0x200000 and entered it at EL2 through
  TF-A's BL31 with x0 = 0x2efec600, the DTB (80201 bytes, 322 nodes)"
  (also `docs/standalone-boot.md:491-492`), so the 256 MiB window (to
  0x10200000) and the 288 MiB one (to 0x12200000) both end below the DTB;
  gl_test's `rpi_5.overlay:9-11` relies on the same address. The device
  tree's `memory@0` is "filled by the bootloader"
  (`driver/docs/rpi5-v3d71-facts.md:256-257`). **The `rpi5_dtb` README
  records nothing about `/reserved-memory`, `/memreserve/` entries or the
  `memory` node's `reg`**: the probe prints only nodes whose compatible
  names `v3d`, `2712-pm`, `vc4`, `hvs`, `vc6` or `firmware-clocks` (`:5-8`)
  and skips any node with children (`:41`), which `/reserved-memory` is.
  So whether the firmware or its BL31 reserves memory below 0x12200000, and
  how much RAM the `memory` node reports, is **unknown** (on the Pi 4 the
  firmware's region starts at 0x3c100000, `driver/docs/glmark2.md:425`).
  Open (section 8).
- `CONFIG_MAX_XLAT_TABLES` and `CONFIG_KERNEL_VM_SIZE` are per image
  (`deqp/boards/rpi_4b.conf:32-33`, `glmark2/boards/rpi_4b.conf:38-39`;
  the probes use 16, `rpi5_triangle/prj.conf:19`; gl_test's `rpi_5.conf`
  takes the Pi 4 gl_test's 64 and 0x10000000); the non-cacheable alias of
  the carve-out costs a table per 2 MiB (`glmark2/boards/rpi_4b.conf:33-37`).
  Take the Pi 4's.
- `CONFIG_NUM_IRQS` is 280 by default and too small for the V3D's IRQs 281
  and 282 (`pre-study-rpi5.md:441-446`); the OSAL polls the bin
  (`zephyr_v3d71.c:40-44`), so no image needs it until the interrupt step.
- The boot partition has to hold the image (glmark2 links in 9,420,183
  bytes of data files alone, `driver/docs/glmark2.md:411`); the Pi 5's free
  space is unknown. The stage should refuse an image over a limit as the DK
  stage does (`dk_limits`, `board-stage.sh:335-345`) once the limit is known.
- Time: the Pi 4's image lifetime is 240 s, the return to Linux took 213 to
  227 s on the Pi 5 probes (`back_after`, `3386307f7:tools/cts/RESULTS.md:821-825`), against
  bounds of 420 s each (`board.sh:419`): 29 images are about 3.7 hours of
  board time plus the T5 image; glmark2 runs 33 scenes of 10 s
  (`glmark2.md:67`) in its 900 s lifetime (`glmark2/prj.conf:48`).

## 4. dEQP-GLES2 on the 7.1 table: what each image needs

Sources of the "has" column: the P9/P10 table of `v3d71-gl-table.md`, the
merged pure modules (section 2), and the compiler counts of
`v3d71-backend.md:950-1018`. **Open** means no module, test or reference
exists yet. The refusals the shared code produces are the Pi 4's (the same
`state.rs`/`backend.rs` decision: `v3d71-gl-table.md:149-151,160-162`); the
Pi 4's list of what 4.2 refuses and which dEQP rows it costs is
`docs/notes/v3d-refusals.md` (GLES3 rows, but the strings are shared).

| Image(s) (cases) | GL features | After P9/P10 the 7.1 table has | Lacks (open) |
|---|---|---|---|
| SMALL 227 (`info`, `prerequisite`, `color_clear`, `implementation_limits`, `read_pixels`, `depth_range`, `dither`, `default_vertex_attrib`, `shader_api`, `buffer`) | `glClear`, `glReadPixels`, limits answers, default attributes, shader API, buffer objects | clear plan (`clearplan71`), readback (the 4.2 path serves 7.1 unchanged, `readback71` finding), limits (`rt71`, `limits71`), buffers; no default-attribute BO (`attr71.rs:139-142`: `default_vertex_attrib` is a generic-attribute answer, not a BO) | `implementation_limits` expects the **7.1 limits** (8 targets, 7680 px) through the shared limit answers, which the table must report; the ES 2.0 caps stay |
| FF 5 (`flush_finish`) | `glFlush`/`glFinish` | synchronous submit (a second submit finishes the first, `zephyr_v3d71.c:45-46`) | none expected |
| T1 181, T2 248, T3 304, T4 67, T5 7, TF 17, RT 200 (`texture.*`, `texture_functions`, `random.texture`) | 2D and cube textures, formats L8/A8/LA/RGB/RGBA 4444/5551/565, wrap, NPOT, filtering, mip chains (`glGenerateMipmap`), 1024 and 2048 sizes, `texture2D`/`textureCube`/`texture2DLod`/projective | `texture71` compose, `texstate71`, `sampler71`, `format71` (per-GL-format answers), `tfuplan71` (mip chain through the TFU with `IOC`, board-proved by `rpi5_tfu`), `texfill71` (C structs). Seamless cube filtering is predicted, not proved (U8, `v3d71-gl-table.md:82`) | **P10 wiring** (`mip71` is merged as a pure module, `src/v3d/mip71.rs`, but not wired); the texture uniform words are merged as a pure module (`texuni71.rs`, `b066d160`) but not wired (no `mod` line in `src/v3d/mod.rs` for it or `mip71`, checked at the tip; only tests use them, through `#[path]`); the textured draw through `glue71`/`fill71` is merged (`57cac44f`: `glue71::ops_textured`, `fill71::fill_textured`; the `gl_tex2d` fill test of `tests/v3d71_glue_tex.rs` no longer ignored), though no 7.1 table calls it yet (`feat71`); **vertex texture fetch** (`texture.vertex`, T1; glmark2 terrain too); the OSAL's 7.1 TFU entry is merged (`osal_v3d71_tfu`, `eeb4e485`; the Kconfig help `zephyr/Kconfig:121-122` still says refused); **compiled shaders with a texture** (`shaders71tex`, not on main); **cube non-seamless** requests are refused by name, which dEQP's `texture.filtering.cube.*` may hit; board proof of the sampled texture (`boardtex71`, not on main) |
| F1 1923 (`fragment_ops`: blend, depth, stencil, scissor, `depth_stencil`, `stencil` ops, `blend` equations and functions, `interaction`) | blending in all equations, depth and stencil tests and ops, scissor, write masks | `draw71` (cfg bits, blend, write masks, stencil, scissor, viewport) checked against Mesa's 7.1 clif for the six gl_test shapes; `zskeep71` (Z/S kept between jobs); Mesa's 7.1 blend, depth and line references (`refs71b`, merged `9e8c8fc9`); the stencil-op reference (`gl_stencilops`, `4bd1bd2d`) with its `draw71` compare (`tests/v3d71_stencilops.rs`, `bac626fa`); the compose check against the three references refs71b added (`compose71d`, `tests/v3d71_compose5.rs`, `8bc24775`) | the table taking these states (waits for `feat71`), and `draw71`'s gaps that `compose71d` keeps `#[ignore]`d: the Z update under `GL_EQUAL`, and no `PacketSpec` for `LINE_WIDTH`, `POINT_SIZE` and `BLEND_CCOLOR`; case 59's refusal "the draw reads stencil an earlier job wrote, and the target has no depth/stencil buffer to keep it in" is the 4.2 table's (`src/v3d/backend.rs:3823`) and the 7.1 one gives the same string (`src/v3d/zskeep71.rs:485`; `glue71.rs:89-93`; `v3d71-gl-table.md:160`). The builder's own D24S8 Z-only/stencil-only gap is fixed (G1, `v3d71-gl-table.md:191-216`) |
| FB1 390, FB2 319 (`fbo.api`, `fbo.completeness`, `fbo.render`) | FBO completeness by format, renderbuffers, render to texture, depth/stencil attachments, RGB565/RGB5_A1/RGBA4 targets | `rt71` (render-target config per GL format, 8 targets, 7680 px), `frame71`, `admit71` | formats with fewer than 8 alpha bits (RGBA4, RGB5_A1) are no longer refused: the 4.2 table draws them as their RGBA8 storage (`src/v3d/state.rs:748-757`, test `:1121-1135`) and the 7.1 glue does the same (`src/v3d/glue71.rs:97-101`); `v3d71-gl-table.md:162` still names the old refusal for case 67. Not run on the Pi 5: a board answer is **open**; a sampled render target needs the P10 wiring and the TFU |
| H 654 (`rasterization`, `clipping`) | points (size, sprite), lines (width, strips/loops), triangle clipping, viewport | `prim71` (draw packet values), compiler Points and Lines variants (`v3d71-backend.md:801-824`), viewport and clip window (`compose2` check); the Mesa **point** reference is in the tree (`gl_prims`, `4bd1bd2d`; points and wide lines in `gl_primswide`, `9e8c8fc9`), its draw packets compared through `glue71`/`fill71` (`tests/v3d71_glue_prims.rs`, `ed36498d`) and through `prim71` (`compose71d`, `tests/v3d71_compose5.rs`, `8bc24775`) | `draw71`'s own packet specs, kept `#[ignore]`d: no `PacketSpec` for `POINT_SIZE`/`LINE_WIDTH` (`compose71d`), and one shared program flags gl_PointSize on every primitive where Mesa compiles a variant without it (`gap_psiz_all_prims`, `tests/v3d71_glue_prims.rs`); line and point rasterization rules at 7.1 are not read in this tree: **open** |
| VA 571, DR 101 (`vertex_arrays`, `draw`) | indexed and array draws, element types, strides, offsets, `drawRangeElements` | `prim71` (indexed/array, index type, instancing), `attr71` (16 arrays, stride, no default-attribute BO) | the table and the GL core behind them: the indexed and instanced comparisons are on the host (`gl_indexed` through `glue71`/`fill71`, `tests/v3d71_glue_prims.rs`, `ed36498d`; `tests/v3d71_instanced.rs`, `0e13f9fc`), leaving `glue_prims`' three named gaps (`gap_index_widen`, `gap_restart_as_lists`, `gap_psiz_all_prims`); the six gl_test cases use `glDrawArrays` only |
| AL 57 (`attribute_location`), U1 1267 (`uniform_api`), LA 19 (`light_amount`) | `glBindAttribLocation`, 16 attribute slots, uniform queries and sets, many lights | `attr71`, compiler | the general uniform-stream fill beyond the six programs: `uniform71` names every other contents a refusal (`uniform71.rs:22`). The sampler and texture-size words are `texuni71.rs` (merged, not wired) |
| D 292, E 352, S1 2949, S2 1910, S3 2171, S4 2012, S5f 98, S5v 100 (`shaders.*`: operators, matrices, loops, functions, random, indexing, conversions, linkage) | the shader compiler at 7.1: control flow, loops, derivatives, built-ins, uniform arrays | the 7.1 compiler compiles all of `tools/shaders/es100`, 874 of the 1090 corpus programs, all 1778 programs of the dEQP-GLES2 `.test` library and 9720 of 10599 harvested dEQP-GLES2 programs (`v3d71-backend.md:973-1011`); the GL link entry `link71` is merged (`966a39a5`) | the GL table (`feat71`). Of the harvested set's 879 refusals, 873 are refused at 4.2 as well and 6 `bind_aliasing` programs are 7.1-only ("more than 16 vertex attributes", `v3d71-backend.md:1003-1011`, listed in `tools/shaders/known-uncompilable-v3d71-deqp-gen.txt`). Code size: 164 corpus programs are over twice Mesa's word count, no es100 one (`v3d71-backend.md:1015-1018`), so a program that fits at 4.2 may exceed a 7.1 limit: expected as a named refusal |
| NS 642 (`negative_api`, `state_query`) | error codes and `glGet*` | shared GL core | none for the table; the Pi 5 values answers (limits, renderer string) must be the 7.1 ones |
| MISC 70 (`depth_stencil_clear`, `polygon_offset`, `multisample`, `lifetime`) | Z/S clear, polygon offset, multisample (reports no MSAA on the V3D), context lifetime | `clearplan71`, `zskeep71`; offset is a `draw71` field | Z/S clear through `Clear Render Targets` and `ZS Clear Values` (checked in `compose`), polygon-offset reference (**open**) |
| XT 12 (`clip_control`, `debug_marker`, `multisampled_render_to_texture`) | extensions the table reports or refuses | shared | the `multisample*` answer must stay the refusal of the 4.2 table |

**Expected refusals.** (a) The same 34 NotSupported as on every board
(`3386307f7:tools/cts/RESULTS.md:36`), unchanged; (b) the stencil refusal of gl_test case 59
("the draw reads stencil an earlier job wrote ...", the same string from
`backend.rs:3823` and `zskeep71.rs:485`; case 67's alpha-bits refusal of
`v3d71-gl-table.md:162` is gone, see the FB row); (c) `V3D 7.1: ...` refusals of the table
(`attr71.rs:144-159`: attribute type, more than 16 arrays, stride above 32
bits, a divisor above 65,535, more than 15 reads of an attribute; more in
`admit71.rs`); (d) a revision that is not 7.1.10 (`ident71.rs`); (e) for
shaders, the compiler's named refusals. A case that fails with none of these
is a new cause and is one issue each; the bar is that every non-pass has one
of these names.

**The order dEQP needs the 7.1 table to grow**, cheapest first: SMALL, FF,
MISC (clear, readback, limits) → AL, U1, S* (the compiler through `link71`
and a general uniform fill) → F1 (`refs71b` → `compose71d` → blend/depth/
stencil in the table) → VA, DR, H (`prim71`, points/lines) → FB1, FB2, then
T1-T5 (the P10 wiring with the TFU and texture uniform words).

## 5. glmark2 on the 7.1 table: what each scene needs

The scenes are the table under `driver/docs/glmark2.md:67` (33 entries of
ten seconds). The expected figures come from nothing on the Pi 5; the Pi 4
column is `3386307f7:tools/cts/RESULTS.md:218-261`. All glmark2-es2 shader pairs that GL can
link (69 of 93) link at 7.1 (`docs/notes/v3d71-backend.md:987,992-998`).

| Scene (entries) | Features | Needs of the 7.1 table (after P9/P10) | Lacks |
|---|---|---|---|
| build (2): client arrays and VBOs | attribute arrays, VBO, indexed draw, depth test | `attr71`, `prim71`, `draw71`, `zskeep71` | the general uniform fill (matrices); the indexed comparison is on the host (`gl_indexed`, `tests/v3d71_glue_prims.rs`, `ed36498d`), its u8/u32-widening gap (`gap_index_widen`) named |
| texture (3): nearest, linear, mipmap | 2D texture, filters, `glGenerateMipmap` of an uploaded texture | `texture71`/`sampler71` and the TFU chain | the wiring of `mip71`, of `texuni71` and of the OSAL's 7.1 TFU entry (both merged as code) |
| shading (4), bump (3), pulsar (1), jellyfish (1), ideas (1) | per-pixel lighting, normal/height maps, blending, many draws | compiler (matrices, `normalize`, loops of the `shading` scenes), blend, textures | the GL table (`feat71`); textures (the blend compose check is on the host: `compose71d`, `tests/v3d71_compose5.rs`, `8bc24775`, its `BLEND_CCOLOR` packet-spec gap named) |
| effect2d (2), desktop (2: blur, shadow) | full-window fragment convolution; render-to-texture composition passes | FBO colour render target sampled as a texture | the sampled render target path (P10) |
| buffer (3): map, subdata, interleave | `GL_OES_mapbuffer` (two of three) | shared; buffers as in SMALL | none expected |
| terrain (1) | **vertex texture fetch**, a multi-pass render-to-texture chain, NPOT mip chains by TFU | `sampler71`, `texture71`, TFU | vertex-stage texture words wired and the textured shaders (`shaders71tex`, not on main); 24 MiB of tiled copies, carve-out over 30.5 MB (`glmark2/boards/rpi_4b.conf:6-11`) |
| shadow (1), refract (1) | **`GL_OES_depth_texture`**, a depth-only framebuffer, a 1600x1200 RGBA8 target with its mip chain every frame | D24S8 sampled as a depth texture (`format71`'s depth rows: not yet a compared board shape), `Clear Render Targets`, `zskeep71` | shadow's depth-texture answer (on the 4.2 table a compared depth texture is an R32F TMU type, the pin of commit `8b3ee326`; the 7.1 answer is **open**); refract's chain needs the TFU in the render image (`glmark2/boards/rpi_4b.conf:13-31`) |
| conditionals (3), function (2), loop (3) | branches, calls and loops in the fragment shader | the compiler's branched programs (`branches_are_structured71`, `v3d71-backend.md:324`) | the GL table (`feat71`); a larger loop may still exceed a 7.1 limit and refuse by name |

Other things glmark2 needs that are not scenes:

- The EGL attribute lists (`config`) are the shared GL core's, not the
  table's; `check.sh` pins them for the Pi 4 (`tools/check.sh:2165`). Nothing
  Pi 5-specific is expected.
- The per-scene counters, `glmark2-counters:` and the frame cost line, read
  V3D exports gated on `CONFIG_YAKOGL_GPU_V3D` (`docs/notes/glmark2-scene-counters.md:27-29,137`):
  on the Pi 5 they must either read the 7.1 table's counters or print `absent`
  (the OSAL already says its packet-skip counters are off,
  `zephyr_v3d71.c:58-60`). Decision: print `absent`; the 4.2 export set is
  not copied.
- `tools/cts/common-tally.py` and `board.sh`'s record words (`GLMARK2` kind
  18, `driver/docs/glmark2.md:456`) are board-specific; the UART lines
  carry the numbers on the Pi 5 until a record screen exists.

## 6. The runner and the stage

`tools/cts/board-stage.sh pi5 common|deqp` ("stage71" in the plan: a
separate item, because it edits `board-stage.sh`, `deps.toml`,
`deps-env.sh`):

- `layout=rpi_5 key=RPI5` and the lease variables `RESOURCE_RPI5_SSH`,
  `RESOURCE_RPI5_CONSOLE_*` next to `:188`/`:298-307`; no `BOARD_HDMI_TIMINGS`
  (`board.sh:277`: pi5 ignores it, `:413` clears it); `BOARD_BOOT` and
  `clear_stale_once` are skipped like the Pi 4's, tryboot (`:309`, `:313`;
  both test `board = pi4` today).
- `common` builds GM and GT with `cts-common.sh pi5` (`cts-common.sh:47`
  lists the three boards; add `pi5`, and `common-images.sh:86-100`); run
  through `board.sh pi5 tree` unchanged. `common-tally.py` needs the `pi5`
  name (`cts-common.sh:53`).
- `deqp` builds `pi5-full-tree.txt` through `pi5-deqp-images.sh` and runs
  `board.sh pi5 tree` (the Pi 4's lines, `board-stage.sh:414-417`).
  `needed_deps` (`:144-155`) gets `rpi_5` and the stage-1 case in
  `deps.toml:408-415`; `DEQP_WORK` for `rpi_5` is its own
  `deqp-stage1-rpi_5` tree (`deps.toml:402-403`), never the sparse
  `VK-GL-CTS-gles3` checkout (section 3.1). The `pi5-full-tree.txt` starts as a copy of the Pi 4's
  29 blocks; where a block mixes cases whose feature arrives at different
  times (for example FB1 and T1), re-cut it so a missing feature does not hide
  the other cases of the image (a hung or refused-everything image costs a
  full 240 s lifetime).
- The board session is `target:rpi5` for ssh and tryboot, and
  `target:rpi5-console` only to observe or recover (the plan's rule); the run
  is from one origin/main commit, and the PM watchdog is the way back (a
  `pi5` image that cannot arm it refuses its GPU init,
  `zephyr_v3d71.c:201-205`). Addresses and UART paths come from the
  environment, never a file.
- Console capture (what a tree run reads for its verdicts). On the tip
  `board.sh` reads the Pi 5 console only from `BOARD_UART`, the debug
  connector, read only (`tools/board.sh:267-273`), through the bridge
  capture into `console.raw` and `console.ts` (`board.sh:731-736`). The
  bridge holds one client (`board.sh:733-734`): when an MCP connection holds
  the console, that capture cannot connect. The `BOARD_CONSOLE_LOG` mode
  (item `boardmcp71`, `[ready]` and not merged: `grep -rn BOARD_CONSOLE_LOG
  tools` finds nothing on the tip) is the way out. The agent fills a log
  file from the MCP console, and `board.sh pi5 run` reads that log instead
  of opening the bridge. Until it lands, a 240 s dEQP block or a glmark2 run
  has no console record on a leased console, so P13's board items (section 7)
  wait for `boardmcp71`. The path of the log, like `BOARD_UART`, comes from
  the environment and never goes into a file.
- `tools/check.sh` rows (P12, `gate71plan`): `zephyr rpi5 deqp image,
  -Werror` and `rpi5 glmark2 image, -Werror` next to the `rpi4 gl_test`
  row (`check.sh:4937`; the `rpi_5` probe-image row is `:5026`), with the stage-1 build as a `gap` until
  `DEQP_WORK` for `rpi_5` exists on the runner (`CLAUDE.md`: a gap is not a
  pass). The deqp sample's own `-Werror` (`YAKOGL_WERROR`) must hold for the
  7.1 branch of `CMakeLists.txt`.

## 7. Ordered item list

Size as in `pre-study-rpi5.md:601`: S a day or less once its inputs exist, M
a few days, L a week or more. "Depends on" names plan items and says for
each whether it is merged at `30273bfb3` (re-checked with `git log` and the
files on 2026-12-05). Of the P13 items below, **1, 2, 3, 4, 6 and 7 are
done** (1 as `35c98f25`, 2 as `7f0258a7b` and `38f29e958`, 3 as `95eb8c3b`,
4 as `e4001734`, 6 as `6ff559e9a`, 7 as `cf5b732e1`: 6 of 6 gl_test cases
pass on the board). Item 5's image builds `-Werror` (`c9cd9fdd2`) but its
run is blocked (below the table). Items 10 to 13 are run on the board as far as
the table reaches ("Board state" below); item 14 waits for the whole tree from
one commit.

At the tip `30273bfb3`, **merged** (the earlier list kept as it was at
`d2dbaa7e`): `backend71` (`f1df7fe7`, `7f791cde`), `fill71` (`90776db5`),
`glue71` (`699353e9`), `link71` (`966a39a5`), `refs71b` (`9e8c8fc9`) and its
check `compose71d` (`tests/v3d71_compose5.rs`, `8bc24775`), the
Mesa-reference compares of the stencil ops, instanced draws, four targets,
prims and textured draw (`bac626fa`, `0e13f9fc`, `050001cc`, `ed36498d`,
`512f3297`), the OSAL's 7.1 TFU (`osaltfu71`, `eeb4e485`), `texglue71`
(`e7737914`) and `backend71tex` (`5bde3959`); `gpu-v3d71` in `Cargo.toml`
with `table71` as the build's `g_backend` (`feat71`, `9f286b5e`), the
table recording clears and draws (`dc6bca24`) and the six gl_test shapes
(`fa704233`), `link71` behind a `gpu-v3d71` build (`c3216765`), the zephyr
7.1 library build passing `gpu-v3d71` to cargo (`79c8e4f2`), and a
`gpu-v3d71` archive referencing no 4.2 job-builder symbol (`f5a64ebc`); the
gl_test image (board files `1bb98759`, CMake branch and `main_rpi5.c`
`dec352ac`, the link `-Werror` `85afd0cf`), the deqp image (`35c98f25`) and
the glmark2 board files with the board layer's BCM2712 arm (`a6bb122f`,
`d4f95c29`, `glmk71bl`); the stage-1 case in `deps.toml` and `deps-env.sh`
(`95eb8c3b`); `tree71` (`e4001734`: `pi5-full-tree.txt`,
`pi5-deqp-images.sh`, the `rpi_5` arm of `deqp-tree-images.sh`, item 4);
`tfu140` (`e8d59f40`). Merged since `d2dbaa7e`, each re-checked:

- `stage71`: `board-stage.sh pi5 common|deqp` with its dry-run selftest,
  `7f0258a7b`; GT on the `board71` build line and GM a named gap,
  `38f29e958`.
- The product recording path: the product `gpu-v3d71` table records clears
  and draws and passed the six gl_test cases on the board (`49dea89a`,
  `cf5b732e1`, item 7). It still refuses a draw that samples a texture
  (`table71::REF_NO_TEXTURES`): the texture path is behind
  `host-test`.
- The P10 wiring in the table: `mip71`, `texuni71`, `table71tex` and the
  texture state, `f7cc337bf` (the table samples textures and makes TFU mip
  chains), with `mod` lines `5f4f51eff`. `mip71`, `table71tex` and
  `texglue71` are `#[cfg(all(feature = "gpu-v3d71", feature = "host-test"))]`
  in `src/v3d/mod.rs`; `texuni71` is in a product build. So textures are
  merged on the host, **not in a product image**.
- The `board.sh pi5` GM dry run (item 6): `6ff559e9a`.
- glmark2 `rpi_5` image (item 5): `c9cd9fdd2` (builds `-Werror`, run
  blocked).
- The Pi 5 gate design: `docs/notes/rpi5-gate-rows.md` (`80b85a5a0` is its
  last change). It is a design: the rows are not in `tools/check.sh`.

**Not on main**: `shaders71tex` (no `src/v3d/shaders71tex.rs`; `git log`
finds no commit by that name), `board71-tex` (no board run of the texture
path), `texverdict71` (the `v3d_tex` and `v3d_cube` verdict lines;
`pi5-gltest-verdicts.sh`, `6fc39a31b`, reads the six gl_test lines only),
`gate71plan` as `check.sh` rows (only the design above is merged), and the
texture path in a product build (the `host-test` gate above). The
`--off-screen` depth fix, a `gpu-v3d71` arm of the host harness and a
`GL_RENDERER` naming V3D 7.1 are not on main either (below the table).

| # | Item | Size | Depends on | Files (new unless said) | Done when |
|---|---|---|---|---|---|
| 1 | **D0 `deqp-rpi5-sample`**: the deqp sample configures and builds for `rpi_5` (no board run): `boards/rpi_5.conf` and `.overlay`, `driver/samples/zephyr/deqp/src/v3d71_board.c` (UART record, watchdog, no screen, section 3.2), the `CONFIG_YAKOGL_GPU_V3D71` branch of `deqp/CMakeLists.txt:95`; `-DYAKOGL_WERROR=ON`, the image prints `v3d_deqp: build` and the end lines | M | `backend71` (merged); `feat71` (merged `9f286b5e`); `gltest71` (merged `85afd0cf`) | deqp sample only; `CMakeLists.txt` edited at the V3D branch (Pi 4 branch unchanged) | **Done (2026-11-27)**: `west build -b rpi_5 ... deqp -DYAKOGL_WERROR=ON` links and `strings` has the two end formats (measured after `9f286b5e` and `79c8e4f2`); the files are `35c98f25`. The image still links with `-DYAKOGL_WERROR=ON` at the integration tip (`link71chk` measured it) |
| 2 | **`stage71`**: `board-stage.sh pi5 common`, then `deqp` (items 3-4 plug in) | S | `gltest71` (merged, `85afd0cf`) | `tools/cts/board-stage.sh`, `cts-common.sh`, `common-images.sh` (`pi5`), `deps-env.sh`, `deps.toml` | **Done**: `board-stage.sh pi5 common|deqp` and its dry-run selftest in `7f0258a7b`; GT on the `board71` build line and GM a named gap in `38f29e958`. No board run yet |
| 3 | **Stage 1 for `rpi_5`**: the stage-1 case in `deps.toml`, one full build of VK-GL-CTS for the A76 (about 1.9 GB, a farm build, not a board; never the sparse `VK-GL-CTS-gles3` checkout) | S (a long build) | 1, 2 | `tools/cts/deps.toml`, `deps-env.sh` | **Done (2026-11-27)**: `95eb8c3b` names the `rpi_5` case (it did not need 2), and `deps-env.sh --build --board rpi_5 DEQP_WORK` produced one full stage-1 tree for the A76 on the farm (its own `deqp-stage1-rpi_5` tree in the runner's dependency cache, the sparse `VK-GL-CTS-gles3` untouched, the A76 flags read back from the build); `check-deqp-images.py` accepts the rpi_5 config. No board |
| 4 | **`pi5-full-tree.txt` and `pi5-deqp-images.sh`**; the `deqp-tree-images.sh` board arm `rpi_5` | S | 1, 3 | `tools/cts/pi5-full-tree.txt`, `pi5-deqp-images.sh`, `deqp-tree-images.sh:78-81`, `images-selftest.sh:403-404` | `--dry-run` lists the table's images; the table check (`cts-selftest`) covers every mustpass name once. Done in the commit `cts: pi5-full-tree.txt and the rpi_5 arm of deqp-tree-images.sh`: 31 images (the Pi 4's 29 with T1 split into T1 + TV and MISC into MISC + PO, sections 4 and 6), 17165 mustpass cases matched once (`check-gles3-tree.py --mustpass gles2-mustpass.txt`), `images-selftest.sh` section 7h |
| 5 | **glmark2 image for `rpi_5`**: the board files, the `YAKOGL_BOARD` question (section 3.2), `--off-screen`, the counters line `absent` | M | 2 (done, `7f0258a7b`), `gltest71` (merged, `85afd0cf`), `mip71` (merged `e6f6e56d`), P10's texture path (`0198ce921`, on main) | `glmark2/boards/rpi_5.{conf,overlay}`, a Pi 5 branch of `main.cpp`/`platform.c` or the board layer; `Kconfig` `depends on` if chosen | the image builds `-Werror`; the host harness prints 33 scenes. **Build done (2026-12-04, `77956ef0`); harness done (2026-12-08, `fde89e9ef`): 33 scenes, 12 record every draw, 13 refused by texture, 8 by the gl_FragCoord y transform; was blocked at `77956ef0`**: the image links with `-DYAKOGL_WERROR=ON` unchanged, the `YAKOGL_BOARD` question and the counters line are settled on main; `--off-screen` cannot start on any `report-es2` build, and the host harness has no `gpu-v3d71` arm. Below the table, "Item 5 at `77956ef0`" |
| 6 | **`board.sh` pi5 windows and end rule for GM/deqp** (done: `LOAD_END` 0x12200000; a pi5 `v3d_deqp: build B DONE|INCOMPLETE|STOPPED` end, only DONE is done; selftest sections 3i2 and the pi5 run checks) | S | 5 (image built, `c9cd9fdd2`); `texverdict71` not on main | `tools/board.sh` | **Done**: `board.sh --dry-run pi5 tree` with a GM row pinned (glmark2 end rule, 288 MiB window, done rule by the GLMARK2 record), `6ff559e9a` with its selftest in `tools/board/selftest/tryboot_selftest.sh` |
| 7 | **7.1 table: P9 complete** (`backend71`, `cases71`, `gltest71`, `board71`): the six gl_test cases pass, or a non-pass is named (59 expected) | M (running) | `backend71`, `fill71`, `glue71`, `feat71` (`9f286b5e`), `cases71` (as `fa704233`) and the gl_test link (`85afd0cf`) merged | n/a | **Done (2026-12-02, `cf5b732e1`)**: the gl_test image built from origin/main `49dea89a` ran on the Pi 5: **6 of 6 PASS** (5, 58, 59, 66, 67, 102; 59 and 67 are not refused), `jobs 27 submitted, 27 completed`, MMU faults 0, hung none, `back_after=375s`; U11's record layout is confirmed (`docs/notes/v3d71-record-u11.md` section 5), record `20261202-2103-gltest-49dea89a-17dcff80` (gitignored), replayed by `tools/board/selftest/tryboot_selftest.sh` row N8. The first run (2026-11-27, `d2dbaa7e`, image `85afd0cf`) had passed 0 of 6 for one named cause, the product table recording nothing (`table71::REF_NO_RECORDING`). |
| 8 | **P10 complete** (`mip71`, `texuni71`, `shaders71tex`, `osaltfu71`, `board71-tex`): textures, TFU mip chains, the first cube-map case | M (running) | 7; `texuni71` (`b066d160`), `osaltfu71` (`eeb4e485`) and `mip71` (`e6f6e56d`) merged as modules, `mip71` and `texuni71` still not wired (no `mod` line in `src/v3d/mod.rs`; only `tests/v3d71_mip.rs` and `v3d71_texuni.rs` use them, through `#[path]`); `texglue71` (`e7737914`) and `backend71tex` (`5bde3959`) merged, pure; `glue71`'s textured draw is pinned by `tests/v3d71_glue_tex.rs` (`512f3297`); `shaders71tex`, `board71-tex` not on main | n/a | `boardtex71` verdict |
| 9 | **7.1 draw state for fragment ops**: `refs71b` then `compose71d`, then the table takes blend, depth/stencil ops, indexed/instanced, points/lines; a gl_test case per group | M | 7, `refs71b` (merged, `9e8c8fc9`), `compose71d` (merged, `tests/v3d71_compose5.rs`, `8bc24775`); Mesa references pinned on the host since: stencil ops (`bac626fa`), instanced draws (`0e13f9fc`), four targets (`050001cc`), indexed draws, points and lines through `glue71` (`ed36498d`); the table taking these states waits for `feat71` | `src/v3d/*71*.rs`, tests | host compare equal; new cases pass |
| 10 | **Run `SMALL`, `FF`, `MISC` on the board** (the first three images) and record the refusals by name | S (board) | 1-4, 7 | `records/` (ignored), a slice under `tools/cts/log/` | 3 records with `verdict=done`, 0 resets |
| 11 | **Run the shader images** (D, E, S1-S5, AL, LA, TF, RT, U1) | M (board, 11 images) | 8 for TF/RT, `link71` (merged) | a slice | each row a record; non-passes carry a name or an issue |
| 12 | **Run `F1`, `VA`, `DR`, `H`, `FB1`, `FB2`, `NS`, `XT`, then `T1`-`T5`** | M (board, 11 images) | 9, 8 | same | the Pi 4's counts, or each non-pass named |
| 13 | **Run GM and GT through `board-stage.sh pi5 common`** (off-screen first) | S (board) | 5, 6, 8 | a slice | 33 scenes, failed 0 or named, GL errors named |
| 14 | **The whole tree from one origin/main commit**, its slices, `ROADMAP.md` stage 5 (the stage 5 bar), the comment for #7 | M | 10-13, P11 (for on-screen glmark2 only), P12 | slices and docs | stage 5 recorded |

**Item 5 at `77956ef0` (2026-12-04, host only, no board).**

*2026-12-08, host run on origin/main `fde89e9ef` (`GM2_WRITE=0 GM2_OFFSCREEN=1
tools/hostharness/glmark2/run.sh <glmark2 22c527cb> <out> v3d71`; record
`records/gm71/` and `records/gm71.log` on the host, gitignored): **the host
harness prints 33 scenes** (33 of 33 entries run to their end, 0 failed,
`--off-screen` starts: `Selected Renderbuffer ColorFormat: GL_RGBA8
DepthFormat: GL_DEPTH_COMPONENT24`). Per entry, as the scratch run below
predicted: **12 record every draw** (entries 0-1 `build`, 5-8 `shading`, 9
`bump:high-poly`, 14 `pulsar`, 17-19 `buffer`, 20 `ideas`: draws recorded,
0 refused). **13 are refused by `V3D 7.1: the table samples no texture in
this build (the texture path is host-test only)`**: 2-4 `texture`, 10-11
`bump:normals|height`, 12-13 `effect2d`, 15-16 `desktop`, 21 `jellyfish`, 22
`terrain`, 23 `shadow`, 24 `refract` (P10, plan #384). **8 are refused by
`uniform71: gl_FragCoord/gl_PointCoord y transform (contents 0x10000) is not
given on 7.1 yet`**: 25-27 `conditionals`, 28-29 `function`, 30-32 `loop`.
No other refusal. One finding outside the list, in all 33 entries: canvas
init's first `glClear` into the off-screen FBO raises `GL error 0x506`
(`GL_INVALID_FRAMEBUFFER_OPERATION`). That error leaves one GL error line at
init and does not block the scene draws, which reach complete FBOs, so it is
not what blocks item 13 and is not tied to the black pictures. Item 13 is
blocked by two separate causes: P10's texture wiring (the 13 texture-refused
entries; plan #384) and the 7.1 `gl_FragCoord` y transform (the 8 refused
entries; a Rust fix in `uniform71.rs`, `fill71.rs` and `backend71.rs`, handed
to plan #384). The host harness's item 5 bar is met.*

*2026-12-05, tip `30273bfb3`: unchanged. `GL_OES_depth24` is still not listed (`src/gl/framebuffer.rs:3080`), `GL_RENDERER` of a `gpu-v3d71` build still reads V3D 4.2 (`src/gl/state.rs:1113`), `tools/hostharness/glmark2/run.sh` last changed at `98fc970a9`. The texture refusal below is still `REF_NO_TEXTURES`.*

- **Build.** `west build -b rpi_5 driver/samples/zephyr/glmark2 --
  -DGLMARK2_SRC=<glmark2 22c527cb> -DYAKOGL_WERROR=ON` links from origin/main
  `77956ef0` with no change to the sample: 0 warnings, RAM 253060 KB of the
  288 MiB window, `zephyr.bin` 13098512 bytes (sha256 `5dd380e5...`).
- **`YAKOGL_BOARD`** (section 3.2): settled on main. `SOC_BCM2712` is in the
  `depends on` of `CONFIG_YAKOGL_BOARD` (`driver/zephyr/lib/board/Kconfig:76`)
  and the board layer's BCM2712 arm gives the record, end and watchdog calls
  (`a6bb122f`, `d4f95c29`); the image has `CONFIG_YAKOGL_BOARD=y`,
  `YAKOGL_RPI5_WDOG`, `YAKOGL_RPI5_MBOX`.
- **Counters line**: settled. `main.cpp` prints `glmark2-counters: <scene>:
  absent` under `CONFIG_YAKOGL_GPU_V3D71` (`main.cpp:1462-1471`); the 4.2
  exports are not linked.
- **`--off-screen`: blocked, every scene.** glmark2's off-screen canvas picks
  the FBO's depth renderbuffer from the chosen EGL config. Both configs the
  GL core offers have 24-bit depth (`0x1` RGBA8888 and `0x3` RGB565). glmark2
  takes `GL_DEPTH_COMPONENT24` only when `GL_OES_depth24` is listed
  (`canvas-generic.cpp:393,437`, upstream `22c527cb`). A `report-es2` build
  does not list it and refuses the format
  (`src/gl/framebuffer.rs:3028-3040`). So `ensure_gl_formats` returns false,
  and the run stops at canvas init (`Selected Renderbuffer ColorFormat:
  GL_RGBA8 DepthFormat: GL_NONE`, then no scene). The extension list is the
  GL core's, not the GPU's, so this is not a Pi 5 defect. `boards/rpi_5.conf`'s `--off-screen` image
  would end the same way on the board. The fix is not in the sample: list
  `GL_OES_depth24` in the GL core, offer a 16-bit-depth EGL config, or
  patch glmark2's format choice. A scratch patch of the last kind
  (`GL_DEPTH24_STENCIL8_OES` when `GL_OES_packed_depth_stencil` is listed)
  starts all 33 entries, with one `GL_INVALID_FRAMEBUFFER_OPERATION` in
  canvas init's first `glClear`.
  *Resolved in the GL core (item offscreen-depth): every `report-es2` build
  lists `GL_OES_depth24` and takes `GL_DEPTH_COMPONENT24` renderbuffers,
  because every back end stores them as D24S8 (`src/gl/state.rs`,
  `ALL_EXTENSION_NAMES`, says how each does); `tests/gl_offscreen_depth24.rs`
  builds glmark2's canvas. The 7.1 table's texture refusal (P10) is what
  still stops the scenes.*
- **Host harness: no `gpu-v3d71` arm.** `tools/hostharness/glmark2/run.sh`
  builds the top-level CMake, which takes `powervr|vivante|v3d` only. A
  `v3d` build with the extra feature `gpu-v3d71` does not link
  (`v3d_job71_begin`, `_draw`, `_end`, `_alloc_sizes` are not in the host
  archive). With the 7.1 job builder linked in, it still does not start:
  `src/osal/linux.c` gives no `OSAL_QUERY_V3D_HUB_IDENT` (`yakogl/v3d71: the
  OSAL does not give the hub identity (query -95): not starting`,
  `eglInitialize` fails, 33 of 33 entries). Both are outside the glmark2
  sample.
- **The 33 entries through the product `gpu-v3d71` table** (scratch only:
  the 7.1 C builder linked, `linux.c` answering the hub identity as
  7.1.10/IPREV 10, the depth patch above, `--off-screen`, `rpi_5.conf`'s V3D
  settings, 3 frames). All 33 run to their end. **12 record every draw**:
  `build` (2), `shading` (4), `bump:high-poly`, `pulsar`, `buffer` (3),
  `ideas`. **13 are refused by texture**:
  `V3D 7.1: the table samples no texture in this build (the texture path is
  host-test only)`. These are `texture` (3), `bump:normals`, `bump:height`,
  `effect2d` (2), `desktop` (2), `jellyfish`, `terrain`, `shadow` and
  `refract` (P10's wiring, item 8, plan #384). **8 are refused by a
  fragment uniform**: `uniform71: gl_FragCoord/gl_PointCoord y transform
  (contents 0x10000) is not given on 7.1 yet`. These are `conditionals`
  (3), `function` (2) and `loop` (3). Windowed, every entry's first clear and
  draw are refused instead by the host's XRGB8888 window: `glue71: V3D 7.1:
  an XRGB8888 surface (B,G,R in memory) needs the R/B swap fill71 does not
  write yet`. That is a host-window shape; the board's stand-in buffer is
  RGBA8888 (`main.cpp:1671-1690`).
- `GL_RENDERER` of a `gpu-v3d71` build reads `Broadcom V3D 4.2 (YakoGL)`
  (`src/gl/state.rs:1113`: `gpu-v3d71` implies `gpu-v3d`).

**Board state (items 10-13).** The results are the slices under
`tools/cts/log/`; read them with `python3 -I tools/cts/slices.py state
--board pi5` (this note holds no counts, shas or scores). Items 10, 11 and 12
ran on the Pi 5 itself, one slice per group of images; item 13's GT ran
through `board-stage.sh pi5 common`. Every row ended `verdict=done` with 0
resets, and `tools/cts/pi5-refusals.py` (on each slice's
`<LABEL>.console.txt`, not on `records/.../console.txt`, whose time prefix
it does not read) names every non-pass as an expected refusal: no new cause.

- **Items 10 and 11 (SMALL, FF, MISC, D, E, S1-S5, AL, LA, TF, RT, U1):**
  done. Non-passes: SMALL `depth-scale` (`DepthScaleTooSmall`), D
  `fragcoord-y` (`uniform71` y transform) and `no-texture` (the
  `discard.*_texture` cases), MISC `multisample` (dEQP's own "No multisample
  buffers"), FF a timing CompatibilityWarning (not a refusal). TF and RT are
  textured images: they wait on the P10 texture path like T1-T5 below.
- **Item 12, images the table reaches:** F1, VA, DR and FB1 pass every case
  (no refusal). H fails none; its only non-pass is the three `lines`
  interpolation QualityWarnings (line varyings interpolated in window space,
  not a refusal). NS and XT fail none; their non-passes are NotSupported
  answers of the platform, not of the table: NS `NoCompressedFormats` (no
  compressed texture format is exposed), XT `NoClipControlExtension` and
  `NoMultisampledRenderToTexture`. PO passes every case.
- **Item 12, images the 7.1 table cannot reach yet, one cause
  (`REF_NO_TEXTURES`, "the table samples no texture in this build (the
  texture path is host-test only)")**: FB2 (`fbo.render.*`: every case that
  draws a textured quad fails; only the renderbuffer clears
  `color_clear.rbo_*` and `shared_colorbuffer_clear.rbo_*` pass), T1, TV
  (the T1 split-off), T2, T3, T4 and T5 (every case of `texture.*` fails: the
  refused draw is not recorded, dEQP then sees `GL_INVALID_OPERATION` or a
  picture without the texture; T5 is the 2048 configuration). The messages
  differ with where dEQP checks the error, not with the cause. T3 also prints
  a link refusal during set-up (a varying not declared in the vertex shader),
  outside every case; the V3D 4.2 reTerminal prints the same line, so it is
  the shared GL front end, not a 7.1 cause. These images are recorded as
  `no-texture` until P10's texture wiring is in a product build (plan #384);
  then they are re-run and the `no-texture` line of
  `tools/cts/pi5-family-refusals.txt` shrinks, and the checker reports what
  is missing.
- **Item 5 (glmark2 `rpi_5` image):** done. It builds with `-Werror`, and the
  host harness (`GM2_OFFSCREEN=1 tools/hostharness/glmark2/run.sh ... v3d71`,
  harness71-run) prints all 33 scenes to their end. The texture path (P10:
  `0198ce921`) and the `gl_FragCoord` y words (`3fd63d1ef`) are on main, so
  the texture scenes are no longer refused wholesale. What still does not
  draw is named by cause under item 13. One
  `GL_INVALID_FRAMEBUFFER_OPERATION` at canvas init appears in every scene
  and does not block the draws.
- **Item 13:** done through `board-stage.sh pi5 common` with off-screen
  glmark2, as the slices `tools/cts/log/2026-12-15-pi5-glmark2-04aaf6ba`
  (GM) and `tools/cts/log/2026-12-15-pi5-gltest-04aaf6ba` (GT), both from a
  main that has P10's texture wiring and the `gl_FragCoord` y fix. GM runs
  all 33 scenes to their end; "ran" is not "drew right", so the GM slice's
  README names each scene whose picture is empty or whose draw was refused.
  What still does not pass, by cause (fixes belong to plan #384, not this
  note):
  - **`gl_FragCoord` y wiring**: the `conditionals`, `function` and `loop`
    scenes. The product stream (`fill71`, `uniform71::word`) still passes an
    absent window-position transform, because the path does not call
    `word_y`/`fill_y`, which `3fd63d1ef` added. The same cause is the dEQP
    family `tools/cts/pi5-gles2-families/fragcoord-y.txt`.
  - **Compare code**: the `shadow` scene's depth-compare sampler is refused
    by `texglue71` (a compare code it does not take).
  - **Copy alignment and memory**: the `desktop` shadow-windows scene is
    refused by `table71tex` because a texture's tiled copy is not 4 KiB
    aligned inside the V3D's 32-bit address space, then runs out of GPU
    memory. Found with the host harness (tex-harness2) and on the board.
  - **`refract`**: a black picture with no refusal line and no GL error; its
    cause is not named yet.
  - The canvas-init clear error is not a blocker.
- **Item 14:** the dEQP tree rows run from one commit are the pi5 gles2
  slices under `tools/cts/log/` (`python3 -I tools/cts/slices.py state
  --board pi5` lists them). Their non-passes are named by the rule files in
  `tools/cts/pi5-gles2-families/` (for instance `fragcoord-y`,
  `no-texture`, `no-texture-texture-tests`, `no-texture-fbo-render`,
  `depth-scale`, `multisample`, `msrtt`, `clip-control`,
  `compressed-formats`, `line-interpolation-window-space`,
  `flush-finish-timing`). `zs-d16-s8-shared-history` covers the FB2 D16+S8
  cases and is a suspected regression from `f7b9996b6`, not a settled cause;
  plan #384 is to confirm or refute it. Not run in a slice yet: the rows of
  the tree after the slice for rows 1-16 at `04aaf6ba` (they wait on the
  console feed of the task machine). P10 is no longer a wait.
- P11 (the scanout of a rendered frame) is in `rpi5-gl-scanout.md`.

**Where each Pi 5 piece stands (2026-12-13, origin/main `90abf8f9f`).**

- **`pi5-deqp-images.sh` and `pi5-full-tree.txt`** (pi5deqpimg): done.
  The tree table and the `rpi_5` arm of `deqp-tree-images.sh` are
  `e40017347`; the unknown-label exit is `4efd0a63e`; the script runs under
  dash with its dry-run selftest row in `90abf8f9f`. The table is the
  builders' filter list, not a `board.sh tree` table (`board.sh pi5 tree`
  takes `name<TAB>image` rows whose names match `[A-Za-z0-9_-]+`).
- **glmark2 `rpi_5` image** (glmark5img): it links with `-DYAKOGL_WERROR=ON`
  and needed no change at the tip. The work behind it is `a6bb122f7` (board
  files), `d4f95c294` (the BCM2712 arm of the board layer) and `8133663ca`
  (off-screen). No new commit delivered this item.
- **`board.sh pi5` windows** (boardsh5win): done, no change needed. The pi5
  end regex is `END_RE_DEFAULT` in the pi5 arm of `tools/board.sh` (line
  672: `deqp: summary`, `v3d_deqp: build B DONE|INCOMPLETE|STOPPED`,
  `v3d_gl_test RECORD end` and the probe end lines); the load window is
  0x200000 to 0x12200000. In `run_tryboot`, an image holding
  `glmark2: upstream` gets 720 s to the end and 480 s back, and
  `|glmark2: score [0-9]+: )` is appended to the end regex unless
  `BOARD_END_RE` is set (`7b46c00d7`).
- **deps** (deps5rest): `deps-env.sh --check rpi_5` is complete for the
  dEQP-GLES2 inputs (the case is `95eb8c3ba`); no deps change was needed.
  Only `DEQP_WORK` must be built, on a host that lacks it:
  `deps-env.sh --build --board rpi_5 DEQP_WORK`. The farm has built it once
  (VK-GL-CTS `93bca01`).
- **Item 8's texture state on main.** In a product `gpu-v3d71` build:
  `texuni71`, `texstate71` and `sampler71` (no `host-test` gate). Still
  behind `host-test` in `src/v3d/mod.rs`: `texture71`, `texglue71`,
  `texfill71`, `mip71`, `tfuplan71` and `table71tex`. The 7.1 library's C
  list builds `v3d_tex71.c`, `v3d_tfu71.c` and `v3d_tiling_mesa.c` (plan item
  tex71clist). `REF_NO_TEXTURES` still exists
  (`src/v3d/table71.rs`): a draw that samples a texture is refused by that
  name. The remaining wiring (the pure modules without an allocator, the
  texture copies, lent textured glue, the table) is pending (plan items
  tex71core, tex71copies, tex71lent, tex71table).
- **Board result for item 7.** The gl_test image built from origin/main
  `03b1d7ae2` passed all six cases 5, 58, 59, 66, 67 and 102 on the Pi 5.
  Cases 59 and 67 are no longer refused (`5ac13cd6c`).
- **The next Pi 5 gl_test case set** is `5,58,59,66,67,102,8,9,10,47`. Append
  `,2,115` only once the texture wiring is in the product image; until then a
  texture case reports `REF_NO_TEXTURES` by name (`e292c1909` is the slice that
  showed 2, 115 and 118 refused so). The default of `V3D_GL_TEST_CASES` for
  `rpi_5` lives in `driver/samples/zephyr/gl_test/Kconfig`; it changes there
  when the set is adopted (plan #403 holds that file, so this note does not
  edit it).
- **Item 13 note.** glmark2 raises one `GL_INVALID_FRAMEBUFFER_OPERATION`
  (0x506) at canvas init (its first `glClear` into the off-screen FBO). That is
  a glmark2 bug, not a 7.1 blocker.

Sequence: 1 and 2 may start as soon as the cargo feature is in the tree
(`feat71`; `backend71` itself is merged); 3 is a farm build and can run beside them; 5 and 6 follow 2;
7 to 9 are the other plan items; the board runs 10 to 13 come last, in that
order, each from one commit.

## 8. Open questions

- **Firmware memory on the Pi 5**: is a 256 MiB (or 288 MiB) window from
  0x200000 free of firmware use on every board size? Known: the DTB is at
  0x2efec600, above both windows (`rpi5_dtb/README.md:42-46`). Unknown: the
  `/reserved-memory` children, the `/memreserve/` entries and the `memory`
  node's `reg`, which `rpi5_dtb` does not print and its README does not
  record (section 3.3). First check: a DTB dump of those nodes (a probe
  change, not P13's) or Linux's `/proc/device-tree` on the board, then one
  boot of the largest image.
- **Pi 5 limits that change a Pi 4 figure** (answered at the tip; the Pi 4
  comparison is still open): the limit queries do not read the GPU table, so
  `YAKOGL_REPORT_ES2=y` is enough and the `dEQP-GLES2` expectations stay the
  Pi 4's.
  - Path of the setting: Kconfig `YAKOGL_REPORT_ES2` (`default y`,
    `zephyr/Kconfig:712-714`) -> `zephyr/CMakeLists.txt:158-162` sets
    `YAKOGL_REPORT_ES2` ON/OFF -> the crate feature `report-es2`
    (`Cargo.toml:81`) -> `crate::REPORT_ES2` (`src/lib.rs:89`).
  - `GL_MAX_DRAW_BUFFERS`: under `REPORT_ES2` the query is `GL_INVALID_ENUM`,
    not a figure (`src/gl/state.rs:1330-1340`; ES 2.0 core has no such
    query). Only an ES 3.0 build answers `context::max_draw_buffers()`
    (`src/gl/state.rs:1341`, `src/gl/context.rs:236-238` ->
    `backend::draw_targets()`, `src/core/backend.rs:930`), the back end's number.
    So 8 on 7.1 against 4 does not show under ES 2.0.
  - `GL_MAX_TEXTURE_SIZE`, `GL_MAX_RENDERBUFFER_SIZE` are the constant 4096
    for every GPU (`src/gl/state.rs:1279,1281`); `GL_MAX_VERTEX_ATTRIBS` is
    16 (`src/gl/state.rs:1273`, `src/gl/context.rs:78`);
    `GL_MAX_VERTEX/FRAGMENT_UNIFORM_VECTORS` are 384 each
    (`src/gl/state.rs:1287-1288`, `src/gl/context.rs:84-90`). None depends on
    the GPU feature or on `REPORT_ES2`.
  - `GL_MAX_VARYING_VECTORS` (`src/gl/state.rs:1289`) is 8 for `gpu-v3d` under
    `report-es2` and 15 without it (`src/gl/context.rs:212-215`), so the
    figure is the Pi 4's as long as the 7.1 build also has `gpu-v3d`
    (below).
  - `rpi_5` deqp config: `CONFIG_YAKOGL_REPORT_ES2=y` as
    `deqp/boards/rpi_4b.conf` has it (its header, lines 4-7), and no limit
    override: there is none to set.
  - The 7.1 table's own limits (`MAX_RENDER_TARGETS71` 8,
    `MAX_FRAMEBUFFER_SIZE71` 7680, `src/v3d/limits71.rs:34-38`) feed its target
    guard; `src/v3d/limits71.rs:28-31` says the GL core reports 4096 and the
    guard changes no GL query value.
  - `gpu-v3d71` must imply `gpu-v3d` (`zephyr/Kconfig:113` states it): the
    varyings cfg above matches `feature = "gpu-v3d"` only. The feature is not
    in `Cargo.toml` yet (`feat71`, not on main), so the implication is a requirement on that
    item, not a fact of the tree.
  - Hardware figures rest on `third_party/mesa-26.2.1/src/broadcom/common/v3d_limits.h`
    and `limits71.rs`: Mesa's `v3d_screen.c` is not vendored.
  - Open: no case-by-case comparison with a real Pi 4 `dEQP-GLES2` run
    (`implementation_limits`, `state_query`) was made; it needs the board
    runs.
- **Seamless cube (U8)**: dEQP's `texture.filtering.cube.*` and
  `texture.wrap.*` cases exercise edges; if the 7.1 TMU is seamless only, the
  non-seamless requests are named refusals (`v3d71-gl-table.md:82`).
- **Compile size**: 164 of the 1090 corpus programs are over twice Mesa's
  word count, no es100 program is (`v3d71-backend.md:1015-1018`); an
  `S`-image program may exceed a limit at 7.1
  that it did not at 4.2. It is expected as a refusal by name; the shortening
  passes of the 7.1 scheduler (`hoist`, `ldvary_back`, reorder) are the
  remedy and belong to P8, not P13.
- **Display** (P11): glmark2 off-screen needs no panel; the on-screen
  numbers, pictures by eye and the record screen wait for
  `rpi5_scanout32` and the board layer (`rpi5-display.md`, sections 2-4).

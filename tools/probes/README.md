<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Probes

Zephyr images that measure one thing on one board and are not samples
(`driver/samples/zephyr` holds `gl_test`, `deqp`, `glmark2` and the Vivante
bring-up samples `gc_fence` and `gc_clear`; `triangle` and `slint` are under
`examples/`). `tools/check.sh` builds each with `-DYAKOGL_WERROR=ON` (the
`zephyr` rows, by path: `zephyr_werror_image`).

- `nanopc_t6/t6_hello`: milestone Z1 on the NanoPC-T6, the build line and the
  watchdog arming (`driver/docs/nanopc-t6-mali.md`).
- `nanopc_t6/t6_gpu`: the second half of Z1, the GPU's power at hand-over.
- `nanopc_t6/t6_mmu`: milestone Z2, AS0's page tables from the image and a
  GPU cache flush round trip, after Z1's power-on.
- `nanopc_t6/t6_fw`: milestone Z3, the Mali CSF firmware boot after Z2's page
  tables (board module `driver/rust/src/board/nanopc_t6_fw.rs`, C entry
  `yd_t6_fw_up`). It prints the build, the firmware digest and Z3's record on
  uart2. The image embeds `driver/src/fw/mali_csffw_blob.h`, which
  `driver/tools/mkmalifw.sh` makes from the board's firmware file and which is
  never committed.
- `nanopc_t6/t6_submit`: milestone Z4, after Z3's firmware boot: CSG 0 / CS 0,
  the tiler heap, the L1 frame from `driver/rust/src/board/nanopc_t6_frame.rs`
  submitted and its sync object waited on (board module
  `driver/rust/src/board/nanopc_t6_submit.rs`, C entry `yd_t6_submit`). It
  prints Z3's record and the Z4 record as the lines Z4a to Z4i on uart2, then
  PASS or FAIL. It embeds the same never-committed
  `driver/src/fw/mali_csffw_blob.h`. Host side only, not run on the board
  (`driver/docs/nanopc-t6-mali.md`, "Z4 board procedure").
- `nanopc_t6/t6_display`: step D2 of the T6 display
  (`driver/docs/nanopc-t6-display.md`, section 2 route (a)): started by a
  crash kexec, it adopts the display Linux left running (board module
  `driver/rust/src/board/nanopc_t6_display.rs`, C entries
  `yd_t6_display_adopt` and `yd_t6_display_status`), shows a CPU-drawn
  pattern in Esmart0, holds the picture (30 s by default), then prints the
  section 5 read-backs and resets. `driver/tools/kexec-zephyr/t6-verdict.sh t6_display`
  judges its record.
- `nanopc_t6/t6_cold`: step D8 of the T6 display (section 2 route (c)):
  started by a normal kexec, which turns the display off, it brings the
  whole chain up from cold with power-cycle (board module
  `driver/rust/src/board/nanopc_t6_display_cold.rs` over
  `soc::rk3588_display_chain`, C entry `yd_t6_display_cold`), prints a line
  before each stage, shows the same pattern in Esmart0, holds the picture
  (30 s by default), then prints the same read-backs and resets. The stage to stop after is a
  build option (`-DT6_COLD_STOP_AFTER=N`, 1..8; `-DT6_COLD_FORCE_COLD=ON`
  stops a port found running), and so is the mode (`-DT6_COLD_MODE=`,
  `1024x768` by default or `1920x1080`, both at 60 Hz; the pattern is
  1024x768 in both, at the top left of the larger mode).
  `t6-verdict.sh t6_cold` judges its record, a stopped one included, by
  the mode the record names.
- `nanopc_t6/common/t6_picture.c`: the picture both display probes show and
  check: the frame buffer with the pattern, the mappings, the hold, the
  read-backs and the PASS or FAIL line. `common/t6_picture.cmake` adds it to
  a probe and takes the hold as a build option of both
  (`-DT6_PICTURE_HOLD_S=N`, a multiple of 10, 30 by default; a hold of N s
  needs a watchdog lifetime above N + 10,
  `-DCONFIG_YAKOGL_NANOPC_T6_LIFETIME_S`). A display that boots with the
  board needs a longer one (`driver/docs/nanopc-t6-display.md`, section 3).
  `t6-verdict.sh` takes the hold and the lifetime from the record.
- `nanopc_t6/common/t6_z1.c`: Z1's record (the hand-over, the clock set,
  the supply, each step of the power-on), shared by the four probes that
  run Z1's power-on: `t6_gpu` prints it on every run, the others when the
  power-on stops. `common/test/t6_z1_test.c` prints a stop record on the
  host; `driver/tools/kexec-zephyr/t6-verdict-test.sh` builds it and checks
  the Z1 stop fixtures against it.
- `stm32mp257f_dk/mp2_identify`: the STM32MP257F-DK's return-trial image, the
  hand-over record and OP-TEE's watchdog armed at boot, then PSCI reset.
- `rpi_4b/fb_pan`: the Pi 4 family's framebuffer four screens tall, and when a
  pan is taken (`tools/probes/rpi_4b/fb_pan/README.md`).
- `rpi_4b/fb_plane`: whether the Pi 4 family's firmware shows a buffer of our
  own as a plane, and when it takes a new address
  (`tools/probes/rpi_4b/fb_plane/README.md`).
- `rpi_5/*`: the Raspberry Pi 5 probes (`tools/probes/rpi_5/README.md`).
- `rpi_5/rpi5_tiled_target`: whether a V3D 7.1 job of ours stores and loads a
  colour target in each tiled layout
  (`tools/probes/rpi_5/rpi5_tiled_target/README.md`).
- `ok3572_c/ok3572_hello`: the first image on the Forlinx OK3572-C
  (`docs/notes/pre-study-ok3572-c.md`, items H3 and B2): the build line and
  the WDT0 arming on uart0, ten seconds on the system timer, then PSCI
  reset. Built, not run on the board.
- `ok3572_c/ok3572_gpu`: the board's first GPU image (items B3 and B4): the
  Mali-G310 powered (PMU domain 1, the CRU gates, the SCMI clock over SMC),
  its identity registers and what `gpu::mali` makes of them (model,
  variant), then the pinned CSF firmware's boot printed as `t6_fw`'s Z3
  record; a line before and after every step, WDT0 armed first, the PSCI
  reset at the end (`tools/probes/ok3572_c/ok3572_gpu/README.md`: the lines
  of a good run and what a different line means). Built, not run on the
  board.
- `orangepi_zero2w/opi_hello`: the first image on the Orange Pi Zero 2W
  (issue #33058): the build line and the SoC watchdog's arming on uart0,
  ten seconds on the system timer, then the watchdog's reset.
- `orangepi_zero2w/opi_wdt`: what the SoC watchdog does when a running count
  gets a shorter interval and no restart, which is how BL31's PSCI reset uses
  it. No GPU.
- `orangepi_zero2w/opi_gpu_id`: the board's first GPU image: the Mali-G31
  powered, clocked and out of reset (`soc::h618`), its identity read with no
  write, then the job manager's bring-up (`gpu::mali::jm`: reset, quirk
  writes, L2, shader cores, tiler), a line after every step, the GPU stopped
  and powered off at the end.
- `orangepi_zero2w/opi_gpu_tri`: the board's first triangle from Zephyr:
  `opi_gpu_id`'s bring-up, then an address space, a write-value job and the
  frame `pf_tri` draws under Linux (`board::orangepi_zero2w_tri`), the
  target compared with Linux's picture; `CONFIG_OPI_GPU_TRI_LAST_STAGE`
  stops it after stage 3 or 4, `CONFIG_OPI_GPU_TRI_AARCH64_TABLES` takes the
  other page-table format.
- `orangepi_zero2w/opi_disp_census`, `opi_disp_link`, `opi_disp_pattern`,
  `opi_disp_bars`: the board's HDMI output from cold
  (`soc::h618_display_chain`, `docs/notes/orange-pi-zero-2w-hdmi.md`), one step
  more per image: its registers read and nothing written; the timing
  controller, the HDMI controller and its PHY; the timing controller's own
  pattern; colour bars from memory. The last two hold the picture for eight
  seconds. The display is turned off before the reset. `disp_common/` is
  their shared body.
- `orangepi_zero2w/opi_gpu_tri_hdmi`: `opi_gpu_tri`'s triangle on the HDMI
  output, the display engine reading the GPU's render target in place;
  `CONFIG_OPI_TRI_HDMI_COPY` shows a copy the CPU enlarged,
  `CONFIG_OPI_DISP_1080P` the larger mode.
- `orangepi_zero2w/opi_gl_tri`: a GL ES 2.0 program on the HDMI output, its
  shaders compiled on the board, over the job-manager Mali's OSAL
  (`docs/notes/orange-pi-zero-2w-gl.md`): two indexed draws, vertex colours,
  uniforms, a texture. `src/gl_scene.h` says what is to be seen; the same C
  file draws under Linux and on the host (`tools/mali/panfrost`,
  `pf_opi_gl`).
- `orangepi_zero2w/noua/`: how the images above are started and read on
  the unit that has no UART access: a one-shot U-Boot script, the console in
  DRAM and a status word in the RTC, both read by Linux after the reset
  (its `README.md` has the board procedure).
- `verdin_imx95/*`: the Verdin iMX95's first-session probes (`imx95_wdog`,
  `imx95_scmi`, `imx95_ident`, `imx95_fw`, `imx95_dsi_ids`) and the Linux
  day-one reading (`linux_day_one/`), `tools/probes/verdin_imx95/README.md`.
- `rpi5_display`: U3 on the Raspberry Pi 5, the display (`driver/docs/rpi5-display.md`): the mailbox framebuffer, display register words, a split screen; with a read-only Linux dump and host tests. Moves under `rpi_5/` when that tree is free.

Gate rows (`tools/check.sh`, reached by a change under `tools/probes/` or
`driver/`):

- `zephyr  rpi_5 probe images`: every directory of `rpi_5/` with a
  `CMakeLists.txt` and a `prj.conf`, `west build -b rpi_5` with
  `-DYAKOGL_WERROR=ON`. Without `ZEPHYR_WS` it is the one gap naming it.
- `zephyr  ok3572_c ok3572_hello image ...`: `ok3572_c/ok3572_hello`,
  `west build -b ok3572_c` with `-DYAKOGL_WERROR=ON` (declared in
  `driver/boards/check.rows`). Every ok3572_c image's link checks that WDT0
  is armed by the board glue with the MMU off and that the image carries
  its marker once (`driver/zephyr/lib/board/ok3572_c/check_early_hooks.cmake`).
  Without `ZEPHYR_WS` it is a gap naming it.
- `zephyr  nanopc_t6 t6_fw image (Z3, the firmware boot), -Werror on our C
  files`: builds `nanopc_t6/t6_fw`. It is a gap without `ZEPHYR_WS` or the
  CSF firmware header (made from the board's file first when one is given).
- `zephyr  nanopc_t6 t6_submit image (Z4), -Werror on our C files`: builds
  `nanopc_t6/t6_submit`. It is a gap without `ZEPHYR_WS` or the CSF firmware
  header (`driver/src/fw/mali_csffw_blob.h`, made by `driver/tools/mkmalifw.sh`,
  never committed).
- `zephyr  stm32mp257f_dk <image> ...`: `stm32mp257f_dk/mp2_hello`,
  `mp2_identify`, `mp2_gpu` and the samples `gc_fence` and `gc_clear`, each
  `west build -b stm32mp257f_dk/stm32mp257fxx/a35` with `-DYAKOGL_WERROR=ON`.
  `mp2_hello` is built with `CONFIG_YAKOGL_STM32MP2_WDOG=y` and must carry the
  watchdog marker `gc_wdog_arm: armed` once. Without `ZEPHYR_WS` they are the
  one gap naming it.
- `zephyr  verdin_imx95 probe images`: every directory of `verdin_imx95/`
  with a `CMakeLists.txt` and a `prj.conf`, `west build -b
  verdin_imx95/mimx9596/a55` with `-DYAKOGL_WERROR=ON`; each image links
  WDOG3's arming and only `imx95_wdog` is built unfed. A gap without
  `ZEPHYR_WS` or the CSF firmware header (`imx95_fw` embeds it).
- `test    rpi_5 fdt_walk host test`: `rpi_5/common/fdt/test/run.sh` (host cc,
  ASan/UBSan, no Zephyr). Ok only with `dtc` on PATH and `fdt_walk: N checks,
  0 failed` without a SKIPPED line; without `dtc` it is a gap naming it. If it
  fails, `test/test_fdt.c` lines 211 to 231 hard-code dtc's layout.

Build (from the west workspace):

```sh
west build -p always -b nanopc_t6 -d build/t6_hello yakogl/tools/probes/nanopc_t6/t6_hello
```

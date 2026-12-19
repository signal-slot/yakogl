<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-19-x2-examples-38fdc5ab

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin
i.MX8MP. Issue #29796: `examples/triangle` built for
`armadillo_x2/mimx8ml8/a53` through the new board-layer entry of
`examples/zephyr.cmake` (`driver/zephyr/lib/board/imx8mp/app_armadillo_x2.conf`
and `app_armadillo_x2.overlay`).

## What ran, against what

- commit: `38fdc5abcca48bdcf4bb8db90c92fedb2f5731e1`, the change of issue
  #29796, one commit on top of origin/main `9d979d9764`.
- Image: `west build -p always -b armadillo_x2/mimx8ml8/a53 examples/triangle
  -- -DZEPHYR_MODULES=<the gate's list> -DYAKOGL_DIR=<checkout>
  -DYAKOGL_WERROR=ON` (the gate row's command, `zephyr_werror_image`).
  The build took `app_armadillo_x2.overlay` and `app_armadillo_x2.conf`
  (its log names both). Its `.config` has `CONFIG_UART_CONSOLE=y`,
  `CONFIG_GC_COMMON_PANEL_CONSOLE` not set, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`,
  `CONFIG_KERNEL_VM_SIZE=0x20000000`; its devicetree has the carve-out
  `0x80000000 0x0f000000` and `display0` (`yakogl,imx8mp-lcdif-adopt`) at
  1920x1080. `zephyr.bin` sha256
  `8328842c6763b59b896939066b6a2a4b0a3f00aa7f6a75ce7691549c8d65cd07`, 1710864
  bytes, build tree `v0.1.0-7670-g38fdc5abcc`, Zephyr
  `v4.4.0-9848-gaf17c0c8aa2a`.
- `examples/slint` and `examples/femtovg` built the same way for the X2 (no
  board run in this slice).
- Run: `tools/board.sh --dry-run x2 run <image> <logdir>`, then
  `BOARD_UART=... tools/board.sh x2 run <image> <logdir>` (kexec-dev, a
  development run), on a farm lease of the board, its console and its KVM.
  Before the jump the board was settled with no container running.
- console.txt is the image's part of the run's console, from its first line
  to the reset (the byte the reset garbled is dropped). The runner's own files
  (meta.txt, INDEX.txt, snvs.txt, kexec.log) stay under `records/` on the
  host; what they say is quoted here.

## Verdict lines (verbatim)

- `x2 display: adopt (LCDIF3 scanning a frame buffer), 1920x1080 32 bpp pitch 7680 at 0xb0100000`
- `I: carveout: 0x80000000 (240 MiB) at 0x71000000`
- `triangle: check PASS (every pixel read back)`
- `triangle: PASS`
- `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:PICTURE resets=0 record=594b0414,ff403f80,35706c4e back_after=89s (kexec-dev: a development run, never a row)`

## What the run shows

The entry gives the X2 its own files: the image printed on UART2, armed
WDOG1 (the runner's marker), adopted the LCDIF mode Linux left at
1920x1080, used the 240 MiB carve-out, drew the triangle, passed its check
and left the PICTURE record, then reset the SoC itself; ssh was back 89 s
after the jump. The screen itself was not photographed in this run.

<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# verdin_imx95 M7 stand-in

A `BOARD_ROOT` that adds the Cortex-M7 targets `verdin_imx95/mimx9596/m7` and
`.../m7/ddr` to the board in `driver/boards/toradex/verdin_imx95` (which has
the A55 target only), as another module's board extension (`extend:
verdin_imx95`) does. The devicetrees are minimal (console on LPUART3). Used
by the gate row "verdin_imx95 minimal images" (`tools/check.sh`): an M7 image
with this repository's `driver/` in `ZEPHYR_MODULES` must configure and build
without the A55 board glue or the aarch64 drivers crate
(`CONFIG_YAKOGL_VERDIN_IMX95` is A55 only). Not a board definition to use.

<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 0c50e71c

## What ran

Commit `0c50e71c297f6ef3eda9bf0c272c14b6721e4c5a` (origin/main), the board-common-am62p
stage on the Verdin AM62P: `tools/cts/board-stage.sh am62p common`
(`BOARD_BOOT=uboot-mmc`, `BOARD_UART=file:`).
GT image sha256 `a0a21958a0ff2a7f256843de9194e103f9dfda21b3f7547b3fcced8df132ecf6`,
`YAKOGL_SAMPLE_TREE=0c50e71c2 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

The console lease held the serial bridge, so `board.sh` read the console from a
file that `tools/cts/imx8mp-glmark2-console-relay.py --from-now` filled from the
lease (`lost 0`). Times in the console are the times of the appends.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=97s

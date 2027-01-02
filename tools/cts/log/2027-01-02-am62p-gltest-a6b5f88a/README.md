<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at a6b5f88a

## What ran

Commit `a6b5f88aa2d881c23a15cedb9b2d04111624a62f` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `6480b6334aa1c64279355c1624c2e416fa2eeea1e7e5e8b9b3890024dd99263c`,
`YAKOGL_SAMPLE_TREE=a6b5f88aa YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=97s

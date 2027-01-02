<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 8d778d6e

## What ran

Commit `8d778d6e474a2ad284efb7c6225c4e754e6fed48` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `e2472b21c5de1a960dd1741dcbfd51696b5f40167be1701d5d0a7ca7cbd68a62`,
`YAKOGL_SAMPLE_TREE=8d778d6e4 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

The console was captured from the serial bridge by `board.sh` itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` (and the host name by `<board-host>`)
in the console.

    board.sh am62p GT rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=95s
